use std::{ffi::OsStr, os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::{
    Foundation::*,
    System::Threading::*,
    UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
};

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

fn arguments(msi: &Path, log: &Path, passive: bool) -> Result<String, String> {
    for path in [msi, log] {
        if !path.is_absolute() || path.to_str().is_none_or(|s| s.contains(['"', '\0'])) {
            return Err("Invalid setup path".into());
        }
    }
    Ok(format!(
        "/i \"{}\" {} /norestart /L*v \"{}\"",
        msi.display(),
        if passive { "/passive" } else { "" },
        log.display()
    ))
}

// The caller holds a read lock on the validated package until Windows Installer exits.
pub fn run(msi: &Path, log: &Path, passive: bool) -> Result<u32, String> {
    let params = wide(OsStr::new(&arguments(msi, log, passive)?));
    let verb = wide(OsStr::new("runas"));
    let mut system = [0u16; 512];
    unsafe {
        let len = windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            system.as_mut_ptr(),
            system.len() as u32,
        ) as usize;
        if len == 0 || len >= system.len() {
            return Err("Windows system directory unavailable".into());
        }
        let dir = std::path::PathBuf::from(String::from_utf16_lossy(&system[..len]));
        let exe = wide(dir.join("msiexec.exe").as_os_str());
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as _;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpVerb = verb.as_ptr();
        info.lpFile = exe.as_ptr();
        info.lpDirectory = system.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 {
            let code = GetLastError();
            if code == ERROR_CANCELLED {
                return Ok(1602);
            }
            return Err(format!("Could not start Windows Installer ({code})"));
        }
        let h = info.hProcess;
        if h.is_null() {
            return Err("Missing installer process".into());
        }
        let mut code = 0;
        let done = WaitForSingleObject(h, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(h, &mut code) != 0;
        CloseHandle(h);
        if done {
            Ok(code)
        } else {
            Err("Cannot determine Windows Installer status".into())
        }
    }
}

#[test]
fn installer_paths_and_ui() {
    let file = Path::new(r"C:\My Files\Clipify.msi");
    let log = Path::new(r"C:\My Files\update.log");
    assert_eq!(
        arguments(file, log, true).unwrap(),
        r#"/i "C:\My Files\Clipify.msi" /passive /norestart /L*v "C:\My Files\update.log""#
    );
    assert!(!arguments(file, log, false).unwrap().contains("/passive"));
    assert!(arguments(Path::new("relative.msi"), log, false).is_err());
    assert!(arguments(Path::new("C:\\foo\".msi"), log, true).is_err());
}
