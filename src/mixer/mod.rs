use super::*;
mod catalog;
mod console;
mod convert;
mod host;
mod installer;
mod policy;
mod routing;
pub(super) mod setup;
mod voice;
use routing::{category, Plan, Rules, Snapshot};
use std::sync::{atomic::Ordering::Relaxed, Arc};
const NAMES: [&str; 4] = ["Gaming", "Chat", "Media", "Aux"];
const COLORS: [u32; 4] = [0xff757d, 0x68abff, 0x46dfab, 0xc3a0ff];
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
                .load_texture("StreamMix", pixels, TextureOptions::LINEAR);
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
    direct: bool,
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
            direct: false,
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
                        if let (Ok(next), Ok(p)) = (
                            serde_json::from_slice(&data),
                            serde_json::from_slice::<Pref>(&data),
                        ) {
                            self.value = next;
                            self.direct = setup::direct_chat(&p.cfg.audio_tracks);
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
        if NAMES.contains(&channel) || matches!(channel, "Microphone" | "Stream") {
            return format!("⭐ Clipify {channel}");
        }
    }
    name.to_owned()
}
pub(super) fn ui_devices() -> Vec<AudioDevice> {
    let mut devices = list_audio_devices();
    for d in &mut devices {
        d.name = display_name(&d.name);
    }
    devices
}
#[test]
fn display_names() {
    for n in NAMES.into_iter().chain(["Microphone", "Stream"]) {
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
struct Preview {
    appearance: AppearanceSync,
    tray: Option<(shell::Tray, Receiver<Event>)>,
    quit: bool,
    library: catalog::Library,
    icons: HashMap<String, Option<TextureHandle>>,
    muted: [bool; 4],
    panel: usize,
    voice: Arc<voice::Voice>,
    processing: voice::Settings,
    levels: [f32; 7],
    resume_routes: bool,
    worker: Option<(Sender<Plan>, Receiver<Snapshot>, thread::JoinHandle<()>)>,
    plan: Plan,
    snapshot: Snapshot,
    confirm: bool,
    confirm_routes: bool,
    message: String,
    installing: Option<Receiver<Result<installer::Outcome, String>>>,
    ready: bool,
    auto_open: bool,
    device_status: String,
    output: String,
    host: Option<(
        Arc<host::Controls>,
        Receiver<String>,
        thread::JoinHandle<Result<(), String>>,
    )>,
    volumes: [u32; 4],
    filter: String,
    manual: String,
    last: [String; 4],
    waiting: bool,
}
impl Default for Preview {
    fn default() -> Self {
        let rules = fs::read(prefs())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| Rules {
                auto: true,
                ..Default::default()
            });
        Self {
            panel: 0,
            appearance: Default::default(),
            tray: None,
            quit: false,
            library: Default::default(),
            levels: [0.; 7],
            resume_routes: false,
            icons: Default::default(),
            muted: [false; 4],
            voice: Default::default(),
            processing: fs::read(home().join("mixer-voice.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
            worker: Some(routing::launch()),
            plan: Plan {
                headphones: None,
                rules,
                active: false,
            },
            snapshot: Default::default(),
            confirm: false,
            confirm_routes: false,
            message: String::new(),
            installing: None,
            ready: false,
            auto_open: false,
            device_status: String::new(),
            output: String::new(),
            host: None,
            volumes: fs::read(home().join("mixer-levels.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<[u32; 4]>(&b).ok())
                .unwrap_or([75; 4])
                .map(|n| n.min(100)),
            filter: String::new(),
            manual: String::new(),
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
        self.ready = false;
        self.device_status.clear();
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
        self.ready = false;
        self.device_status.clear();
        self.voice.connected.store(false, Relaxed);
        self.voice.streaming.store(false, Relaxed);
        self.voice.test.store(0, Relaxed);
        if let Some((controls, _, handle)) = self.host.take() {
            controls.stop.store(true, Relaxed);
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
        self.waiting = false;
    }
    fn refresh(&self) {
        if let Some((tx, ..)) = &self.worker {
            let _ = tx.send(self.plan.clone());
        }
    }
    fn poll(&mut self) {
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
            if let Some(d) = self
                .snapshot
                .outputs
                .iter()
                .find(|d| d.is_default && !d.name.to_lowercase().contains("clipify"))
            {
                self.output = d.name.clone();
                self.start_host();
            } else {
                self.panel = 4;
                self.message = "Choose your headphones and start outputs.".into();
            }
        }
        if let Some((c, rx, h)) = &self.host {
            for text in rx.try_iter() {
                self.message = text;
                self.ready = true;
                self.waiting = true;
                self.refresh();
            }
            for (i, (g, v)) in c.gain.iter().zip(self.volumes).enumerate() {
                g.store(if self.muted[i] { 0 } else { v }, Relaxed);
            }
            if h.is_finished() {
                self.ready = false;
                self.device_status.clear();
                self.panel = 4;
                self.plan.active = false;
                self.waiting = false;
                let (_, _, h) = self.host.take().unwrap();
                self.message = h
                    .join()
                    .unwrap_or_else(|_| Err("Output worker stopped".into()))
                    .err()
                    .unwrap_or("Outputs stopped. Check the listening device.".into());
                self.plan.rules.outputs = self.last.clone();
                self.refresh();
            } else if self.ready {
                let absent = setup::missing(&self.snapshot.mixer_ids, 6);
                self.device_status = if absent.is_empty() {
                    String::new()
                } else {
                    format!("Missing Windows audio devices: {absent}. Checking again automatically. Check Devices if this persists.")
                };
                let ids: [String; 4] = std::array::from_fn(|i| self.snapshot.mixer_ids[i].clone());
                if self.waiting {
                    self.message.clear();
                }
                if ids.iter().all(|id| !id.is_empty())
                    && (self.waiting || self.plan.rules.outputs != ids)
                {
                    self.plan.rules.outputs = ids;
                    if self.resume_routes {
                        self.resume_routes = false;
                        self.plan.active = true;
                        self.refresh();
                    }
                    self.waiting = false;
                    self.message = String::new();
                }
            }
        }
    }
    fn driver(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Virtual outputs");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.snapshot.driver {
                        ui.colored_label(readable(ui, rgb(0x46dfab)), "Driver detected");
                    } else if self.installing.is_some() {
                        ui.spinner();
                        ui.label("Waiting for setup");
                    } else if action(ui, "Install optional driver") {
                        self.confirm = true;
                    }
                });
            });
            if !self.snapshot.driver {
                note(ui,"Want dedicated Clipify outputs? Install Synchronous Audio Router to try Gaming, Chat, Media and Aux. You can also use existing devices below.");
            } else {
                note(ui,"Sample rates adapt automatically. Surround devices play the stereo mix through front left and right. Closing the window keeps the mixer in the tray.");
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(self.host.is_none(), |ui| {
                        ComboBox::from_id_salt("physical")
                            .width(340.)
                            .selected_text(if self.output.is_empty() {
                                "Choose headphones or speakers"
                            } else {
                                &self.output
                            })
                            .show_ui(ui, |ui| {
                                for d in &self.snapshot.outputs {
                                    if !d.name.to_lowercase().contains("clipify") {
                                        ui.selectable_value(
                                            &mut self.output,
                                            d.name.clone(),
                                            &d.name,
                                        );
                                    }
                                }
                            });
                    });
                    if self.host.is_none() {
                        if ui
                            .add_enabled(
                                !self.output.is_empty() && !self.plan.active,
                                Button::new("Start outputs"),
                            )
                            .clicked()
                        {
                            self.start_host();
                        }
                    } else if ui
                        .add_enabled(!self.plan.active, Button::new("Stop outputs"))
                        .clicked()
                    {
                        self.stop_host();
                        self.plan.rules.outputs = self.last.clone();
                        self.message = "Stopping outputs…".into();
                    }
                });
            }
            if !self.message.is_empty() {
                ui.colored_label(readable(ui, rgb(ORANGE)), &self.message);
            }
        });
    }
    fn channels(&mut self, ui: &mut Ui) {
        ui.columns(4, |cols| {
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
                ui.heading("Applications");
                self.library.toggle(ui);
                ui.checkbox(&mut self.plan.rules.auto, "Auto-categorize");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Refresh").clicked() {
                        self.refresh()
                    }
                    ui.add(
                        TextEdit::singleline(&mut self.filter)
                            .hint_text("Search apps")
                            .desired_width(165.),
                    );
                });
            });
            self.library.show(ui, &mut self.plan.rules);
            note(ui,"Browsers and music players go to Media, voice apps to Chat and recognized games to Gaming. Unknown apps keep their Windows output.");
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.manual)
                        .hint_text("Add a rule by name, e.g. game.exe")
                        .desired_width(300.),
                );
                if ui.button("Add rule").clicked() {
                    let name = self.manual.trim().to_ascii_lowercase();
                    if name.ends_with(".exe") && name.len() > 4 && !name.contains(['\\', '/']) {
                        self.plan.rules.overrides.entry(name).or_insert(4);
                        self.manual.clear();
                    }
                }
            });
            ui.separator();
            let mut names: std::collections::BTreeSet<_> = self
                .snapshot
                .apps
                .iter()
                .map(|a| a.exe.to_lowercase())
                .collect();
            names.extend(self.plan.rules.overrides.keys().cloned());
            let mut reset = None;
            for name in names {
                let friendly = catalog::lookup(&name).map(|p| p.0).unwrap_or(&name);
                if !name.contains(&self.filter.to_lowercase())
                    && !friendly
                        .to_lowercase()
                        .contains(&self.filter.to_lowercase())
                {
                    continue;
                }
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
                        vec2(ui.available_width() * 0.32, 26.),
                        Sense::hover(),
                    );
                    ui.painter().with_clip_rect(r).text(
                        r.left_center(),
                        Align2::LEFT_CENTER,
                        friendly,
                        FontId::proportional(14.),
                        ui.visuals().text_color(),
                    );
                    let (r, _) = ui.allocate_exact_size(vec2(100., 26.), Sense::hover());
                    ui.painter().text(
                        r.left_center(),
                        Align2::LEFT_CENTER,
                        k.map(|i| NAMES[i]).unwrap_or("Unassigned"),
                        FontId::proportional(14.),
                        color,
                    );
                    ComboBox::from_id_salt(&name)
                        .width(138.)
                        .selected_text(NAMES.get(choice).copied().unwrap_or(if choice == 4 {
                            "Leave unchanged"
                        } else {
                            "Automatic"
                        }))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut choice, 5, "Automatic");
                            for (i, label) in NAMES.iter().enumerate() {
                                ui.selectable_value(&mut choice, i, *label);
                            }
                            ui.selectable_value(&mut choice, 4, "Leave unchanged");
                        });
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
            if let Some(key) = reset {
                self.plan.rules.overrides.remove(&key);
            }
        });
    }
}

