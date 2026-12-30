use super::*;
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use std::{
    io::Read,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    process::Command,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/muheyyy/Clipify/releases/latest";
type Result<T> = std::result::Result<T, String>;
fn parts(s: &str) -> Option<[u16; 3]> {
    let mut it = s.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let p = it.next()?;
        *n = p.parse().ok()?;
        if n.to_string() != p {
            return None;
        }
    }
    (it.next().is_none() && v[0] <= 255 && v[1] <= 255).then_some(v)
}
fn newer(s: &str) -> bool {
    parts(s).is_some_and(|v| v > parts(VERSION).unwrap())
}
fn name(v: &str) -> String {
    format!("Clipify-Native-{v}-x64.msi")
}
fn dir() -> PathBuf {
    home().join("updates")
}
fn system(file: &str) -> Command {
    let mut cmd = Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join(file),
    );
    cmd.creation_flags(0x08000000);
    cmd
}
fn fetch(url: &str, max: usize) -> Result<Vec<u8>> {
    let out = system("curl.exe")
        .args([
            "-q",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-fsSL",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--max-time",
            "90",
            "--max-filesize",
            &max.to_string(),
            "-A",
            "Clipify-Native",
            url,
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() || out.stdout.len() > max {
        return Err(format!("GitHub request failed ({})", out.status));
    }
    Ok(out.stdout)
}
fn verify(v: &str, bytes: &[u8], sig: &[u8]) -> Result<()> {
    let key = VerifyingKey::from_sec1_bytes(include_bytes!("../assets/update.pub"))
        .map_err(|e| e.to_string())?;
    let signature = Signature::from_slice(sig).map_err(|e| e.to_string())?;
    let mut data = format!("Clipify Native {v}\n").into_bytes();
    data.extend_from_slice(bytes);
    key.verify(&data, &signature)
        .map_err(|_| "Invalid update signature".into())
}
fn check() -> Result<State> {
    let release: serde_json::Value =
        serde_json::from_slice(&fetch(API, 1048576)?).map_err(|e| e.to_string())?;
    let tag = release["tag_name"].as_str().ok_or("Missing release tag")?;
    let v = tag.strip_prefix('v').ok_or("Expected vX.Y.Z")?;
    parts(v).ok_or("Invalid version")?;
    if !newer(v) {
        return Ok(State::Current);
    }
    let assets = release["assets"]
        .as_array()
        .ok_or("Missing release assets")?;
    for file in [name(v), format!("{}.sig", name(v))] {
        if !assets.iter().any(|a| a["name"].as_str() == Some(&file)) {
            return Err("Missing installer or signature".into());
        }
    }
    Ok(State::Available(v.into()))
}
fn download(v: String) -> Result<State> {
    if !newer(&v) {
        return Err("Invalid upgrade".into());
    }
    let file = name(&v);
    let url = format!("https://github.com/muheyyy/Clipify/releases/download/v{v}/{file}");
    let sig = fetch(&format!("{url}.sig"), 256)?;
    let bytes = fetch(&url, 67108864)?;
    verify(&v, &bytes, &sig)?;
    fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    fs::write(dir().join(&file), bytes).map_err(|e| e.to_string())?;
    fs::write(dir().join(format!("{file}.sig")), sig).map_err(|e| e.to_string())?;
    Ok(State::Ready(v))
}
pub enum State {
    Idle,
    Checking,
    Current,
    Available(String),
    Downloading,
    Ready(String),
    Failed,
}
pub struct Updates {
    running: bool,
    busy: bool,
    show_dialog: bool,
    announce: bool,
    state: State,
    rx: Option<Receiver<Result<State>>>,
    last: Option<Instant>,
}
impl Default for Updates {
    fn default() -> Self {
        Self {
            running:false,
            busy:false,
            show_dialog: false,
            announce: false,
            state: State::Idle,
            rx: None,
            last: None,
        }
    }
}
impl Updates {
    pub fn session(&mut self,running:bool,busy:bool){self.running=running;self.busy=busy;}
    fn start(&mut self, version: Option<String>) {
        self.last = Some(Instant::now());
        self.state = if version.is_some() {
            State::Downloading
        } else {
            State::Checking
        };
        let (tx, rx) = channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(match version {
                Some(v) => download(v),
                None => check(),
            });
        });
    }
    pub fn poll(&mut self, auto: bool) {
        if let Some(rx) = &self.rx {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Disconnected) => Err("Update worker stopped".into()),
                _ => return,
            };
            self.rx = None;
            self.state = result.unwrap_or_else(|e| {
                log(&e);
                State::Failed
            });
            self.announce = matches!(self.state, State::Available(_));
        }
        if auto
            && matches!(self.state, State::Idle | State::Current | State::Failed)
            && self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(21600))
        {
            self.start(None);
        }
    }
    fn dot(ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(16., 18.), Sense::hover());
        let pulse = ui.input(|i| (i.time * std::f64::consts::TAU / 2.4).sin()) as f32;
        let red = |alpha| Color32::from_rgba_unmultiplied(255, 66, 82, alpha);
        ui.painter().circle_filled(r.center(), 8., red((30. + 13. * pulse) as u8));
        ui.painter().circle_filled(r.center(), 4.5, red((210. + 45. * pulse) as u8));
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }

    pub fn badge_label(&self, de: bool) -> Option<&'static str> {
        Some(match self.state {
            State::Available(_) => if de { "Update verfügbar" } else { "Update available" },
            State::Ready(_) => if de { "Update bereit" } else { "Update ready" },
            State::Downloading => if de { "Update wird geladen…" } else { "Downloading…" },
            _ => return None,
        })
    }

    pub fn badge(&mut self, ui: &mut Ui, de: bool) {
        let Some(label) = self.badge_label(de) else { return };
        let button = ui.button(RichText::new(label).strong());
        Self::dot(ui);
        if button.clicked() {
            self.announce = false;
            self.show_dialog = true;
        }
    }

    pub fn dialog(&mut self, ctx: &Context, de: bool, busy: bool) -> bool {
        if self.announce && !busy {
            self.announce = false;
            self.show_dialog = true;
        }
        if !self.show_dialog { return false; }
        let mut close = false;
        let mut install = false;
        let modal = Modal::new(Id::new("clipify-update")).show(ctx, |ui| {
            ui.set_width(386.);
            ui.add_space(6.);
            ui.horizontal(|ui| {
                Self::dot(ui);
                ui.heading(match self.state {
                    State::Ready(_) => if de { "Update bereit" } else { "Update ready" },
                    State::Failed => if de { "Update fehlgeschlagen" } else { "Update failed" },
                    State::Checking | State::Current => "Updates",
                    _ => if de { "Update verfügbar" } else { "Update available" },
                });
            });
            ui.add_space(8.);
            if let State::Available(v) | State::Ready(v) = &self.state {
                ui.strong(format!("Clipify   v{VERSION}   →   v{v}"));
            }
            ui.add_space(8.);
            install = self.controls(ui, de);
            ui.add_space(8.);
            close = ui.button(if de { "Später" } else { "Later" }).clicked();
        });
        if close || modal.should_close() || install { self.show_dialog = false; }
        install
    }
    pub fn ui(&mut self, ui: &mut Ui, de: bool) -> bool {
        ui.label(format!("Clipify  v{VERSION}"));
        self.controls(ui, de)
    }
    fn controls(&mut self, ui: &mut Ui, de: bool) -> bool {
        let t = |a: &'static str, b: &'static str| if de { b } else { a };
        match &self.state {
            State::Available(v) => {
                if ui
                    .button(format!("{} v{v}", t("Download update", "Update laden")))
                    .clicked()
                {
                    self.start(Some(v.clone()));
                }
            }
            State::Ready(v) => {
                if self.busy{
                    ui.label(t("Finish recording, editing or driver setup before installing.","Beende zuerst Aufnahme, Bearbeitung oder Treiberinstallation."));
                    return false;
                }
                ui.label(t("Save your replay first. Clipify and Mixer will close and restart automatically. Audio will pause briefly.","Speichere zuerst deinen Clip. Clipify und Mixer starten automatisch neu. Der Ton pausiert kurz."));
                if ui
                    .button(format!(
                        "{} v{v}",
                        t("Install and restart", "Installieren und neu starten")
                    ))
                    .clicked()
                {
                    match launch(v,self.running) {
                        Ok(()) => return true,
                        Err(e) => {
                            log(&e);
                            self.state = State::Failed;
                        }
                    }
                }
            }
            State::Checking => {
                ui.label(t("Checking…", "Suche läuft…"));
            }
            State::Downloading => {
                ui.label(t("Downloading and verifying…", "Laden und Prüfen…"));
            }
            _ => {
                if matches!(self.state, State::Current) {
                    ui.label(t("Up to date", "Aktuell"));
                }
                if matches!(self.state, State::Failed) {
                    ui.label(t(
                        "Update failed. Check the log.",
                        "Update fehlgeschlagen. Siehe Protokoll.",
                    ));
                }
                if ui
                    .button(t("Check for updates", "Nach Updates suchen"))
                    .clicked()
                {
                    self.start(None);
                }
            }
        }
        false
    }
}
#[test]
fn update_dialog_only_announces_once() {
    let mut updates = Updates::default();
    let (tx,rx) = channel();
    updates.rx = Some(rx);
    tx.send(Ok(State::Available("3.0.7".into()))).unwrap();
    updates.poll(true);
    let ctx = Context::default();
    let draw = |updates: &mut Updates, busy, de| {
        let _ = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| updates.badge(ui,de));
            assert!(!updates.dialog(ctx,de,busy));
        });
    };
    draw(&mut updates,true,false);
    assert!(!updates.show_dialog);
    draw(&mut updates,false,false);
    assert!(updates.show_dialog);
    updates.show_dialog = false;
    updates.poll(true);
    draw(&mut updates,false,true);
    assert!(!updates.show_dialog);
    updates.state = State::Ready("3.0.7".into());
    updates.session(true,true);
    assert!(updates.busy && updates.running);
    updates.show_dialog = true;
    draw(&mut updates,false,true);
    assert!(updates.show_dialog);
    updates.session(false,false);
    draw(&mut updates,false,false);
    assert!(!updates.busy && !updates.running);
}

