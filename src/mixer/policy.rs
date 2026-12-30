use std::ffi::c_void;
use windows::core::{Interface, HRESULT, HSTRING};
use windows::Win32::System::WinRT::*;

// Windows' internal per-app render preferences. Only use the two known IIDs.
// Unlike global defaults, these settings are scoped to a running application.
#[repr(C)]
pub struct Table {
    base: windows::core::IInspectable_Vtbl,
    reserved: [usize; 19],
    set: unsafe extern "system" fn(*mut c_void, u32, i32, i32, *mut c_void) -> HRESULT,
    get: unsafe extern "system" fn(*mut c_void, u32, i32, i32, *mut HSTRING) -> HRESULT,
}
windows_core::imp::define_interface!(Modern, Table, 0xab3d4648_e242_459f_b02f_541c70306324);
windows_core::imp::define_interface!(Legacy, Table, 0x2a59116d_6c4f_45e0_a74f_707e3fef9258);
pub struct Policy(Modern);
impl Policy {
    pub fn open() -> Result<Self, String> {
        let class = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
        unsafe {
            RoGetActivationFactory::<Modern>(&class)
                .or_else(|_| {
                    RoGetActivationFactory::<Legacy>(&class).map(|p| Modern::from_raw(p.into_raw()))
                })
                .map(Self)
                .map_err(|e| e.to_string())
        }
    }
    pub fn read(&self, pid: u32, role: i32) -> Result<String, String> {
        let mut id = HSTRING::new();
        let hr = unsafe { (self.0.vtable().get)(self.0.as_raw(), pid, 0, role, &mut id) };
        if hr.0 as u32 == 0x80070490 {
            return Ok(String::new());
        }
        hr.ok().map_err(|e| e.to_string())?;
        Ok(id.to_string_lossy())
    }
    pub fn set(&self, pid: u32, role: i32, value: &str) -> Result<(), String> {
        let id = HSTRING::from(value);
        let raw = if value.is_empty() {
            std::ptr::null_mut()
        } else {
            unsafe { std::mem::transmute_copy(&id) }
        };
        unsafe { (self.0.vtable().set)(self.0.as_raw(), pid, 0, role, raw) }
            .ok()
            .map_err(|e| e.to_string())?;
        if !self.read(pid, role)?.eq_ignore_ascii_case(value) {
            return Err("Windows did not retain this preference".into());
        }
        Ok(())
    }
}
pub fn endpoint(id: &str) -> String {
    format!(
        r"\\?\SWD#MMDEVAPI#{}#{{e6327cad-dcec-4949-ae8a-991e976a79d2}}",
        id
    )
}
#[test]
#[ignore]
fn routing_read_only() {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
    let policy = Policy::open().unwrap();
    let apps = super::list_audio_apps();
    println!("{} sessions", apps.len());
    for app in apps {
        for role in 0..2 {
            let result = policy.read(app.pid, role);
            println!("role {role} {:?}", result.as_ref().map(|x| x.len()));
            assert!(result.is_ok())
        }
    }
    drop(policy);
    unsafe { RoUninitialize() }
}

