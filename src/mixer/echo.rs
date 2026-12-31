//! Keep Discord's headset loopback out of full-screen shares. Only touch
//! Discord on the monitored render endpoint while it is also on Clipify Chat.
use std::collections::{HashMap, HashSet};
use windows::{
    core::{Interface, Result, HSTRING, PCWSTR},
    Win32::{Media::Audio::*, System::Com::*},
};

pub(super) fn discord(pid: u32) -> bool {
    discord_exe(pid).is_some()
}
pub(super) fn image_path(pid: u32) -> Option<String> {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
    }
    Some(String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase())
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(super) struct Client {
    pub name: &'static str,
    pub exe: &'static str,
    pub owner: String,
}

pub(super) fn identify(path: &str) -> Option<Client> {
    let (dir, file) = path.rsplit_once('\\')?;
    let exe = super::setup::DISCORD.into_iter().find(|&x| x == file)?;
    let phoenix = dir
        .split('\\')
        .any(|p| p == "discordphoenix" || p.starts_with("phoenix-"));
    let name = match exe {
        "rustcord.exe" => "RustCord",
        "discordptb.exe" => "Discord PTB",
        "discordcanary.exe" => "Discord Canary",
        "discord_media.exe" => "Discord Phoenix",
        _ if phoenix => "Discord Phoenix",
        _ => "Discord",
    };
    Some(Client {
        name,
        exe,
        owner: if exe == "discord_media.exe" {
            format!(r"{dir}\discord.exe")
        } else {
            path.to_owned()
        },
    })
}

pub(super) fn client(pid: u32) -> Option<Client> {
    let path = image_path(pid)?;
    if path.ends_with(r"\msedgewebview2.exe") {
        return super::detector::webview_owner(pid);
    }
    identify(&path)
}

// Never apply a persisted audio route to the shared WebView2 executable.
pub(super) fn discord_exe(pid: u32) -> Option<&'static str> {
    identify(&image_path(pid)?).map(|c| c.exe)
}

#[test]
fn separate_clients_and_helpers() {
    let phoenix = identify(r"c:\discordphoenix\app\discord.exe").unwrap();
    assert_eq!(phoenix.name, "Discord Phoenix");
    assert_eq!(
        phoenix.owner,
        identify(r"c:\discordphoenix\app\discord_media.exe")
            .unwrap()
            .owner
    );
    assert_ne!(
        phoenix.owner,
        identify(r"c:\discord\app-1\discord.exe").unwrap().owner
    );
    assert_eq!(
        identify(r"c:\programs\rustcord\rustcord.exe").unwrap().name,
        "RustCord"
    );
    assert!(identify(r"c:\other\msedgewebview2.exe").is_none());
    assert!(identify(r"c:\other\phoenix.exe").is_none());
}
struct OwnedMute(ISimpleAudioVolume);
impl Drop for OwnedMute {
    fn drop(&mut self) {
        unsafe {
            if let Err(e) = self.0.SetMute(false, std::ptr::null()) {
                log::warn!("Discord session restore: {e}");
            }
        }
    }
}