fn launch(v: &str,running:bool) -> Result<()> {
    let helper = dir().join("ClipifyUpdate.exe");
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    fs::copy(&exe, &helper).map_err(|e| e.to_string())?;
    Command::new(helper)
        .arg("--install-update")
        .arg(v)
        .arg(std::process::id().to_string())
        .arg(exe)
        .arg(if running{"--start-recording"}else{"--replay-paused"})
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn install(v: &str, pid: u32, restore_mixer:&mut bool) -> Result<()> {
    use windows::Win32::{Foundation::*, System::Threading::*};
    if !newer(v) {
        return Err("Invalid update version".into());
    }
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let wait = WaitForSingleObject(handle, 15000);
            let _ = CloseHandle(handle);
            if wait != WAIT_OBJECT_0 {
                return Err("Clipify is still open".into());
            }
        }
    }
    let file = dir().join(name(v));
    let mut lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&file)
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    (&mut lock)
        .take(67108865)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let sig = fs::read(dir().join(format!("{}.sig", name(v)))).map_err(|e| e.to_string())?;
    verify(v, &bytes, &sig)?;
    *restore_mixer=shell::stop_mixer_for_update()?;
    let code=crate::msi::run(&file,&home().join("update.log"),true)?;
    match code{
        0=>Ok(()),
        3010=>{log("Update installed. Windows restart required.");Ok(())},
        1602=>Err("Update cancelled. Reopening Clipify.".into()),
        _=>Err(format!("Installer exited {code}. See update.log")),
    }
}
// Do not block the recorder UI. The updater is a separate process and can
// wait for the replacement Mixer to own its tray before resuming capture.
pub(super) fn start_mixer_and_wait(command: &mut Command) -> Result<u32> {
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    for _ in 0..100 {
        if shell::mixer_pid() == Some(child.id()) {
            return Ok(child.id());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Err(format!("Mixer exited during startup ({status})"));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err("Mixer tray did not appear within 10 seconds".into())
}

fn restart_commands(exe: &std::path::Path, replay: Option<&std::ffi::OsStr>, restore: bool, ok: bool) -> (Option<Command>, Command) {
    let mut recorder = Command::new(exe);
    if let Some(flag) = replay { recorder.arg(flag); }
    if !ok { recorder.arg("--update-failed"); }
    let mixer = restore.then(|| {
        let mut cmd = Command::new(exe);
        cmd.args(["--mixer", "--setup"]);
        cmd
    });
    (mixer, recorder)
}

#[test]
fn update_restarts_both_from_same_build_only_when_needed() {
    for ok in [true, false] {
        let exe = std::path::Path::new(if ok { "new/clipify-native.exe" } else { "old/clipify-native.exe" });
        for restore in [true, false] {
            for flag in ["--start-recording", "--replay-paused"] {
                let (mix, rec) = restart_commands(exe, Some(flag.as_ref()), restore, ok);
                assert_eq!(rec.get_program(), exe);
                assert!(rec.get_args().any(|a| a == flag));
                assert_eq!(rec.get_args().any(|a| a == "--update-failed"), !ok);
                assert_eq!(mix.is_some(), restore);
                if let Some(mix) = mix {
                    assert_eq!(mix.get_program(), rec.get_program());
                    assert!(mix.get_args().any(|a| a == "--mixer"));
                }
            }
        }
    }
}

pub fn helper() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--install-update")) {
        return false;
    }
    let Some(v) = args.next().and_then(|v| v.into_string().ok()) else {
        return true;
    };
    let Some(pid) = args.next().and_then(|v| v.to_str()?.parse().ok()) else {
        return true;
    };
    let Some(old) = args.next().map(PathBuf::from) else {
        return true;
    };
    let installed = PathBuf::from(std::env::var_os("ProgramFiles").unwrap())
        .join("Clipify Native/clipify-native.exe");
    let replay=args.next().filter(|a|a=="--start-recording" || a=="--replay-paused");
    let mut restore_mixer=false;
    let ok = match install(&v, pid,&mut restore_mixer) {
        Ok(()) => true,
        Err(e) => {
            log(&e);
            false
        }
    };
    if ok {
        if let Err(e) = crate::startup::after_update(&old,&installed) {
            log(&format!("Startup path after update: {e}"));
        }
    }
    let exe = if ok { installed } else { old };
    if exe.is_absolute() && exe.file_name() == Some(std::ffi::OsStr::new("clipify-native.exe")) {
        let (mixer, mut cmd) = restart_commands(&exe, replay.as_deref(), restore_mixer, ok);
        if let Some(mut mixer) = mixer {
            match start_mixer_and_wait(&mut mixer) {
                Ok(pid) => log(&format!("Update restored Mixer pid={pid} from {}", exe.display())),
                Err(e) => {
                    log(&format!("Update Mixer restart: {e}. Retrying from Clipify."));
                    cmd.arg("--restore-mixer");
                }
            }
        }
        if let Err(e) = cmd.spawn() {
            log(&e.to_string());
        }
    }
    true
}
#[test]
fn release_versions() {
    let [major, minor, patch] = parts(VERSION).unwrap();
    assert!(newer(&format!("{major}.{minor}.{}", patch + 1)));
    assert!(newer(&format!("{major}.{}.0", minor + 1)));
    assert!(!newer("3.0.7"));
    for v in [VERSION, "2.4.8", "3.0.0", "3.0.1-beta", "3.0.1/../", "03.1.1"] {
        assert!(!newer(v));
    }
}

#[test]
#[ignore = "Requires a packaged local release"]
fn signed_package() {
    let file = PathBuf::from("target/installer").join(name(VERSION));
    let mut bytes = fs::read(&file).unwrap();
    let sig = fs::read(file.with_extension("msi.sig")).unwrap();
    verify(VERSION, &bytes, &sig).unwrap();
    assert!(verify("0.0.0", &bytes, &sig).is_err());
    bytes[1024] ^= 1;
    assert!(verify(VERSION, &bytes, &sig).is_err());
}

#[test]
#[ignore = "Queries the live GitHub release endpoint"]
fn live_feed() {
    assert!(matches!(
        check().unwrap(),
        State::Current | State::Available(_)
    ));
}
