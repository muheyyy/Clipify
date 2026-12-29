use super::*;
mod catalog;
mod console;
mod convert;
mod diagnostics;
mod echo;
mod host;
mod installer;
mod layout;
mod policy;
mod routing;
pub(super) mod setup;
mod stereo;
mod video;
mod voice;
use routing::{category, Plan, Rules, Snapshot};
use std::sync::{atomic::Ordering::Relaxed, Arc};
const NAMES: [&str; 3] = ["Gaming", "Chat", "Media"];
const COLORS: [u32; 3] = [0xff757d, 0x68abff, 0x46dfab];
const ORANGE: u32 = 0xff925e;
const ICON: &[u8] = include_bytes!("../../assets/mixer.png");
pub(super) fn icon(ui: &Ui, center: Pos2, size: f32) {
    let id = Id::new("clipify-mixer-mark");
    let texture = ui
        .ctx()
        .data(|d| d.get_temp::<TextureHandle>(id))
        .unwrap_or_else(|| {
            let rgba = image::load_from_memory(ICON)
                .expect("embedded mixer icon")
                .thumbnail(96, 96)
                .to_rgba8();
            let pixels = ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            );
            let handle = ui
                .ctx()
                .load_texture("Clipify Mixer", pixels, TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp(id, handle.clone()));
            handle
        });
    ui.painter().image(
        texture.id(),
        Rect::from_center_size(center, Vec2::splat(size)),
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
}
struct AppearanceSync {
    value: themes::Appearance,
    checked: Option<Instant>,
    modified: Option<std::time::SystemTime>,
    caption: Option<themes::Theme>,
}
impl Default for AppearanceSync {
    fn default() -> Self {
        let theme = themes::Theme::Slate;
        Self {
            value: themes::Appearance {
                theme,
                accent: theme.palette().2,
                compact: false,
                round: 8,
            },
            checked: None,
            modified: None,
            caption: None,
        }
    }
}
impl AppearanceSync {
    fn sync(&mut self, ctx: &Context, frame: &eframe::Frame) {
        if self
            .checked
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(650))
        {
            self.checked = Some(Instant::now());
            let path = home().join("settings.json");
            if let Ok(stamp) = path.metadata().and_then(|m| m.modified()) {
                if self.modified != Some(stamp) {
                    // A save can overlap this read. Keep the last complete theme until the next pass.
                    if let Ok(data) = fs::read(path) {
                        if let Ok(next) = serde_json::from_slice(&data) {
                            self.value = next;
                            self.modified = Some(stamp);
                        }
                    }
                }
            }
        }
        self.value.apply(ctx);
        if self.caption != Some(self.value.theme) && shell::theme_caption(frame, self.value.theme) {
            self.caption = Some(self.value.theme);
        }
    }
}
fn readable(ui: &Ui, color: Color32) -> Color32 {
    let bg = settings::surface(ui);
    let ink = if ui.visuals().dark_mode {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    let mut c = color;
    for _ in 0..10 {
        let a = Rgba::from(c).intensity() + 0.05;
        let b = Rgba::from(bg).intensity() + 0.05;
        if a.max(b) / a.min(b) >= 4.5 {
            break;
        }
        c = c.lerp_to_gamma(ink, 0.12);
    }
    c
}
pub(super) fn display_name(name: &str) -> String {
    if let Some(channel) = name
        .strip_prefix("⭐ Clipify (")
        .and_then(|s| s.strip_suffix(')'))
    {
        if NAMES.contains(&channel) || channel == "Microphone" {
            return format!("⭐ Clipify {channel}");
        }
    }
    name.to_owned()
}
pub(super) fn ui_devices() -> Vec<AudioDevice> {
    let mut devices = list_audio_devices();
    devices.retain(|d| policy::mixer_slot(d) != Some(4));
    for d in &mut devices {
        d.name = display_name(&d.name);
    }
    devices
}
#[test]
fn display_names() {
    for n in NAMES.into_iter().chain(["Microphone"]) {
        assert_eq!(
            display_name(&format!("⭐ Clipify ({n})")),
            format!("⭐ Clipify {n}")
        );
    }
    assert_eq!(display_name("Headphones (USB)"), "Headphones (USB)");
}
fn prefs() -> PathBuf {
    home().join("mixer-preview.json")
}
fn write_json(path: &std::path::Path, data: &impl Serialize) -> Result<(), String> {
    fs::create_dir_all(home()).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    fs::write(
        &tmp,
        serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?,
    )
    .and_then(|_| fs::rename(tmp, path))
    .map_err(|e| e.to_string())
}
#[derive(Default)]
struct Recovery {
    next: Option<Instant>,
    attempts: u8,
    resume: bool,
    missing_since: Option<Instant>,
}
impl Recovery {
    fn schedule(&mut self, now: Instant, resume: bool) {
        let delay = (2u64 << self.attempts.min(4)).min(30);
        self.attempts = self.attempts.saturating_add(1);
        self.next = Some(now + Duration::from_secs(delay));
        self.resume = resume;
        self.missing_since = None;
    }
    fn due(&self, now: Instant, matching: usize) -> bool {
        matching == 1 && self.next.is_some_and(|t| now >= t)
    }
}
#[test]
fn reconnect_waits_for_selected_output() {
    let t = Instant::now();
    let mut r = Recovery::default();
    assert!(!r.due(t, 1));
    r.schedule(t, false);
    assert!(!r.due(t, 1));
    for n in [0, 2] {
        assert!(!r.due(t + Duration::from_secs(60), n));
    }
    assert!(r.due(t + Duration::from_secs(2), 1));
    assert!(!r.resume);
    for _ in 0..50 {
        r.schedule(t, true);
    }
    assert!(!r.due(t + Duration::from_secs(29), 1));
    assert!(r.due(t + Duration::from_secs(30), 1) && r.resume);
}
struct Preview {
    recovery: Recovery,
    reports: diagnostics::Reports,
    appearance: AppearanceSync,
    tray: Option<(shell::Tray, Receiver<Event>)>,
    quit: bool,
    library: catalog::Library,
    icons: HashMap<String, Option<TextureHandle>>,
    muted: [bool; 3],
    panel: usize,
    voice: Arc<voice::Voice>,
    processing: voice::Settings,
    levels: [f32; 5],
    resume_routes: bool,
    worker: Option<(Sender<Plan>, Receiver<Snapshot>, thread::JoinHandle<()>)>,
    plan: Plan,
    snapshot: Snapshot,

    confirm_routes: bool,
    message: String,
    installing: Option<Receiver<Result<installer::Outcome, String>>>,
    ready: bool,
    auto_open: bool,
    switch_output: bool,
    device_status: String,
    output: String,
    host: Option<(
        Arc<host::Controls>,
        Receiver<String>,
        thread::JoinHandle<Result<(), String>>,
    )>,
    volumes: [u32; 3],
    filter: String,

    last: [String; 3],
    waiting: bool,
}
impl Preview {
    fn new(live: bool) -> Self {
        let mut rules = fs::read(prefs())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| Rules {
                auto: true,
                ..Default::default()
            });
        for v in rules.overrides.values_mut() {
            if *v == 3 {
                *v = 4;
            }
        }
        Self {
            panel: 0,
            reports: Default::default(),
            recovery: Default::default(),
            appearance: Default::default(),
            tray: None,
            quit: false,
            library: Default::default(),
            levels: [0.; 5],
            resume_routes: false,
            icons: Default::default(),
            muted: [false; 3],
            voice: Default::default(),
            processing: fs::read(home().join("mixer-voice.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
            worker: live.then(routing::launch),
            plan: Plan {
                playback_defaults: false,
                rules,
                active: false,
                video_pid: 0,
            },
            snapshot: Default::default(),

            confirm_routes: false,
            message: String::new(),
            installing: None,
            ready: false,
            auto_open: false,
            switch_output: false,
            device_status: String::new(),
            output: String::new(),
            host: None,
            volumes: fs::read(home().join("mixer-levels.json"))
                .ok()
                .and_then(|b| {
                    serde_json::from_slice::<Vec<u32>>(&b)
                        .ok()
                        .and_then(|v| v.get(..3)?.try_into().ok())
                })
                .unwrap_or([100; 3])
                .map(|n| n.min(100)),
            filter: String::new(),

            last: Default::default(),
            waiting: false,
        }
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        if let Some((tx, _, handle)) = self.worker.take() {
            drop(tx);
            let _ = handle.join();
        }
        self.stop_host();
    }
}
fn card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .inner_margin(if ui.spacing().item_spacing.y < 6. {
            10
        } else {
            16
        })
        .corner_radius(ui.visuals().widgets.inactive.corner_radius)
        .fill(settings::surface(ui))
        .stroke(settings::edge(ui))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            body(ui);
        });
}
fn note(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(12.).color(settings::muted(ui)));
}
fn contrast_ink(accent: Color32) -> Color32 {
    if Rgba::from(accent).intensity() > 0.18 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}