// Remember each Windows playback role independently. Only undo automatic
// changes to our own newly published endpoints, never an unrelated device.
#[repr(C)]
pub struct DefaultsTable {
    base: windows::core::IUnknown_Vtbl,
    reserved: [usize; 9],
    set_property: unsafe extern "system" fn(
        *mut c_void,
        windows::core::PCWSTR,
        i32,
        *const windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY,
        *const LabelValue,
    ) -> HRESULT,
    set: unsafe extern "system" fn(*mut c_void, windows::core::PCWSTR, i32) -> HRESULT,
}
windows_core::imp::define_interface!(
    DefaultPolicy,
    DefaultsTable,
    0xf8679f50_850a_41cf_9c72_430f290290c8
);
use windows::Win32::{Media::Audio::*, System::Com::*};
pub struct Defaults {
    enumerator: IMMDeviceEnumerator,
    original: [Option<String>; 6],
}
impl Defaults {
    fn id(e: &IMMDeviceEnumerator, r: usize) -> Option<String> {
        unsafe {
            let d = e
                .GetDefaultAudioEndpoint(
                    if r < 3 { eRender } else { eCapture },
                    ERole((r % 3) as i32),
                )
                .ok()?;
            let ptr = d.GetId().ok()?;
            let id = ptr.to_string().ok();
            CoTaskMemFree(Some(ptr.0.cast()));
            id
        }
    }
    pub fn capture() -> Result<Self, String> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(|e| e.to_string())?;
        let original = std::array::from_fn(|r| Self::id(&enumerator, r));
        Ok(Self {
            enumerator,
            original,
        })
    }
    pub fn restore(&self) -> Result<(), String> {
        let devices = super::list_audio_devices();
        for (r, old) in self.original.iter().enumerate() {
            let Some(old) = old else { continue };
            let Some(new) = Self::id(&self.enumerator, r) else {
                continue;
            };
            if &new == old
                || !devices
                    .iter()
                    .any(|d| d.id == new && mixer_slot(d).is_some())
            {
                continue;
            }
            if !devices.iter().any(|d| &d.id == old) {
                return Err("Previous playback device disconnected".into());
            }
            set_default(old, (r % 3) as i32)?;
        }
        Ok(())
    }
    pub fn unchanged(&self) -> bool {
        self.original
            .iter()
            .enumerate()
            .all(|(r, id)| Self::id(&self.enumerator, r) == *id)
    }
}
// Windows caches the original description by endpoint ID across SAR sessions.
// Only upgrade unmodified Clipify labels. Never replace a custom user name.
#[repr(C)]
struct LabelValue {
    kind: u16,
    reserved: [u16; 3],
    text: *const u16,
    padding: usize,
}
pub const ENDPOINT_IDS: [usize; 5] = [0, 1, 2, 4, 6];
fn parse_slot(kind: &str, slot: &str) -> Option<usize> {
    let raw = slot.strip_prefix("ClipifyMixer")?.parse::<usize>().ok()?;
    let i = ENDPOINT_IDS.iter().position(|&n| n == raw)?;
    (kind == if i == 3 { "capture" } else { "render" }).then_some(i)
}
#[test]
fn slot_does_not_depend_on_label() {
    for (i, n) in ENDPOINT_IDS.iter().enumerate() {
        let id = format!("ClipifyMixer{n}");
        assert_eq!(
            parse_slot(if i == 3 { "capture" } else { "render" }, &id),
            Some(i)
        );
        assert_eq!(
            parse_slot(if i == 3 { "render" } else { "capture" }, &id),
            None
        );
    }
    assert_eq!(parse_slot("render", "ClipifyMixer3"), None);
    assert_eq!(parse_slot("capture", "ClipifyMixer5"), None);
}
pub fn playback_slot(id: &str) -> Option<usize> {
    parse_slot("render", &endpoint_key("render", id)?).filter(|i| *i < 3)
}
pub fn mixer_slot(d: &super::AudioDevice) -> Option<usize> {
    parse_slot(&d.kind, &endpoint_key(&d.kind, &d.id)?)
}
pub fn retired(kind: &str, id: &str) -> bool {
    matches!(
        (kind, endpoint_key(kind, id).as_deref()),
        ("render", Some("ClipifyMixer3")) | ("capture", Some("ClipifyMixer5"))
    )
}
fn endpoint_key(kind: &str, id: &str) -> Option<String> {
    let (_, guid) = id.split_once("}.{")?;
    let flow = if kind == "capture" {
        "Capture"
    } else {
        "Render"
    };
    let path = format!(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\{flow}\{{{guid}\Properties"
    );
    let props = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(path)
        .ok()?;
    let slot: String = props
        .get_value("{f4b15b6f-8c3f-48b6-a115-42fde19ef05b},0")
        .ok()?;
    Some(slot)
}
fn needs_label(name: &str, n: &str) -> bool {
    name.is_empty()
        || name == "⭐ Clipify (Synchronous Audio Router)"
        || name == format!("⭐ Clipify {n} ({n})")
        || name == format!("Clipify {n} ({n})")
        || name == format!("⭐ Clipify {n} ()")
        || name == format!("⭐ Clipify {n} (Synchronous Audio Router)")
        || name == format!("Clipify {n} (Synchronous Audio Router)")
}
#[test]
fn delayed_capture_names() {
    for (slot, n) in [(3, "Microphone")] {
        assert_eq!(super::setup::LABELS[slot], n);
        assert!(needs_label("⭐ Clipify (Synchronous Audio Router)", n));
        assert!(!needs_label(&format!("⭐ Clipify ({n})"), n));
        assert!(!needs_label("My custom input", n));
    }
}
pub fn upgrade_names() -> windows::core::Result<()> {
    repair_names(&super::list_audio_devices())
}
pub fn repair_names(devices: &[super::AudioDevice]) -> windows::core::Result<()> {
    use windows::{
        core::{GUID, PCWSTR},
        Win32::UI::Shell::PropertiesSystem::PROPERTYKEY,
    };
    let clsid = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    let mut policy: Option<DefaultPolicy> = None;
    let key = PROPERTYKEY {
        fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc),
        pid: 6,
    };
    for d in devices {
        let Some(slot) = mixer_slot(&d) else { continue };
        let n = super::setup::LABELS.get(slot).copied().unwrap_or("Video");
        if !needs_label(&d.name, n) {
            continue;
        }
        if policy.is_none() {
            policy = Some(unsafe { CoCreateInstance(&clsid, None, CLSCTX_ALL) }?);
        }
        let policy = policy.as_ref().unwrap();
        let id = HSTRING::from(d.id.as_str());
        let desc = PROPERTYKEY {
            fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
            pid: 2,
        };
        for (key, label) in [(&key, n), (&desc, "⭐ Clipify")] {
            let text = HSTRING::from(label);
            // Device descriptions require VT_LPWSTR. Keep the UTF-16 data alive for the call.
            let value = LabelValue {
                kind: 31,
                reserved: [0; 3],
                text: text.as_ptr(),
                padding: 0,
            };
            unsafe {
                (policy.vtable().set_property)(policy.as_raw(), PCWSTR(id.as_ptr()), 0, key, &value)
            }
            .ok()?;
        }
    }
    Ok(())
}
#[test]
#[ignore]
fn migrate_mixer_names() {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap() };
    upgrade_names().unwrap();
}

