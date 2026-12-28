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
            let clsid = windows::core::GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
            let policy: DefaultPolicy =
                unsafe { CoCreateInstance(&clsid, None, CLSCTX_ALL) }.map_err(|e| e.to_string())?;
            let endpoint = windows::core::HSTRING::from(old.as_str());
            unsafe {
                (policy.vtable().set)(
                    policy.as_raw(),
                    windows::core::PCWSTR(endpoint.as_ptr()),
                    (r % 3) as i32,
                )
            }
            .ok()
            .map_err(|e| e.to_string())?;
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