impl eframe::App for Preview {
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
        self.poll();
        ctx.request_repaint_after(Duration::from_millis(if self.host.is_some() {
            80
        } else {
            500
        }));
        let old = self.plan.clone();
        self.plan.headphones = self.appearance.direct.then(|| self.output.clone());
        let previous_levels = self.volumes;
        let before = self.processing.clone();
        self.meters();
        let look = self.appearance.value;
        CentralPanel::default().frame(Frame::new().fill(look.theme.palette().0).inner_margin(if look.compact{14}else{22})).show(ctx,|ui|{
 ui.horizontal(|ui|{
 let (rect,_)=ui.allocate_exact_size(Vec2::splat(30.),Sense::hover());
 icon(ui,rect.center(),30.);
 ui.label(RichText::new("Clipify Mixer").size(26.).family(heading_family()));
 ui.label(RichText::new("EXPERIMENTAL").strong().size(11.).color(readable(ui,rgb(ORANGE)))).on_hover_text("Check your microphone and playback devices before streaming.");
 ui.colored_label(readable(ui,ui.visuals().selection.bg_fill),if self.plan.active{"ROUTING ON"}else{"PREVIEW"});
 ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
 if self.plan.active{if ui.button("Stop & restore routes").clicked(){self.plan.active=false;}}
 else{
 let valid=self.snapshot.available && self.plan.rules.outputs.iter().any(|id|self.snapshot.outputs.iter().any(|d|d.id==*id));
 ui.add_enabled_ui(valid,|ui|{if action(ui,"Enable routing"){self.confirm_routes=true;}});
 if self.host.is_none() && ui.button("Match Sonar outputs").on_hover_text("Fill the four menus only. Windows routing stays off.").clicked(){
 for(i,label)in NAMES.iter().enumerate(){if let Some(d)=self.snapshot.outputs.iter().find(|d|{let s=d.name.to_lowercase();s.contains("sonar")&&s.contains(&label.to_lowercase())}){self.plan.rules.outputs[i]=d.id.clone();}}
 }
 }
 });
 });
 self.navigation(ui);
 if self.appearance.direct {note(ui,"Discord direct • Choose Default or your physical headset in Discord. The recorder captures Discord separately. Chat faders control other apps.");}
 if !self.device_status.is_empty(){ui.colored_label(readable(ui,rgb(ORANGE)),&self.device_status);}
 if !self.snapshot.error.is_empty(){ui.colored_label(readable(ui,rgb(ORANGE)),&self.snapshot.error);}
 if !self.plan.active&&self.snapshot.pending>0{ui.colored_label(readable(ui,rgb(ORANGE)),format!("{} app(s) awaiting restoration. Reopen them with Mixer running to retry.",self.snapshot.pending));}
 ScrollArea::vertical().auto_shrink([false,false]).show(ui,|ui|{
 self.page(ui);ui.add_space(12.);
 });
 });
        if self.confirm {
            Modal::new(Id::new("install_sar")).show(ctx,|ui|{
 ui.set_width(440.);ui.heading("Install the optional audio driver?");
 ui.strong("Clipify Mixer is experimental.");
 ui.label("Clipify will download the official Synchronous Audio Router 0.14.0 x64 installer from GitHub and check its SHA-256 hash. Windows will ask for administrator permission.");
 ui.label("This installs system-wide audio software, including SAR’s ASIO components. It may interrupt playback or require a restart. Close active calls first. You can uninstall it from Windows Installed apps.");
 ui.hyperlink_to("Review SAR release and licenses",installer::URL);
 ui.horizontal(|ui|{
 if ui.button("Cancel").clicked(){self.confirm=false}
 if action(ui,"Download & open setup"){self.confirm=false;let(tx,rx)=channel();self.installing=Some(rx);self.message.clear();thread::spawn(move||{let _=tx.send(installer::install());});}
 });
 });
        }
        if self.confirm_routes {
            Modal::new(Id::new("routes")).show(ctx,|ui|{
 ui.set_width(460.);ui.heading("Apply Windows audio routes?");
 ui.label("This changes playback preferences for matching apps now and as they launch. New rules apply immediately. Apps with their own device setting may need to use Default or restart.");
 ui.label("Stop routing to restore the previous preferences. Closed apps must reopen with Mixer running for restoration. Windows defaults and microphone inputs stay unchanged.");
 for(i,id)in self.plan.rules.outputs.iter().enumerate(){if let Some(d)=self.snapshot.outputs.iter().find(|d|d.id==*id){ui.colored_label(readable(ui,rgb(COLORS[i])),format!("{}  →  {}",NAMES[i],d.name));}}
 ui.horizontal(|ui|{if ui.button("Cancel").clicked(){self.confirm_routes=false}if action(ui,"Apply routes"){self.plan.active=true;self.confirm_routes=false;}});
 });
        }
        if self.volumes != previous_levels {
            if let Err(e) = write_json(&home().join("mixer-levels.json"), &self.volumes) {
                self.message = e;
            }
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
            let mut app = Preview::default();
            if std::env::args().any(|a| a == "--apps") {
                app.panel = 2;
            }
            app.auto_open = std::env::args().any(|a| a == "--setup");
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
                if host::installed() {
                    app.start_host();
                }
            }
            Ok(Box::new(app))
        }),
    )
}
