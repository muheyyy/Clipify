use super::*;
pub const LABELS: [&str; 6] = ["Gaming", "Chat", "Media", "Aux", "Microphone", "Stream"];
pub type Slots = [String; 6];
pub const DISCORD: [&str; 3] = ["discord.exe", "discordptb.exe", "discordcanary.exe"];
pub fn direct_source() -> TrackSource {
    TrackSource::Apps {
        apps: DISCORD.iter().map(|n| n.to_string()).collect(),
    }
}
pub fn direct_chat(tracks: &[TrackSpec]) -> bool {
    let source = direct_source();
    tracks.iter().any(|t| t.source == source)
}
pub fn switch_chat(tracks: &mut [TrackSpec], id: &str, direct: bool) -> bool {
    if id.is_empty() {
        return false;
    }
    let virtual_chat = TrackSource::Device {
        device_id: id.to_owned(),
    };
    let apps = direct_source();
    let (from, to) = if direct {
        (virtual_chat, apps)
    } else {
        (apps, virtual_chat)
    };
    if tracks.iter().any(|t| t.source == to) {
        return false;
    }
    let Some(t) = tracks.iter_mut().find(|t| t.source == from) else {
        return false;
    };
    t.source = to;
    true
}
#[test]
fn discord_roundtrip() {
    let mut tracks = vec![
        track(
            "Chat".into(),
            TrackSource::Device {
                device_id: "chat".into(),
            },
        ),
        track("Mic".into(), TrackSource::Mic),
    ];
    let old = serde_json::to_vec(&tracks).unwrap();
    assert!(!switch_chat(&mut tracks, "", true));
    assert!(switch_chat(&mut tracks, "chat", true));
    assert!(direct_chat(&tracks));
    assert!(!switch_chat(&mut tracks, "chat", true));
    assert!(switch_chat(&mut tracks, "chat", false));
    assert_eq!(old, serde_json::to_vec(&tracks).unwrap());
}
pub fn slots(devices: &[AudioDevice]) -> Slots {
    let mut ids = Slots::default();
    for d in devices {
        if let Some(i) = policy::mixer_slot(d) {
            ids[i] = d.id.clone();
        }
    }
    ids
}
pub fn missing(ids: &Slots, count: usize) -> String {
    LABELS
        .iter()
        .zip(ids)
        .take(count)
        .filter_map(|(name, id)| id.is_empty().then_some(*name))
        .collect::<Vec<_>>()
        .join(", ")
}
fn role(track: &TrackSpec, ids: &Slots) -> Option<usize> {
    match &track.source {
        TrackSource::Device { device_id } | TrackSource::Input { device_id } => {
            if let Some(i) = ids.iter().position(|id| !id.is_empty() && id == device_id) {
                return (i < 5).then_some(i);
            }
        }
        TrackSource::Apps { .. } => return None,
        _ => {}
    }
    let lower = track.name.to_lowercase();
    let words: Vec<_> = lower.split(|c: char| !c.is_alphanumeric()).collect();
    for (i, names) in [
        &["gaming", "game", "spiel"][..],
        &["chat", "discord"],
        &["media", "music", "musik"],
        &["aux"],
        &["mic", "microphone", "mikrofon"],
    ]
    .iter()
    .enumerate()
    {
        if names.iter().any(|name| words.contains(name)) {
            return Some(i);
        }
    }
    match track.source {
        TrackSource::Mic | TrackSource::Input { .. } => Some(4),
        TrackSource::System => Some(0),
        _ => None,
    }
}
fn assign(tracks: &mut Vec<TrackSpec>, ids: &Slots) -> Result<(), String> {
    let absent = missing(ids, 5);
    if !absent.is_empty() {
        return Err(format!("Waiting for {absent}"));
    }
    let mut next = tracks.clone();
    let mut filled = [false; 5];
    for a in &mut next {
        if let Some(i) = role(a, ids) {
            if filled[i] {
                continue;
            }
            filled[i] = true;
            let label = LABELS[i];
            if (a.source == TrackSource::System && a.name == "System")
                || a.name == format!("Clipify {label} (Synchronous Audio Router)")
                || a.name == format!("⭐ Clipify {label} (Synchronous Audio Router)")
                || a.name == format!("⭐ Clipify ({label})")
            {
                a.name = LABELS[i].into();
            }
            a.source = source(i, &ids[i]);
        }
    }
    for i in 0..5 {
        if !filled[i] {
            next.push(track(LABELS[i].into(), source(i, &ids[i])));
        }
    }
    if next.len() > 6 {
        return Err("Six-track limit. Remove extra tracks to make room for StreamMix. Current tracks are unchanged.".into());
    }
    *tracks = next;
    Ok(())
}
fn source(i: usize, id: &str) -> TrackSource {
    if i == 4 {
        TrackSource::Input {
            device_id: id.into(),
        }
    } else {
        TrackSource::Device {
            device_id: id.into(),
        }
    }
}
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Preferences {
    introduced: bool,
    pub opted_in: bool,
    pub assigned: bool,
    pub startup_dots: bool,
}
impl Pref {
    pub fn introduce_mixer(&mut self) -> bool {
        if self.streammix.introduced {
            return false;
        }
        self.streammix.introduced = true;
        self.setup_pending |= 1 << 3;
        true
    }
}
#[derive(Default)]
pub struct Setup {
    pub offer: bool,
    installing: Option<Receiver<Result<installer::Outcome, String>>>,
    pub status: String,
    next: Option<Instant>,
    scan: Option<Receiver<Vec<AudioDevice>>>,
    pub system_open: bool,
    pub launched: bool,
    marker_check: Option<Instant>,
}
pub fn signal_installed() {
    if let Err(e) = fs::write(home().join("streammix-installed.pending"), b"1") {
        log(&format!("StreamMix setup marker: {e}"))
    }
}
fn launch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe)
        .args(["--mixer", "--setup"])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
