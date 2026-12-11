//! User settings. Stored as a single JSON file next to the executable's
//! app-data folder. No cloud, no account, no telemetry - ClipFlow never opens
//! an outbound socket.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::foreground;
use crate::media::recorder::{default_output_dir, Codec, RecorderConfig};

/// One per-game capture preset (ShadowPlay style). Applying a profile copies
/// its capture values into the global settings; the buffer window applies to
/// the running engine immediately, fps/bitrate/codec on the next engine start.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureProfile {
    /// Stable slug, e.g. "competitivo".
    pub id: String,
    pub name: String,
    pub buffer_seconds: u32,
    pub target_fps: u32,
    pub bitrate_kbps: u32,
    pub codec: Codec,
}

/// Maps a foreground executable to a profile. Keys on the exe name so the
/// match is exact and cheap (no fuzzy matching on window titles).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileMapEntry {
    pub profile_id: String,
    /// Lowercase executable name, e.g. "cs2.exe".
    pub exe_name: String,
}

/// One user-defined audio track. Every enabled track becomes its own MP4
/// audio stream; the editor can balance them before exporting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrackSetting {
    pub id: String,
    #[serde(default)]
    pub icon: String,
    /// Free text, shown in the editor and stored with every clip.
    pub name: String,
    /// "system" (whole PC), "mic" or "apps" (only the listed executables).
    pub source: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub noise_suppression: bool,
    #[serde(default = "default_true")]
    pub send_to_stream: bool,
    #[serde(default = "default_100")]
    pub stream_volume: u32,
    #[serde(default = "default_true")]
    pub send_to_monitor: bool,
    #[serde(default = "default_100")]
    pub monitor_volume: u32,
    #[serde(default)]
    pub apps: Vec<String>,
    /// 0-200 %. Applies live while recording.
    #[serde(default = "default_100")]
    pub volume: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl AudioTrackSetting {
    pub fn to_spec(&self, mic_muted: bool) -> crate::media::audio::TrackSpec {
        use crate::media::audio::{TrackSource, TrackSpec};
        let source = match self.source.as_str() {
            "mic" => TrackSource::Mic,
            "input" => TrackSource::Input { device_id: self.device_id.clone() },
            "device" => TrackSource::Device { device_id: self.device_id.clone() },
            "apps" => TrackSource::Apps {
                apps: self
                    .apps
                    .iter()
                    .map(|a| a.trim().to_ascii_lowercase())
                    .filter(|a| !a.is_empty())
                    .collect(),
            },
            _ => TrackSource::System,
        };
        let muted = mic_muted && matches!(source, TrackSource::Mic | TrackSource::Input { .. });
        TrackSpec {
            name: self.name.clone(),
            source,
            volume: if muted { 0 } else { self.volume.min(200) },
            noise_suppression: self.noise_suppression,
            send_to_stream: self.send_to_stream,
            stream_volume: self.stream_volume.min(200),
            send_to_monitor: self.send_to_monitor,
            monitor_volume: self.monitor_volume.min(200),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub buffer_seconds: u32,
    pub target_fps: u32,
    pub bitrate_kbps: u32,
    pub codec: Codec,
    pub monitor_index: u32,
    pub capture_system_audio: bool,
    pub capture_microphone: bool,
    pub output_dir: String,
    pub hotkey_save: String,
    pub hotkey_toggle: String,
    pub open_trimmer_after_save: bool,
    pub minimize_to_tray: bool,
    pub autostart_buffer: bool,
    pub play_save_sound: bool,
    /// Keep the control deck pinned above full-screen games.
    #[serde(default)]
    pub always_on_top: bool,
    /// Per-game capture profiles. Seeded with three stock presets on first run.
    #[serde(default)]
    pub profiles: Vec<CaptureProfile>,
    /// Foreground exe → profile mapping (auto-switch).
    #[serde(default)]
    pub profile_map: Vec<ProfileMapEntry>,
    /// When true, the mapped profile follows the game that has focus.
    #[serde(default)]
    pub auto_switch_profiles: bool,
    /// Launch ClipFlow hidden to tray at Windows sign-in.
    #[serde(default)]
    pub launch_at_startup: bool,
    /// Delete clips older than N days at launch (0 = keep everything).
    #[serde(default)]
    pub auto_cleanup_days: u32,
    /// Save clips into per-game subfolders and tag them with the game.
    #[serde(default = "default_true")]
    pub organize_by_game: bool,
    /// When the foreground game leaves focus, save its last 30 s automatically.
    #[serde(default)]
    pub autosave_on_game_exit: bool,
    /// Show the small always-on-top recording indicator while armed.
    #[serde(default)]
    pub hud_enabled: bool,
    /// Privacy mode: when no game has the foreground focus, the buffer stops
    /// accumulating (and is cleared), so clips can never contain desktop
    /// content — only gameplay.
    #[serde(default)]
    pub privacy_pause_when_unfocused: bool,
    /// System (game) audio volume in the mix, 0-100. Applies live.
    #[serde(default = "default_100")]
    pub game_volume: u32,
    /// Microphone volume in the mix, 0-100. Applies live.
    #[serde(default = "default_100")]
    pub mic_volume: u32,
    /// Adaptive capture (ECO): on battery or under memory pressure the deck
    /// shrinks the rolling buffer live and caps the fps. Invisible when off.
    #[serde(default)]
    pub adaptive_eco: bool,
    /// Battery % at or below which ECO kicks in while on battery.
    #[serde(default = "default_30")]
    pub eco_battery_threshold_pct: u32,
    /// Free physical RAM (GiB) below which ECO kicks in.
    #[serde(default = "default_4")]
    pub eco_ram_free_gbs: u32,
    /// Last user-dragged HUD position (physical screen coords). `None` means
    /// auto-anchor to the deck's bottom-right corner on show.
    #[serde(default)]
    pub hud_position: Option<(i32, i32)>,
    /// Output height in pixels (0 = native). Width follows the monitor's
    /// aspect ratio. Only ever downscales. Applies on the next engine start.
    #[serde(default = "default_1080")]
    pub output_height: u32,
    /// Hotkey: save a PNG screenshot of the captured monitor ("" = off).
    #[serde(default = "default_hk_screenshot")]
    pub hotkey_screenshot: String,
    /// Hotkey: mute / unmute the microphone in the clip mix ("" = off).
    #[serde(default = "default_hk_mic")]
    pub hotkey_toggle_mic: String,
    /// Mic muted in the mix (toggled by hotkey, persisted).
    #[serde(default)]
    pub mic_muted: bool,
    /// When launched by Windows at sign-in, stay hidden in the tray.
    #[serde(default = "default_true")]
    pub start_minimized: bool,
    /// Show a Windows toast after every saved clip / screenshot.
    #[serde(default = "default_true")]
    pub save_notification: bool,
    /// Free-form UI preferences owned by the frontend (theme, accent, ...).
    #[serde(default)]
    pub ui: serde_json::Value,
    /// User-defined audio tracks (system / mic / specific apps).
    #[serde(default)]
    pub audio_tracks: Vec<AudioTrackSetting>,
    #[serde(default)]
    pub streamer_output_device_id: String,
    #[serde(default)]
    pub monitor_output_device_id: String,
}

fn default_1080() -> u32 {
    1080
}

fn default_hk_screenshot() -> String {
    "Alt+Shift+S".into()
}

fn default_hk_mic() -> String {
    "Alt+Shift+M".into()
}

fn default_30() -> u32 {
    30
}

fn default_4() -> u32 {
    4
}

fn default_100() -> u32 {
    100
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            buffer_seconds: 60,
            target_fps: 60,
            bitrate_kbps: 12_000,
            codec: Codec::H264,
            monitor_index: 0,
            capture_system_audio: true,
            capture_microphone: false,
            output_dir: default_output_dir().to_string_lossy().to_string(),
            hotkey_save: "Alt+C".into(),
            hotkey_toggle: "Alt+Shift+C".into(),
            open_trimmer_after_save: true,
            minimize_to_tray: true,
            autostart_buffer: true,
            play_save_sound: true,
            always_on_top: false,
            profiles: Vec::new(),
            profile_map: Vec::new(),
            auto_switch_profiles: false,
            launch_at_startup: false,
            auto_cleanup_days: 0,
            organize_by_game: true,
            autosave_on_game_exit: false,
            hud_enabled: false,
            privacy_pause_when_unfocused: false,
            game_volume: 100,
            mic_volume: 100,
            adaptive_eco: false,
            eco_battery_threshold_pct: 30,
            eco_ram_free_gbs: 4,
            hud_position: None,
            output_height: default_1080(),
            hotkey_screenshot: default_hk_screenshot(),
            hotkey_toggle_mic: default_hk_mic(),
            mic_muted: false,
            start_minimized: true,
            save_notification: true,
            ui: serde_json::Value::Null,
            audio_tracks: Vec::new(),
            streamer_output_device_id: String::new(),
            monitor_output_device_id: String::new(),
        }
    }
}