fn action(ui: &mut Ui, s: &str) -> bool {
    let accent = ui.visuals().selection.bg_fill;
    let ink = contrast_ink(accent);
    ui.add(
        Button::new(RichText::new(s).color(ink).strong())
            .fill(accent)
            .min_size(vec2(0., 32.)),
    )
    .clicked()
}
impl Preview {
    fn start_host(&mut self) {
        self.recovery.next = None;
        self.recovery.missing_since = None;
        self.ready = false;
        self.device_status.clear();
        self.resume_routes = true;
        self.processing.output = self.output.clone();
        self.last = self.plan.rules.outputs.clone();
        *self.voice.settings.lock() = self.processing.clone();
        if let Err(e) = write_json(&home().join("mixer-voice.json"), &self.processing) {
            self.message = e;
            return;
        }
        let c = Arc::new(host::Controls {
            voice: self.voice.clone(),
            ..Default::default()
        });
        for (i, (g, v)) in c.gain.iter().zip(self.volumes).enumerate() {
            g.store(if self.muted[i] { 0 } else { v }, Relaxed);
        }
        let ctl = c.clone();
        let out = self.output.clone();
        let (tx, rx) = channel();
        self.message = "Opening the listening device…".into();
        self.host = Some((c, rx, thread::spawn(move || host::run(out, ctl, tx))));
    }
    fn stop_host(&mut self) {
        self.recovery = Recovery::default();
        self.ready = false;
        self.device_status.clear();
        self.voice.connected.store(false, Relaxed);
        self.voice.test.store(0, Relaxed);
        if let Some((controls, _, handle)) = self.host.take() {
            controls.stop.store(true, Relaxed);
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
        self.waiting = false;
        self.resume_routes = false;
    }
    fn refresh(&self) {
        if let Some((tx, ..)) = &self.worker {
            let mut plan = self.plan.clone();
            plan.playback_defaults = self.processing.playback_defaults && self.ready
                && self.host.as_ref().is_some_and(|(c,_,_)|
                    !c.stop.load(Relaxed) && c.ticks.load(Relaxed) > 0);
            let _ = tx.send(plan);
        }
    }
    fn poll(&mut self) {
        let pid = self.host.as_ref().map_or(0, |(c, ..)| {
            let enabled = self.plan.active
                && self.processing.echo_guard
                && self.processing.discord_video
                && self.ready;
            c.video.enabled.store(enabled, Relaxed);
            c.video.routed.store(
                if enabled && self.snapshot.routed_video_pid == self.plan.video_pid {
                    self.snapshot.routed_video_pid
                } else {
                    0
                },
                Relaxed,
            );
            if enabled {
                c.video.pid.load(Relaxed)
            } else {
                0
            }
        });
        if self.plan.video_pid != pid {
            self.plan.video_pid = pid;
            self.refresh();
        }
        if let Some((_, rx, _)) = &self.worker {
            for s in rx.try_iter() {
                self.snapshot = s
            }
        }
        if let Some(rx) = &self.installing {
            if let Ok(r) = rx.try_recv() {
                self.message = match r {
                    Ok(installer::Outcome::Ready) => {
                        setup::signal_installed();
                        self.auto_open = true;
                        self.panel = 0;
                        "Starting outputs…".into()
                    }
                    Ok(installer::Outcome::Restart) => {
                        setup::signal_installed();
                        "Restart Windows to finish setup.".into()
                    }
                    Ok(installer::Outcome::Cancelled) => "Setup cancelled.".into(),
                    Err(e) => e,
                };
                self.installing = None;
                self.refresh();
            }
        }
        if self.host.is_none()
            && !self.output.is_empty()
            && self.snapshot.driver
            && self.recovery.due(
                Instant::now(),
                self.snapshot
                    .outputs
                    .iter()
                    .filter(|d| d.name == self.output)
                    .count(),
            )
        {
            let resume = self.recovery.resume;
            diagnostics::event("Retrying selected headset".into());
            self.start_host();
            self.resume_routes = resume;
        }
        if self.auto_open
            && self.host.is_none()
            && self.snapshot.driver
            && !self.snapshot.outputs.is_empty()
        {
            self.auto_open = false;
            if self.processing.input.is_empty() {
                if let Some(d) = self
                    .snapshot
                    .inputs
                    .iter()
                    .find(|d| d.is_default && !d.name.to_lowercase().contains("clipify"))
                {
                    self.processing.input = d.name.clone();
                }
            }
            if let Some(d) = self.snapshot.outputs.iter().find(|d| {
                !d.name.to_lowercase().contains("clipify")
                    && if self.processing.output.is_empty() {
                        d.is_default
                    } else {
                        d.name == self.processing.output
                    }
            }) {
                self.output = d.name.clone();
                if self.processing.input.is_empty() {
                    self.panel = 1;
                }
                self.start_host();
            } else {
                self.panel = 1;
                self.message = "Select your headset.".into();
                if !self.processing.output.is_empty() {
                    self.output = self.processing.output.clone();
                    self.recovery.schedule(Instant::now(), true);
                    self.message = "Waiting for your saved headset…".into();
                }
            }
        }
        if let Some((c, rx, h)) = &self.host {
            for text in rx.try_iter() {
                diagnostics::event("Headset opened, waiting for virtual devices".into());
                self.message = text;
                self.ready = true;
                self.waiting = true;
                if !cfg!(test) {
                    setup::signal_refresh();
                }
                self.refresh();
            }
            for (i, (g, v)) in c.gain.iter().zip(self.volumes).enumerate() {
                g.store(if self.muted[i] { 0 } else { v }, Relaxed);
            }
            if h.is_finished() {
                let resume = self.plan.active || self.resume_routes;
                self.ready = false;
                self.device_status.clear();
                self.panel = 1;
                self.plan.active = false;
                self.waiting = false;
                let (_, _, h) = self.host.take().unwrap();
                self.message = h
                    .join()
                    .unwrap_or_else(|_| Err("Output worker stopped".into()))
                    .err()
                    .unwrap_or("Outputs stopped. Check the listening device.".into());
                self.plan.rules.outputs = self.last.clone();
                if self.switch_output {
                    self.switch_output = false;
                    self.recovery = Recovery::default();
                    self.start_host();
                    self.resume_routes = resume;
                } else if !self.output.is_empty() && self.snapshot.driver {
                    diagnostics::event(self.message.clone());
                    self.recovery.schedule(Instant::now(), resume);
                    self.message
                        .push_str(" Retrying the selected headset automatically.");
                }
                self.refresh();
            } else if self.ready {
                let absent = setup::missing(&self.snapshot.mixer_ids, 4);
                if absent.is_empty() {
                    if self.recovery.missing_since.take().is_some() || self.recovery.attempts > 0 {
                        diagnostics::event("All four recording endpoints available".into());
                    }
                    self.recovery.attempts = 0;
                } else if self.snapshot.available && !self.switch_output {
                    let since = self.recovery.missing_since.get_or_insert_with(|| {
                        diagnostics::event(format!("Missing {absent}"));
                        Instant::now()
                    });
                    if since.elapsed() > Duration::from_secs(15) && !c.stop.swap(true, Relaxed) {
                        diagnostics::event(format!("Restarting after loss of {absent}"));
                    }
                }
                self.device_status = if absent.is_empty() {
                    String::new()
                } else {
                    format!("Waiting for {absent}…")
                };
                let ids: [String; 3] = std::array::from_fn(|i| self.snapshot.mixer_ids[i].clone());
                if self.waiting {
                    if self.recovery.attempts == 0 {
                        self.message.clear();
                    }
                }
                if ids.iter().all(|id| !id.is_empty())
                    && (self.waiting || self.plan.rules.outputs != ids)
                {
                    self.plan.rules.outputs = ids;

                    self.waiting = false;
                    self.message = String::new();
                    self.refresh();
                }
                if self.resume_routes
                    && c.ticks.load(Relaxed) > 0
                    && absent.is_empty()
                    && self.snapshot.available
                    && self.voice.connected.load(Relaxed)
                    && !self.processing.input.is_empty()
                    && !self.output.is_empty()
                {
                    self.resume_routes = false;
                    self.plan.active = true;
                    self.refresh();
                }
            }
        }
    }
    fn driver(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            if !self.snapshot.driver {
                ui.heading("Set up Clipify Mixer");
                ui.horizontal(|ui| {
                    for (i, label) in setup::LABELS.iter().enumerate() {
                        editor::icon(ui, i);
                        ui.colored_label(
                            readable(ui, rgb(COLORS.get(i).copied().unwrap_or(ORANGE))),
                            *label,
                        );
                        ui.add_space(12.);
                    }
                });
                ui.label("Use your Windows headset and mic. Clipify assigns apps and recording tracks automatically.");
                note(ui,"Installs the SAR audio driver for Windows. Close calls first. Setup can interrupt audio, clear the unsaved replay or require a restart.");
                ui.horizontal(|ui| {
                    if self.installing.is_some() {
                        ui.spinner();
                        ui.label("Installing…");
                    } else if action(ui, "Install Mixer") {
                        if host::installed() {
                            self.auto_open = true;
                            self.refresh();
                            return;
                        }
                        let (tx, rx) = channel();
                        self.installing = Some(rx);
                        self.message.clear();
                        thread::spawn(move || {
                            let _ = tx.send(installer::install());
                        });
                    }
                    ui.hyperlink_to("Driver details", installer::URL);
                });
            } else {
                ui.horizontal(|ui| {
                    ui.set_min_width(150.);
                    ui.add_sized([144., 32.], Label::new(RichText::new("Headset").strong()));
                    ComboBox::from_id_salt("physical")
                        .width(420.)
                        .truncate()
                        .selected_text(if self.output.is_empty() {
                            "Choose headphones or speakers"
                        } else {
                            &self.output
                        })
                        .show_ui(ui, |ui| {
                            for d in &self.snapshot.outputs {
                                if !d.name.to_lowercase().contains("clipify") {
                                    ui.selectable_value(&mut self.output, d.name.clone(), &d.name);
                                }
                            }
                        });
                    if self.recovery.next.is_some() && ui.button("Cancel retry").clicked() {
                        self.recovery = Recovery::default();
                        self.message = "Automatic reconnect cancelled.".into();
                    }
                    if self.host.is_none()
                        && self.output.is_empty()
                        && !self.plan.active
                        && ui.button("Use Windows defaults").clicked()
                    {
                        self.processing.output.clear();
                        self.processing.input.clear();
                        self.auto_open = true;
                        self.refresh();
                    }
                    if self.host.is_none()
                        && !self.output.is_empty()
                        && !self.plan.active
                        && ui.button("Connect").clicked()
                    {
                        self.start_host();
                    }
                });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    use layout::Layout::*;
                    ui.add_sized(
                        [144., 32.],
                        Label::new(RichText::new("Playback channels").strong()),
                    );
                    for choice in [Auto, Stereo, Surround51, Surround71] {
                        ui.selectable_value(&mut self.processing.layout, choice, choice.label());
                    }
                    if let Some((c, ..)) = &self.host {
                        let n = c.width.load(Relaxed) as usize;
                        if n != 0 {
                            note(
                                ui,
                                &format!(
                                    "Mixer: {} · Headset: {} ch",
                                    layout::name(n),
                                    c.channels.load(Relaxed)
                                ),
                            );
                        }
                    }
                });
                note(ui,"Auto matches your headset. Changing channels reconnects Gaming, Chat and Media. Reselect Chat in Discord if needed.");
            }
            if !self.message.is_empty() {
                ui.colored_label(readable(ui, rgb(ORANGE)), &self.message);
            }
        });
    }
    fn channels(&mut self, ui: &mut Ui) {
        ui.columns(3, |cols| {
            for (i, col) in cols.iter_mut().enumerate() {
                let color = readable(col, rgb(COLORS[i]));
                let count = self
                    .snapshot
                    .apps
                    .iter()
                    .filter(|a| category(&a.exe, &self.plan.rules) == Some(i))
                    .count();
                let id = &mut self.plan.rules.outputs[i];
                let dest = self
                    .snapshot
                    .outputs
                    .iter()
                    .find(|d| d.id == *id)
                    .map(|d| d.name.as_str())
                    .unwrap_or(if id.is_empty() {
                        "No output"
                    } else {
                        "Disconnected"
                    });
                card(col, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(NAMES[i]).size(17.).color(color));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.small(if count == 1 {
                                "1 app".to_string()
                            } else {
                                format!("{count} apps")
                            });
                        });
                    });
                    ui.add_space(4.);
                    ui.add_enabled_ui(!self.plan.active && self.host.is_none(), |ui| {
                        ComboBox::from_id_salt(i)
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(dest)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(id, String::new(), "No output");
                                for d in &self.snapshot.outputs {
                                    ui.selectable_value(id, d.id.clone(), &d.name);
                                }
                            });
                    });
                });
            }
        });
    }
    fn apps(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut self.filter).hint_text("Search apps").desired_width(240.));
                self.library.toggle(ui);
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    if ui.button("Refresh").clicked(){self.refresh()}
                    ui.checkbox(&mut self.plan.rules.auto,"Auto-assign").on_hover_text("Games → Gaming, voice → Chat, browsers and music → Media. Other apps keep their Windows output.");
                });
            });
            self.library.show(ui, &mut self.plan.rules);
            ui.separator();
            let mut names: std::collections::BTreeSet<_> = self
                .snapshot
                .apps
                .iter()
                .map(|a| a.exe.to_lowercase())
                .collect();
            names.extend(self.plan.rules.overrides.keys().cloned());
            let mut reset = None;
            let mut shown = false;
            for name in names {
                let friendly = catalog::lookup(&name).map(|p| p.0).unwrap_or(&name);
                if !name.contains(&self.filter.to_lowercase())
                    && !friendly
                        .to_lowercase()
                        .contains(&self.filter.to_lowercase())
                {
                    continue;
                }
                shown = true;
                let k = category(&name, &self.plan.rules);
                let live = self
                    .snapshot
                    .apps
                    .iter()
                    .find(|a| a.exe.eq_ignore_ascii_case(&name));
                let mut choice = self.plan.rules.overrides.get(&name).copied().unwrap_or(5);
                ui.horizontal(|ui| {
                    let color = k
                        .map(|i| readable(ui, rgb(COLORS[i])))
                        .unwrap_or(settings::muted(ui));
                    let (r, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4., color);
                    let (r, _) = ui.allocate_exact_size(
                        vec2(ui.available_width() * 0.24, 26.),
                        Sense::hover(),
                    );
                    ui.painter().with_clip_rect(r).text(
                        r.left_center(),
                        Align2::LEFT_CENTER,
                        friendly,
                        FontId::proportional(14.),
                        ui.visuals().text_color(),
                    );
                    for (id, label) in [
                        (5, "Auto"),
                        (0, "Gaming"),
                        (1, "Chat"),
                        (2, "Media"),
                        (4, "Windows"),
                    ] {
                        let shade = COLORS
                            .get(id)
                            .map(|&v| readable(ui, rgb(v)))
                            .unwrap_or_else(|| readable(ui, ui.visuals().selection.bg_fill));
                        let selected = choice == id;
                        let fill = if selected {
                            settings::surface(ui).lerp_to_gamma(shade, 0.18)
                        } else {
                            Color32::TRANSPARENT
                        };
                        let ink = if selected { shade } else { settings::muted(ui) };
                        let response = ui.add(
                            Button::new(RichText::new(label).size(13.).color(ink))
                                .fill(fill)
                                .stroke(Stroke::new(
                                    1_f32,
                                    if selected {
                                        shade
                                    } else {
                                        Color32::TRANSPARENT
                                    },
                                ))
                                .min_size(vec2(64., 30.)),
                        );
                        if response.clicked() {
                            choice = id;
                        }
                        if id == 5 {
                            response
                                .on_hover_text(k.map(|i| NAMES[i]).unwrap_or("Windows default"));
                        } else if id == 4 {
                            response.on_hover_text("Keep the previous Windows output");
                        }
                    }
                    if choice == 5 {
                        self.plan.rules.overrides.remove(&name);
                    } else {
                        self.plan.rules.overrides.insert(name.clone(), choice);
                    }
                    let status = match live {
                        None => "Not running",
                        Some(_) if !self.plan.active => "Preview",
                        Some(a) => self
                            .snapshot
                            .status
                            .get(&a.exe)
                            .map(String::as_str)
                            .unwrap_or("Checking"),
                    };
                    ui.add(
                        Label::new(RichText::new(status).size(12.).color(settings::muted(ui)))
                            .truncate(),
                    )
                    .on_hover_text(status);
                    if live.is_none() && ui.button("Remove").clicked() {
                        reset = Some(name.clone());
                    }
                });
            }
            if !shown {
                note(ui, "No matching apps. Use + Add app to choose one.");
            }
            if let Some(key) = reset {
                self.plan.rules.overrides.remove(&key);
            }
        });
    }
}

