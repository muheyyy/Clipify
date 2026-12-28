#![windows_subsystem = "windows"]
#[path = "../src/msi.rs"]
mod msi;
use std::{fs, io::Read, os::windows::fs::OpenOptionsExt};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
const PACKAGE: &[u8] = include_bytes!(env!("CLIPIFY_SETUP_MSI"));

fn setup() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "Clipify-Setup-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_millis()
    ));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("Clipify.msi");
    let log = dir.join("install.log");
    let install = || -> Result<u32, String> {
        fs::write(&path, PACKAGE).map_err(|e| e.to_string())?;
        let mut lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        (&mut lock)
            .take(PACKAGE.len() as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes != PACKAGE {
            return Err("Installer verification failed".into());
        }
        drop(bytes);
        msi::run(&path, &log, false)
    };
    let result = install();
    let _ = fs::remove_file(&path);
    match result? {
        0 | 1602 => {
            let _ = fs::remove_file(&log);
            let _ = fs::remove_dir(&dir);
            Ok(())
        }
        3010 => {
            alert(
                "Restart Windows to finish installing Clipify.",
                MB_ICONINFORMATION,
            );
            Ok(())
        }
        code => Err(format!(
            "Windows Installer returned {code}.\n\nSetup log\n{}",
            log.display()
        )),
    }
}
fn alert(msg: &str, icon: u32) {
    let text: Vec<u16> = msg.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            windows_sys::w!("Clipify Setup"),
            MB_OK | icon,
        );
    }
}
fn main() {
    if let Err(e) = setup() {
        alert(&e, MB_ICONERROR);
        std::process::exit(1);
    }
}
