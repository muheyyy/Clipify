use super::*;
pub const LABELS: [&str; 4] = ["Gaming", "Chat", "Media", "Microphone"];
pub type Slots = [String; 4];
pub const DISCORD: [&str; 5] = ["discord.exe", "discordptb.exe", "discordcanary.exe", "discord_media.exe", "rustcord.exe"];
const LEGACY_DISCORD: [&str; 3] = ["discord.exe", "discordptb.exe", "discordcanary.exe"];
// Only the exact source written by 3.5.2 is eligible for migration.
fn legacy_discord(t: &TrackSpec) -> bool {
    matches!(&t.source,TrackSource::Apps{apps} if apps.as_slice()==LEGACY_DISCORD)
}
fn restore_chat(tracks: &mut Vec<TrackSpec>, id: &str) {
    if id.is_empty() {
        return;
    }
    let target = source(1, id);
    if tracks.iter().any(|t| t.source == target) {
        tracks.retain(|t| !legacy_discord(t));
    } else if let Some(t) = tracks.iter_mut().find(|t| legacy_discord(t)) {
        t.source = target;
        t.send_to_monitor = false;
        tracks.retain(|t| !legacy_discord(t));
    }
}
#[test]
fn discord_restores_once_without_duplicate_audio() {
    let old = track(
        "Chat".into(),
        TrackSource::Apps {
            apps: LEGACY_DISCORD.map(String::from).to_vec(),
        },
    );
    let custom = track(
        "Custom".into(),
        TrackSource::Apps {
            apps: vec!["example.exe".into()],
        },
    );
    let mut v = vec![old.clone(), custom.clone()];
    v[0].volume = 67;
    v[0].send_to_monitor = true;
    restore_chat(&mut v, "");
    assert!(legacy_discord(&v[0]));
    restore_chat(&mut v, "chat");
    assert_eq!(v[0].source, source(1, "chat"));
    assert_eq!(v[0].volume, 67);
    assert!(!v[0].send_to_monitor);
    v.push(old);
    restore_chat(&mut v, "chat");
    assert_eq!(v.len(), 2);
    assert_eq!(v[1].source, custom.source);
}
pub fn slots(devices: &[AudioDevice]) -> Slots {
    let mut ids = Slots::default();
    for d in devices {
        if let Some(i) = policy::mixer_slot(d).filter(|i| *i < ids.len()) {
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
// Only remove our retired SAR endpoint IDs, never a similarly named user device.
pub fn remove_retired(cfg: &mut RecorderConfig) -> bool {
    let count = cfg.audio_tracks.len();
    cfg.audio_tracks.retain(|t| match &t.source {
        TrackSource::Device { device_id } => !policy::retired("render", device_id),
        TrackSource::Input { device_id } => !policy::retired("capture", device_id),
        _ => true,
    });
    // Legacy recorder monitoring duplicates playback already handled by Mixer.
    let had_monitor = !cfg.monitor_output_device_id.is_empty()
        || cfg.audio_tracks.iter().any(|t| t.send_to_monitor);
    cfg.monitor_output_device_id.clear();
    for track in &mut cfg.audio_tracks {
        track.send_to_monitor = false;
    }
    had_monitor || cfg.audio_tracks.len() != count
}

#[test]
fn old_personal_mix_is_retired_once() {
    let mut cfg = Pref::default().cfg;
    cfg.monitor_output_device_id = "headset".into();
    let mut mic = track("Mic".into(), TrackSource::Input { device_id: "usb".into() });
    mic.send_to_monitor = true;
    mic.noise_suppression = true;
    mic.volume = 76;
    cfg.audio_tracks = vec![mic];
    assert!(remove_retired(&mut cfg));
    assert!(!remove_retired(&mut cfg));
    assert!(cfg.monitor_output_device_id.is_empty());
    assert!(!cfg.audio_tracks[0].send_to_monitor);
    assert!(cfg.audio_tracks[0].noise_suppression);
    assert_eq!(cfg.audio_tracks[0].volume, 76);
    let json = serde_json::to_string(&cfg).unwrap();
    assert!(!json.contains("send_to_monitor") && !json.contains("monitor_output_device_id"));

}
fn role(track: &TrackSpec, ids: &Slots) -> Option<usize> {
    match &track.source {
        TrackSource::Device { device_id } | TrackSource::Input { device_id } => {
            if let Some(i) = ids.iter().position(|id| !id.is_empty() && id == device_id) {
                return Some(i);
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
        TrackSource::Mic | TrackSource::Input { .. } => Some(3),
        TrackSource::System => Some(0),
        _ => None,
    }
}
fn assign(tracks: &mut Vec<TrackSpec>, ids: &Slots) -> Result<(), String> {
    let absent = missing(ids, 4);
    if !absent.is_empty() {
        return Err(format!("Waiting for {absent}"));
    }
    let mut next = tracks.clone();
    restore_chat(&mut next, &ids[1]);
    let mut filled = [false; 4];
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
    for i in 0..4 {
        if !filled[i] {
            next.push(track(LABELS[i].into(), source(i, &ids[i])));
        }
    }
    if next.len() > 6 {
        return Err("Six-track limit. Remove extra tracks to make room for Clipify Mixer. Current tracks are unchanged.".into());
    }
    *tracks = next;
    Ok(())
}
fn source(i: usize, id: &str) -> TrackSource {
    if i == 3 {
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
    driver_check: Option<(Instant, bool)>,
    installing: Option<Receiver<Result<installer::Outcome, String>>>,
    pub status: String,
    next: Option<Instant>,
    refresh_until: Option<Instant>,
    scan: Option<Receiver<Vec<AudioDevice>>>,
    pub system_open: bool,
    pub launched: bool,
    marker_check: Option<Instant>,
    pending_layout: bool,
}
pub fn signal_installed() {
    if let Err(e) = fs::write(home().join("streammix-installed.pending"), b"1") {
        log(&format!("Clipify Mixer setup marker: {e}"))
    }
}
pub fn signal_refresh() {
    let _ = fs::write(home().join("mixer-refresh.pending"), b"1");
}
pub(crate) fn launch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe)
        .args(["--mixer", "--setup"])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
impl Setup {
    pub fn installing(&self) -> bool {
        self.installing.is_some()
    }
    pub fn refresh_devices(&mut self) {
        self.next = None;
        self.refresh_until = Some(Instant::now() + Duration::from_secs(30));
    }
    fn connect(&mut self, p: &mut Preferences) {
        p.opted_in = true;
        self.launched = true;
        self.refresh_devices();
        self.status = match launch() {
            Ok(()) if p.assigned => "Mixer opened.".into(),
            Ok(()) => "Starting Clipify Mixer…".into(),
            Err(e) => e,
        };
    }
    fn install(&mut self) {
        if self.installing.is_some() {
            return;
        }
        self.status = "Starting audio setup…".into();
        let (tx, rx) = channel();
        self.installing = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(installer::install());
        });
    }
    fn primary(&mut self, ui: &mut Ui, p: &mut Preferences, de: bool) -> bool {
        if self.installing.is_some() {
            ui.spinner();
            ui.label(if de {
                "Installation läuft…"
            } else {
                "Installing…"
            });
            return false;
        }
        if self
            .driver_check
            .is_none_or(|(t, _)| t.elapsed() >= Duration::from_secs(2))
        {
            self.driver_check = Some((Instant::now(), host::installed()));
        }
        let installed = self.driver_check.unwrap().1;
        let label = match (installed, p.assigned, de) {
            (false, _, false) => "Install Mixer",
            (false, _, true) => "Mixer installieren",
            (true, false, false) => "Set up Mixer",
            (true, false, true) => "Mixer einrichten",
            (_, _, false) => "Open Mixer",
            (_, _, true) => "Mixer öffnen",
        };
        if !action(ui, label) {
            return false;
        }
        if host::installed() {
            self.connect(p)
        } else {
            self.install()
        }
        true
    }
    pub fn settings(&mut self, ui: &mut Ui, p: &mut Preferences, de: bool) {
        ui.horizontal_wrapped(|ui| {
            self.primary(ui, p, de);
            if p.opted_in && self.installing.is_none() {
                if ui
                    .button(if de {
                        "Autostart deaktivieren"
                    } else {
                        "Stop auto-launch"
                    })
                    .on_hover_text(if de {
                        "Beendet auch die automatische Spurzuweisung."
                    } else {
                        "Also stops pending track setup."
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
            note(ui, &self.status);
        }
    }
    pub fn dialog(&mut self, ctx: &Context, p: &mut Preferences, de: bool) {
        if !self.offer {
            return;
        }
        Modal::new(Id::new("streammix-offer")).show(ctx,|ui|{
            ui.set_width(425.);
            ui.heading("Clipify Mixer");
            ui.label(if de{"Spiel, Chat, Medien und Mikrofon automatisch auf vier Spuren aufnehmen."}else{"Record games, chat, media and your mic on separate tracks."});
            note(ui,if de{"Der optionale SAR-Treiber benötigt Administratorrechte. Die Einrichtung startet die Aufnahme neu und leert den Replay-Puffer."}else{"The optional SAR audio driver needs admin approval. Setup restarts capture and clears your unsaved replay."});
            ui.horizontal(|ui|{
                if self.primary(ui,p,de)||ui.button(if de{"Später"}else{"Maybe later"}).clicked(){self.offer=false;}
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
            self.driver_check = None;
            self.installing = None;
            match res {
                Ok(installer::Outcome::Ready) => self.connect(&mut p.streammix),
                Ok(installer::Outcome::Restart) => {
                    p.streammix.opted_in = true;
                    self.launched = true;
                    self.status = "Restart Windows to finish Clipify Mixer installation.".into();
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
            let refresh = home().join("mixer-refresh.pending");
            if refresh.exists() && fs::remove_file(refresh).is_ok() {
                self.refresh_devices();
            }
            if marker.exists() && fs::remove_file(marker).is_ok() {
                p.streammix.opted_in = true;
                self.launched = false;
            }
        }
        if p.streammix.opted_in && !self.launched {
            self.launched = true;
            if host::installed() && !shell_running() {
                self.connect(&mut p.streammix);
            }
        }
        let migrate = p.streammix.assigned && p.cfg.audio_tracks.iter().any(legacy_discord);
        let setup = p.streammix.opted_in && !p.streammix.assigned;
        if let Some(found) = self.scan.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.scan = None;
            self.next = Some(Instant::now() + Duration::from_secs(2));
            let ids = slots(&found);
            let absent = missing(&ids, 4);
            *devices = found;
            if absent.is_empty() {
                self.refresh_until = None;
            }
            if migrate {
                if ids[1].is_empty() {
                    self.status = "Waiting for Clipify Chat. Current tracks are unchanged.".into();
                } else if recording {
                    self.status = "Finish the current recording to switch to Clipify Chat.".into();
                } else {
                    restore_chat(&mut p.cfg.audio_tracks, &ids[1]);
                    self.status = "Chat restored. Set Discord output to ⭐ Clipify (Chat).".into();
                    *notice = self.status.clone();
                    return;
                }
            } else if !setup {
                if absent.is_empty() && p.streammix.assigned {
                    self.pending_layout = recording;
                    if !recording
                        && reconnect_tracks(&mut p.cfg.audio_tracks, &ids, policy::playback_slot)
                    {
                        self.status =
                            "Mixer tracks reconnected. Check Discord’s Chat output.".into();
                        *notice = self.status.clone();
                    }
                }
            } else if !absent.is_empty() {
                self.status = format!("Waiting for {absent}. Check Mixer → Devices.");
            } else if recording {
                self.status = "Tracks ready. Finish the current recording to apply them.".into();
            } else {
                match assign(&mut p.cfg.audio_tracks, &ids) {
                    Ok(()) => {
                        p.streammix.assigned = true;
                        self.status =
                            "Clipify Mixer connected. You can now edit each track.".into();
                        *notice = self.status.clone();
                    }
                    Err(e) => self.status = e,
                }
            }
        }
        if ((self.pending_layout && !recording)
            || (setup && !p.streammix.assigned)
            || migrate
            || self.refresh_until.is_some_and(|t| Instant::now() < t))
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
pub(crate) fn shell_running() -> bool {
    shell::mixer_pid().is_some()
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
    fn missing_is_atomic() {
        let mut tracks = vec![
            track("System".into(), TrackSource::System),
            track("Mic".into(), TrackSource::Mic),
        ];
        tracks[0].volume = 43;
        let before = serde_json::to_vec(&tracks).unwrap();
        let mut slots = ids();
        slots[3].clear();
        assert_eq!(missing(&slots, 4), "Microphone");
        assert!(assign(&mut tracks, &slots).is_err());
        assert_eq!(before, serde_json::to_vec(&tracks).unwrap());
        slots = ids();
        assign(&mut tracks, &slots).unwrap();
        assert_eq!(tracks.len(), 4);
        assert_eq!(tracks[0].volume, 43);
        for i in 0..4 {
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
        assert_eq!(t.len(), 5);
        assert_eq!(t[0].name, "Custom");
        t[1] = t[0].clone();
        t[2] = t[0].clone();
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
    assert_eq!(missing(&ids, 4), "");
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
    for i in 0..4 {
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
    app.refresh_devices();
    list.clear();
    for _ in 0..50 {
        app.poll(&mut p, &mut list, false, &mut message);
        if !list.is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(slots(&list), ids);
    app.poll(&mut p, &mut list, false, &mut message);
    assert_eq!(p.cfg.audio_tracks[0].source, TrackSource::System);
    assert!(app.scan.is_none());
}

fn reconnect_tracks(
    tracks: &mut [TrackSpec],
    ids: &Slots,
    slot: impl Fn(&str) -> Option<usize>,
) -> bool {
    let mut changed = false;
    for t in tracks {
        if let TrackSource::Device { device_id } = &mut t.source {
            if let Some(i) = slot(device_id) {
                if i < 3 && !ids[i].is_empty() && *device_id != ids[i] {
                    *device_id = ids[i].clone();
                    changed = true;
                }
            }
        }
    }
    changed
}
#[test]
fn refresh_only_previous_mixer_tracks() {
    let mut tracks = vec![
        track("Custom".into(), source(1, "oldchat")),
        track("Other".into(), source(0, "other")),
    ];
    let ids = ["g".into(), "newchat".into(), "m".into(), "mic".into()];
    assert!(reconnect_tracks(&mut tracks, &ids, |s| (s == "oldchat").then_some(1)));
    assert_eq!(tracks[0].name, "Custom");
    assert_eq!(tracks[0].source, source(1, "newchat"));
    assert_eq!(tracks[1].source, source(0, "other"));
}
