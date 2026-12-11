//! Global shortcut registration.
//!
//! Defaults (all rebindable from Settings → Hotkeys, "" disables one):
//! `Alt + C`         ➜ save the rolling buffer as a clip
//! `Alt + Shift + C` ➜ start / stop recording
//! `Alt + Shift + S` ➜ PNG screenshot of the capture monitor
//! `Alt + Shift + M` ➜ mute / unmute the microphone in the mix
//!
//! The handler must return in microseconds: it does nothing but kick a task on
//! the async runtime, otherwise Windows would consider the hook unresponsive
//! and silently unregister it mid-game.

use std::str::FromStr;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::commands::{AppState, EVT_ERROR, EVT_HOTKEY, EVT_SCREENSHOT, EVT_SETTINGS};

pub fn parse(accelerator: &str) -> Result<Shortcut, String> {
    Shortcut::from_str(accelerator)
        .map_err(|e| format!("invalid shortcut '{accelerator}': {e}"))
}

/// Every action that can be bound to a global hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    SaveClip,
    ToggleBuffer,
    Screenshot,
    ToggleMic,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::SaveClip => "save clip",
            Action::ToggleBuffer => "start/stop recording",
            Action::Screenshot => "screenshot",
            Action::ToggleMic => "mute mic",
        }
    }
}

/// Parses + rejects combos that Windows would treat as dangerous (a bare key
/// with no modifier can hijack typing in every app). Bare function keys
/// (F1–F24) are allowed — they are what most clipping tools use.
pub fn validate(accelerator: &str) -> Result<Shortcut, String> {
    let sc = parse(accelerator)?;
    let lower = accelerator.to_ascii_lowercase();
    let has_modifier = [
        "alt", "ctrl", "control", "shift", "super", "win", "cmd", "meta", "option", "command",
    ]
    .iter()
    .any(|m| lower.contains(m));
    let is_fkey = lower.len() >= 2
        && lower.starts_with('f')
        && lower[1..].parse::<u8>().map(|n| (1..=24).contains(&n)).unwrap_or(false);
    if !has_modifier && !is_fkey {
        return Err(format!(
            "'{accelerator}' needs a modifier (Alt, Ctrl, Shift or Win) or must be an F-key"
        ));
    }
    Ok(sc)
}