impl Settings {
    /// Seeds the three stock profiles on first run. The "default" one mirrors
    /// whatever the user's global capture settings currently are, so applying
    /// it later is a true "back to my baseline" action.
    pub fn seed_default_profiles(&mut self) {
        if !self.profiles.is_empty() {
            return;
        }
        self.profiles = vec![
            CaptureProfile {
                id: "default".into(),
                name: "Default".into(),
                buffer_seconds: self.buffer_seconds,
                target_fps: self.target_fps,
                bitrate_kbps: self.bitrate_kbps,
                codec: self.codec,
            },
            CaptureProfile {
                id: "competitivo".into(),
                name: "Competitivo".into(),
                buffer_seconds: 30,
                target_fps: 60,
                bitrate_kbps: 12_000,
                codec: Codec::H264,
            },
            CaptureProfile {
                id: "cine".into(),
                name: "Cine".into(),
                buffer_seconds: 120,
                target_fps: 60,
                bitrate_kbps: 25_000,
                codec: Codec::Hevc,
            },
        ];
    }

    pub fn profile_by_id(&self, id: &str) -> Option<&CaptureProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// The profile mapped to `exe` (case-insensitive match), if any.
    pub fn profile_for_exe(&self, exe: &str) -> Option<&CaptureProfile> {
        let exe = exe.to_ascii_lowercase();
        self.profile_map
            .iter()
            .find(|m| m.exe_name.to_ascii_lowercase() == exe)
            .and_then(|m| self.profile_by_id(&m.profile_id))
    }

