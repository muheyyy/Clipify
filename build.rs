use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/clipify.ico");
    println!("cargo:rerun-if-changed=assets/mixer.ico");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("clipify.res");
    let rc = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            let root = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
            fs::read_dir(root)
                .ok()?
                .flatten()
                .map(|d| d.path().join("x64/rc.exe"))
                .filter(|p| p.is_file())
                .max()
        })
        .unwrap_or_else(|| "rc.exe".into());
    let version = env!("CARGO_PKG_VERSION");
    let numeric = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let script = out.with_extension("rc");
    fs::write(
        &script,
        fs::read_to_string("app.rc")
            .unwrap()
            .replace("APP_NUM", &numeric)
            .replace("APP_VERSION", &format!("{version:?}")),
    )
    .unwrap();
    let status = Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&out)
        .arg(script)
        .status()
        .expect("Install Windows SDK or set RC to rc.exe");
    assert!(status.success(), "Could not compile Windows resources");
    println!("cargo:rustc-link-arg-bin=clipify-native={}", out.display());
    if env::var_os("CARGO_FEATURE_SETUP_EXE").is_some() {
        println!("cargo:rustc-link-arg-bin=clipify-setup={}", out.display());
    }
}
