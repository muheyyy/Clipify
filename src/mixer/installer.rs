use sha2::{Digest, Sha256};
use std::{
    fs::OpenOptions,
    io::Read,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    process::Command,
};
pub const URL: &str = "https://github.com/eiz/SynchronousAudioRouter/releases/tag/v0.14.0";
const SHA: &str = "cc3a22c972927ce7c0773118d79ef2e0369b700d12607aebc77959c552255de6";
fn verify(path: &std::path::Path) -> Result<std::fs::File, String> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(4_000_001)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if format!("{:x}", Sha256::digest(&bytes)) != SHA {
        return Err("Unexpected installer hash. Setup cancelled.".into());
    }
    Ok(file)
}
pub enum Outcome {
    Ready,
    Restart,
    Cancelled,
}
pub fn install() -> Result<Outcome, String> {
    let system =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows path unavailable")?)
            .join("System32");
    let dir = std::env::temp_dir().join(format!(
        "ClipifyMixer-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_millis()
    ));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("SynchronousAudioRouter-0.14.0.433-x64.msi");
    let result = (|| {
        let status=Command::new(system.join("curl.exe")).creation_flags(0x08000000).args(["-q","--proto","=https","--proto-redir","=https","-fsSL","--max-filesize","4000000","--max-time","120","-o"]).arg(&path).arg("https://github.com/eiz/SynchronousAudioRouter/releases/download/v0.14.0/SynchronousAudioRouter-0.14.0.433-x64.msi").status().map_err(|e|e.to_string())?;
        if !status.success() {
            return Err("Could not download SAR from GitHub.".into());
        }
        let _verified = verify(&path)?;
        let status = Command::new(system.join("msiexec.exe"))
            .arg("/i")
            .arg(&path)
            .arg("/norestart")
            .status()
            .map_err(|e| e.to_string())?;
        match status.code() {
            Some(0) => Ok(Outcome::Ready),
            Some(3010) => Ok(Outcome::Restart),
            Some(1602) => Ok(Outcome::Cancelled),
            _ => Err(format!("Installer exited with {status}")),
        }
    })();
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_dir(dir);
    result
}
#[test]
#[ignore]
fn verify_reference() {
    assert!(verify(std::path::Path::new("../../sar-review/sar.msi")).is_ok());
    assert!(verify(std::path::Path::new("Cargo.toml")).is_err());
}
