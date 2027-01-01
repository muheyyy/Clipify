#![windows_subsystem = "windows"]
mod art;
mod audio_ui;
mod chrome;
mod discord;
mod idle;
mod mixer;
mod feedback;
mod gallery;
mod startup;
mod themes;
mod updates;
mod msi;
mod watchdog;
use art::Icon;
mod drag;
mod editor;
use clipify_native::foreground;
mod settings;
mod shell;
use base64::Engine;
use clipify_native::media::{audio::*, recorder::enumerate_monitors, *};
use eframe::egui::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::mpsc::*,
    thread,
    time::{Duration, Instant},
};
fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Clipify Native")
}
struct CaptureLog;
impl log::Log for CaptureLog {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        m.level() <= log::Level::Info && (m.target().starts_with("clipify_native::media::recorder")
            || m.target().starts_with("clipify_native::media::audio"))
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            log(&format!("{} {}", record.level(), record.args()));
        }
    }
    fn flush(&self) {}
}
fn log(s: &str) {
    static FILE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_lock) = FILE_LOCK.try_lock() else { return };
    let path = home().join("native.log");
    if path.metadata().is_ok_and(|m| m.len() >= 4 * 1024 * 1024) {
        let _ = fs::rename(&path, home().join("native.previous.log"));
    }
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(home().join("native.log"))
    {
        let _ = writeln!(f, "{} {s}", chrono::Local::now());
    }
}
fn folder_path(p: &std::path::Path) -> std::io::Result<PathBuf> {
    if !p.is_absolute() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid folder path",
        ));
    }
    let path: PathBuf = p.components().collect();
    fs::create_dir_all(&path)?;
    Ok(path)
}
fn open_folder(p: &std::path::Path) -> Result<(), String> {
    let path = folder_path(p).map_err(|e| e.to_string())?;
    let explorer = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Missing Windows folder")?)
        .join("explorer.exe");
    std::process::Command::new(explorer)
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{} ({})", e, path.display()))
}
fn open(p: impl AsRef<std::path::Path>) {
    if let Err(e) = open_folder(p.as_ref()) {
        log(&e);
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Pref {
    streammix:mixer::setup::Preferences,
    smart_idle: bool,
    idle_minutes: u16,
    auto_updates: bool,
    start_minimized: bool,
    startup_initialized_402: bool,
    setup_pending: u8,
    save_volume: u8,
    save_sound: feedback::Sound,
    icons: HashMap<String, usize>,
    cfg: RecorderConfig,
    de: bool,
    auto: bool,
    stars: HashSet<String>,
    accent: [u8; 3],
    size: f32,
    details: bool,
    compact: bool,
    round: u8,
    discord: discord::Settings,
    tray: bool,
    key: u32,
    mute: bool,
    group: bool,
    #[serde(skip_serializing)]
    light: bool,
    theme: themes::Theme,
    accents: HashMap<u8, [u8; 3]>,
}
fn track(name: String, source: TrackSource) -> TrackSpec {
    TrackSpec {
        name,
        source,
        volume: 100,
        noise_suppression: false,
        send_to_monitor: false,
        monitor_volume: 100,
    }
}
impl Pref {
    fn first_install(&mut self) {
        self.streammix.startup_dots=true;
        themes::select_theme(self, themes::Theme::Slate);
        self.auto = true;
        self.tray = true;
        self.auto_updates = true;
        self.setup_pending = 0b0100_1110;
    }
    fn visit(&mut self, section: usize) {
        if matches!(section, 1..=3 | 6) {
            self.setup_pending &= !(1 << section);
        }
    }
}
impl Default for Pref {
    fn default() -> Self {
        let mut cfg = RecorderConfig::default();
        cfg.height = 1080;
        cfg.output_dir =
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("Videos/Clipify Native");
        cfg.audio_tracks
            .push(track("System".into(), TrackSource::System));
        Self {
            cfg,
            auto_updates: true,
            smart_idle: true,
            idle_minutes: 30,
            start_minimized: false,
            startup_initialized_402: false,
            setup_pending: 0,
            streammix:Default::default(),
            save_volume: 65,
            save_sound: feedback::Sound::LevelUp,
            de: false,
            auto: false,
            icons: Default::default(),
            stars: Default::default(),
            accent: [141, 123, 255],
            size: 270.,
            details: true,
            compact: false,
            round: 8,
            discord: Default::default(),
            tray: false,
            key: 0x677,
            mute: false,
            group: false,
            light: false,
            theme: Default::default(),
            accents: Default::default(),
        }
    }
}
const PRE: [(u32, u32, u32); 4] = [
    (720, 30, 6000),
    (1080, 60, 12000),
    (0, 60, 25000),
    (0, 60, 50000),
];
fn preset(c: &RecorderConfig) -> usize {
    PRE.iter()
        .position(|v| *v == (c.height, c.target_fps, c.bitrate_kbps))
        .unwrap_or(4)
}
fn apply(c: &mut RecorderConfig, i: usize) {
    (c.height, c.target_fps, c.bitrate_kbps) = PRE[i];
}
enum Job {
    Idle(bool),
    StatsRead,
    #[cfg(all(test, feature = "headless-sim"))]
    Interrupt,
    Feedback(u8, bool, feedback::Sound),
    Run(Option<RecorderConfig>),
    Record(bool),
    Save(Option<String>, bool),
    Gain(Vec<u32>),
    Quit,
}
enum Event {
    Tray(i32),
    Recycled(String, Result<(), String>),
    Conflict(u32, u32),
    Stats(EngineStats),
    Recording(bool),
    Saved(String),
    Error(String),
    Library(PathBuf, Vec<ClipMetadata>),
    Thumbnail(String, String, u64, Option<ColorImage>),
}
#[derive(Default)]
struct Recovery {
    recovering_since: Option<Instant>,
    interrupted: bool,
    healthy_since: Option<Instant>,
    attempts: u32,
}
impl Recovery {
    fn needs_alert(&mut self, now: Instant, stopped: bool, recovering: bool) -> bool {
        if stopped {
            return true;
        }
        if !recovering {
            self.recovering_since = None;
            return false;
        }
        self.healthy_since = None;
        now.duration_since(*self.recovering_since.get_or_insert(now)) >= Duration::from_secs(3)
    }
    fn interrupt(&mut self) -> bool {
        self.healthy_since = None;
        !std::mem::replace(&mut self.interrupted, true)
    }
    fn delay(&mut self) -> Duration {
        let seconds = (3u64 << self.attempts.min(4)).min(30);
        self.attempts = self.attempts.saturating_add(1);
        Duration::from_secs(seconds)
    }
    fn observe(&mut self, now: Instant, healthy: bool) {
        if !healthy {
            self.healthy_since = None;
        } else if self.interrupted
            && now.duration_since(*self.healthy_since.get_or_insert(now)) >= Duration::from_secs(5)
        {
            *self = Self::default();
        }
    }
}

#[test]
fn retry_policy() {
    let mut r = Recovery::default();
    let now = Instant::now();
    assert!(r.interrupt());
    for seconds in [3, 6, 12, 24, 30, 30] {
        assert!(!r.interrupt());
        assert_eq!(r.delay().as_secs(), seconds);
    }
    r.observe(now, true);
    r.observe(now + Duration::from_secs(3), false);
    r.observe(now + Duration::from_secs(5), true);
    assert!(r.interrupted);
    r.observe(now + Duration::from_secs(10), true);
    assert!(r.interrupt());
    assert_eq!(r.delay().as_secs(), 3);
}

#[derive(Default)]
struct StartupGuard {
    path: Option<PathBuf>,
    interrupted: u8,
    armed: bool,
}
impl StartupGuard {
    fn open(path: PathBuf) -> Self {
        let interrupted = fs::read_to_string(&path).ok().and_then(|v| v.trim().parse::<u8>().ok()).unwrap_or_default();
        Self { path: Some(path), interrupted, armed: false }
    }
    fn local() -> Self {
        if cfg!(test) { Self::default() } else { Self::open(home().join("capture-start.pending")) }
    }
    fn safe(&self) -> bool { self.interrupted >= 2 }
    fn arm(&mut self) {
        if self.armed { return; }
        if let Some(path) = &self.path {
            if let Err(e) = fs::write(path, self.interrupted.saturating_add(1).to_string()) {
                log(&format!("cannot write startup marker: {e}"));
                return;
            }
            self.armed = true;
        }
    }
    fn clear(&mut self) {
        if !self.armed { return; }
        if let Some(path) = &self.path {
            if let Err(e) = fs::remove_file(path) {
                log(&format!("cannot remove startup marker: {e}"));
            }
        }
        self.armed = false;
        self.interrupted = 0;
    }
}
#[test]
fn interrupted_startup_recovery() {
    let path = std::env::temp_dir().join(format!("clipify-test-{}.pending",std::process::id()));
    let mut first = StartupGuard::open(path.clone());
    assert!(!first.safe());
    first.arm();
    first.arm();
    let mut retry = StartupGuard::open(path.clone());
    assert_eq!(retry.interrupted,1);
    retry.arm();
    let mut safe = StartupGuard::open(path.clone());
    assert!(safe.safe());
    safe.arm();
    safe.clear();
    assert!(!path.exists());
}

fn finish_recording(e: &CaptureEngine, session: &mut Option<recorder::SessionRecording>, tx: &Sender<Event>) -> bool {
    let Some(s) = session.take() else { return true };
    let full = s.overflow.load(std::sync::atomic::Ordering::Acquire);
    match e.finish_session(s) {
        Ok(c) => {
            editor::remember(&c, foreground::activity());
            let _ = tx.send(Event::Saved(c.file_name));
            if full { let _ = tx.send(Event::Error("Recording stopped early. Disk writer fell behind.".into())); }
            !full
        }
        Err(err) => {
            let _ = tx.send(Event::Error(format!("Recording stopped: {err}")));
            false
        }
    }
}

fn worker(rx: Receiver<Job>, tx: Sender<Event>) {
    let mut record = false;
    let mut session: Option<recorder::SessionRecording> = None;
    let mut guard = StartupGuard::local();
    let mut recovery = Recovery::default();
    let mut next_report = Instant::now() + Duration::from_secs(30);
    let mut desired: Option<RecorderConfig> = None;
    let mut idle_requested = false;
    let mut paused = false;
    let mut stats_pending = false;

    let mut feedback_settings = None;
    let mut mic_warning = false;
    let e = CaptureEngine::new();
    #[cfg(not(test))]
    {
        let probe = e.progress_probe();
        watchdog::spawn(move || {
            let (n, privacy) = probe();
            (n, privacy || idle::PAUSED.load(std::sync::atomic::Ordering::Acquire))
        });
    }
    let mut pending: Option<(Instant, RecorderConfig)> = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(Job::Idle(value)) => idle_requested=value,
            Ok(Job::StatsRead) => { stats_pending=false; continue; }
            #[cfg(all(test, feature = "headless-sim"))]
            Ok(Job::Interrupt) => e.stop(),
            Ok(Job::Record(on)) => {
                record = on && desired.is_some();
                if !record {
                    finish_recording(&e,&mut session,&tx);
                    let _ = tx.send(Event::Recording(false));
                }
            }
            Ok(Job::Run(cfg)) => {
                if !finish_recording(&e,&mut session,&tx) || cfg.is_none() {
                    record = false;
                    let _ = tx.send(Event::Recording(false));
                }
                recovery = Recovery::default();
                desired = cfg.clone();
                let running = e.is_running();
                if running || e.capture_exited() {
                    e.stop();
                }
                if cfg.is_none() { guard.clear(); }
                pending = cfg.map(|c| {
                    (
                        Instant::now()
                            + Duration::from_secs(if running || pending.is_some() { 3 } else { 0 }),
                        c,
                    )
                });
            }
            Ok(Job::Feedback(v, de, sound)) => feedback_settings = Some((v, de, sound)),
            Ok(Job::Save(game, group)) => {
                if paused {
                    let _ = tx.send(Event::Error("Smart Idle · No replay buffered".into()));
                    continue;
                }
                e.set_output_subfolder(if group { game.clone() } else { None });
                let _ = tx.send(match e.flush_to_disk(None) {
                    Ok(c) => {
                        if let Some((v, de, sound)) = feedback_settings {
                            feedback::show(v, de, false, sound);
                        }
                        editor::remember(&c, game);
                        Event::Saved(c.file_name)
                    }
                    Err(err) => Event::Error(err.to_string()),
                });
            }
            Ok(Job::Gain(g)) => {
                if let Some(cfg) = &mut desired {
                    for (a, v) in cfg.audio_tracks.iter_mut().zip(&g) {
                        a.volume = *v;
                    }
                }
                if let Some((_, cfg)) = &mut pending {
                    for (a, v) in cfg.audio_tracks.iter_mut().zip(&g) {
                        a.volume = *v
                    }
                }
                e.set_track_volumes(&g)
            }
            Ok(Job::Quit) | Err(RecvTimeoutError::Disconnected) => {
                finish_recording(&e,&mut session,&tx);
                e.stop();
                guard.clear();
                break;
            }
            _ => {}
        }
        // A manual stop always cancels automatic resume. Full sessions take priority.
        let pause = desired.is_some() && idle_requested && !record && session.is_none();
        if pause != paused {
            if pause {
                e.stop();
                guard.clear();
                recovery = Recovery::default();
                log("Smart Idle: replay paused, capture resources released");
            } else if let Some(cfg) = desired.clone() {
                pending = Some((Instant::now(), cfg));
                log("Smart Idle: resuming replay");
            }
            paused = pause;
            #[cfg(not(test))]
            idle::PAUSED.store(paused,std::sync::atomic::Ordering::Release);
            stats_pending = false;
        }
        if paused {
            pending = None;
            if !stats_pending {
                let mut s=e.stats();
                s.state=EngineState::Paused;
                s.last_error=None;
                let _=tx.send(Event::Stats(s));
                stats_pending=!cfg!(test);
            }
            continue;
        }
        let mut failure = None;
        if pending.as_ref().is_some_and(|(t, _)| Instant::now() >= *t) {
            let (_, mut cfg) = pending.take().unwrap();
            cfg.target_fps = cfg.target_fps.min(120);
            guard.arm();
            log(&format!("starting {}p {}fps monitor={} display={:?} duplication={} audio tracks={}", cfg.height, cfg.target_fps, cfg.monitor_index, cfg.display_name, cfg.prefer_duplication, cfg.audio_tracks.len()));

            if let Err(err) = e.start(cfg) {
                failure = Some(err.to_string());
            }
        }
        if pending.is_some() {
            continue;
        }
        let mut stats = e.stats();
        let mic_problem = desired.is_some() && stats.track_health.iter().any(|h|
            matches!(h.source, TrackSource::Mic | TrackSource::Input { .. }) && h.error.lock().is_some());
        if mic_problem && !mic_warning {
            if let Some((_, de, _)) = feedback_settings {
                feedback::notify(if de { "Mikrofon unterbrochen · Neuer Versuch…" }
                                 else { "Microphone interrupted · Retrying…" });
            }
        }
        mic_warning = mic_problem;
        if session.as_ref().is_some_and(|s| s.finished()) && !finish_recording(&e,&mut session,&tx) {
            record = false;
            let _ = tx.send(Event::Recording(false));
        }
        if record && session.is_none() && stats.state == EngineState::Buffering && stats.ring_frames > 0 {
            match e.start_session() {
                Ok(s) => {
                    session = Some(s);
                    let _ = tx.send(Event::Recording(true));
                }
                Err(RecorderError::EmptyBuffer) => {}
                Err(err) => {
                    record = false;
                    let _ = tx.send(Event::Recording(false));
                    let _ = tx.send(Event::Error(format!("Recording failed: {err}")));
                }
            }
        }
        if stats.buffered_seconds >= 1.0 && stats.ring_frames > 0 {
            guard.clear();
        } else if stats.state == EngineState::Recovering && desired.is_some() {
            guard.arm();
        }
        if let Some(cfg) = desired.as_ref() {
            let stopped = failure.is_some()
                || !e.is_running()
                || e.capture_exited()
                || matches!(stats.state, EngineState::Idle | EngineState::Error);
            // The engine rebuilds display devices itself. Avoid racing that rebuild.
            let alert = recovery.needs_alert(
                Instant::now(),
                stopped,
                stats.state == EngineState::Recovering,
            );
            if stats.state == EngineState::Recovering && !alert {
                stats.last_error = None;
            }
            if alert {
                if recovery.interrupt() {
                    if let Some((_, de, _)) = feedback_settings {
                        feedback::interrupted(de);
                    }
                    log(&format!(
                        "capture interrupted: {:?}",
                        failure.as_ref().or(stats.last_error.as_ref())
                    ));
                }
            }
            if stopped {
                let delay = recovery.delay();
                let reason = failure
                    .or_else(|| stats.last_error.clone())
                    .unwrap_or_else(|| "capture thread exited".into());
                log(&format!("{reason}, retry in {}s", delay.as_secs()));
                stats.state = EngineState::Recovering;
                stats.last_error = Some(reason);
                e.stop();
                pending = Some((Instant::now() + delay, cfg.clone()));
            }
            recovery.observe(
                Instant::now(),
                stats.state == EngineState::Buffering && stats.ring_frames > 0,
            );
        }
        if stats.state == EngineState::Buffering && Instant::now() >= next_report {
            log(&format!("capture {:.1} fps, {:.1}s buffered, {} MiB replay, {} MiB total, {} dropped, {} resets",
                stats.capture_fps,stats.buffered_seconds,stats.ring_bytes>>20,stats.process_rss_bytes>>20,stats.dropped_frames,stats.device_resets));
            next_report = Instant::now()
                + Duration::from_secs(
                    if stats.buffered_seconds < stats.buffer_seconds as f32 - 2.0 {
                        60
                    } else {
                        600
                    },
                );
        }
        if !stats_pending {
            let _ = tx.send(Event::Stats(stats));
            stats_pending = !cfg!(test);
        }
    }
}
struct App {
    mixer_setup:mixer::setup::Setup,
    idle_config: Sender<Option<u16>>,
    recording: bool,
    worker_thread: Option<thread::JoinHandle<()>>,
    login_start: bool,
    hide_at_login: Option<Instant>,
    updates: updates::Updates,
    pending_delete: Option<ClipMetadata>,
    deleting: HashSet<String>,
    caption_light: Option<themes::Theme>,
    editor: Option<editor::Editor>,
    p: Pref,
    settings: bool,
    section: usize,
    query: String,
    filter: String,
    stars: bool,
    sort: usize,
    clips: Vec<ClipMetadata>,
    images: HashMap<String, TextureHandle>,
    devices: Vec<AudioDevice>,
    monitors: Vec<MonitorInfo>,
    display_epoch: u32,
    prefer_duplication: bool,
    tx: Sender<Job>,
    events: Sender<Event>,
    rx: Receiver<Event>,
    stats: EngineStats,
    running: bool,
    restart: Option<Instant>,
    notice: String,
    activity: String,
    poll: Instant,
    path: String,
    key: shell::Tray,
    ctx: Context,
    was_focused: bool,
    thumbnails: SyncSender<(String, String, u64, f32)>,
    pending_images: HashSet<String>,
    failed_images: HashSet<String>,
    scanning: bool,
    again: bool,
    quit: bool,
}
fn main() -> eframe::Result {
    if std::env::args_os().any(|a| a == "--mixer") || std::env::current_exe().ok().and_then(|p|p.file_stem().map(|s|s.to_string_lossy().to_lowercase())).as_deref()==Some("clipify-mixer-preview"){return mixer::preview();}
    let _ = fs::create_dir_all(home());
    std::panic::set_hook(Box::new(|e| {
        let msg = e.payload().downcast_ref::<String>().map(String::as_str)
            .or_else(||e.payload().downcast_ref::<&str>().copied()).unwrap_or("unknown panic");
        let at = e.location().map(|l|format!("{}:{}",l.file().rsplit(['/', '\\']).next().unwrap_or("?"),l.line())).unwrap_or_default();
        log(&format!("v{} panic at {at} {msg}",env!("CARGO_PKG_VERSION")));
    }));
    if updates::helper() {
        return Ok(());
    }
    watchdog::wait_for_parent();
    if shell::existing() {
        return Ok(());
    }
    if log::set_logger(&CaptureLog).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    log(&format!("Clipify v{} started",env!("CARGO_PKG_VERSION")));
    editor::cleanup();
    let opt = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/clipify.png")).unwrap(),
            )
            .with_inner_size([1100., 720.])
            .with_min_inner_size([860., 560.]),
        ..Default::default()
    };
    eframe::run_native(
        "Clipify",
        opt,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            let mut p: Pref = fs::read(home().join("settings.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            let first_run = home()
                .join("settings.json")
                .try_exists()
                .is_ok_and(|exists| !exists);
            // Register once per profile, including upgrades with existing settings.
            let register_startup = !p.startup_initialized_402;
            if register_startup {
                match startup::set(true) {
                    Ok(()) => p.startup_initialized_402 = true,
                    Err(e) => log(&format!("Start with Windows: {e}")),
                }
            }
            if first_run {
                p.first_install();
                if let Some(legacy) = std::env::var_os("APPDATA")
                    .and_then(|root| {
                        fs::read(PathBuf::from(root).join("Clipify/settings.json")).ok()
                    })
                    .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                    .and_then(|j| j["outputDir"].as_str().map(PathBuf::from))
                    .filter(|path| path.is_absolute() && path.is_dir())
                {
                    p.cfg.output_dir = legacy;
                }
            }
            if p.light {
                p.theme = themes::Theme::Light;
                p.light = false;
            }
            let guard = StartupGuard::local();
            let retired=mixer::setup::remove_retired(&mut p.cfg);
            let offer_mixer=p.introduce_mixer();
            let safe = guard.safe() || std::env::args_os().any(|a| a == "--safe-mode");
            let monitors = if safe { Vec::new() } else { enumerate_monitors() };
            let previous = (p.cfg.monitor_index, p.cfg.monitor_id.clone());
            p.cfg.refresh_monitor(&monitors);
            if register_startup || retired || first_run || offer_mixer || p.key <= 12 || p.cfg.target_fps > 120
                || previous != (p.cfg.monitor_index, p.cfg.monitor_id.clone()) {
                if p.key <= 12 {
                    p.key = 0x600 + 0x6f + p.key.max(1);
                }
                p.cfg.target_fps = p.cfg.target_fps.min(120);
                if let Err(e) = fs::write(
                    home().join("settings.json"),
                    serde_json::to_vec_pretty(&p).unwrap(),
                ) {
                    log(&e.to_string());
                }
            }
            discord::spawn(&p.discord);
            let (tx, jobs) = channel();
            let (events, rx) = channel();
            let _ = tx.send(Job::Feedback(p.save_volume, p.de, p.save_sound));
            let out = events.clone();
            let worker_thread = thread::spawn(move || worker(jobs, out));
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let RawWindowHandle::Win32(window) = cc.window_handle()?.as_raw() else {
                unreachable!()
            };
            let key = shell::start(
                events.clone(),
                cc.egui_ctx.clone(),
                tx.clone(),
                window.hwnd.get(),
            );
            let _ = key.send((p.key, p.group, p.de));
            let start = !safe && !std::env::args_os().any(|a|a=="--replay-paused") && (p.auto || std::env::args_os().any(|a| a == "--start-recording"));
            log(&format!("startup previous interruptions={} safe={safe} recording={start}",guard.interrupted));
            let minimized =
                !safe && !offer_mixer && p.start_minimized && std::env::args_os().any(|arg| arg == "--autostart");
            let mut mixer_setup=mixer::setup::Setup::default();
            mixer_setup.offer=offer_mixer;
            mixer_setup.launched=safe;
            // Older update helpers also pass this flag. Restore even if the
            // user normally launches Mixer manually, without changing that preference.
            if !safe && std::env::args_os().any(|a| a == "--restore-mixer") {
                mixer_setup.launched = mixer::setup::shell_running() || match mixer::setup::launch() {
                    Ok(()) => true,
                    Err(e) => { log(&format!("Mixer restore failed: {e}")); false }
                };
                mixer_setup.refresh_devices();
            }
            let mut a = App {
                mixer_setup,
                idle_config: idle::monitor(tx.clone(), p.smart_idle.then_some(p.idle_minutes)),
                recording: false,
                worker_thread: Some(worker_thread),
                section: if p.setup_pending != 0 { 0 } else { 2 },
                login_start: startup::enabled(),
                hide_at_login: minimized.then(Instant::now),
                updates: Default::default(),
                pending_delete: None,
                deleting: Default::default(),
                caption_light: None,
                path: p.cfg.output_dir.display().to_string(),
                running: start,
                restart: start.then(Instant::now),
                p,
                editor: None,
                settings: std::env::args_os().any(|arg| arg == "--settings"),

                query: String::new(),
                filter: String::new(),
                stars: false,
                sort: 0,
                clips: vec![],
                images: Default::default(),
                devices: mixer::ui_devices(),
                display_epoch: clipify_native::media::recorder::display_epoch(),
                prefer_duplication: guard.interrupted == 1 || watchdog::restarted(),
                monitors,
                tx,
                events: events.clone(),
                rx,
                stats: CaptureEngine::new().stats(),
                notice: String::new(),
                activity: String::new(),
                poll: Instant::now(),
                key,
                ctx: cc.egui_ctx.clone(),
                was_focused: true,
                thumbnails: thumbnail_worker(cc.egui_ctx.clone(), events.clone()),
                pending_images: Default::default(),
                failed_images: Default::default(),
                scanning: false,
                again: false,
                quit: false,
            };
            if std::env::args_os().any(|a| a == "--update-failed") {
                a.notice = if a.p.de {
                    "Update abgebrochen oder fehlgeschlagen."
                } else {
                    "Update cancelled or failed. Check native.log."
                }
                .into();
            }
            if safe {
                a.notice = if a.p.de { "Abgesicherter Modus. Aufnahme pausiert. Prüfe den Monitor unter Einstellungen → Aufnahme." }
                    else { "Safe mode. Recording paused. Check your monitor in Settings → Capture before starting." }.into();
            }
            a.scan();
            Ok(Box::new(a))
        }),
    )
}
fn detail_family() -> FontFamily {
    FontFamily::Name("Detail".into())
}

