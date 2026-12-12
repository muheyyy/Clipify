//! Clipify — zero-bloat instant replay for Windows.
//!
//! Tauri v2 application setup: tray icon, global shortcuts, the stats
//! heartbeat and the IPC surface.

pub mod clipmeta;
pub mod commands;
pub mod dragout;
pub mod foreground;
pub mod hotkeys;
pub mod logging;
pub mod media;
pub mod power;
pub mod screenshot;
pub mod settings;

/// Passed by the Windows Run key so we know to start hidden in the tray.
pub const AUTOSTART_ARG: &str = "--autostart";

use std::sync::Arc;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};
use tauri_plugin_global_shortcut::ShortcutState;

use commands::{AppState, EVT_STATS};

/// Throttle for persisting the HUD's dragged position — a drag emits a stream
/// of move events, and rewriting settings.json at 60 Hz would be wasteful.
static LAST_HUD_SAVE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

#[cfg(windows)]
static INSTANCE_EVENT: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

static UNCLEAN_PREVIOUS_EXIT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
fn first_instance() -> bool {
    use std::sync::atomic::Ordering;
    use windows::core::w;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, EVENT_MODIFY_STATE,
    };

    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, w!("Local\\Clipify.SingleInstance.6efaa530"))
        else {
            return true;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            for _ in 0..20 {
                if let Ok(event) = OpenEventW(
                    EVENT_MODIFY_STATE,
                    false,
                    w!("Local\\Clipify.ShowMain.6efaa530"),
                ) {
                    let _ = SetEvent(event);
                    let _ = CloseHandle(event);
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            return false;
        }
        if let Ok(event) = CreateEventW(None, false, false, w!("Local\\Clipify.ShowMain.6efaa530"))
        {
            INSTANCE_EVENT.store(event.0 as isize, Ordering::SeqCst);
        }
        // The mutex must remain open for the lifetime of the process.
        let _ = mutex;
        true
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(e) = logging::init() {
        eprintln!("Clipify could not open its log file: {e}");
    }

    #[cfg(windows)]
    if !first_instance() {
        log::info!("Second Clipify launch forwarded to the running window");
        return;
    }

    UNCLEAN_PREVIOUS_EXIT.store(
        logging::mark_running(),
        std::sync::atomic::Ordering::Release,
    );

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_notification::init())
        // Optional "launch at Windows sign-in". Kept entirely native (Rust
        // calls only), so no extra JS surface or capability is needed.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART_ARG]),
        ))
        // GitHub Releases auto-updater — check() / downloadAndInstall() are
        // driven from the UI; nothing runs in the background.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    hotkeys::on_shortcut(app, shortcut, event.state());
                })
                .build(),
        )
        // Second instance ⇒ just surface the existing window; ClipFlow is a
        // single-instance app by design (one buffer, one encoder session).
        .manage(AppState::new())
        .setup(|app| {
            let handle = app.handle().clone();

            #[cfg(windows)]
            {
                use std::sync::atomic::Ordering;
                let event = INSTANCE_EVENT.load(Ordering::SeqCst);
                if event != 0 {
                    let h = handle.clone();
                    std::thread::spawn(move || {
                        use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
                        use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
                        while unsafe { WaitForSingleObject(HANDLE(event as *mut _), INFINITE) }
                            == WAIT_OBJECT_0
                        {
                            let h2 = h.clone();
                            let _ = h.run_on_main_thread(move || {
                                if let Some(w) = h2.get_webview_window("main") {
                                    let _ = w.show();
                                    let _ = w.unminimize();
                                    let _ = w.set_focus();
                                }
                            });
                        }
                    });
                }
            }

            build_tray(&handle)?;

            let (settings_snapshot, autostart, cfg) = {
                let state = handle.state::<AppState>();
                let s = state.settings.read();
                (
                    s.clone(),
                    s.autostart_buffer,
                    // If auto-switch is on and the game already in the foreground
                    // maps to a profile, arm the buffer with that profile's
                    // capture values from frame zero.
                    s.active_profile()
                        .map(|p| s.to_profile_config(p))
                        .unwrap_or_else(|| s.to_recorder_config()),
                )
            };

            // The main window is created hidden; show it unless Windows
            // launched us at sign-in and the user wants to stay in the tray.
            let by_autostart = std::env::args().any(|a| a == AUTOSTART_ARG);
            let safe_start = UNCLEAN_PREVIOUS_EXIT.load(std::sync::atomic::Ordering::Acquire);
            if safe_start || !(by_autostart && settings_snapshot.start_minimized) {
                if let Some(w) = handle.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }

            // Keep the Windows Run key in sync with the saved preference.
            {
                use tauri_plugin_autostart::ManagerExt;
                let want = handle.state::<AppState>().settings.read().launch_at_startup;
                let autostart = handle.autolaunch();
                let is_on = autostart.is_enabled().unwrap_or(false);
                if want {
                    // (Re-)enable so older entries without --autostart get the arg.
                    let _ = autostart.enable();
                } else if !want && is_on {
                    let _ = autostart.disable();
                }
            }

            if let Err(e) = hotkeys::register_all(&handle, &settings_snapshot) {
                log::warn!("[clipflow] hotkey registration: {e}");
                let h = handle.clone();
                let msg = e.clone();
                tauri::async_runtime::spawn(async move {
                    // Give the webview a beat to attach its listeners.
                    tokio::time::sleep(Duration::from_millis(900)).await;
                    let _ = h.emit(commands::EVT_ERROR, msg);
                });
            }

            // Clips in a custom folder must be playable in the editor.
            let dir = handle
                .state::<AppState>()
                .settings
                .read()
                .output_dir
                .clone();
            commands::allow_media_dir(&handle, std::path::Path::new(&dir));

            // The app used to be called ClipFlow: drop its stale Run entry.
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("reg")
                    .args([
                        "delete",
                        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                        "/v",
                        "ClipFlow",
                        "/f",
                    ])
                    .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                    .output();
            }

            // Pinned window: honour the saved always-on-top preference.
            if let Some(w) = handle.get_webview_window("main") {
                let on_top = handle.state::<AppState>().settings.read().always_on_top;
                if on_top {
                    let _ = w.set_always_on_top(true);
                }
            }

            // Privacy mode starts gated when the deck or desktop is focused
            // (positively known), so the ring never accumulates desktop footage
            // before the UI's first 2 s foreground poll has a chance to run.
            if handle
                .state::<AppState>()
                .settings
                .read()
                .privacy_pause_when_unfocused
            {
                handle
                    .state::<AppState>()
                    .engine
                    .set_privacy_gate(commands::privacy_should_gate());
            }

            // Arm the buffer immediately so the very first Alt+C already has
            // history behind it.
            if autostart && !safe_start {
                let h = handle.clone();
                tauri::async_runtime::spawn(async move {
                    let state = h.state::<AppState>();
                    let engine = Arc::clone(&state.engine);
                    let result =
                        tauri::async_runtime::spawn_blocking(move || engine.start(cfg)).await;
                    match result {
                        Ok(Ok(stats)) => {
                            let _ = h.emit(commands::EVT_BUFFER_STATE, stats);
                        }
                        Ok(Err(e)) => {
                            let _ = h.emit(commands::EVT_ERROR, e.to_string());
                        }
                        Err(e) => {
                            let _ = h.emit(commands::EVT_ERROR, format!("autostart failed: {e}"));
                        }
                    }
                });
            }

            // Stats heartbeat: 4 Hz is enough for smooth gauges and costs
            // roughly nothing (one atomic read per field).
            let h = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_millis(250));
                let mut topmost_tick = 0u32;
                loop {
                    ticker.tick().await;
                    let Some(state) = h.try_state::<AppState>() else {
                        break;
                    };
                    let stats = state.engine.stats();
                    if h.emit(EVT_STATS, stats).is_err() {
                        break;
                    }
                    // WebView2 can silently drop the HUD's topmost style;
                    // re-assert it every ~2 s while the HUD is visible so it
                    // stays pinned above games (incl. borderless fullscreen).
                    topmost_tick = topmost_tick.wrapping_add(1);
                    if topmost_tick % 8 == 0 {
                        if let Some(hud) = h.get_webview_window("hud") {
                            if hud.is_visible().unwrap_or(false) {
                                commands::force_topmost(&hud);
                            }
                        }
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            // Remember where the user dragged the HUD so it comes back to the
            // same spot next time the buffer arms (throttled to ~2 writes/s).
            if let WindowEvent::Moved(pos) = event {
                if window.label() == "hud" {
                    let now = std::time::Instant::now();
                    let due = LAST_HUD_SAVE
                        .lock()
                        .map(|last| {
                            last.map_or(true, |t| {
                                now.duration_since(t) >= Duration::from_millis(500)
                            })
                        })
                        .unwrap_or(false);
                    if due {
                        *LAST_HUD_SAVE.lock().unwrap() = Some(now);
                        if let Some(state) = window.app_handle().try_state::<AppState>() {
                            let mut s = state.settings.write();
                            s.hud_position = Some((pos.x, pos.y));
                            let _ = s.save();
                        }
                    }
                }
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                let minimize = window
                    .app_handle()
                    .try_state::<AppState>()
                    .map(|s| s.settings.read().minimize_to_tray)
                    .unwrap_or(true);
                if minimize && window.label() == "main" {
                    // Closing the window must never kill the buffer.
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::start_replay_buffer,
            commands::stop_replay_buffer,
            commands::get_engine_stats,
            commands::set_buffer_seconds,
            commands::save_instant_replay,
            commands::get_recorded_clips,
            commands::get_clip_thumbnail,
            commands::trim_clip,
            commands::split_clip,
            commands::export_clip_gif,
            commands::delete_clip,
            commands::delete_clips,
            commands::delete_all_clips,
            commands::copy_clips_to_clipboard,
            commands::set_clips_favorite,
            commands::add_clips_tag,
            commands::remove_clips_tag,
            commands::rename_clip,
            commands::extract_png_frame,
            commands::save_png_snapshot,
            commands::copy_clip_to_clipboard,
            commands::reveal_clip_in_folder,
            commands::open_output_folder,
            commands::open_log_folder,
            commands::report_frontend_error,
            commands::open_clip_external,
            commands::read_clip_as_data_url,
            commands::get_settings,
            commands::update_settings,
            commands::get_monitors,
            commands::get_output_dir,
            commands::get_foreground_game,
            commands::get_profiles,
            commands::save_profile,
            commands::delete_profile,
            commands::set_profile_map,
            commands::apply_profile,
            commands::cleanup_old_clips,
            commands::set_clip_favorite,
            commands::set_clip_tags,
            commands::set_clip_trim,
            commands::set_privacy_gate,
            commands::set_hud_visible,
            commands::get_power_state,
            commands::set_save_hotkey,
            commands::set_toggle_hotkey,
            commands::open_releases_page,
            commands::show_main_window,
            commands::hide_main_window,
            commands::get_system_report,
            commands::quit_app,
            commands::simulate_device_loss,
            commands::take_screenshot,
            commands::toggle_mic,
            commands::launched_by_autostart,
            commands::get_clip_tracks,
            commands::get_clip_track_audio,
            commands::export_clip,
            commands::list_audio_apps,
            commands::list_audio_devices,
            commands::start_drag,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Clipify")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    state.engine.stop();
                }
                logging::mark_clean_exit();
            }
        });
}

