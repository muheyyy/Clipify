use super::*;
use parking_lot::Mutex;
use rodio::{OutputStream, Sink, Source};
use std::path::Path;
use std::sync::Arc;

// Use only the editor's output stream. A process-wide rule would also route the
// mixer host into its own input when both apps use the installed executable.
fn preview_device() -> Option<cpal::Device> {
    use cpal::traits::{DeviceTrait, HostTrait};
    if !mixer::setup::shell_running() {
        return None;
    }
    let devices = list_audio_devices();
    let media = &mixer::setup::slots(&devices)[2];
    if media.is_empty() {
        return None;
    }
    let target = devices.iter().find(|d| d.kind == "render" && d.id == *media)?;
    let mut matches = cpal::default_host().output_devices().ok()?
        .filter(|d| d.name().ok().as_ref() == Some(&target.name));
    let device = matches.next()?;
    matches.next().is_none().then_some(device)
}

fn preview_output() -> Result<(OutputStream, rodio::OutputStreamHandle), rodio::StreamError> {
    if let Some(device) = preview_device() {
        match OutputStream::try_from_device(&device) {
            Ok(stream) => {
                log("Editor playback via Clipify Media");
                return Ok(stream);
            }
            Err(e) => log(&format!("Editor Media unavailable, using default output: {e}")),
        }
    }
    OutputStream::try_default()
}

#[test]
#[ignore = "Requires a running Mixer. Opens a silent stream on the editor output."]
fn live_editor_media() {
    use cpal::traits::DeviceTrait;
    let device = preview_device().expect("unique active Clipify Media output");
    let (_stream,handle) = OutputStream::try_from_device(&device).unwrap();
    let _sink = Sink::try_new(&handle).unwrap();
    println!("Editor output opened on {}",device.name().unwrap());
}
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
struct Edit {
    #[serde(skip_serializing_if="Option::is_none")]
    game: Option<String>,
    names: Vec<String>,
    icons: Vec<usize>,
    start: f32,
    end: f32,
    gains: Vec<f32>,
    muted: Vec<bool>,
}
fn side(path: &str) -> PathBuf {
    Path::new(path).with_extension("mp4.clipify.json")
}
pub fn load_game(path: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct LabelOnly { game: Option<String> }
    let edit: LabelOnly = serde_json::from_slice(&fs::read(side(path)).ok()?).ok()?;
    edit.game.filter(|s| foreground::valid_label(s))
}
pub fn remember(c: &ClipWriteResult, game: Option<String>) {
    let e = Edit {
        game,
        names: c.audio_tracks.clone(),
        end: c.duration_seconds,
        ..Default::default()
    };
    if let Err(err) = fs::write(side(&c.path), serde_json::to_vec(&e).unwrap()) {
        log(&err.to_string())
    }
}