fn medium_family() -> FontFamily {
    FontFamily::Name("Inter Medium".into())
}

fn heading_family() -> FontFamily {
    FontFamily::Name("Inter Bold".into())
}

fn setup_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, bytes, family) in [
        ("Inter Regular", include_bytes!("../assets/fonts/Inter-400.ttf").as_slice(), detail_family()),
        ("Inter Medium", include_bytes!("../assets/fonts/Inter-500.ttf").as_slice(), medium_family()),
        ("Inter SemiBold", include_bytes!("../assets/fonts/Inter-600.ttf").as_slice(), FontFamily::Proportional),
        ("Inter Bold", include_bytes!("../assets/fonts/Inter-700.ttf").as_slice(), heading_family()),
    ] {
        fonts.font_data.insert(name.into(), FontData::from_static(bytes).into());
        let mut list = fallback.clone();
        list.insert(0, name.into());
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    ctx.style_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Small, FontId::new(11., detail_family()));
    });
}
fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as _, (v >> 8) as _, v as _)
}
// Only decode visible cards. A small queue bounds stale work after scrolling.
fn thumbnail_worker(ctx: Context, events: Sender<Event>) -> SyncSender<(String, String, u64, f32)> {
    let (tx, rx) = sync_channel::<(String, String, u64, f32)>(2);
    thread::spawn(move || {
        for (path, id, size, duration) in rx {
            let image = library::extract_thumbnail(std::path::Path::new(&path), (duration * 0.25).clamp(0.2, 8.0))
                .ok()
                .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s.rsplit(',').next()?).ok())
                .and_then(|b| image::load_from_memory(&b).ok())
                .map(|png| {
                    let img = png.to_rgba8();
                    ColorImage::from_rgba_unmultiplied([img.width() as _, img.height() as _], &img)
                });
            if events.send(Event::Thumbnail(path, id, size, image)).is_err() { break; }
            ctx.request_repaint();
        }
    });
    tx
}
impl App {
    fn scan(&mut self) {
        if self.scanning {
            self.again = true;
            return;
        }
        self.scanning = true;
        let dir = self.p.cfg.output_dir.clone();
        let tx = self.events.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let mut clips = library::scan_directory(&dir, false).unwrap_or_else(|e| {
                let _ = tx.send(Event::Error(e.to_string()));
                vec![]
            });
            for clip in clips.iter_mut().filter(|c| c.game.is_none()) {
                clip.game = editor::load_game(&clip.path);
            }
            let _ = tx.send(Event::Library(dir, clips));
            ctx.request_repaint();
        });
    }
    fn toggle(&mut self) {
        self.running = !self.running;
        self.notice.clear();
        self.restart = self.running.then(Instant::now);
        if !self.running {
            watchdog::enable(false);
            let _ = self.tx.send(Job::Run(None));
        }
    }
    fn save_clip(&self) {
        let _ = self.tx.send(Job::Save(foreground::activity(), self.p.group));
    }
    fn gains(&self) -> Vec<u32> {
        self.p
            .cfg
            .audio_tracks
            .iter()
            .map(|t| {
                if self.p.mute && matches!(t.source, TrackSource::Mic | TrackSource::Input { .. }) {
                    0
                } else {
                    t.volume
                }
            })
            .collect()
    }

    fn gallery(&mut self, ui: &mut Ui) {
        let de = self.p.de;
        let t = |a, b| if de { b } else { a };
        let c = &self.p.cfg;
        let i = preset(c);
        let quality = if de {
            ["NIEDRIG", "MITTEL", "HOCH", "ULTRA", "EIGENE"]
        } else {
            ["LOW", "MEDIUM", "HIGH", "ULTRA", "CUSTOM"]
        };
        let detail = format!(
            "{}  ·  {} fps",
            if c.height == 0 {
                "Native".into()
            } else {
                format!("{}p", c.height)
            },
            c.target_fps
        );
        let active =
            self.running && self.restart.is_none() && self.stats.state == EngineState::Buffering;
        let state = if self.running && self.stats.state == EngineState::Paused {
            t("Idle", "Inaktiv")
        } else if active {
            t("Running", "Läuft")
        } else if self.running {
            if self.stats.state == EngineState::Recovering {
                t("Restarting…", "Neustart…")
            } else {
                t("Starting…", "Startet…")
            }
        } else {
            t("Start capture", "Starten")
        };
        let muted = settings::muted(ui);
        gallery::glow(ui);
        let accent = ui.visuals().selection.bg_fill;

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if self.stars {
                    t("Favorites", "Favoriten")
                } else {
                    t("All clips", "Alle Clips")
                })
                .font(FontId::new(24., heading_family()))
                .strong(),
            );
            let n = if self.stars {
                self.clips
                    .iter()
                    .filter(|c| self.p.stars.contains(&c.path))
                    .count()
            } else {
                self.clips.len()
            };
            Frame::new()
                .fill(accent.gamma_multiply(0.22))
                .inner_margin(Margin::symmetric(8, 3))
                .corner_radius(10)
                .show(ui, |ui| {
                    ui.label(RichText::new(n.to_string()).size(12.).strong());
                });
        });
        ui.label(RichText::new(t("Search your recordings or open a clip to trim, mix and share.",
            "Durchsuche deine Aufnahmen oder öffne einen Clip zum Schneiden, Mischen und Teilen."))
            .font(FontId::new(13.,detail_family())).color(muted));
        ui.add_space(5.);
        Frame::new().fill(settings::surface(ui)).stroke(settings::edge(ui)).corner_radius(15)
            .inner_margin(10).show(ui,|ui|{
        ui.set_width(ui.available_width());
        let width=ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            for (index, w) in [146., width - 146. - 124. - 117. - 140. - 32., 124., 117.,140.]
                .into_iter()
                .enumerate()
            {
                let (r, res) = ui.allocate_exact_size(
                    vec2(w, 58.),
                    if index == 1 {
                        Sense::hover()
                    } else {
                        Sense::click()
                    },
                );
                let p = ui.painter();
                gallery::glass(
                    ui,
                    r,
                    self.p.round + 3,
                    res.hovered() && index != 1,
                    if index == 3 {
                        Some(if active {
                            accent
                        } else {
                            accent.gamma_multiply(0.52)
                        })
                    } else {
                        None
                    },
                );
                let text = |pos, align, label: &str, size, c| {
                    p.text(pos, align, label, FontId::proportional(size), c);
                };
                let fg = ui.visuals().strong_text_color();
                match index {
                    0 => {
                        p.circle_filled(
                            r.left_center() + vec2(20., 0.),
                            4.,
                            if active {
                                rgb(0x43d88b)
                            } else if self.running {
                                rgb(0xf9bd62)
                            } else {
                                muted
                            },
                        );
                        text(
                            r.left_center() + vec2(34., 0.),
                            Align2::LEFT_CENTER,
                            state,
                            14.,
                            fg,
                        );
                        if res
                            .on_hover_text(t("Toggle replay capture", "Replay-Puffer umschalten"))
                            .clicked()
                        {
                            self.toggle()
                        }
                    }
                    1 => {
                        art::draw(ui, Icon::Game, r.left_center() + vec2(24., 0.), muted);
                        text(
                            r.left_center() + vec2(45., 0.),
                            Align2::LEFT_CENTER,
                            if w < 215. { "" } else { t("Activity", "Aktivität") },
                            13.,
                            muted,
                        );
                        let name = if self.activity.is_empty() {
                            "Desktop"
                        } else {
                            &self.activity
                        };
                        let rect =
                            Rect::from_min_max(r.min + vec2(if w < 215. { 42. } else { 109. }, 0.), r.max - vec2(12., 0.));
                        ui.new_child(
                            UiBuilder::new()
                                .max_rect(rect)
                                .layout(Layout::left_to_right(Align::Center)),
                        )
                        .add(Label::new(RichText::new(name).strong().size(14.)).truncate())
                        .on_hover_text(name);
                    }
                    2 => {
                        text(
                            r.center() - vec2(0., 18.),
                            Align2::CENTER_CENTER,
                            t("QUALITY", "QUALITÄT"),
                            10.,
                            muted,
                        );
                        text(r.center(), Align2::CENTER_CENTER, quality[i], 14., fg);
                        text(
                            r.center() + vec2(0., 18.),
                            Align2::CENTER_CENTER,
                            &detail,
                            11.,
                            muted,
                        );
                        if res
                            .on_hover_text(t(
                                "Switch preset and restart recording",
                                "Qualität wechseln und Aufnahme neu starten",
                            ))
                            .clicked()
                        {
                            apply(&mut self.p.cfg, (i + 1) % 4)
                        }
                    }
                    4 => {
                        let rec = self.recording;
                        let red = rgb(0xff5366);
                        let center = r.left_center()+vec2(19.,0.);
                        if rec {
                            p.rect_filled(Rect::from_center_size(center,vec2(11.,11.)),2.,red);
                        } else {
                            p.circle_filled(center,5.,red);
                        }
                        text(r.center()+vec2(8.,0.),Align2::CENTER_CENTER,
                            if rec {t("Stop & save","Speichern")} else {t("Record","Aufnehmen")},14.,fg);
                        if res.on_hover_text(t("Record a full session until stopped. Capture changes start a new file.",
                            "Bis zum Stopp aufnehmen. Aufnahmeänderungen starten eine neue Datei.")).clicked() {
                            if !rec && !self.running {
                                self.toggle();
                                self.restart = None;
                                self.start_capture();
                            }
                            self.recording = !rec;
                            let _ = self.tx.send(Job::Record(!rec));
                        }
                    }
                    _ => {
                        art::draw(
                            ui,
                            Icon::Save,
                            r.left_center() + vec2(20., 0.),
                            Color32::WHITE,
                        );
                        text(
                            r.center() + vec2(8., 0.),
                            Align2::CENTER_CENTER,
                            t("Save clip", "Speichern"),
                            14.,
                            Color32::WHITE,
                        );
                        if res.on_hover_text(shell::shortcut(self.p.key)).clicked() && active {
                            self.save_clip()
                        }
                    }
                }
            }
        });
        ui.add_space(2.);
        ui.separator();
        ui.add_space(2.);
        ui.horizontal(|ui| {
            Frame::new()
                .fill(ui.visuals().extreme_bg_color)
                .stroke(settings::edge(ui))
                .corner_radius(7)
                .inner_margin(Margin::symmetric(10, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16., 28.), Sense::hover());
                        settings::symbol(ui, 8, r.center(), muted);
                        ui.add(
                            TextEdit::singleline(&mut self.query)
                                .desired_width((width-555.).max(105.))
                                .frame(false)
                                .hint_text(t("Search clips", "Clips suchen")),
                        );
                    });
                });
            self.stars = settings::choices(
                ui,
                &[t("All", "Alle"), t("Favorites", "Favoriten")],
                self.stars as usize,
            ) == 1;
            let sorts = [
                t("Newest", "Neueste"),
                t("Oldest", "Älteste"),
                t("Largest", "Größte"),
            ];
            ComboBox::from_id_salt("sort").width(97.)
                .selected_text(sorts[self.sort])
                .show_ui(ui, |ui| {
                    for (i, s) in sorts.iter().enumerate() {
                        ui.selectable_value(&mut self.sort, i, *s);
                    }
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if art::button(
                    ui,
                    Icon::Folder,
                    t("Folder", "Ordner"),
                    t("Open folder", "Ordner öffnen"),
                    false,
                )
                .clicked()
                {
                    if let Err(e) = open_folder(&self.p.cfg.output_dir) {
                        self.notice = e;
                    }
                }
                if art::button(ui, Icon::Reset, "", t("Refresh", "Aktualisieren"), false).clicked()
                {
                    self.scan()
                }
                ui.colored_label(
                    muted,
                    format!(
                        "{:.1} MB",
                        self.clips.iter().map(|c| c.size_bytes).sum::<u64>() as f64 / 1e6
                    ),
                );
            });
        });
        });
        ui.add_space(6.);
        let mut clips: Vec<_> = self
            .clips
            .iter()
            .filter(|c| {
                (!self.stars || self.p.stars.contains(&c.path))
                    && format!("{} {}", c.title, c.game.as_deref().unwrap_or(""))
                        .to_lowercase()
                        .contains(&self.query.to_lowercase())
            })
            .collect();
        if self.sort == 1 {
            clips.reverse()
        } else if self.sort == 2 {
            clips.sort_by_key(|c| std::cmp::Reverse(c.size_bytes))
        }
        if clips.is_empty() {
            ui.add_space((ui.available_height()*0.32).min(100.));
            ui.vertical_centered(|ui| {
                let (r,_)=ui.allocate_exact_size(vec2(48.,48.),Sense::hover());
                ui.painter().rect_filled(r,15,accent.gamma_multiply(0.14));
                let searching=!self.query.is_empty();
                if searching {
                    settings::symbol(ui,8,r.center(),accent);
                } else {
                    art::draw(ui,if self.stars {Icon::Star} else {Icon::Play},r.center(),accent);
                }
                ui.strong(if self.scanning {
                    t("Loading…", "Laden…")
                } else if searching {
                    t("No matching clips","Keine passenden Clips")
                } else if self.stars {
                    t("No favorites yet","Noch keine Favoriten")
                } else {
                    t("No clips yet", "Noch keine Clips")
                });
                if !self.scanning {
                    let hint=if searching { t("Try another game or clip name.","Versuche einen anderen Spiel- oder Clipnamen.").to_owned() }
                    else if self.stars { t("Select the star on a clip to save it here.","Markiere einen Clip mit dem Stern.").to_owned() }
                    else if active {format!("{}  {}", t("Save your first replay with","Speichere dein erstes Replay mit"),shell::shortcut(self.p.key))}
                    else { t("Start capture to save your first replay.","Starte die Aufnahme für dein erstes Replay.").to_owned() };
                    ui.label(RichText::new(hint).font(FontId::new(13.,detail_family())).color(muted));
                }
            });
        }
        let gap = 16.;
        let cols = ((ui.available_width() + gap) / (self.p.size + gap))
            .floor()
            .max(1.) as usize;
        let w = ((ui.available_width() - gap * (cols - 1) as f32 - 8.) / cols as f32).floor();
        let mut visible = HashSet::new();
        ScrollArea::vertical().show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for row in clips.chunks(cols) {
                ui.horizontal_top(|ui| {
                    for &c in row {
                        if ui.is_rect_visible(Rect::from_min_size(
                            ui.next_widget_position(),
                            vec2(w, w * 0.5625 + 84.),
                        )) {
                            visible.insert(c.path.as_str());
                            if !self.images.contains_key(&c.path)
                                && !self.pending_images.contains(&c.path)
                                && !self.failed_images.contains(&c.path)
                                && self.pending_images.len() < 3
                                && self.thumbnails.try_send((c.path.clone(), c.id.clone(), c.size_bytes, c.duration_seconds)).is_ok()
                            {
                                self.pending_images.insert(c.path.clone());
                            }
                        }
                        match gallery::card(
                            ui,
                            w,
                            c,
                            &self.p,
                            self.images.get(&c.path),
                            self.deleting.contains(&c.path),
                        ) {
                            gallery::Action::Open => {
                                let mut editor = editor::Editor::new(c.clone(), &self.p);
                                editor.nav.index = clips.iter().position(|item| item.path == c.path).unwrap_or(0);
                                editor.nav.paths = clips.iter().map(|item| item.path.clone()).collect();
                                self.editor = Some(editor)
                            }
                            gallery::Action::Delete => self.pending_delete = Some(c.clone()),
                            gallery::Action::Star => {
                                if !self.p.stars.remove(&c.path) {
                                    self.p.stars.insert(c.path.clone());
                                }
                            }
                            gallery::Action::None => {}
                        }
                    }
                });
            }
        });
        self.images
            .retain(|path, _| visible.contains(path.as_str()));
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        feedback::set_appearance(themes::Appearance::from_pref(&self.p));
        if self.caption_light != Some(self.p.theme) && shell::theme_caption(frame, self.p.theme) {
            self.caption_light = Some(self.p.theme);
        }
        ctx.request_repaint_after(Duration::from_millis(450));
        if self.p.tray && !self.quit && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.key.available() {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                feedback::notify(if self.p.de {
                    "Clipify läuft im Infobereich"
                } else {
                    "Clipify is running in the tray"
                });
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        }
        if let Some(since) = self.hide_at_login {
            if self.key.available() {
                self.hide_at_login = None;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            } else if since.elapsed() >= Duration::from_secs(3) {
                self.hide_at_login = None;
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        }
        self.updates.poll(self.p.auto_updates);
        let old = self.p.clone();
        self.mixer_setup.poll(&mut self.p,&mut self.devices,self.recording,&mut self.notice);
        if let Some(key) = shell::take_key() {
            self.p.key = key;
        }
        if shell::picking() {
            ctx.request_repaint_after(Duration::from_millis(40));
            if !self.settings || self.section != 4 {
                shell::listen(false)
            }
        }
        let focused = ctx.input(|i| i.focused && !i.viewport().minimized.unwrap_or(false));
        let mut refresh = focused && !self.was_focused;
        self.was_focused = focused;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Event::Tray(action) => {
                    self.hide_at_login = None;
                    if action == 4 {
                        self.quit = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                        return;
                    }
                    if action == 2 {
                        self.settings = true;
                    }
                    refresh = true;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Event::Conflict(request, previous) => {
                    if self.p.key == request {
                        if previous != 0 {
                            self.p.key = previous;
                        }
                        self.notice = format!(
                            "{} · {}",
                            shell::shortcut(request),
                            if self.p.de {
                                "Tastenkombination nicht verfügbar"
                            } else {
                                "Shortcut unavailable"
                            }
                        );
                    }
                }
                Event::Recording(on) => self.recording = on,
                Event::Stats(s) => {
                    let _ = self.tx.send(Job::StatsRead);
                    if s.audio_error.is_none() && self.stats.audio_error.as_ref() == Some(&self.notice) {
                        self.notice.clear();
                    }
                    if let Some(e) = s.last_error.as_ref().or(s.audio_error.as_ref()) {
                        if &self.notice != e {
                            log(e);
                            self.notice = e.clone()
                        }
                    }
                    self.stats = s;
                }
                Event::Error(s) => {
                    log(&s);
                    self.notice = s;
                }
                Event::Saved(s) => {
                    self.notice = s;
                    self.scan()
                }
                Event::Recycled(path, result) => {
                    self.deleting.remove(&path);
                    match result {
                        Ok(()) => {
                            self.p.stars.remove(&path);
                            self.images.remove(&path);
                            self.clips.retain(|c| c.path != path);
                            self.notice = if self.p.de {
                                "In den Papierkorb verschoben"
                            } else {
                                "Moved to Recycle Bin"
                            }
                            .into();
                        }
                        Err(e) => {
                            log(&format!("Recycle Bin: {e}"));
                            self.notice = e;
                        }
                    }
                    self.scan();
                }
                Event::Thumbnail(path, id, size, image) => {
                    self.pending_images.remove(&path);
                    if self.clips.iter().any(|c| c.path == path && c.id == id && c.size_bytes == size) {
                        if let Some(img) = image {
                            self.images.insert(path.clone(), ctx.load_texture(path, img, Default::default()));
                        } else {
                            self.failed_images.insert(path);
                        }
                    }
                }
                Event::Library(dir, v) => {
                    self.scanning = false;
                    if self.again || dir != self.p.cfg.output_dir {
                        self.again = false;
                        self.scan()
                    } else {
                        self.failed_images.clear();
                        self.images.retain(|p, _| {
                            let old = self.clips.iter().find(|c| &c.path == p);
                            v.iter().any(|c| &c.path == p && old.is_some_and(|o| o.id == c.id && o.size_bytes == c.size_bytes))
                        });
                        self.clips = v;
                    }
                }
            }
        }
        if refresh && !self.scanning { self.scan(); }
        if self.poll.elapsed().as_secs() >= 2 {
            self.poll = Instant::now();
            let epoch = clipify_native::media::recorder::display_epoch();
            if epoch != self.display_epoch || (self.monitors.is_empty() && self.settings && self.section == 1) {
                self.monitors = enumerate_monitors();
                self.display_epoch = epoch;
                self.p.cfg.refresh_monitor(&self.monitors);
                log(&format!("display refresh {epoch}, {} monitors",self.monitors.len()));
            }
            self.activity = foreground::activity().unwrap_or_default();
        }
        themes::Appearance::from_pref(&self.p).apply(ctx);
        let de = self.p.de;
        let library_open = !self.settings && self.editor.is_none();
        if !library_open || self.recording || self.updates.badge_label(de).is_some() {
            TopBottomPanel::top("bar")
                .frame(
                    Frame::new()
                        .inner_margin(Margin::symmetric(10, 0))
                        .fill(self.p.theme.bar()),
                )
                .exact_height(if self.editor.is_some() && !self.settings { 38. } else { 46. })
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        if self.recording && ui.button(RichText::new("■ REC").color(rgb(0xff5366))).on_hover_text(if de {"Stoppen und speichern"} else {"Stop and save"}).clicked() {
                            self.recording = false;
                            let _ = self.tx.send(Job::Record(false));
                        }
                        if self.editor.is_some() && !self.settings && art::text_button(ui,if de {"Einstellungen"} else {"Settings"}, false).clicked() {
                            self.settings = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            self.updates.badge(ui, de);
                            if library_open {
                                return;
                            }
                            if settings::tool(ui, 4, false, if de { "Tastenkürzel" } else { "Hotkeys" })
                            {
                                self.settings = true;
                                self.section = 4;
                            }
                            if settings::tool(
                                ui,
                                9,
                                self.p.mute,
                                if de {
                                    "Mikrofon umschalten"
                                } else {
                                    "Toggle microphone"
                                },
                            ) {
                                self.p.mute = !self.p.mute;
                            }
                        });
                    });
                });
        }
        if !self.notice.is_empty() {
            TopBottomPanel::bottom("notice").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("×").clicked() {
                        self.notice.clear()
                    }
                    ui.label(&self.notice);
                });
            });
        }
        if self.editor.is_none() || self.settings {
            chrome::rail(self, ctx);
        }
        if self.settings {
            if let Some(e) = &self.editor {
                e.pause()
            }
            self.options(ctx)
        } else {
            CentralPanel::default()
                .frame(if self.editor.is_some() {
                    Frame::central_panel(&ctx.style()).inner_margin(Margin::symmetric(12, 8))
                } else { chrome::panel(ctx, self.p.theme, 20, 17) })
                .show(ctx, |ui| {
                    if let Some(e) = &mut self.editor {
                        if e.show(ui, &mut self.p) {
                            self.editor = None
                        } else if let Some(idx) = e.nav.target.take() {
                            let path = &e.nav.paths[idx];
                            if let Some(clip) = self.clips.iter().find(|c| &c.path == path && std::path::Path::new(path).is_file()).cloned() {
                                let mut nav = std::mem::take(&mut e.nav);
                                nav.index = idx;
                                // Stop playback and persist edits before starting the next decoder.
                                drop(self.editor.take());
                                let mut next = editor::Editor::new(clip, &self.p);
                                next.nav = nav;
                                self.editor = Some(next);
                            } else {
                                e.nav.paths.remove(idx);
                                if idx < e.nav.index { e.nav.index -= 1; }
                            }
                            ctx.request_repaint();
                        }
                    } else {
                        self.gallery(ui)
                    }
                });
        }
        if self.settings || self.editor.is_some() {
            self.images.clear();
        }
        gallery::confirm(self, ctx);
        if self.mixer_setup.system_open && (!self.settings||self.section!=6){self.p.streammix.startup_dots=false;}
        self.mixer_setup.system_open=self.settings&&self.section==6;
        if self.pending_delete.is_none(){self.mixer_setup.dialog(ctx,&mut self.p.streammix,de);}
        self.updates.session(self.running,self.recording || self.editor.is_some() || self.mixer_setup.installing());
        if !self.mixer_setup.offer && self.pending_delete.is_none() && self.updates.dialog(ctx, de, self.recording || self.editor.is_some()) {
            self.quit = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let json = |p: &Pref| serde_json::to_vec_pretty(p).unwrap();
        if json(&old) != json(&self.p) {
            discord::apply(&self.p.discord);
            if (old.smart_idle,old.idle_minutes)!=(self.p.smart_idle,self.p.idle_minutes) {
                let _=self.idle_config.send(self.p.smart_idle.then_some(self.p.idle_minutes));
            }
            if let Err(err) = fs::write(home().join("settings.json"), json(&self.p)) {
                self.notice = err.to_string()
            }
            if old.save_volume != self.p.save_volume || old.de != self.p.de || old.save_sound != self.p.save_sound {
                let _ = self.tx.send(Job::Feedback(self.p.save_volume, self.p.de, self.p.save_sound));
            }
            if old.key != self.p.key || old.group != self.p.group || old.de != self.p.de {
                let _ = self.key.send((self.p.key, self.p.group, self.p.de));
            }
            if old.cfg.output_dir != self.p.cfg.output_dir {
                self.scan()
            }
            let mut prev = old.cfg;
            if prev.monitor_id.is_some() && prev.monitor_id == self.p.cfg.monitor_id {
                prev.monitor_index = self.p.cfg.monitor_index;
            }
            for (a, b) in prev.audio_tracks.iter_mut().zip(&self.p.cfg.audio_tracks) {
                a.volume = b.volume;
            }
            if self.running
                && serde_json::to_vec(&prev).ok() != serde_json::to_vec(&self.p.cfg).ok()
            {
                self.restart = Some(Instant::now() + Duration::from_millis(450));
            } else if self.running {
                let _ = self.tx.send(Job::Gain(self.gains()));
            }
        }
        if self.restart.is_some_and(|t| Instant::now() >= t) {
            self.restart = None;
            self.start_capture();
        }
    }
}
impl App {
    fn start_capture(&mut self) {
            let mut cfg = self.p.cfg.clone();
            cfg.prefer_duplication = self.prefer_duplication;
            cfg.refresh_monitor(&self.monitors);
            for (a, g) in cfg.audio_tracks.iter_mut().zip(self.gains()) {
                a.volume = g;
            }
            watchdog::enable(true);
            let _ = self.tx.send(Job::Run(Some(cfg)));
            self.stats.state = EngineState::Starting;
    }
}
impl Drop for App {
    fn drop(&mut self) {
        watchdog::enable(false);
        let _ = self.tx.send(Job::Quit);
        if let Some(worker) = self.worker_thread.take() { let _ = worker.join(); }
    }
}