/// Registers every non-empty binding. Collects errors instead of stopping at
/// the first one so a single conflicting combo never disables the others.
pub fn register_all(app: &AppHandle, settings: &crate::settings::Settings) -> Result<(), String> {
    let gs = app.global_shortcut();
    let mut errors = Vec::new();
    for (action, accel) in settings.hotkey_bindings() {
        if accel.trim().is_empty() {
            continue;
        }
        match validate(accel) {
            Ok(sc) => {
                if !gs.is_registered(sc) {
                    if let Err(e) = gs.register(sc) {
                        errors.push(format!(
                            "could not register {accel} ({}): {e} — another app may own it",
                            action.label()
                        ));
                    }
                }
            }
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Registers the new combo (if different) and then drops the old one. Order
/// matters: registering first means a failed rebind (e.g. another app owns the
/// combo) leaves the previous hotkey intact instead of disabling it. An empty
/// `next` simply disables the binding.
pub fn rebind(app: &AppHandle, previous: &str, next: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    let prev_sc = if previous.trim().is_empty() { None } else { parse(previous).ok() };
    if next.trim().is_empty() {
        if let Some(prev) = prev_sc {
            if gs.is_registered(prev) {
                let _ = gs.unregister(prev);
            }
        }
        return Ok(());
    }
    let sc = validate(next)?;
    if prev_sc.as_ref() == Some(&sc) {
        return Ok(()); // nothing to do — same combo
    }
    gs.register(sc)
        .map_err(|e| format!("could not register {next}: {e}"))?;
    if let Some(prev) = prev_sc {
        if gs.is_registered(prev) {
            let _ = gs.unregister(prev);
        }
    }
    Ok(())
}

/// The single handler wired into the plugin builder.
pub fn on_shortcut(app: &AppHandle, shortcut: &Shortcut, state: ShortcutState) {
    if state != ShortcutState::Pressed {
        return;
    }

    let Some(app_state) = app.try_state::<AppState>() else {
        return;
    };
    let settings = app_state.settings.read().clone();

    let hit = settings.hotkey_bindings().into_iter().find(|(_, accel)| {
        !accel.trim().is_empty() && parse(accel).map(|s| &s == shortcut).unwrap_or(false)
    });
    let Some((action, accel)) = hit else {
        return;
    };
    let _ = app.emit(EVT_HOTKEY, accel.to_string());
    match action {
        Action::SaveClip => trigger_save(app.clone()),
        Action::ToggleBuffer => trigger_toggle(app.clone()),
        Action::Screenshot => trigger_screenshot(app.clone()),
        Action::ToggleMic => trigger_toggle_mic(app.clone()),
    }
}

fn toast(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Grabs the captured monitor as a PNG into `<output>/Screenshots`.
pub fn trigger_screenshot(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let (monitor, dir, notify) = {
            let s = state.settings.read();
            (
                s.monitor_index,
                std::path::PathBuf::from(&s.output_dir).join("Screenshots"),
                s.save_notification,
            )
        };
        let result =
            tauri::async_runtime::spawn_blocking(move || crate::screenshot::capture(monitor, &dir))
                .await;
        match result {
            Ok(Ok(path)) => {
                if notify {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    toast(&app, "Screenshot gespeichert", &name);
                }
                let _ = app.emit(EVT_SCREENSHOT, path.to_string_lossy().to_string());
            }
            Ok(Err(e)) => {
                let _ = app.emit(EVT_ERROR, format!("screenshot failed: {e}"));
            }
            Err(e) => {
                let _ = app.emit(EVT_ERROR, format!("screenshot task failed: {e}"));
            }
        }
    });
}

/// Mutes / unmutes the microphone in the clip mix (applies live).
pub fn trigger_toggle_mic(app: AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let snapshot = {
        let mut s = state.settings.write();
        s.mic_muted = !s.mic_muted;
        state.engine.set_track_volumes(&s.track_volumes());
        let _ = s.save();
        s.clone()
    };
    if snapshot.save_notification {
        toast(
            &app,
            if snapshot.mic_muted { "Mikrofon stumm" } else { "Mikrofon aktiv" },
            "Clipify",
        );
    }
    let _ = app.emit(EVT_SETTINGS, snapshot);
}

/// Fire-and-forget flush. Never blocks the hook thread.
pub fn trigger_save(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };

        let flush_lock = Arc::clone(&state.flush_lock);
        let engine = Arc::clone(&state.engine);
        if !engine.is_running() {
            let _ = app.emit(
                EVT_ERROR,
                "Aufnahme ist nicht aktiv — starte sie zuerst (Standard: Alt+Shift+C).",
            );
            return;
        }

        let open_trimmer = state.settings.read().open_trimmer_after_save;

        // Per-game organisation (same rule as the UI save path).
        let game_folder = crate::commands::resolve_game_folder(&state, None);
        state.engine.set_output_subfolder(game_folder.clone());

        // The foreground is sampled inside the same blocking task so a hung
        // foreground window cannot stall the async runtime. The privacy check
        // runs there too: never flush desktop footage from a hotkey.
        let privacy_enabled = state.settings.read().privacy_pause_when_unfocused;
        let result = tauri::async_runtime::spawn_blocking(move || {
            let _guard = match flush_lock.try_lock() {
                Some(g) => g,
                None => {
                    return Err((
                        crate::media::recorder::RecorderError::Other(
                            "Save replay already in progress".into(),
                        ),
                        None,
                    ))
                }
            };
            let focused = crate::foreground::get_foreground_game();
            let focused_err = focused.clone();
            if privacy_enabled {
                // Pause only on a *positive* deck/desktop detection; when the
                // query fails (elevated game) we keep recording and saving.
                let gated = focused
                    .as_ref()
                    .map(|g| {
                        let e = g.exe.to_ascii_lowercase();
                        e.starts_with("clipify") || e.starts_with("clipflow") || e.starts_with("explorer")
                    })
                    .unwrap_or(false);
                if gated {
                    return Err((
                        crate::media::recorder::RecorderError::Other(
                            "Privacy mode: nothing recorded — no game is focused. Focus a game to arm the buffer again."
                                .into(),
                        ),
                        focused_err,
                    ));
                }
            }
            engine
                .flush_to_disk(None)
                .map(|w| (w, focused))
                .map_err(|e| (e, focused_err))
        })
        .await;

        match result {
            Ok(Ok((write, focused))) => {
                state
                    .clip_meta
                    .lock()
                    .set_tracks(&write.path, write.audio_tracks.clone());
                let path = std::path::PathBuf::from(&write.path);
                let thumbnail = crate::media::library::extract_thumbnail(
                    &path,
                    (write.duration_seconds * 0.35).clamp(0.2, 6.0),
                )
                .ok();

                let clip = crate::media::library::ClipMetadata {
                    id: format!(
                        "{}-{}",
                        write.file_name,
                        chrono::Utc::now().timestamp_millis()
                    ),
                    path: write.path.clone(),
                    file_name: write.file_name.clone(),
                    title: write.file_name.trim_end_matches(".mp4").replace('_', " "),
                    duration_seconds: write.duration_seconds,
                    size_bytes: write.size_bytes,
                    created_unix_ms: chrono::Utc::now().timestamp_millis(),
                    width: write.width,
                    height: write.height,
                    fps: write.fps,
                    has_audio: write.has_audio,
                    game: game_folder,
                    thumbnail,
                    favorite: false,
                    tags: Vec::new(),
                    trim_start_seconds: 0.0,
                    trim_end_seconds: None,
                };

                // Never steal focus from a fullscreen game. Raising the deck
                // mid-match minimises/pauses exclusive-fullscreen games, which
                // is exactly what the user reported. Only raise ClipFlow when
                // the foreground is *explicitly* known to be our own window or
                // the desktop; when a game has focus — or the query fails and
                // we cannot tell (conservative default) — confirm the save
                // with a native Windows toast instead, because toasts do not
                // steal focus.
                let focused_exe = focused
                    .map(|g| g.exe.to_ascii_lowercase())
                    .unwrap_or_default();
                let safe_to_raise =
                    focused_exe.starts_with("clipify") || focused_exe.starts_with("clipflow") || focused_exe.starts_with("explorer");
                let raise_deck = open_trimmer && safe_to_raise;

                if !raise_deck && state.settings.read().save_notification {
                    toast(
                        &app,
                        "Clip gespeichert",
                        &format!("{} · {:.0} s", write.file_name, write.duration_seconds),
                    );
                }

                let _ = app.emit(
                    crate::commands::EVT_CLIP_SAVED,
                    crate::commands::ClipSavedPayload {
                        clip,
                        flush_ms: write.flush_ms,
                        triggered_by: "hotkey".into(),
                        open_trimmer: raise_deck,
                    },
                );

                if raise_deck {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.show();
                        let _ = w.unminimize();
                        let _ = w.set_focus();
                    }
                }
            }
            Ok(Err((e, _))) => {
                let _ = app.emit(EVT_ERROR, e.to_string());
            }
            Err(e) => {
                let _ = app.emit(EVT_ERROR, format!("flush task failed: {e}"));
            }
        }
    });
}

pub fn trigger_toggle(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let engine = Arc::clone(&state.engine);
        let cfg = state.settings.read().to_recorder_config();

        let stats = tauri::async_runtime::spawn_blocking(move || {
            if engine.is_running() {
                engine.stop();
            } else if let Err(e) = engine.start(cfg) {
                return Err(e.to_string());
            }
            Ok(engine.stats())
        })
        .await;

        match stats {
            Ok(Ok(s)) => {
                let _ = app.emit(crate::commands::EVT_BUFFER_STATE, s);
            }
            Ok(Err(e)) => {
                let _ = app.emit(EVT_ERROR, e);
            }
            Err(e) => {
                let _ = app.emit(EVT_ERROR, format!("toggle failed: {e}"));
            }
        }
    });
}