fn kind(s: &str) -> usize {
    let s = s.to_lowercase();
    if s.contains("mic") || s.contains("mikro") {
        3
    } else if s.contains("chat") {
        1
    } else if s.contains("media") || s.contains("music") {
        2
    } else if s.contains("gam") || s.contains("spiel") {
        0
    } else {
        4
    }
}
#[test]
fn game_label_survives_trim_in_flat_library() {
    let dir = std::env::temp_dir().join(format!("clipify-label-test-{}",std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let clip = ClipWriteResult {
        path:dir.join("Replay.mp4").to_string_lossy().into_owned(), file_name:"Replay.mp4".into(),
        duration_seconds:10.,size_bytes:0,flush_ms:0.,width:1920,height:1080,fps:60,
        has_audio:false,audio_tracks:vec![]
    };
    remember(&clip,Some("VALORANT".into()));
    let path=side(&clip.path);
    let mut edit:Edit=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    edit.mark_in(2.);
    fs::write(&path,serde_json::to_vec(&edit).unwrap()).unwrap();
    assert_eq!(load_game(&clip.path).as_deref(),Some("VALORANT"));
    fs::write(&path,b"{}").unwrap();
    assert!(load_game(&clip.path).is_none());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
fn color(i: usize) -> Color32 {
    rgb([0xff6666, 0x579fff, 0x42d98d, 0xff9a47, 0xa18aff][i.min(4)])
}
pub fn icon(ui: &mut Ui, i: usize) -> Response {
    let (r, res) = ui.allocate_exact_size(vec2(26., 24.), Sense::click());
    let p = ui.painter();
    let c = color(i);
    let s = Stroke::new(1.7_f32, c);
    let pt = |x, y| r.center() + vec2(x, y);
    let line = |x, y, a, b| {
        p.line_segment([pt(x, y), pt(a, b)], s);
    };
    match i {
        0 => {
            p.rect_stroke(
                Rect::from_center_size(r.center(), vec2(21., 13.)),
                5,
                s,
                StrokeKind::Inside,
            );
            line(-7., 0., -2., 0.);
            line(-4.5, -2.5, -4.5, 2.5);
            for x in [3., 7.] {
                p.circle_filled(pt(x, if x == 3. { 1. } else { -1. }), 1.3, c);
            }
        }
        1 => {
            p.rect_stroke(
                Rect::from_center_size(pt(0., -2.), vec2(18., 13.)),
                3,
                s,
                StrokeKind::Inside,
            );
            line(-6., 4., -6., 8.);
            line(-6., 8., 0., 4.);
            line(-5., -2., 5., -2.);
        }
        2 => {
            line(-4., 5., -4., -6.);
            line(-4., -6., 7., -9.);
            line(7., -9., 7., 2.);
            p.circle_filled(pt(-6., 5.), 3., c);
            p.circle_filled(pt(5., 2.), 3., c);
        }
        3 => {
            p.rect_stroke(
                Rect::from_center_size(pt(0., -3.), vec2(7., 13.)),
                4,
                s,
                StrokeKind::Inside,
            );
            p.add(Shape::line(
                vec![
                    pt(-7., -1.),
                    pt(-6., 3.),
                    pt(0., 6.),
                    pt(6., 3.),
                    pt(7., -1.),
                ],
                s,
            ));
            line(0., 6., 0., 9.);
        }
        _ => {
            for (x, h) in [(-8., 3.), (-4., 6.), (0., 9.), (4., 4.), (8., 7.)] {
                line(x, -h, x, h)
            }
        }
    }
    res
}
pub fn picker(ui: &mut Ui, name: &str, map: &mut HashMap<String, usize>) {
    let i = map.get(name).copied().unwrap_or_else(|| kind(name));
    if icon(ui, i).on_hover_text("Change icon").clicked() {
        map.insert(name.into(), (i + 1) % 5);
    }
}
#[derive(Default)]
struct Clock {
    peaks: [f32; 6],
    at: usize,
    playing: bool,
    gains: Vec<f32>,
    limit: usize,
}
struct Mix {
    clock: Arc<Mutex<Clock>>,
    tracks: Vec<mixdown::PreviewAudio>,
}
impl Iterator for Mix {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let mut c = self.clock.lock();
        if !c.playing || c.at >= c.limit {
            c.playing = false;
            return Some(0.);
        }
        let j = c.at;
        c.at += 1;
        let mut mixed = 0.;
        for (i, track) in self.tracks.iter().take(c.gains.len()).enumerate() {
            let sample = track.sample(j) as f32 * c.gains[i] / 32768.;
            if let Some(peak) = c.peaks.get_mut(i) {
                *peak = peak.max(sample.abs());
            }
            mixed += sample;
        }
        Some(mixed.clamp(-1., 1.))
    }
}
impl Source for Mix {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        48000
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
enum Msg {
    Audio(Vec<mixdown::PreviewAudio>),

    Error(String),
    Progress(f32),
    Ready(PathBuf, f32),
}
pub struct Editor {
    clip: ClipMetadata,
    edit: Edit,
    solo: Option<usize>,
    clock: Arc<Mutex<Clock>>,
    sound: Option<(Sink, OutputStream)>,
    last: Instant,
    seek: Sender<f32>,
    frame: Option<TextureHandle>,
    latest: Arc<Mutex<Option<ColorImage>>>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    loading: bool,
    share: bool,
    size: u64,
    progress: Option<f32>,
    result: Option<(PathBuf, f32)>,
    error: String,
    dirty: bool,
    drag: i32,
    requested: f32,
    saved: Option<Instant>,
}
fn samples(t: f32) -> usize {
    (t * 48000.).round() as usize * 2
}
fn tick(t: f32) -> f32 {
    (t * 2.).round() * 0.5
}
impl Edit {
    fn mark_in(&mut self, t: f32) {
        self.start = tick(t).min(((self.end - 0.5) * 2.).floor().max(0.) * 0.5);
    }
    fn mark_out(&mut self, t: f32, dur: f32) {
        self.end = if t >= dur {
            dur
        } else {
            tick(t).max(self.start + 0.5).min(dur)
        };
    }
    fn limit_at(&self, at: usize, dur: f32) -> usize {
        if at >= samples(self.start) && at < samples(self.end) {
            samples(self.end)
        } else {
            samples(dur)
        }
    }
}
fn time(t: f32) -> String {
    let t = tick(t);
    format!("{:02}:{:05.2}", t as u32 / 60, t % 60.)
}
fn export(
    path: &Path,
    name: &str,
    edit: &Edit,
    gains: &[f32],
    mb: u64,
    tx: &Sender<Msg>,
) -> Result<(PathBuf, f32), String> {
    let dir = home().join("Exports").join(format!(
        "{}-{}",
        std::process::id(),
        chrono::Local::now().timestamp_micros()
    ));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(format!(
        "{}.mp4",
        name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], " ")
    ));
    let target = (mb > 0).then_some(mb * 1024 * 1024);
    let result = mixdown::export_sized(path, &dest, edit.start, edit.end, gains, target, &|v| {
        let _ = tx.send(Msg::Progress(v));
    });
    match result {
        Ok((_, snap, _)) => Ok((dest, snap)),
        Err(e) => {
            let _ = fs::remove_file(dest);
            Err(e.to_string())
        }
    }
}
pub fn cleanup() {
    let Ok(dirs) = fs::read_dir(home().join("Exports")) else {
        return;
    };
    for d in dirs.flatten() {
        if !d.file_type().is_ok_and(|t| t.is_dir())
            || !d
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() > 86400))
        {
            continue;
        }
        if let Ok(files) = fs::read_dir(d.path()) {
            for f in files.flatten() {
                if f.path().extension().is_some_and(|x| x == "mp4") {
                    let _ = fs::remove_file(f.path());
                }
            }
        }
        let _ = fs::remove_dir(d.path());
    }
}
impl Editor {
    pub fn new(clip: ClipMetadata, p: &Pref) -> Self {
        let mut edit: Edit = fs::read(side(&clip.path))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let dur = clip.duration_seconds.max(0.01);
        if edit.end <= edit.start || edit.end > dur + 0.1 {
            edit.start = 0.;
            edit.end = dur
        }
        edit.end = edit.end.min(dur);
        edit.mark_out(edit.end, dur);
        edit.mark_in(edit.start);
        for (i, n) in edit.names.iter().enumerate() {
            if let Some(&v) = p.icons.get(n) {
                edit.icons.resize(edit.names.len(), 5);
                edit.icons[i] = v;
            }
        }
        let (tx, rx) = channel();
        let (seek, requests) = channel::<f32>();
        let latest = Arc::new(Mutex::new(None));
        let output = latest.clone();
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancelled.clone();
        let path = PathBuf::from(&clip.path);
        let send = tx.clone();
        #[cfg(not(feature = "headless-sim"))]
        thread::spawn(move || {
            let run = || -> Result<(), RecorderError> {
                let mut reader = library::preview::Video::new(&path)?;
                while let Ok(t) = requests.recv() {
                    let t = requests.try_iter().last().unwrap_or(t);
                    if let Some(img) = reader.frame(t)? {
                        *output.lock() = Some(img);
                    }
                }
                Ok(())
            };
            if let Err(e) = run() {
                let _ = send.send(Msg::Error(e.to_string()));
            }
        });
        let path = PathBuf::from(&clip.path);
        let send = tx.clone();
        thread::spawn(move || {
            let result = mixdown::track_count(&path).and_then(|n| {
                (0..n)
                    .take_while(|_| !stop.load(std::sync::atomic::Ordering::Relaxed))
                    .map(|i| mixdown::preview_audio(&path, i, &stop))
                    .collect::<Result<Vec<_>, _>>()
            });
            match result {
                Ok(v) => {
                    let _ = send.send(Msg::Audio(v));
                }
                Err(e) => {
                    let _ = send.send(Msg::Error(e.to_string()));
                    let _ = send.send(Msg::Audio(vec![]));
                }
            }
        });
        let clock = Arc::new(Mutex::new(Clock {
            at: samples(edit.start),
            limit: samples(edit.end),
            ..Default::default()
        }));
        Self {
            clip,
            edit,
            clock,
            sound: None,
            solo: None,
            last: Instant::now(),
            tx,
            rx,
            seek,
            frame: None,
            latest,
            cancelled,
            loading: true,
            share: false,
            size: 0,
            progress: None,
            result: None,
            error: String::new(),
            dirty: false,
            drag: 0,
            requested: -1.,
            saved: None,
        }
    }
    fn persist(&mut self) {
        if self.dirty {
            match fs::write(
                side(&self.clip.path),
                serde_json::to_vec(&self.edit).unwrap(),
            ) {
                Ok(_) => self.dirty = false,
                Err(e) => self.error = e.to_string(),
            }
        }
    }
    fn gains(&self) -> Vec<f32> {
        self.edit
            .gains
            .iter()
            .take(self.edit.muted.len())
            .enumerate()
            .map(|(i, g)| {
                if self.edit.muted[i] || self.solo.is_some_and(|j| j != i) {
                    0.
                } else {
                    *g
                }
            })
            .collect()
    }
    pub fn pause(&self) {
        self.clock.lock().playing = false
    }