#[cfg(test)]
#[test]
#[ignore = "Records a local desktop sample with system audio"]
fn preset_switch() {
    let (tx, jobs) = channel();
    let (events, rx) = channel();
    let handle = thread::spawn(move || worker(jobs, events));
    let mut cfg = Pref::default().cfg;
    cfg.output_dir = std::env::temp_dir().join("clipify-fps-test");
    for i in [0, 1, 2, 1] {
        apply(&mut cfg, i);
        tx.send(Job::Run(Some(cfg.clone()))).unwrap();
        let until = Instant::now() + Duration::from_secs(16);
        loop {
            assert!(Instant::now() < until, "timed out");
            match rx.recv_timeout(Duration::from_secs(12)).unwrap() {
                Event::Stats(s)
                    if s.target_fps == cfg.target_fps
                        && (cfg.height == 0 || s.height == cfg.height)
                        && s.buffered_seconds > 3.0 =>
                {
                    println!(
                        "{}p {} frames / {}s",
                        s.height, s.ring_frames, s.buffered_seconds
                    );
                    assert!(
                        s.ring_frames as f32 / s.buffered_seconds > 0.9 * cfg.target_fps as f32
                    );
                    break;
                }

                _ => {}
            }
        }
    }
    tx.send(Job::Save(None, false)).unwrap();
    loop {
        match rx.recv_timeout(Duration::from_secs(4)).unwrap() {
            Event::Saved(path) => {
                println!("{path}");
                break;
            }
            Event::Error(msg) => panic!("{msg}"),
            _ => {}
        }
    }
    tx.send(Job::Quit).unwrap();
    handle.join().unwrap();
}