    /// The profile that should be live right now under auto-switch: the one
    /// mapped to the game currently in the foreground, if any.
    pub fn active_profile(&self) -> Option<&CaptureProfile> {
        if !self.auto_switch_profiles {
            return None;
        }
        let game = foreground::get_foreground_game()?;
        self.profile_for_exe(&game.exe)
    }

    /// Copies a profile's capture values into the global settings.
    pub fn apply_profile_values(&mut self, profile: &CaptureProfile) {
        self.buffer_seconds = profile.buffer_seconds.clamp(5, 600);
        self.target_fps = profile.target_fps.clamp(24, 240);
        self.bitrate_kbps = profile.bitrate_kbps.clamp(1_000, 150_000);
        self.codec = profile.codec;
    }

    /// RecorderConfig for a specific profile (used at launch when the
    /// auto-switch profile should be armed from the very first frame).
    pub fn to_profile_config(&self, profile: &CaptureProfile) -> RecorderConfig {
        let mut cfg = self.to_recorder_config();
        cfg.buffer_seconds = profile.buffer_seconds.clamp(5, 600);
        cfg.target_fps = profile.target_fps.clamp(24, 240);
        cfg.bitrate_kbps = profile.bitrate_kbps.clamp(1_000, 150_000);
        cfg.codec = profile.codec;
        cfg
    }

    pub fn to_recorder_config(&self) -> RecorderConfig {
        RecorderConfig {
            buffer_seconds: self.buffer_seconds.clamp(5, 600),
            target_fps: self.target_fps.clamp(24, 240),
            width: 0,
            // Width 0 + height N => recorder derives width from aspect ratio.
            height: self.output_height,
            bitrate_kbps: self.bitrate_kbps.clamp(1_000, 150_000),
            codec: self.codec,
            monitor_index: self.monitor_index,
            audio_tracks: self.recording_tracks().iter().map(|t| t.to_spec(self.mic_muted)).collect(),
            streamer_output_device_id: self.streamer_output_device_id.clone(),
            monitor_output_device_id: self.monitor_output_device_id.clone(),
            output_dir: PathBuf::from(&self.output_dir),
            output_subfolder: None,
        }
    }

    pub fn config_path() -> PathBuf {
        #[cfg(windows)]
        {
            if let Ok(appdata) = std::env::var("APPDATA") {
                return PathBuf::from(appdata).join("Clipify").join("settings.json");
            }
        }
        std::env::temp_dir().join("Clipify").join("settings.json")
    }