    fn actions(&mut self, ui: &mut Ui, p: &mut Pref, busy: bool) {
        let t = |a,b| if p.de {b} else {a};
        if art::button(
            ui,
            Icon::Scissors,
            t("Save selection", "Auswahl speichern"),
            t("Save trim points on original", "Schnittpunkte speichern"),
            false,
        )
        .clicked()
        {
            self.dirty = true;
            self.persist();
            if !self.dirty {
                self.saved = Some(Instant::now());
            }
        }
        let export_button = ui
            .add_enabled_ui(!busy && !self.loading, |ui| {
                art::button(
                    ui,
                    Icon::Export,
                    t("Export & share", "Exportieren & teilen"),
                    t("Create temporary MP4", "Temporäre MP4 erstellen"),
                    true,
                )
            })
            .inner;
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("export_test"), export_button.rect.center()));
        if export_button.clicked() {
            self.pause();
            self.share = true;
            self.size = 0;
            self.result = None;
            self.persist();
        }
        let star = p.stars.contains(&self.clip.path);
        if art::button(
            ui,
            Icon::Star,
            "",
            t("Toggle favorite", "Favorit umschalten"),
            star,
        )
        .clicked()
        {
            if star {
                p.stars.remove(&self.clip.path);
            } else {
                p.stars.insert(self.clip.path.clone());
            }
        }
        if self.saved.is_some_and(|s| s.elapsed().as_secs() < 2) {
            ui.colored_label(rgb(0x43d88b), t("Saved", "Gespeichert"));
        }
    }

    fn track_row(&mut self, ui: &mut Ui, i: usize, de: bool) {
        let t = |a,b| if de {b} else {a};
        ui.push_id(i, |ui| {
            let e = &mut self.edit;
            let col = color(e.icons[i]);
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 23.;
                ui.spacing_mut().button_padding = vec2(5., 2.);
                ui.spacing_mut().item_spacing.x = 4.;
                ui.visuals_mut().selection.bg_fill = col;
                ui.visuals_mut().slider_trailing_fill = true;

                if icon(ui, e.icons[i])
                    .on_hover_text(t("Change icon", "Symbol ändern"))
                    .clicked()
                {
                    e.icons[i] = (e.icons[i] + 1) % 5;
                    self.dirty = true;
                }
                let width = (ui.available_width() * 0.29).min(190.);
                ui.add_sized(
                    [width, 26.],
                    Label::new(RichText::new(&e.names[i]).strong().color(col))
                        .halign(Align::Min)
                        .truncate(),
                )
                .on_hover_text(&e.names[i]);
                self.dirty |= ui
                    .toggle_value(&mut e.muted[i], "M")
                    .on_hover_text(t("Mute", "Stumm"))
                    .changed();
                if ui
                    .selectable_label(self.solo == Some(i), "S")
                    .on_hover_text("Solo")
                    .clicked()
                {
                    self.solo = (self.solo != Some(i)).then_some(i);
                }
                ui.spacing_mut().slider_width =
                    (ui.available_width() - 92.).max(80.);
                self.dirty |= themes::volume_slider(ui,
                        Slider::new(&mut e.gains[i], 0.0..=2.)
                            .step_by(0.01)
                            .show_value(false),
                    )
                    .changed();
                ui.monospace(format!("{:3.0} %", e.gains[i] * 100.));
                if art::button(
                    ui,
                    Icon::Reset,
                    "",
                    t("Reset track", "Spur zurücksetzen"),
                    false,
                )
                .clicked()
                {
                    e.gains[i] = 1.;
                    e.muted[i] = false;
                    self.solo = None;
                    self.dirty = true;
                }
            });
        });
    }

    pub fn show(&mut self, ui: &mut Ui, p: &mut Pref) -> bool {
        gallery::glow(ui);
        let de = p.de;
        let t = |a, b| if de { b } else { a };
        let dur = self.clip.duration_seconds.max(0.01);
        let newest = self.latest.lock().take();
        if let Some(img) = newest {
            if let Some(f) = &mut self.frame {
                f.set(img, TextureOptions::LINEAR)
            } else {
                self.frame = Some(
                    ui.ctx()
                        .load_texture("preview", img, TextureOptions::LINEAR),
                );
            }
        }
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Msg::Audio(wavs) => {
                    self.loading = false;
                    let n = wavs.len();
                    let e = &mut self.edit;
                    e.names.truncate(n);
                    while e.names.len() < n {
                        e.names
                            .push(format!("{} {}", t("Track", "Spur"), e.names.len() + 1));
                    }
                    e.gains.resize(n, 1.);
                    e.muted.resize(n, false);
                    e.icons.resize(n, 5);
                    for i in 0..n {
                        if e.icons[i] >= 5 {
                            e.icons[i] = kind(&e.names[i])
                        }
                    }
                    if n > 0 {
                        match preview_output()
                            .map_err(|e| e.to_string())
                            .and_then(|(stream, h)| {
                                Sink::try_new(&h)
                                    .map(|s| (s, stream))
                                    .map_err(|e| e.to_string())
                            }) {
                            Ok((sink, stream)) => {
                                sink.append(Mix {
                                    clock: self.clock.clone(),
                                    tracks: wavs,
                                });
                                self.sound = Some((sink, stream));
                            }
                            Err(e) => self.error = e,
                        }
                    }
                    self.clock.lock().gains = self.gains();
                }
                Msg::Error(e) => {
                    self.error = e;
                    self.progress = None;
                }
                Msg::Progress(v) => self.progress = Some(v),
                Msg::Ready(path, snap) => {
                    self.result = Some((path, snap));
                    self.progress = None;
                }
            }
        }
        let mut close = false;
        let busy = self.progress.is_some();
        let muted = settings::muted(ui);
        ui.spacing_mut().item_spacing = vec2(6., 4.);
        ui.spacing_mut().interact_size.y = 24.;
        ui.spacing_mut().button_padding = vec2(7., 3.);
        let wide = ui.available_width() >= 1030.;
        ui.horizontal(|ui| {
            if art::button(
                ui,
                Icon::Back,
                "Clips",
                t("Back to clips", "Zurück zu Clips"),
                false,
            )
            .clicked()
                && !busy
            {
                close = true
            }
            let title_width = (ui.available_width() - if wide { 730. } else { 550. }).clamp(100., 380.);
            ui.add_sized(
                [title_width, 30.],
                Label::new(RichText::new(&self.clip.title).size(14.).strong())
                    .halign(Align::Min)
                    .truncate(),
            )
            .on_hover_text(format!("{}\n{} × {} · {} fps · {:.1} MB",self.clip.title,
                self.clip.width,self.clip.height,self.clip.fps,self.clip.size_bytes as f32/1e6));
            let (grip, drag) = ui.allocate_exact_size(vec2(22., 30.), Sense::drag());
            art::draw(ui, Icon::Grip, grip.center(), muted);
            if drag
                .on_hover_cursor(CursorIcon::Grab)
                .on_hover_text(t("Drag original MP4", "Original ziehen"))
                .drag_started()
            {
                unsafe {
                    let h = windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();
                    if let Err(err) = crate::drag::drag(h.0 as _, &[PathBuf::from(&self.clip.path)])
                    {
                        self.error = err.to_string()
                    }
                }
            }
            if wide { ui.colored_label(
                muted,
                format!(
                    "{}p  ·  {} fps  ·  {:.1} MB",
                    self.clip.height,
                    self.clip.fps,
                    self.clip.size_bytes as f32 / 1e6
                ),
            ); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if art::button(ui, Icon::Close, "", t("Close", "Schließen"), false).clicked()
                    && !busy
                {
                    close = true
                }
                self.actions(ui, p, busy);
            });
        });

        if !self.error.is_empty() {
            ui.colored_label(rgb(0xff8177), &self.error);
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) && !busy {
            if self.share {
                self.share = false
            } else {
                close = true
            }
        }
        if close {
            self.persist();
            return true;
        }
        let now = Instant::now();
        let mut c = self.clock.lock();
        if c.playing && self.sound.is_none() {
            c.at += ((now - self.last).as_secs_f32() * 48000.) as usize * 2;
            if c.at >= c.limit {
                c.at = c.limit;
                c.playing = false
            }
        }
        self.last = now;
        let at = c.at as f32 / 96000.;
        let playing = c.playing;
        let peaks = std::mem::take(&mut c.peaks);
        drop(c);
        if playing || self.loading || busy {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(if playing { 15 } else { 60 }));
        }
        if (self.requested - at).abs() > 0.0001 {
            self.requested = at;
            let _ = self.seek.send(at.min((dur - 0.03).max(0.)));
        }
        let mix_id = ui.make_persistent_id("compact_mixer");
        let folded = ui.data(|d| d.get_temp::<bool>(mix_id).unwrap_or(false));
        let tracks = self.edit.names.len().min(self.edit.gains.len()).min(self.edit.icons.len());
        let rows = if folded { 0 } else { tracks.div_ceil(2) };
        let mixer_height = if rows == 0 { 0. } else { 12. + rows as f32 * 34. };
        let height = (ui.available_height() - 70. - mixer_height).max(100.);
        let (rect, click) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        ui.painter().rect_filled(rect, 8, Color32::BLACK);
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(Id::new("preview_rect"), rect));
        if let Some(f) = &self.frame {
            let sz = f.size_vec2();
            let scale = (rect.width() / sz.x).min(rect.height() / sz.y);
            ui.painter().image(
                f.id(),
                Rect::from_center_size(rect.center(), sz * scale),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        let mut toggle = click.clicked() || ui.input(|i| i.key_pressed(Key::Space));
        ui.horizontal(|ui| {
            toggle |= art::button(
                ui,
                if playing { Icon::Pause } else { Icon::Play },
                "",
                t("Play / pause", "Wiedergabe / Pause"),
                false,
            )
            .clicked();
            ui.monospace(format!("{} / {}", time(at), time(dur)));
            if self.loading {
                ui.spinner();
            }
            if art::button(ui, Icon::In, t("Mark in", "Anfang"), "I", false).clicked()
                || (!self.share && ui.input(|i| i.key_pressed(Key::I)))
            {
                self.edit.mark_in(at);
                let mut c = self.clock.lock();
                c.at = samples(self.edit.start);
                c.limit = samples(self.edit.end);
                self.dirty = true
            }
            if art::button(ui, Icon::Out, t("Mark out", "Ende"), "O", false).clicked()
                || (!self.share && ui.input(|i| i.key_pressed(Key::O)))
            {
                self.edit.mark_out(at, dur);
                let mut c = self.clock.lock();
                c.at = samples(self.edit.end);
                c.limit = c.at;
                c.playing = false;
                self.dirty = true
            }
            if art::button(ui, Icon::Reset, "", t("Reset trim", "Zurücksetzen"), false).clicked() {
                self.edit.start = 0.;
                self.edit.end = dur;
                self.clock.lock().limit = samples(dur);
                self.dirty = true
            }
            ui.weak(format!("{} – {}",time(self.edit.start),time(self.edit.end)))
                .on_hover_text(format!("{}  {}",t("Selection", "Auswahl"),time(self.edit.end-self.edit.start)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tracks > 0 {
                    let label = format!("{}  {}  {}", t("Audio tracks","Audiospuren"), tracks, if folded { "+" } else { "−" });
                    let button = ui.button(label);
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(Id::new("mixer_button"),button.rect.center()));
                    if button.clicked() {
                        ui.data_mut(|d| d.insert_temp(mix_id,!folded));
                    }
                    if !folded && art::button(ui,Icon::Reset,"",t("Reset mix","Mix zurücksetzen"),false).clicked() {
                        self.edit.gains.fill(1.);
                        self.edit.muted.fill(false);
                        self.solo = None;
                        self.dirty = true;
                    }
                } else if !self.loading { ui.weak(t("No audio","Kein Ton")); }
            });
        });
        if toggle && !self.share && !self.loading {
            let mut c = self.clock.lock();
            if c.at >= c.limit {
                c.at = samples(self.edit.start);
                c.limit = samples(self.edit.end);
            }
            if !c.playing {
                c.limit = self.edit.limit_at(c.at, dur);
            }
            c.playing = !c.playing;
        }
        let (bar, r) =
            ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click_and_drag());

        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::new("bar_test"), bar.center().y));
        let bar = bar.shrink2(vec2(7., 4.));
        let x = |s: f32| bar.left() + bar.width() * s / dur;
        let (a, b) = (x(self.edit.start), x(self.edit.end));
        let accent = ui.visuals().selection.bg_fill;
        ui.painter().rect_filled(bar, 5, rgb(0x272727));
        ui.painter().rect_filled(
            Rect::from_min_max(pos2(a, bar.top()), pos2(b, bar.bottom())),
            4,
            accent.gamma_multiply(0.48),
        );
        if bar.width() / dur >= 10. {
            for i in 1..(dur * 2.).ceil() as usize {
                ui.painter().vline(
                    x(i as f32 * 0.5),
                    bar.bottom() - if i % 2 == 0 { 7. } else { 4. }..=bar.bottom(),
                    Stroke::new(1_f32, Color32::from_white_alpha(85)),
                );
            }
        }
        for v in [a, b] {
            ui.painter().rect_filled(
                Rect::from_center_size(pos2(v, bar.center().y), vec2(9., 25.)),
                3,
                accent,
            );
        }
        ui.painter()
            .vline(x(at), bar.y_range(), Stroke::new(2_f32, Color32::WHITE));
        if r.drag_started() {
            let v = ui.input(|i| i.pointer.press_origin()).unwrap_or_default().x;
            self.drag = if (v - a).abs() < 9. {
                1
            } else if (v - b).abs() < 9. {
                2
            } else {
                0
            };
        }
        if let Some(pt) = r
            .interact_pointer_pos()
            .filter(|_| r.clicked() || r.dragged())
        {
            let target = ((pt.x - bar.left()) / bar.width()).clamp(0., 1.) * dur;
            let mut clock = self.clock.lock();
            match if r.clicked() { 0 } else { self.drag } {
                1 => {
                    self.edit.mark_in(target);
                    clock.at = samples(self.edit.start);
                    clock.limit = samples(self.edit.end);
                    self.dirty = true;
                    clock.playing = false;
                }
                2 => {
                    self.edit.mark_out(target, dur);
                    clock.at = samples(self.edit.end);
                    clock.limit = clock.at;
                    self.dirty = true;
                    clock.playing = false;
                }
                _ => {
                    let ended = clock.at >= clock.limit;
                    clock.at = samples(target);
                    clock.limit = self.edit.limit_at(clock.at, dur);
                    if !self.loading
                        && (ended || target < self.edit.start || target >= self.edit.end)
                    {
                        clock.playing = true;
                    }
                }
            }

            ui.ctx().request_repaint();
        }
        if rows > 0 {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = vec2(8., 5.);
                for row in 0..rows {
                    ui.columns(2, |cols| {
                        for (column, ui) in cols.iter_mut().enumerate() {
                            let i = row * 2 + column;
                            if i >= tracks { break; }
                            let tint = color(self.edit.icons[i]);
                            let _card = gallery::channel_card(ui, tint, true, self.solo == Some(i), |ui| {
                                self.track_row(ui, i, de);
                            });
                            // Read post-gain peaks from the existing preview, never from live inputs.
                            let peak = peaks.get(i).copied().unwrap_or_default();
                            let level = if playing { (1. + peak.log10() / 3.).clamp(0., 1.) } else { 0. };
                            let rail = _card.rect.shrink2(vec2(12., 3.));
                            if level > 0. {
                                ui.painter().hline(rail.left()..=rail.left()+rail.width()*level,
                                    rail.bottom(), Stroke::new(2_f32, tint));
                            }
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| d.insert_temp(Id::new(("track_bounds",i)), _card.rect));
                        }
                    });
                }
            });
        }
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(Id::new("editor_bounds"), ui.min_rect()));

        self.clock.lock().gains = self.gains();
        if self.dirty && !ui.input(|i| i.pointer.any_down()) {
            self.persist()
        }
        if self.share {
            Modal::new(Id::new("share")).show(ui.ctx(), |ui| {
                ui.set_width(405.);
                ui.heading(t("Export clip", "Clip exportieren"));
                ui.weak(format!(
                    "{} – {}",
                    time(self.edit.start),
                    time(self.edit.end)
                ));
                if let Some(v) = self.progress {
                    ui.add(ProgressBar::new(v).show_percentage());
                    return;
                }
                if let Some((path, snap)) = &self.result {
                    let size = fs::metadata(path).map_or(0, |m| m.len());
                    ui.strong(path.file_name().unwrap().to_string_lossy());
                    ui.label(format!(
                        "{:.2} MB   ·   {} {}",
                        size as f32 / 1048576.,
                        t("Starts at", "Beginn"),
                        time(*snap)
                    ));
                    if self.size > 0 && size > self.size * 1048576 {
                        ui.colored_label(
                            Color32::YELLOW,
                            t("Above target size", "Größer als Zielgröße"),
                        );
                    }
                    if ui
                        .add_sized(
                            [400., 58.],
                            Button::new(t("Drag MP4 to Discord", "MP4 zu Discord ziehen"))
                                .sense(Sense::drag()),
                        )
                        .drag_started()
                    {
                        unsafe {
                            let h = windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();
                            if let Err(err) =
                                crate::drag::drag(h.0 as _, std::slice::from_ref(path))
                            {
                                self.error = err.to_string()
                            }
                        }
                    }
                    if ui
                        .button(t("Show in Explorer", "Im Explorer anzeigen"))
                        .clicked()
                    {
                        open(path.parent().unwrap())
                    }
                    if ui.button(t("Another size", "Andere Größe")).clicked() {
                        self.result = None;
                        self.size = 0;
                    }
                } else {
                    ui.horizontal(|ui| {
                        for n in [0, 10, 50, 100] {
                            ui.selectable_value(
                                &mut self.size,
                                n,
                                if n == 0 {
                                    "Original".into()
                                } else {
                                    format!("{n} MB")
                                },
                            );
                        }
                    });
                    ui.weak(t(
                        "Temporary MP4 · Original video may start at an earlier keyframe.",
                        "Temporäre MP4 · Original kann am vorherigen Schlüsselbild beginnen.",
                    ));
                    if ui.button(t("Create MP4", "MP4 erstellen")).clicked() {
                        let date =
                            chrono::DateTime::from_timestamp_millis(self.clip.created_unix_ms)
                                .unwrap_or_default()
                                .with_timezone(&chrono::Local);
                        let name = format!(
                            "{} {}",
                            self.clip
                                .game
                                .as_deref()
                                .unwrap_or("Desktop")
                                .trim_end_matches(".exe")
                                .replace(['_', '-'], " "),
                            date.format("%d-%m")
                        );
                        let (tx, edit, path, gains, size) = (
                            self.tx.clone(),
                            self.edit.clone(),
                            PathBuf::from(&self.clip.path),
                            self.gains(),
                            self.size,
                        );
                        self.progress = Some(0.);
                        self.error.clear();
                        thread::spawn(move || {
                            let _ = tx.send(match export(&path, &name, &edit, &gains, size, &tx) {
                                Ok((p, s)) => Msg::Ready(p, s),
                                Err(e) => Msg::Error(e),
                            });
                        });
                    }
                }
                if !self.error.is_empty() {
                    ui.label(&self.error);
                }
                if self.progress.is_none() && ui.button(t("Close", "Schließen")).clicked() {
                    self.share = false;
                }
            });
        }
        false
    }
}
impl Drop for Editor {
    fn drop(&mut self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.persist();
    }
}