fn set_default(id: &str, role: i32) -> Result<(), String> {
    let clsid = windows::core::GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    let policy: DefaultPolicy =
        unsafe { CoCreateInstance(&clsid, None, CLSCTX_ALL) }.map_err(|e| e.to_string())?;
    let endpoint = HSTRING::from(id);
    unsafe {
        (policy.vtable().set)(policy.as_raw(), windows::core::PCWSTR(endpoint.as_ptr()), role)
    }.ok().map_err(|e| e.to_string())
}

// Windows does not tell us who changed a role. Limit recovery to the specific
// Steam render device and leave all other manual choices alone.
fn steam_speakers(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "steam streaming speakers" || n.ends_with("(steam streaming speakers)")
}

#[derive(Default)]
struct Drift {
    pending: Option<(String, std::time::Instant)>,
    attempted: Option<std::time::Instant>,
    manual: bool,
}

impl Drift {
    fn repair(&mut self, now: std::time::Instant, expected: &str, current: &str,
              steam: bool, enabled: bool) -> bool {
        use std::time::Duration;
        if current == expected {
            self.pending = None;
            self.manual = false;
            return false;
        }
        if !steam { self.manual = true; }
        if !enabled || self.manual {
            self.pending = None;
            return false;
        }
        if self.pending.as_ref().is_none_or(|(id,_)| id != current) {
            self.pending = Some((current.to_owned(),now));
            return false;
        }
        if now.duration_since(self.pending.as_ref().unwrap().1) < Duration::from_secs(2)
            || self.attempted.is_some_and(|t| now.duration_since(t) < Duration::from_secs(60)) {
            return false;
        }
        self.attempted = Some(now);
        self.pending = None;
        true
    }
}

#[derive(Default)]
pub(super) struct Playback {
    applied: Option<[String; 3]>,
    previous: [Option<String>; 3],
    drift: [Drift; 3],
}

impl Playback {
    pub fn update(&mut self, outputs: Option<&[String; 3]>, devices: &[super::AudioDevice], enabled: bool) -> Result<(),String> {
        let target = outputs.map(|ids| [ids[0].clone(), ids[0].clone(), ids[1].clone()]);
        if self.applied == target {
            let Some(ids) = target else {return Ok(())};
            let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(|e| e.to_string())?;
            let now = std::time::Instant::now();
            let mut failed = false;
            for (r, expected) in ids.iter().enumerate() {
                let Some(current) = Defaults::id(&enumerator,r) else {
                    self.drift[r].pending = None;
                    continue;
                };
                let Some(device) = devices.iter().find(|d| d.kind=="render" && d.id==current) else {
                    self.drift[r].pending = None;
                    continue;
                };
                if !self.drift[r].repair(now,expected,&current,steam_speakers(&device.name),enabled) {continue;}
                // Re-read just before writing in case a user switched during the scan.
                if Defaults::id(&enumerator,r).as_ref()!=Some(&current) {continue;}
                let ok = set_default(expected,r as i32).is_ok()
                    && Defaults::id(&enumerator,r).as_ref()==Some(expected);
                super::diagnostics::event(format!("Steam playback recovery role={r} verified={ok}"));
                failed |= !ok;
            }
            return if failed {Err("Windows did not restore Clipify playback. Check Sound settings.".into())} else {Ok(())};
        }
        self.drift = Default::default();
        let defaults = Defaults::capture()?;
        self.change(target, |r| Defaults::id(&defaults.enumerator, r),
            |r, id| set_default(id, r as i32))
    }