pub(super) fn sessions(m: &IAudioSessionManager2) -> Result<Vec<(u32, IAudioSessionControl2)>> {
    unsafe {
        let list = m.GetSessionEnumerator()?;
        let mut active = Vec::new();
        for i in 0..list.GetCount()? {
            let Ok(a) = list
                .GetSession(i)
                .and_then(|s| s.cast::<IAudioSessionControl2>())
            else {
                continue;
            };
            if a.GetState().ok() != Some(AudioSessionStateActive) {
                continue;
            }
            if let Ok(pid) = a.GetProcessId() {
                if pid != 0 {
                    active.push((pid, a));
                }
            }
        }
        Ok(active)
    }
}
pub(super) fn manager(e: &IMMDeviceEnumerator, id: &str) -> Result<IAudioSessionManager2> {
    let name = HSTRING::from(id);
    unsafe {
        e.GetDevice(PCWSTR(name.as_ptr()))?
            .Activate(CLSCTX_ALL, None)
    }
}
struct Pair {
    chat: IAudioSessionManager2,
    phones: IAudioSessionManager2,
}
impl Pair {
    fn open(output: &str) -> Result<Self> {
        let devices = super::list_audio_devices();
        let chat = super::setup::slots(&devices)[1].clone();
        let mut matches = devices
            .iter()
            .filter(|d| d.kind == "render" && d.name == output);
        let d = matches
            .next()
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        if matches.next().is_some()
            || chat.is_empty()
            || d.id == chat
            || super::policy::mixer_slot(d).is_some()
        {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let e: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
        Ok(Self {
            chat: manager(&e, &chat)?,
            phones: manager(&e, &d.id)?,
        })
    }
}
#[derive(Default)]
pub(super) struct Guard {
    pair: Option<Pair>,
    owned: HashMap<String, OwnedMute>,
}
impl Guard {
    pub fn update(&mut self, output: &str, enabled: bool) -> Result<bool> {
        if !enabled {
            *self = Self::default();
            return Ok(false);
        }
        let res = self.sync(output);
        if res.is_err() {
            *self = Self::default();
        }
        res
    }
    fn sync(&mut self, output: &str) -> Result<bool> {
        if self.pair.is_none() {
            self.pair = Some(Pair::open(output)?);
        }
        let pair = self.pair.as_ref().unwrap();
        let chat: HashSet<String> = sessions(&pair.chat)?
            .into_iter()
            .filter_map(|(pid, _)| client(pid).map(|c| c.owner))
            .collect();
        let mut current = HashSet::new();
        let mut protected = false;
        for (pid, session) in sessions(&pair.phones)? {
            if chat.is_empty() || !client(pid).is_some_and(|c| chat.contains(&c.owner)) {
                continue;
            }
            unsafe {
                let ptr = session.GetSessionInstanceIdentifier()?;
                let id = ptr.to_string();
                CoTaskMemFree(Some(ptr.0.cast()));
                let id = id?;
                let vol = session.cast::<ISimpleAudioVolume>()?;
                if !vol.GetMute()?.as_bool() {
                    vol.SetMute(true, std::ptr::null())?;
                    self.owned
                        .entry(id.clone())
                        .or_insert_with(|| OwnedMute(vol.clone()));
                }
                protected |= vol.GetMute()?.as_bool();
                current.insert(id);
            }
        }
        self.owned.retain(|id, _| current.contains(id));
        Ok(protected)
    }
}
#[test]
fn echo_guard_defaults_on() {
    let old: super::voice::Settings = serde_json::from_str(r#"{"gain":2}"#).unwrap();
    assert!(old.echo_guard);
    assert!(old.discord_video);
    let fresh = super::voice::Settings::default();
    assert!(fresh.echo_guard && fresh.discord_video);
    let saved: super::voice::Settings =
        serde_json::from_str(r#"{"discord_video":false,"echo_guard":false,"gain":7}"#).unwrap();
    assert!(!saved.discord_video && !saved.echo_guard);
    assert_eq!(saved.gain, 7);
    assert!(!discord(std::process::id()));
    let off: super::voice::Settings = serde_json::from_str(r#"{"echo_guard":false}"#).unwrap();
    assert!(!off.echo_guard);
}
#[test]
#[ignore = "Live Discord + Clipify Chat required"]
fn live_echo_guard() {
    use windows::Win32::System::WinRT::*;
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    let name = std::env::var("MIXER_TEST_DEVICE").unwrap();
    let mut g = Guard::default();
    assert!(g.update(&name, true).unwrap());
    println!("sessions newly muted: {}", g.owned.len());
    assert!(g.update(&name, true).unwrap());
    assert!(!g.update(&name, false).unwrap());
    assert!(g.owned.is_empty());
    unsafe {
        RoUninitialize();
    }
}