#[cfg(test)]
#[test]
#[ignore = "Requires a local Native recording with audio in CLIPIFY_SAMPLE"]
#[cfg(not(feature = "headless-sim"))]
fn playback_export() {
    let path = PathBuf::from(std::env::var_os("CLIPIFY_SAMPLE").unwrap());
    let raw = fs::read(&path).unwrap();
    let mut reader = library::preview::Video::new(&path).unwrap();
    for at in [0., 1.4, 2.1, 0.3] {
        assert!(reader.frame(at).unwrap().is_some());
    }
    let n = mixdown::track_count(&path).unwrap();
    assert!(n > 0);
    let pcm = mixdown::decode_track(&path, 0).unwrap();
    assert!(pcm.len() > 96000 * 2);
    let edit = Edit {
        start: 0.4,
        end: 2.5,
        ..Default::default()
    };
    let (tx, _) = channel();
    for mb in [10, 0] {
        let (out, snap) = export(&path, "Test 17-12", &edit, &vec![1.; n], mb, &tx).unwrap();
        let probe = library::probe(&out).unwrap();
        println!(
            "{} MB: {} fps, {} s, start {}",
            mb, probe.fps, probe.duration_seconds, snap
        );
        assert_eq!(mixdown::track_count(&out).unwrap(), 1);
        assert!(probe.duration_seconds > 1.9 && probe.duration_seconds < 2.7);
        assert!(probe.fps >= 59);
        assert_eq!(raw, fs::read(&path).unwrap());
        fs::remove_file(&out).unwrap();
        fs::remove_dir(out.parent().unwrap()).unwrap();
    }
}