    fn change(&mut self, target: Option<[String;3]>, read: impl Fn(usize)->Option<String>,
              set: impl Fn(usize, &str)->Result<(),String>) -> Result<(),String> {
        if self.applied == target { return Ok(()); }
        if self.applied.is_some() {
            self.restore_owned(&read, &set)?;
        }
        let Some(ids) = target else {return Ok(())};
        let original: [Option<String>;3] = std::array::from_fn(&read);
        if original.iter().any(Option::is_none) {
            return Err("Waiting for Windows playback defaults".into());
        }
        self.applied = Some(ids.clone());
        for r in 0..3 {
            if original[r].as_ref() == Some(&ids[r]) { continue; }
            self.previous[r] = original[r].clone();
            if let Err(e) = set(r,&ids[r]) {
                self.restore_owned(&read, &set)?;
                return Err(format!("Windows playback defaults unavailable: {e}"));
            }
        }
        if (0..3).any(|r| read(r).as_ref()!=Some(&ids[r])) {
            self.restore_owned(&read, &set)?;
            return Err("Windows did not keep Gaming and Chat defaults. Retrying…".into());
        }
        super::diagnostics::event("Windows playback defaults verified: Gaming / Gaming / Chat".into());
        Ok(())
    }

    fn restore_owned(&mut self, read: &impl Fn(usize)->Option<String>,
                     set: &impl Fn(usize,&str)->Result<(),String>) -> Result<(), String> {
        let Some(ids) = &self.applied else {return Ok(())};
        let mut failed = false;
        for (r, prior) in self.previous.iter_mut().enumerate() {
            let Some(id) = prior.as_ref() else {continue};
            if read(r).as_ref() == Some(&ids[r]) && set(r,id).is_err() {
                failed = true;
                continue;
            }
            *prior = None;
        }
        if failed { return Err("Could not restore a previous Windows output. Check Sound settings.".into()); }
        self.applied = None;
        Ok(())
    }
}
impl Drop for Playback {
    fn drop(&mut self) {
        if let Err(e) = self.update(None, &[], false) { super::diagnostics::event(e); }
    }
}

#[test]
fn playback_ownership_and_rollback() {
    use std::cell::RefCell;
    let initial = ["speaker".to_string(),"headset".to_string(),"calls".to_string()];
    let desired = ["gaming".to_string(),"gaming".to_string(),"chat".to_string()];
    let current = RefCell::new(initial.clone());
    let read = |r:usize| Some(current.borrow()[r].clone());
    let write = |r:usize,id:&str| {current.borrow_mut()[r]=id.to_owned(); Ok(())};
    let mut lease = Playback::default();
    assert!(lease.change(Some(desired.clone()),read,|r,id| {
        if r==2 {Err("rejected".into())} else {write(r,id)}
    }).is_err());
    assert_eq!(*current.borrow(),initial);
    lease.change(Some(desired.clone()),read,write).unwrap();
    assert_eq!(*current.borrow(),desired);
    write(1,"manual").unwrap();
    lease.change(Some(desired),read,write).unwrap();
    assert_eq!(current.borrow()[1],"manual");
    lease.change(None,read,write).unwrap();
    assert_eq!(*current.borrow(),["speaker","manual","calls"]);
}

#[test]
fn steam_recovery_is_scoped_debounced_and_bounded() {
    use std::time::{Instant,Duration};
    let now = Instant::now();
    let mut role = Drift::default();
    let mut tick = |s, current: &str, enabled| role.repair(now + Duration::from_secs(s),
        "chat", current, steam_speakers(current), enabled);
    let steam = "Lautsprecher (Steam Streaming Speakers)";
    assert!(!tick(0,steam,true));
    assert!(!tick(1,steam,true));
    assert!(tick(3,steam,true));
    assert!(!tick(6,steam,true));
    assert!(!tick(9,steam,true));
    assert!(!tick(70,"chat",true));
    assert!(!tick(71,steam,true));
    assert!(!tick(74,"Headphones",true));
    assert!(!tick(77,steam,true));
    assert!(!tick(81,steam,true));
    assert!(!tick(84,"chat",true));
    assert!(!tick(85,steam,false));
    assert!(!tick(90,steam,false));
    assert!(!tick(91,steam,true));
    assert!(tick(94,steam,true));
    assert!(!steam_speakers("Steam Streaming Microphone"));
    assert!(steam_speakers("Steam Streaming Speakers"));
    assert!(steam_speakers("Speakers (Steam Streaming Speakers)"));
    assert!(!steam_speakers("My Steam Streaming Speakers test"));
    let cfg: super::voice::Settings=serde_json::from_str(r#"{"gate":false}"#).unwrap();
    assert!(cfg.recover_steam && cfg.playback_defaults && !cfg.gate);
}
