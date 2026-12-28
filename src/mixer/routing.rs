use super::*;
use std::collections::BTreeMap;
use windows::Win32::System::WinRT::*;
#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Rules {
    pub overrides: BTreeMap<String, usize>,
    #[serde(deserialize_with = "read_outputs")]
    pub outputs: [String; 3],
    pub auto: bool,
}
fn read_outputs<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[String; 3], D::Error> {
    let mut ids = Vec::<String>::deserialize(d)?.into_iter();
    Ok(std::array::from_fn(|_| ids.next().unwrap_or_default()))
}
#[test]
fn old_routes_keep_three_outputs() {
    let r: Rules = serde_json::from_str(
        r#"{"auto":true,"outputs":["g","c","m","old"],"overrides":{"custom.exe":3}}"#,
    )
    .unwrap();
    assert_eq!(r.outputs, ["g", "c", "m"]);
    assert_eq!(category("custom.exe", &r), None);
}
pub fn category(exe: &str, rules: &Rules) -> Option<usize> {
    let exe = exe.to_ascii_lowercase();
    if let Some(&v) = rules.overrides.get(&exe) {
        return (v < NAMES.len()).then_some(v);
    }
    if !rules.auto {
        return None;
    }
    super::catalog::lookup(&exe).map(|(_, ch)| ch)
}
#[derive(Clone, Default, PartialEq)]
pub struct Plan {
    pub video_pid: u32,
    pub active: bool,
    pub rules: Rules,
}
#[test]
fn discord_uses_real_chat_output() {
    let mut r = Rules {
        auto: true,
        ..Default::default()
    };
    for exe in setup::DISCORD {
        assert_eq!(category(exe, &r), Some(1));
    }
    r.overrides.insert("discord.exe".into(), 0);
    assert_eq!(category("Discord.exe", &r), Some(0));
}
#[derive(Default)]
pub struct Snapshot {
    pub routed_video_pid: u32,
    pub video_error: Option<String>,
    pub mixer_ids: super::setup::Slots,
    pub inputs: Vec<AudioDevice>,
    pub apps: Vec<AudioApp>,
    pub outputs: Vec<AudioDevice>,
    pub status: HashMap<String, String>,
    pub error: String,
    pub pending: usize,
    pub available: bool,
    pub driver: bool,
}
#[derive(Serialize, Deserialize, Default)]
struct Backup {
    old: String,
    last: String,
}
type Journal = BTreeMap<String, BTreeMap<i32, Backup>>;
fn journal() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir()
            .join(format!("Clipify-probe-routes-{}.json", std::process::id()));
    }
    home().join("mixer-preview-routes.json")
}
fn save(j: &Journal) -> Result<(), String> {
    write_json(&journal(), j)
}
fn route(
    policy: &policy::Policy,
    app: &AudioApp,
    want: Option<&str>,
    journal: &mut Journal,
) -> Result<String, String> {
    let key = app.exe.to_ascii_lowercase();
    if want.is_none() && !journal.contains_key(&key) {
        return Ok("Unchanged".into());
    }
    for role in [0, 1] {
        let current = policy.read(app.pid, role)?;
        let prior = journal.get(&key).and_then(|r| r.get(&role));
        if let Some(previous) = prior {
            if current != previous.last && current != previous.old {
                return Err("Changed in Windows • skipped".into());
            }
        }
        if let Some(id) = want {
            let next = policy::endpoint(id);
            if current == next {
                continue;
            }
            let old = prior.map(|p| p.old.clone()).unwrap_or(current);
            journal.entry(key.clone()).or_default().insert(
                role,
                Backup {
                    old,
                    last: next.clone(),
                },
            );
            save(journal)?;
            policy.set(app.pid, role, &next)?;
        } else if let Some(previous) = prior {
            if current != previous.old {
                policy.set(app.pid, role, &previous.old)?
            }
            let entries = journal.get_mut(&key).unwrap();
            entries.remove(&role);
            if entries.is_empty() {
                journal.remove(&key);
            }
            save(journal)?;
        }
    }
    Ok(if want.is_some() {
        "Assigned"
    } else {
        "Restored"
    }
    .into())
}
#[cfg(test)]
pub(super) fn test_default(
    policy: &policy::Policy,
    pid: u32,
    label: &str,
    id: &str,
) -> cpal::Device {
    use cpal::traits::{DeviceTrait, HostTrait};
    let exe = match label {
        "Gaming" => "valorant.exe",
        "Chat" => "discord.exe",
        "Media" => "opera.exe",
        _ => "probe.exe",
    };
    let rules = Rules {
        auto: true,
        ..Default::default()
    };
    let index = category(exe, &rules).unwrap();
    assert_eq!(NAMES[index], label);
    let app = AudioApp {
        pid,
        exe: exe.into(),
        title: String::new(),
    };
    let mut j = Journal::new();
    let original = [policy.read(pid, 0).unwrap(), policy.read(pid, 1).unwrap()];
    let applied = route(policy, &app, Some(id), &mut j);
    std::thread::sleep(Duration::from_millis(300));
    let device = cpal::default_host().default_output_device();
    let restored = route(policy, &app, None, &mut j);
    println!("{label} applied {applied:?} restore {restored:?}");
    assert!(j.is_empty() && applied.is_ok() && restored.is_ok());
    assert_eq!(
        original,
        [policy.read(pid, 0).unwrap(), policy.read(pid, 1).unwrap()]
    );
    let dev = device.unwrap();
    assert!(
        super::display_name(&dev.name().unwrap()).contains(&format!("Clipify {label}")),
        "Default was {:?}",
        dev.name()
    );
    dev
}
fn prefer_active_client(apps: &mut Vec<AudioApp>, exe: &str, pid: u32) {
    if let Some(app) = apps
        .iter_mut()
        .find(|app| app.exe.eq_ignore_ascii_case(exe))
    {
        app.pid = pid;
    } else {
        apps.push(AudioApp {
            exe: exe.into(),
            pid,
            title: exe.trim_end_matches(".exe").into(),
        });
    }
}
fn scan(plan: &Plan, j: &mut Journal) -> Snapshot {
    // Capture endpoints can arrive after SAR's render endpoints or revert to
    // generic names. Recheck on the existing worker, never on the audio thread.
    let mut devices = super::list_audio_devices();
    if let Err(e) = policy::repair_names(&devices) {
        log::warn!("Clipify device labels: {e}");
    }
    let video = devices
        .iter()
        .find(|d| policy::mixer_slot(d) == Some(4))
        .map(|d| d.id.clone());
    for d in &mut devices {
        d.name = super::display_name(&d.name);
    }
    let mut s = Snapshot {
        mixer_ids: super::setup::slots(&devices),
        inputs: devices
            .iter()
            .filter(|d| d.kind == "capture")
            .cloned()
            .collect(),
        apps: list_audio_apps(),
        outputs: devices.into_iter().filter(|d| d.kind == "render").collect(),
        driver: host::installed(),
        ..Default::default()
    };
    // list_audio_apps deduplicates by EXE. An older Chromium audio session
    // can still be enumerated first when Discord replaces its voice worker.
    if plan.active && plan.video_pid != 0 {
        if let Some(exe) = echo::discord_exe(plan.video_pid) {
            prefer_active_client(&mut s.apps, exe, plan.video_pid);
        }
    }
    s.apps.retain(|a| {
        !matches!(
            a.exe.to_ascii_lowercase().as_str(),
            "clipify-native.exe" | "audiodg.exe" | "system" | "explorer.exe"
        )
    });
    let policy = match policy::Policy::open() {
        Ok(p) => p,
        Err(e) => {
            s.error = format!("Windows routing unavailable • {e}");
            return s;
        }
    };
    s.available = true;
    for app in &s.apps {
        let split = video.is_some()
            && split_discord(plan, &app.exe, app.pid)
            && echo::discord_exe(app.pid).is_some_and(|exe| exe.eq_ignore_ascii_case(&app.exe));
        let dest = category(&app.exe, &plan.rules)
            .map(|k| {
                if split {
                    video.as_deref().unwrap()
                } else {
                    plan.rules.outputs[k].as_str()
                }
            })
            .filter(|id| plan.active && s.outputs.iter().any(|d| d.id == *id));
        let msg = match route(&policy, app, dest, j) {
            Ok(_) if split && dest.is_some() => {
                s.routed_video_pid = app.pid;
                "Chat + Media".into()
            }
            Err(e) if split => {
                // A failed second role must not strand the first on Video.
                let chat = &plan.rules.outputs[1];
                let fallback = (!chat.is_empty() && s.outputs.iter().any(|d| d.id == *chat))
                    .then_some(chat.as_str());
                let msg = match route(&policy, app, fallback, j) {
                    Ok(_) => "Video relay unavailable. Using Chat and retrying.".to_owned(),
                    Err(reason) => format!("Check Discord output in Windows. {reason}"),
                };
                log::warn!("Discord relay route: {e}");
                s.video_error = Some(msg);
                "Check routing".into()
            }
            Ok(msg) => msg,
            Err(e) => format!("Skipped • {e}"),
        };
        s.status.insert(app.exe.clone(), msg);
    }
    s.pending = j.len();
    s
}
fn split_discord(plan: &Plan, exe: &str, pid: u32) -> bool {
    plan.active
        && pid != 0
        && plan.video_pid == pid
        && setup::DISCORD.iter().any(|d| exe.eq_ignore_ascii_case(d))
        && category(exe, &plan.rules) == Some(1)
}
#[test]
fn discord_video_respects_user_routes() {
    let mut plan = Plan::default();
    plan.active = true;
    plan.rules.auto = true;
    plan.video_pid = 9;
    assert!(split_discord(&plan, "Discord.exe", 9));
    assert!(!split_discord(&plan, "Discord.exe", 10));
    assert!(!split_discord(&plan, "firefox.exe", 9));
    plan.rules.overrides.insert("discord.exe".into(), 2);
    assert!(!split_discord(&plan, "Discord.exe", 9));
}
#[test]
fn discord_restart_prefers_live_session_for_each_client() {
    for exe in setup::DISCORD {
        let mut apps = Vec::new();
        prefer_active_client(&mut apps, exe, 21);
        prefer_active_client(&mut apps, &exe.to_uppercase(), 32);
        assert_eq!(apps.len(), 1);
        let mut plan = Plan::default();
        plan.active = true;
        plan.rules.auto = true;
        plan.video_pid = 32;
        assert!(split_discord(&plan, exe, apps[0].pid));
        assert!(!split_discord(&plan, exe, 21));
        plan.video_pid = 0;
        assert!(!split_discord(&plan, exe, 32));
        assert_eq!(category(exe, &plan.rules), Some(1));
    }
}
pub fn launch() -> (Sender<Plan>, Receiver<Snapshot>, thread::JoinHandle<()>) {
    let (tx, rx) = channel::<Plan>();
    let (reply, out) = channel();
    let handle = thread::spawn(move || {
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return;
        }
        let mut j: Journal = match fs::read(journal()) {
            Ok(v) => match serde_json::from_slice(&v) {
                Ok(j) => j,
                Err(_) => {
                    let _ = reply.send(Snapshot {
                        error: "Route backup unreadable. Routing disabled.".into(),
                        ..Default::default()
                    });
                    return;
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Journal::default(),
            Err(e) => {
                let _ = reply.send(Snapshot {
                    error: e.to_string(),
                    ..Default::default()
                });
                return;
            }
        };
        let mut p = Plan::default();
        loop {
            let snapshot = scan(&p, &mut j);
            if reply.send(snapshot).is_err() {
                break;
            }
            match rx.recv_timeout(Duration::from_secs(3)) {
                Ok(v) => p = v,
                Err(RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
            for newer in rx.try_iter() {
                p = newer;
            }
        }
        if !j.is_empty() {
            scan(&Plan::default(), &mut j);
        }
        unsafe { RoUninitialize() }
    });
    (tx, out, handle)
}
#[test]
fn assignments() {
    let mut r = Rules {
        auto: true,
        ..Default::default()
    };
    for (exe, id) in [
        ("VALORANT-Win64-Shipping.exe", 0),
        ("Discord.exe", 1),
        ("chrome.exe", 2),
        ("Opera.exe", 2),
        ("spotify.exe", 2),
    ] {
        assert_eq!(category(exe, &r), Some(id))
    }
    assert_eq!(category("unknown.exe", &r), None);
    r.overrides.insert("opera.exe".into(), 0);
    assert_eq!(category("OPERA.EXE", &r), Some(0));
    r.auto = false;
    assert_eq!(category("chrome.exe", &r), None);
    assert_eq!(category("opera.exe", &r), Some(0));
}
#[test]
#[ignore]
fn reversible_route() {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
    let policy = policy::Policy::open().unwrap();
    let (_stream, _handle) = rodio::OutputStream::try_default().unwrap();
    let pid = std::process::id();
    let id = list_audio_devices()
        .into_iter()
        .find(|d| d.kind == "render" && d.is_default)
        .unwrap()
        .id;
    for role in [0, 1] {
        let before = policy.read(pid, role).unwrap();
        let result = policy.set(pid, role, &policy::endpoint(&id));
        let restore = policy.set(pid, role, &before);
        assert_eq!(policy.read(pid, role).unwrap(), before);
        restore.unwrap();
        result.unwrap();
    }
}