#[cfg(test)]
#[test]
fn editor_interactions() {
    let ctx = Context::default();
    let p = Pref::default();
    let (tx, rx) = channel();
    let (seek, _) = channel();
    let clock = Arc::new(Mutex::new(Clock {
        at: 576000,
        limit: 576000,
        ..Default::default()
    }));
    let mut e = Editor {
        latest: Default::default(),
        cancelled: Default::default(),
        clip: ClipMetadata {
            duration_seconds: 6.,
            id: String::new(),
            path: String::new(),
            file_name: String::new(),
            title: String::new(),
            size_bytes: 0,
            created_unix_ms: 0,
            width: 1920,
            height: 1080,
            fps: 60,
            has_audio: false,
            game: None,
            thumbnail: None,
            favorite: false,
            tags: vec![],
            trim_start_seconds: 0.,
            trim_end_seconds: None,
        },
        edit: Edit {
            start: 1.,
            end: 3.,
            ..Default::default()
        },
        clock,
        sound: None,
        solo: None,
        last: Instant::now(),
        tx,
        rx,
        seek,
        frame: None,
        loading: false,
        share: false,
        size: 50,
        progress: None,
        result: None,
        error: String::new(),
        dirty: false,
        drag: 0,
        requested: -1.,
        saved: None,
    };
    let draw = |e: &mut Editor, pt: Pos2, pressed: bool| {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 720.))),
            ..Default::default()
        };
        input.events = vec![
            eframe::egui::Event::PointerMoved(pt),
            eframe::egui::Event::PointerButton {
                pos: pt,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ];
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                e.show(ui, &mut p.clone());
            });
        });
    };
    draw(&mut e, Pos2::ZERO, false);
    let y = ctx.data(|d| d.get_temp::<f32>(Id::new("bar_test")).unwrap());
    for pressed in [false, true, false] {
        draw(&mut e, pos2(850., y), pressed);
    }
    assert!(e.clock.lock().playing);
    assert!(e.clock.lock().at > 3 * 96000);
    for pressed in [false, true, false] {
        draw(&mut e, pos2(390., y), pressed);
    }
    assert_eq!(e.clock.lock().limit, 3 * 96000);
    e.last = Instant::now() - Duration::from_secs(2);
    draw(&mut e, pos2(390., y), false);
    assert_eq!(e.clock.lock().at, 3 * 96000);
    assert!(!e.clock.lock().playing);
    for pressed in [true, false] {
        draw(&mut e, pos2(90., y), pressed);
    }
    assert!(e.clock.lock().playing);
    assert_eq!(e.clock.lock().limit, 6 * 96000);
    e.edit.mark_in(1.34);
    e.edit.mark_out(2.74, 6.);
    assert_eq!((e.edit.start, e.edit.end), (1.5, 2.5));
    for pressed in [false, true, false] {
        draw(
            &mut e,
            ctx.data(|d| d.get_temp::<Pos2>(Id::new("export_test")).unwrap()),
            pressed,
        );
    }
    assert!(e.share);
    assert_eq!(e.size, 0);
    e.share = false;
    e.clip.title = "Recording 2026-12-19 05-29-38-614".into();
    setup_fonts(&ctx);
    for (w,h,n,de) in [(1100.,720.,4,false),(860.,560.,6,true),(1100.,720.,0,true),(1100.,720.,4,true)] {
        e.edit.names = vec!["SteelSeries Sonar - Microphone".into();n];
        e.edit.icons = vec![1;n];
        e.edit.muted = vec![false;n];
        e.edit.gains = vec![1.;n];
        let mut prefs = p.clone();
        prefs.de = de;
        let _ = ctx.run(RawInput {
            screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(w,h))),..Default::default()
        }, |ctx| {
            TopBottomPanel::top("bar").exact_height(42.).show(ctx, |_| {});
            CentralPanel::default().frame(Frame::central_panel(&ctx.style()).inner_margin(Margin::symmetric(12,8))).show(ctx, |ui| {
                e.show(ui,&mut prefs);
            });
        });
        let bounds = ctx.data(|d| d.get_temp::<Rect>(Id::new("editor_bounds")).unwrap());
        let preview = ctx.data(|d| d.get_temp::<Rect>(Id::new("preview_rect")).unwrap());
        eprintln!("{w}x{h} tracks={n} bounds={bounds:?} preview={preview:?}");
        assert!(bounds.right()<=w && bounds.bottom()<=h && bounds.left()>=0.);
        assert!(preview.height()>=if h>=720. {450.} else {260.});
        for i in (0..n).step_by(2) {
            let track = |idx:usize|ctx.data(|d| d.get_temp::<Rect>(Id::new(("track_bounds",idx))).unwrap());
            assert!(track(i).right()+6.<=track(i+1).left());
            assert!(track(i+1).right()<=w-10.);
            if i>=2 { assert!(track(i-2).bottom()+4.<=track(i).top()); }
        }
    }
    let button = || ctx.data(|d| d.get_temp::<Pos2>(Id::new("mixer_button")).unwrap());
    let height = || ctx.data(|d| d.get_temp::<Rect>(Id::new("preview_rect")).unwrap().height());
    draw(&mut e,Pos2::ZERO,false);
    let initial = height();
    for folded in [true,false] {
        let pos=button();
        for pressed in [false,true,false,false] { draw(&mut e,pos,pressed); }
        assert_eq!(height(),initial + if folded {80.} else {0.});
    }
}