/// Clean shutdown. The old path called `std::process::exit` from inside the
/// tray-menu callback while the capture/audio threads (D3D11, Media
/// Foundation, WASAPI) were still alive, which tore COM down underneath them
/// and crashed on exit. Now: hide the windows, stop the engine on a worker
/// thread (joins every capture thread), then let Tauri exit its event loop
/// normally so WebView2 and the tray icon are disposed properly.
pub fn shutdown(app: &tauri::AppHandle) {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    for label in ["main", "hud"] {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.hide();
        }
    }
    let h = app.clone();
    std::thread::spawn(move || {
        if let Some(state) = h.try_state::<AppState>() {
            state.engine.stop();
        }
        h.exit(0);
    });
}

/// Tray menu: everything you need mid-game without alt-tabbing.
fn build_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    let save = MenuItem::with_id(app, "save", "Clip speichern", true, None::<&str>)?;
    let last30 = MenuItem::with_id(app, "save30", "Letzte 30 s speichern", true, None::<&str>)?;
    let shot = MenuItem::with_id(app, "shot", "Screenshot", true, None::<&str>)?;
    let toggle = MenuItem::with_id(
        app,
        "toggle",
        "Aufnahme starten / stoppen",
        true,
        None::<&str>,
    )?;
    let mic = MenuItem::with_id(app, "mic", "Mikrofon stumm / aktiv", true, None::<&str>)?;
    let show = MenuItem::with_id(app, "show", "Clipify öffnen", true, None::<&str>)?;
    let folder = MenuItem::with_id(app, "folder", "Clip-Ordner öffnen", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Beenden", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;

    let capture = Submenu::with_id_and_items(
        app,
        "capture",
        "Aufnahme",
        true,
        &[&save, &last30, &shot, &toggle, &mic],
    )?;
    let menu = Menu::with_items(app, &[&capture, &sep, &show, &folder, &sep, &quit])?;

    let mut builder = TrayIconBuilder::with_id("clipify-tray")
        .menu(&menu)
        .tooltip("Clipify")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "save" => hotkeys::trigger_save(app.clone()),
            "save30" => {
                let h = app.clone();
                tauri::async_runtime::spawn(async move {
                    let Some(state) = h.try_state::<AppState>() else {
                        return;
                    };
                    // Privacy mode: the ring is empty while no game is focused.
                    if let Some(msg) = commands::privacy_blocked_message(&state, None) {
                        let _ = h.emit(commands::EVT_ERROR, msg);
                        return;
                    }
                    let engine = Arc::clone(&state.engine);
                    if let Ok(Ok(w)) = tauri::async_runtime::spawn_blocking(move || {
                        engine.flush_to_disk(Some(30.0))
                    })
                    .await
                    {
                        state
                            .clip_meta
                            .lock()
                            .set_tracks(&w.path, w.audio_tracks.clone());
                        let _ = h.emit(commands::EVT_CLIPS_CHANGED, ());
                    }
                });
            }
            "toggle" => hotkeys::trigger_toggle(app.clone()),
            "shot" => hotkeys::trigger_screenshot(app.clone()),
            "mic" => hotkeys::trigger_toggle_mic(app.clone()),
            "show" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
            "folder" => {
                use tauri_plugin_opener::OpenerExt;
                if let Some(state) = app.try_state::<AppState>() {
                    let dir = state.settings.read().output_dir.clone();
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = app.opener().open_path(dir, None::<&str>);
                }
            }
            "quit" => shutdown(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                let app = tray.app_handle();
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
            _ => {}
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}

/// Re-exported so `main.rs` stays a one-liner and integration tests can drive
/// the shortcut handler directly.
pub use tauri_plugin_global_shortcut::ShortcutState as GlobalShortcutState;
const _: fn(ShortcutState) -> bool = |s| matches!(s, ShortcutState::Pressed);