#[test]
fn smart_idle_defaults_and_opt_out() {
    let legacy: Pref = serde_json::from_str("{}").unwrap();
    assert!(legacy.smart_idle);
    assert_eq!(legacy.idle_minutes, 30);
    let saved: Pref = serde_json::from_str(r#"{"smart_idle":false,"idle_minutes":15}"#).unwrap();
    assert!(!saved.smart_idle);
    assert_eq!(saved.idle_minutes, 15);
}

#[cfg(all(test, feature = "headless-sim"))]
#[test]
fn session_controls() {
    let (tx,jobs) = channel();
    let (events,rx) = channel();
    let worker = thread::spawn(move || worker(jobs,events));
    let mut cfg = RecorderConfig::default();
    cfg.output_dir = std::env::temp_dir().join(format!("Clipify-session-controls-{}",chrono::Utc::now().timestamp_millis()));
    cfg.bitrate_kbps = 500;
    let wait = |recording:bool| {
        let deadline = Instant::now()+Duration::from_secs(10);
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap() {
                Event::Recording(on) if on == recording => break,
                Event::Error(msg) => panic!("{msg}"),
                _ => {}
            }
        }
    };
    tx.send(Job::Run(Some(cfg.clone()))).unwrap();
    tx.send(Job::Record(true)).unwrap();
    wait(true);
    tx.send(Job::Idle(true)).unwrap();
    thread::sleep(Duration::from_millis(1300));
    tx.send(Job::Save(None, false)).unwrap();
    cfg.height = 720;
    tx.send(Job::Run(Some(cfg.clone()))).unwrap();
    wait(true);
    thread::sleep(Duration::from_millis(1300));
    tx.send(Job::Record(false)).unwrap();
    wait(false);
    tx.send(Job::Quit).unwrap();
    worker.join().unwrap();
    let files: Vec<_> = fs::read_dir(&cfg.output_dir).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().to_string()).collect();
    assert_eq!(files.iter().filter(|f| f.starts_with("Recording_") && f.ends_with(".mp4")).count(),2);
    assert_eq!(files.iter().filter(|f| f.starts_with("Clipify_") && f.ends_with(".mp4")).count(),1);
    assert!(!files.iter().any(|f| f.ends_with(".partial")));
}