// The audio callback and routing worker never acquire this lock. The
// supervisor keeps device discovery and relay handshakes alive without frames.
struct MixerWindow {
    state: Arc<std::sync::Mutex<Preview>>,
    stop: Sender<()>,
    supervisor: Option<thread::JoinHandle<()>>,
}
impl MixerWindow {
    fn new(app: Preview) -> Self {
        let state = Arc::new(std::sync::Mutex::new(app));
        let shared = state.clone();
        let (stop, rx) = channel();
        let supervisor = thread::spawn(move || loop {
            if let Ok(mut state) = shared.try_lock() {
                state.poll();
            }
            if !matches!(
                rx.recv_timeout(Duration::from_millis(100)),
                Err(RecvTimeoutError::Timeout)
            ) {
                break;
            }
        });
        Self {
            state,
            stop,
            supervisor: Some(supervisor),
        }
    }
}
impl Drop for MixerWindow {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.supervisor.take() {
            let _ = worker.join();
        }
    }
}
impl eframe::App for MixerWindow {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.state.lock().unwrap().update(ctx, frame)
    }
}
impl Preview {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.appearance.sync(ctx, frame);
        if let Some((tray, rx)) = &self.tray {
            for event in rx.try_iter() {
                if matches!(event, Event::Tray(5)) && self.host.is_none() {
                    self.auto_open = true;
                    self.refresh();
                }
                if matches!(event, Event::Tray(4)) {
                    self.quit = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                setup::signal_refresh();
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            if !self.quit && ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(if tray.available() {
                    ViewportCommand::Visible(false)
                } else {
                    ViewportCommand::Minimized(true)
                });
            }
        }

        ctx.request_repaint_after(Duration::from_millis(if self.host.is_some() {
            80
        } else {
            500
        }));
        let old = self.plan.clone();
        let previous_levels = self.volumes;
        let before = self.processing.clone();
        let prior_output = self.output.clone();
        self.meters();
        let look = self.appearance.value;
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(look.theme.palette().0)
                    .inner_margin(if look.compact { 14 } else { 22 }),
            )
            .show(ctx, |ui| {
                gallery::glow(ui);
                self.navigation(ui);
                ui.add_space(6.);
                if let Some(message) = self.relay_warning() {
                    ui.colored_label(readable(ui, rgb(ORANGE)), message);
                }
                for text in [&self.device_status, &self.snapshot.error] {
                    if !text.is_empty() {
                        ui.colored_label(readable(ui, rgb(ORANGE)), text);
                    }
                }
                if !self.plan.active && self.snapshot.pending > 0 {
                    ui.colored_label(
                        readable(ui, rgb(ORANGE)),
                        format!(
                            "Reopen {} app(s) to restore their audio.",
                            self.snapshot.pending
                        ),
                    );
                }
                ScrollArea::vertical()
                    .id_salt(("mixer-page", self.panel))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.page(ui);
                        ui.add_space(12.);
                    });
            });
        if self.confirm_routes {
            Modal::new(Id::new("routes")).show(ctx,|ui|{
 ui.set_width(460.);ui.heading("Apply Windows audio routes?");
 ui.label("Matching apps will use these outputs. Some apps may need to restart.");
 note(ui,"Stop routing to restore previous settings. Reopen closed apps to finish restoring them.");
 for(i,id)in self.plan.rules.outputs.iter().enumerate(){if let Some(d)=self.snapshot.outputs.iter().find(|d|d.id==*id){ui.colored_label(readable(ui,rgb(COLORS[i])),format!("{}  →  {}",NAMES[i],d.name));}}
 ui.horizontal(|ui|{if ui.button("Cancel").clicked(){self.confirm_routes=false}if action(ui,"Apply routes"){self.plan.active=true;self.confirm_routes=false;}});
 });
        }
        if self.volumes != previous_levels {
            if let Err(e) = write_json(&home().join("mixer-levels.json"), &self.volumes) {
                self.message = e;
            }
        }
        if self.host.is_some()
            && ((prior_output != self.output && self.processing.output != self.output)
                || before.layout != self.processing.layout)
        {
            self.switch_output = true;
            self.message = "Reconnecting audio…".into();
            if let Some((controls, ..)) = &self.host {
                controls.stop.store(true, Relaxed);
            }
        } else if before.input != self.processing.input || prior_output != self.output {
            if !self.output.is_empty()
                && !self.processing.input.is_empty()
                && self.snapshot.driver
                && !self.plan.active
            {
                if self.host.is_none() {
                    self.start_host()
                } else {
                    self.resume_routes = true;
                }
            }
        }
        if before.playback_defaults != self.processing.playback_defaults {
            self.refresh();
        }
        if self.processing != before {
            *self.voice.settings.lock() = self.processing.clone();
            if let Err(e) = write_json(&home().join("mixer-voice.json"), &self.processing) {
                self.message = e;
            }
        }
        if old != self.plan {
            let mut rules = self.plan.rules.clone();
            if self.host.is_some() {
                rules.outputs = self.last.clone();
            }
            if let Err(e) = write_json(&prefs(), &rules) {
                self.message = e;
                self.plan.active = false;
            }
            self.refresh();
        }
    }
}
pub fn preview() -> eframe::Result {
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
        System::Threading::CreateMutexW,
    };
    let name: Vec<u16> = "Local\\ClipifyMixerPreview\0".encode_utf16().collect();
    let lock = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if lock.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if shell::show_mixer(std::env::args().any(|a| a == "--setup")) {
            return Ok(());
        }
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::*;
            if let Ok(hwnd) = FindWindowW(None, windows::core::w!("Clipify Mixer · Preview")) {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
        return Ok(());
    }
    unsafe {
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
            windows::core::w!("Clipify.StreamMix"),
        );
    }
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_icon(eframe::icon_data::from_png_bytes(ICON).unwrap())
            .with_inner_size([1170., 800.])
            .with_min_inner_size([980., 540.]),
        ..Default::default()
    };
    eframe::run_native(
        "Clipify Mixer · Preview",
        opts,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            let mut app = Preview::new(true);
            if !host::installed()
                || (app.processing.output.is_empty() && !std::env::args().any(|a| a == "--setup"))
            {
                app.panel = 1;
            }
            if std::env::args().any(|a| a == "--apps") {
                app.panel = 2;
            }
            app.auto_open = std::env::args().any(|a| a == "--setup")
                || (!app.processing.input.is_empty() && !app.processing.output.is_empty());
            setup::signal_refresh();
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let RawWindowHandle::Win32(window) = cc.window_handle()?.as_raw() else {
                unreachable!()
            };
            shell::mixer_taskbar_icon(window.hwnd.get());
            let (out, rx) = channel();
            app.tray = Some((
                shell::mixer_tray(out, cc.egui_ctx.clone(), window.hwnd.get()),
                rx,
            ));
            app.resume_routes = std::env::args().any(|a| a == "--resume-routing");
            if let Some(input) =
                std::env::args().find_map(|s| s.strip_prefix("--mic=").map(str::to_owned))
            {
                app.processing.input = input;
            }
            if let Some(output) =
                std::env::args().find_map(|s| s.strip_prefix("--listen=").map(str::to_owned))
            {
                app.output = output;
                app.auto_open = false;
                if host::installed() {
                    app.start_host();
                }
            }
            Ok(Box::new(MixerWindow::new(app)))
        }),
    )
}

#[test]
fn disconnected_host_schedules_only_its_previous_route() {
    for active in [true, false] {
        let mut app = Preview::new(false);
        app.snapshot.driver = true;
        app.output = "Offline headset".into();
        app.plan.active = active;
        app.resume_routes = false;
        let (_tx, rx) = channel();
        let h = thread::spawn(|| Err("simulated device invalidation 0x88890004".into()));
        while !h.is_finished() {
            thread::yield_now();
        }
        app.host = Some((Arc::new(host::Controls::default()), rx, h));
        app.poll();
        assert_eq!(app.recovery.resume, active);
        assert!(app.recovery.next.is_some() && !app.plan.active);
        app.recovery.next = Some(Instant::now());
        app.snapshot.outputs.push(AudioDevice {
            id: "unrelated".into(),
            kind: "render".into(),
            name: "Other speaker".into(),
            is_default: true,
        });
        app.poll();
        assert!(app.host.is_none());
        app.stop_host();
        assert!(app.recovery.next.is_none());
    }
}