    pub fn load() -> Self {
        migrate_legacy_appdata();
        let path = Self::config_path();
        match std::fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_else(|e| {
                log::warn!("[clipify] settings parse error ({e}); using defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| e.to_string())
    }
}

impl Settings {
    /// First run (or upgrade from the two fixed sources): one track for the
    /// whole PC, one for the microphone.
    pub fn seed_audio_tracks(&mut self) {
        if !self.audio_tracks.is_empty() {
            return;
        }
        self.audio_tracks = vec![
            AudioTrackSetting {
                id: "system".into(),
                icon: "game".into(),
                name: "Spiel & PC".into(),
                source: "system".into(),
                apps: Vec::new(),
                volume: self.game_volume.min(200),
                enabled: self.capture_system_audio,
                device_id: String::new(),
                noise_suppression: false,
                send_to_stream: true,
                stream_volume: 100,
                send_to_monitor: true,
                monitor_volume: 100,
            },
            AudioTrackSetting {
                id: "mic".into(),
                icon: "mic".into(),
                name: "Mikrofon".into(),
                source: "mic".into(),
                apps: Vec::new(),
                volume: self.mic_volume.min(200),
                enabled: self.capture_microphone,
                device_id: String::new(),
                noise_suppression: false,
                send_to_stream: true,
                stream_volume: 100,
                send_to_monitor: true,
                monitor_volume: 100,
            },
        ];
    }

    /// Enabled tracks, in file order (capped like the engine).
    pub fn recording_tracks(&self) -> Vec<&AudioTrackSetting> {
        self.audio_tracks
            .iter()
            .filter(|t| t.enabled
                && (t.source != "apps" || t.apps.iter().any(|a| !a.trim().is_empty()))
                && (t.source != "device" || !t.device_id.trim().is_empty())
                && (t.source != "input" || !t.device_id.trim().is_empty()))
            .take(crate::media::audio::MAX_TRACKS)
            .collect()
    }

    /// Live volumes for the running engine, same order as `recording_tracks`.
    pub fn track_volumes(&self) -> Vec<u32> {
        self.recording_tracks()
            .iter()
            .map(|t| t.to_spec(self.mic_muted).volume)
            .collect()
    }

    /// All hotkey bindings, in a fixed order. Empty strings are disabled.
    pub fn hotkey_bindings(&self) -> [(crate::hotkeys::Action, &str); 4] {
        use crate::hotkeys::Action;
        [
            (Action::SaveClip, self.hotkey_save.as_str()),
            (Action::ToggleBuffer, self.hotkey_toggle.as_str()),
            (Action::Screenshot, self.hotkey_screenshot.as_str()),
            (Action::ToggleMic, self.hotkey_toggle_mic.as_str()),
        ]
    }
}

/// One-time move from the old "ClipFlow" AppData folder: settings and clip
/// metadata are copied (never moved) so a rollback keeps working.
pub fn migrate_legacy_appdata() {
    #[cfg(windows)]
    if let Ok(appdata) = std::env::var("APPDATA") {
        let old = PathBuf::from(&appdata).join("ClipFlow");
        let new = PathBuf::from(&appdata).join("Clipify");
        for f in ["settings.json", "clip_meta.json", "probe_cache.json"] {
            let (src, dst) = (old.join(f), new.join(f));
            if src.exists() && !dst.exists() {
                let _ = std::fs::create_dir_all(&new);
                let _ = std::fs::copy(&src, &dst);
            }
        }
    }
}

#[cfg(test)]
mod audio_tests {
    use super::*;

    #[test]
    fn existing_tracks_keep_defaults_and_named_inputs_obey_mute() {
        let legacy = r#"{"id":"mic","name":"Mic","source":"mic","apps":[],"volume":100,"enabled":true}"#;
        let old: AudioTrackSetting = serde_json::from_str(legacy).unwrap();
        assert_eq!(old.stream_volume, 100);
        assert!(old.send_to_stream);
        assert!(!old.noise_suppression);

        let mut input = old;
        input.source = "input".into();
        input.device_id = "capture-id".into();
        input.noise_suppression = true;
        let spec = input.to_spec(true);
        assert!(matches!(spec.source, crate::media::audio::TrackSource::Input { .. }));
        assert_eq!(spec.volume, 0);
        assert!(spec.noise_suppression);
    }
}