#[cfg(all(test, feature = "headless-sim"))]
#[test]
fn automatic_restart() {
    let (tx, jobs) = channel();
    let (events, rx) = channel();
    let handle = thread::spawn(move || worker(jobs, events));
    let mut cfg = Pref::default().cfg;
    cfg.audio_tracks.clear();
    let wait = |state| {
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            if let Event::Stats(s) = rx
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .unwrap()
            {
                if s.state == state {
                    break;
                }
            }
        }
    };
    tx.send(Job::Run(Some(cfg))).unwrap();
    wait(EngineState::Buffering);
    tx.send(Job::Idle(true)).unwrap();
    wait(EngineState::Paused);
    tx.send(Job::Idle(false)).unwrap();
    wait(EngineState::Buffering);
    tx.send(Job::Interrupt).unwrap();
    wait(EngineState::Recovering);
    wait(EngineState::Buffering);
    tx.send(Job::Interrupt).unwrap();
    wait(EngineState::Recovering);
    tx.send(Job::Idle(true)).unwrap();
    wait(EngineState::Paused);
    tx.send(Job::Run(None)).unwrap();
    tx.send(Job::Idle(false)).unwrap();
    wait(EngineState::Idle);
    let until = Instant::now() + Duration::from_secs(7);
    while Instant::now() < until {
        if let Event::Stats(s) = rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            assert_eq!(s.state, EngineState::Idle);
        }
    }
    tx.send(Job::Quit).unwrap();
    handle.join().unwrap();
}

