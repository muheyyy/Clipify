use std::{io, path::Path};
use winreg::{enums::*, RegKey};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "Clipify Native";

fn command(exe: &Path) -> String {
    format!(r#""{}" --autostart"#, exe.display().to_string().replace('/', "\\"))
}
pub fn enabled() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<String, _>(NAME))
        .is_ok_and(|value| value.eq_ignore_ascii_case(&command(&exe)))
}
pub fn set(on: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    write(&key, &exe, on)
}
// A successful in-app upgrade can move a preview into Program Files.
// Migrate only the entry belonging to the copy that requested the update.
pub fn after_update(old: &Path, installed: &Path) -> io::Result<()> {
    if old == installed || !installed.is_file() {return Ok(());}
    let key=RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN, KEY_READ | KEY_SET_VALUE)?;
    migrate(&key, old, installed)
}

fn migrate(key: &RegKey, old: &Path, installed: &Path) -> io::Result<()> {
    if key.get_value::<String,_>(NAME).is_ok_and(|v| v.eq_ignore_ascii_case(&command(old))) {
        write(key,installed,true)?;
    }
    Ok(())
}
fn write(key: &RegKey, exe: &Path, on: bool) -> io::Result<()> {
    let value = command(exe);
    if on {
        if value.encode_utf16().count() >= 260 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Startup path too long",
            ));
        }
        key.set_value(NAME, &value)?;
    } else if key
        .get_value::<String, _>(NAME)
        .is_ok_and(|s| s.eq_ignore_ascii_case(&value))
    {
        key.delete_value(NAME)?;
    }
    Ok(())
}

#[test]
fn quoted_startup() {
    assert_eq!(command(Path::new(r"C:\Program Files\Clipify Native/clipify-native.exe")),
        command(Path::new(r"C:\Program Files\Clipify Native\clipify-native.exe")));
    assert_eq!(
        command(Path::new(
            r"C:\Program Files\Clipify Native\clipify-native.exe"
        )),
        r#""C:\Program Files\Clipify Native\clipify-native.exe" --autostart"#
    );
}
#[test]
#[ignore = "Uses a disposable registry subkey outside Windows startup"]
fn isolated_toggle() {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let path = format!(r"Software\ClipifyNativeTest-{}", std::process::id());
    let (key, _) = root.create_subkey(&path).unwrap();
    let exe = std::env::current_exe().unwrap();
    write(&key, &exe, true).unwrap();
    assert_eq!(key.get_value::<String, _>(NAME).unwrap(), command(&exe));
    let next = Path::new(r"C:\Program Files\Clipify Native\clipify-native.exe");
    migrate(&key, next, next).unwrap();
    assert_eq!(key.get_value::<String,_>(NAME).unwrap(),command(&exe));
    migrate(&key, &exe, next).unwrap();
    assert_eq!(key.get_value::<String,_>(NAME).unwrap(),command(next));
    write(&key, next, false).unwrap();
    migrate(&key, &exe, next).unwrap();
    assert!(key.get_value::<String, _>(NAME).is_err());
    drop(key);
    root.delete_subkey(path).unwrap();
}