impl Setup {
    fn connect(&mut self, p: &mut Preferences) {
        p.opted_in = true;
        self.launched = true;
        self.next = None;
        self.status = match launch() {
            Ok(()) if p.assigned => {
                "Track setup already applied. Your current choices are preserved.".into()
            }
            Ok(()) => "Starting StreamMix…".into(),
            Err(e) => e,
        };
    }
    fn install(&mut self) {
        if self.installing.is_some() {
            return;
        }
        self.status = "Opening the verified StreamMix driver installer…".into();
        let (tx, rx) = channel();
        self.installing = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(installer::install());
        });
    }
    pub fn settings(&mut self, ui: &mut Ui, p: &mut Preferences, de: bool) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.installing.is_none(),
                    Button::new(if de {
                        "StreamMix installieren"
                    } else {
                        "Install StreamMix"
                    }),
                )
                .clicked()
            {
                self.install()
            }
            if ui
                .button(if !p.assigned {
                    if de {
                        "Mixer einrichten"
                    } else {
                        "Set up mixer"
                    }
                } else if de {
                    "Mixer öffnen"
                } else {
                    "Open mixer"
                })
                .clicked()
            {
                self.connect(p);
            }
            if p.opted_in {
                if ui
                    .button(if de {
                        "Automatik deaktivieren"
                    } else {
                        "Stop automatic setup & launch"
                    })
                    .clicked()
                {
                    p.opted_in = false;
                    self.scan = None;
                    self.status.clear();
                }
            }
        });
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }
    pub fn dialog(&mut self, ctx: &Context, p: &mut Preferences, de: bool) {
        if !self.offer {
            return;
        }
        Modal::new(Id::new("streammix-offer")).show(ctx,|ui|{
            ui.set_width(410.);
            ui.heading(if de{"Experimentellen Mixer installieren?"}else{"Install the experimental mixer?"});
            ui.label(if de{"StreamMix verwendet den optionalen Synchronous Audio Router. Die Einrichtung öffnet den Mixer und ordnet fünf Aufnahmespuren zu. Später unter Audiospuren verfügbar."}else{"StreamMix uses the optional Synchronous Audio Router driver. Setup opens the mixer and assigns five recording tracks when ready. You can install it later under Audio Tracks."});
            ui.label(if de{"Die Audioausgabe kann kurz unterbrochen werden. Die Aufnahme startet nach der Zuweisung neu."}else{"Audio may pause briefly. Applying the tracks restarts replay capture and clears the unsaved replay."});
            ui.horizontal(|ui|{
                if ui.button(if de{"Ja"}else{"Yes"}).clicked(){
                    self.offer=false;
                    if host::installed(){self.connect(p)}else{self.install()}
                }
                if ui.button(if de{"Nein"}else{"No"}).clicked(){self.offer=false;}
            });
        });
    }
    pub fn poll(
        &mut self,
        p: &mut Pref,
        devices: &mut Vec<AudioDevice>,
        recording: bool,
        notice: &mut String,
    ) {
        if let Some(res) = self.installing.as_ref().and_then(|r| r.try_recv().ok()) {
            self.installing = None;
            match res {
                Ok(installer::Outcome::Ready) => self.connect(&mut p.streammix),
                Ok(installer::Outcome::Restart) => {
                    p.streammix.opted_in = true;
                    self.launched = true;
                    self.status = "Restart Windows to finish StreamMix installation.".into();
                }
                Ok(installer::Outcome::Cancelled) => self.status = "Installation cancelled.".into(),
                Err(e) => self.status = e,
            }
            *notice = self.status.clone();
        }
        if self.offer || self.installing.is_some() {
            return;
        }
        if self.marker_check.is_none_or(|t| Instant::now() >= t) {
            self.marker_check = Some(Instant::now() + Duration::from_secs(2));
            let marker = home().join("streammix-installed.pending");
            if marker.exists() && fs::remove_file(marker).is_ok() {
                p.streammix.opted_in = true;
                self.launched = false;
            }
        }
        if !p.streammix.opted_in {
            return;
        }
        if !self.launched {
            self.launched = true;
            if host::installed() && !shell_running() {
                self.connect(&mut p.streammix);
            }
        }
        if p.streammix.assigned {
            return;
        }
        if let Some(found) = self.scan.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.scan = None;
            self.next = Some(Instant::now() + Duration::from_secs(2));
            let ids = slots(&found);
            let absent = missing(&ids, 5);
            if !absent.is_empty() {
                self.status=format!("Waiting for {absent}. Start outputs in Mixer → Devices. Current tracks are unchanged.");
            } else if recording {
                self.status = "Tracks ready. Finish the current recording to apply them.".into();
            } else {
                match assign(&mut p.cfg.audio_tracks, &ids) {
                    Ok(()) => {
                        *devices = found;
                        p.streammix.assigned = true;
                        self.status = "StreamMix connected. You can now edit each track.".into();
                        *notice = self.status.clone();
                    }
                    Err(e) => self.status = e,
                }
            }
        }
        if !p.streammix.assigned
            && self.scan.is_none()
            && self.next.is_none_or(|t| Instant::now() >= t)
        {
            let (tx, rx) = channel();
            self.scan = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(ui_devices());
            });
        }
    }
}
fn shell_running() -> bool {
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::FindWindowW(
            None,
            windows::core::w!("Clipify Mixer · Preview"),
        )
        .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids() -> Slots {
        std::array::from_fn(|i| format!("endpoint{i}"))
    }
    #[test]
    fn upgrade_dot_once() {
        let mut p: Pref =
            serde_json::from_str(r#"{"setup_pending":0,"start_minimized":true,"tray":false}"#)
                .unwrap();
        assert!(p.introduce_mixer());
        assert_eq!(p.setup_pending, 8);
        assert!(!p.streammix.opted_in && !p.streammix.startup_dots && p.start_minimized && !p.tray);
        let mut p: Pref = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert!(!p.introduce_mixer());
        assert_eq!(p.setup_pending, 8);
        p.visit(3);
        assert_eq!(p.setup_pending, 0);
        assert!(!p.introduce_mixer());
        let mut fresh = Pref::default();
        fresh.first_install();
        assert!(fresh.streammix.startup_dots && !fresh.start_minimized);
    }
    #[test]
    fn missing_is_atomic_and_stream_is_optional() {
        let mut tracks = vec![
            track("System".into(), TrackSource::System),
            track("Mic".into(), TrackSource::Mic),
        ];
        tracks[0].volume = 43;
        let before = serde_json::to_vec(&tracks).unwrap();
        let mut slots = ids();
        slots[3].clear();
        slots[4].clear();
        assert_eq!(missing(&slots, 5), "Aux, Microphone");
        assert!(assign(&mut tracks, &slots).is_err());
        assert_eq!(before, serde_json::to_vec(&tracks).unwrap());
        slots = ids();
        slots[5].clear();
        assign(&mut tracks, &slots).unwrap();
        assert_eq!(tracks.len(), 5);
        assert_eq!(tracks[0].volume, 43);
        for i in 0..5 {
            assert!(tracks.iter().any(|a| a.source == source(i, &slots[i])));
        }
    }
    #[test]
    fn keep_extra_and_never_partially_overwrite() {
        let mut t = vec![track(
            "Custom".into(),
            TrackSource::Apps {
                apps: vec!["voice.exe".into()],
            },
        )];
        assign(&mut t, &ids()).unwrap();
        assert_eq!(t.len(), 6);
        assert_eq!(t[0].name, "Custom");
        t[1] = t[0].clone();
        let before = serde_json::to_vec(&t).unwrap();
        assert!(assign(&mut t, &ids()).is_err());
        assert_eq!(before, serde_json::to_vec(&t).unwrap());
    }
}

#[test]
#[ignore]
fn live_setup_dry_run() {
    let mut p: Pref =
        serde_json::from_slice(&fs::read(home().join("settings.json")).unwrap()).unwrap();
    let devices = ui_devices();
    let ids = slots(&devices);
    assert_eq!(missing(&ids, 6), "");
    let before = p.cfg.clone();
    p.streammix.opted_in = true;
    p.streammix.assigned = false;
    let mut app = Setup {
        launched: true,
        marker_check: Some(Instant::now() + Duration::from_secs(60)),
        ..Default::default()
    };
    let mut list = vec![];
    let mut message = String::new();
    for _ in 0..50 {
        app.poll(&mut p, &mut list, false, &mut message);
        if p.streammix.assigned {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert!(p.streammix.assigned, "{}", app.status);
    for i in 0..5 {
        assert!(p
            .cfg
            .audio_tracks
            .iter()
            .any(|a| a.source == source(i, &ids[i])));
        println!("{} matched", LABELS[i]);
    }
    let mut check = p.cfg.clone();
    check.audio_tracks = before.audio_tracks.clone();
    assert_eq!(
        serde_json::to_vec(&check).unwrap(),
        serde_json::to_vec(&before).unwrap()
    );
    p.cfg.audio_tracks[0].source = TrackSource::System;
    app.poll(&mut p, &mut list, false, &mut message);
    assert_eq!(p.cfg.audio_tracks[0].source, TrackSource::System);
    assert!(app.scan.is_none());
}