#[test]
fn short_display_changes_are_silent() {
    let mut r = Recovery::default();
    let t = Instant::now();
    assert!(!r.needs_alert(t, false, true));
    assert!(!r.needs_alert(t + Duration::from_secs(2), false, false));
    assert!(!r.needs_alert(t + Duration::from_secs(9), false, true));
    assert!(r.needs_alert(t + Duration::from_secs(12), false, true));
    assert!(r.needs_alert(t, true, false));
}

#[test]
fn first_run_and_existing_settings() {
    let old: Pref =
        serde_json::from_str(r#"{"auto":false,"tray":false,"auto_updates":false}"#).unwrap();
    assert!(!old.auto && !old.tray && !old.auto_updates && old.setup_pending == 0);
    let mut new = Pref::default();
    new.first_install();
    assert!(new.auto && new.tray && new.auto_updates);
    assert_eq!(new.setup_pending, 78);
    assert_eq!(old.save_sound, feedback::Sound::LevelUp);
    new.save_sound = feedback::Sound::Notification051;
    new.visit(0);
    new.visit(2);
    let mut restored: Pref = serde_json::from_slice(&serde_json::to_vec(&new).unwrap()).unwrap();
    assert_eq!(restored.setup_pending, 74);
    assert_eq!(restored.save_sound, feedback::Sound::Notification051);
    restored.visit(1);
    restored.visit(3);
    assert_eq!(restored.setup_pending, 1 << 6);
    restored.visit(6);
    assert_eq!(restored.setup_pending, 0);
}
#[test]
fn mixed_folder_path() {
    let root = std::env::temp_dir().join(format!("Clipify-folder-{}", std::process::id()));
    let path = folder_path(&root.join("Videos/Clipify Native")).unwrap();
    assert!(path.is_dir());
    assert!(!path.to_string_lossy().contains('/'));
    fs::remove_dir(&path).unwrap();
    fs::remove_dir(root.join("Videos")).unwrap();
    fs::remove_dir(root).unwrap();
}
#[test]
#[ignore = "Opens the configured clip directory in Windows Explorer"]
fn folder_button() {
    let p: Pref = serde_json::from_slice(&fs::read(home().join("settings.json")).unwrap()).unwrap();
    open_folder(&p.cfg.output_dir).unwrap();
}

#[test]
#[ignore = "Reads a local video library specified by CLIPIFY_TEST_LIBRARY"]
fn staged_gallery_preview() {
    let dir = PathBuf::from(std::env::var_os("CLIPIFY_TEST_LIBRARY").unwrap());
    for pass in 1..=2 {
        let start = Instant::now();
        let list = library::scan_directory(&dir, false).unwrap();
        assert!(list.iter().all(|c| c.thumbnail.is_none()));
        let elapsed = start.elapsed();
        let first = &list[0];
        let (tx, rx) = channel();
        let jobs = thumbnail_worker(Context::default(), tx);
        jobs.send((first.path.clone(), first.id.clone(), first.size_bytes, first.duration_seconds)).unwrap();
        let Event::Thumbnail(path, id, size, Some(image)) = rx.recv_timeout(Duration::from_secs(10)).unwrap() else { panic!("no thumbnail") };
        assert_eq!((path,id,size),(first.path.clone(),first.id.clone(),first.size_bytes));
        assert!(image.width()>0 && image.height()>0);
        println!("Pass {pass}: {} metadata records in {elapsed:?}, first thumbnail at {:?}", list.len(), start.elapsed());
    }
}
