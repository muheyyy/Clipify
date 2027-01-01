use std::time::{Duration, Instant};

// Keep only the last game across a brief trip to the desktop or clip UI.
#[derive(Default)]
struct Recent(Option<(Instant, String)>);
impl Recent {
    fn update(&mut self, now: Instant, exe: Option<&str>, fullscreen: bool) -> Option<String> {
        let stem = exe.unwrap_or_default().trim_end_matches(".exe");
        let name = match stem {
            "valorant-win64-shipping" => Some("VALORANT"),
            "osu!" | "osu" => Some("osu!"),
            "robloxplayerbeta" | "windows10universal" => Some("Roblox"),
            "cs2" => Some("Counter-Strike 2"),
            "league of legends" => Some("League of Legends"),
            "fortniteclient-win64-shipping" => Some("Fortnite"),
            "rocketleague" => Some("Rocket League"),
            "detroitbecomehuman" => Some("Detroit Become Human"),
            "raft" => Some("Raft"),
            "rustclient" => Some("Rust"),
            "r5apex" | "r5apex_dx12" => Some("Apex Legends"),
            "gta5" | "gta5_enhanced" => Some("Grand Theft Auto V"),
            "minecraft.windows" => Some("Minecraft"),
            "overwatch" => Some("Overwatch"),
            ""
            | "explorer"
            | "dwm"
            | "steam"
            | "steamwebhelper"
            | "opera"
            | "chrome"
            | "firefox"
            | "msedge"
            | "brave"
            | "spotify"
            | "applicationframehost"
            | "searchhost"
            | "shellexperiencehost"
            | "taskmgr"
            | "code"
            | "vlc" => None,
            n if n.starts_with("discord") || n.starts_with("clipify") => None,
            n if fullscreen || n.ends_with("-win64-shipping") => {
                Some(n.trim_end_matches("-win64-shipping"))
            }
            _ => None,
        };
        if let Some(name) = name.filter(|n| valid_label(n)) {
            self.0 = Some((now, name.to_owned()));
        }
        self.0
            .as_ref()
            .filter(|(at, _)| now.saturating_duration_since(*at) < Duration::from_secs(30))
            .map(|(_, name)| name.clone())
    }
}

pub fn valid_label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 120
        && !s.ends_with(['.', ' '])
        && !s
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
}

pub fn activity() -> Option<String> {
    static RECENT: std::sync::Mutex<Recent> = std::sync::Mutex::new(Recent(None));
    let exe = foreground_exe();
    #[cfg(all(windows, not(feature = "headless-sim")))]
    let fullscreen = unsafe {
        use windows::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
        let hwnd = GetForegroundWindow();
        let mut r = RECT::default();
        let mut m = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetWindowRect(hwnd, &mut r).is_ok()
            && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL), &mut m).as_bool()
            && r.left <= m.rcMonitor.left
            && r.top <= m.rcMonitor.top
            && r.right >= m.rcMonitor.right
            && r.bottom >= m.rcMonitor.bottom
    };
    #[cfg(any(not(windows), feature = "headless-sim"))]
    let fullscreen = false;
    RECENT
        .lock()
        .ok()?
        .update(Instant::now(), exe.as_deref(), fullscreen)
}

/// Display name of a game known by its exe name, whatever its window looks like.
pub fn known_game(exe: &str) -> Option<String> {
    Recent::default().update(Instant::now(), Some(exe), false)
}

/// Process IDs and lowercase exe names of everything running.
#[cfg(all(windows, not(feature = "headless-sim")))]
fn processes() -> Vec<(u32, String)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut list = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return list;
        };
        let mut entry = PROCESSENTRY32W::default();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut next = Process32FirstW(snapshot, &mut entry).is_ok();
        while next {
            let raw = &entry.szExeFile;
            let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
            list.push((
                entry.th32ProcessID,
                String::from_utf16_lossy(&raw[..len]).trim().to_ascii_lowercase(),
            ));
            next = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    list
}
#[cfg(any(not(windows), feature = "headless-sim"))]
fn processes() -> Vec<(u32, String)> {
    Vec::new()
}

/// Whether a program with this (lowercase) exe name is running.
pub fn is_running(exe: &str) -> bool {
    processes().iter().any(|(_, name)| name == exe)
}

/// Exe names of programs with a visible window, for picking a game.
pub fn windowed_programs() -> Vec<String> {
    let mut pids = std::collections::HashSet::<u32>::new();
    #[cfg(all(windows, not(feature = "headless-sim")))]
    unsafe {
        use windows::Win32::{
            Foundation::{BOOL, HWND, LPARAM},
            UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
        };
        unsafe extern "system" fn visit(hwnd: HWND, out: LPARAM) -> BOOL {
            if IsWindowVisible(hwnd).as_bool() {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                (*(out.0 as *mut std::collections::HashSet<u32>)).insert(pid);
            }
            true.into()
        }
        let _ = EnumWindows(Some(visit), LPARAM(&mut pids as *mut _ as isize));
    }
    pids.remove(&0);
    let mut names: Vec<String> = processes()
        .into_iter()
        .filter(|(pid, _)| pids.contains(pid))
        .map(|(_, name)| name)
        .filter(|name| {
            !name.starts_with("clipify")
                && !matches!(
                    name.as_str(),
                    "explorer.exe"
                        | "applicationframehost.exe"
                        | "textinputhost.exe"
                        | "shellexperiencehost.exe"
                        | "startmenuexperiencehost.exe"
                        | "searchhost.exe"
                        | "systemsettings.exe"
                )
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

#[test]
fn recent_game_survives_alt_tab() {
    let mut r = Recent::default();
    let t = Instant::now();
    assert_eq!(
        r.update(t, Some("valorant-win64-shipping.exe"), false)
            .as_deref(),
        Some("VALORANT")
    );
    for app in ["discord.exe", "explorer.exe", "clipify-native.exe"] {
        assert_eq!(r.update(t, Some(app), true).as_deref(), Some("VALORANT"));
    }
    assert_eq!(r.update(t + Duration::from_secs(31), None, false), None);
    assert_eq!(
        r.update(t, Some("example.exe"), true).as_deref(),
        Some("example")
    );
    assert!(!valid_label("../example"));
    assert_eq!(r.update(t, Some("osu!.exe"), false).as_deref(), Some("osu!"));
    assert_eq!(r.update(t, Some("robloxplayerbeta.exe"), false).as_deref(), Some("Roblox"));
}

/// Lowercase exe name of the foreground process, if any.
///
/// Title-less on purpose: it resolves the name via the process snapshot and
/// never calls `GetWindowTextW` (a cross-process message that blocks while a
/// hung app ignores it), so it is safe to call from the main thread — the
/// privacy gate in `update_settings` and the startup path use it for exactly
/// that reason.
#[cfg(all(windows, not(feature = "headless-sim")))]
pub fn foreground_exe() -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        exe_name_for_pid(pid)
    }
}

/// Resolves the (lowercase) executable name for a PID.
///
/// Primary path: a `CreateToolhelp32Snapshot` process list. Snapshotting does
/// **not** open the target process, so it works for elevated games and
/// anti-cheat-protected processes that deny `OpenProcess` from a non-elevated
/// ClipFlow — the classic reason a game was never detected (and, before the
/// privacy-mode fix, why the deck showed "no game focused" mid-match). Falls
/// back to `OpenProcess` + `QueryFullProcessImageNameW` if the snapshot fails.
#[cfg(all(windows, not(feature = "headless-sim")))]
fn exe_name_for_pid(pid: u32) -> Option<String> {
    unsafe {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };
        if let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W::default();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut name: Option<String> = None;
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    if entry.th32ProcessID == pid {
                        let raw = &entry.szExeFile;
                        let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
                        name = Some(String::from_utf16_lossy(&raw[..len]));
                        break;
                    }
                    if !Process32NextW(snapshot, &mut entry).is_ok() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
            if let Some(n) = name {
                let trimmed = n.trim().to_ascii_lowercase();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
        }
    }

    // Fallback: classic handle-based path query.
    unsafe {
        use windows::core::PWSTR;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        };
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let query = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        if query.is_err() {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let exe = path.rsplit('\\').next().unwrap_or("").to_ascii_lowercase();
        if exe.is_empty() {
            None
        } else {
            Some(exe)
        }
    }
}

#[cfg(any(not(windows), feature = "headless-sim"))]
pub fn foreground_exe() -> Option<String> {
    None
}

// Do not use the recent-game label for scaling. It deliberately survives an Alt+Tab.
#[cfg(all(windows, not(feature = "headless-sim")))]
#[derive(Default)]
pub(crate) struct ValorantWindow {
    identity: Option<(usize, u32, bool)>,
}
#[cfg(all(windows, not(feature = "headless-sim")))]
impl ValorantWindow {
    pub(crate) fn active_on(&mut self, display: usize) -> bool {
        use windows::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_invalid() || display == 0 { return false; }
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
            if monitor.0 as usize != display { return false; }
            let mut r = RECT::default();
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetWindowRect(hwnd, &mut r).is_err() || !GetMonitorInfoW(monitor, &mut info).as_bool()
                || r.left > info.rcMonitor.left || r.top > info.rcMonitor.top
                || r.right < info.rcMonitor.right || r.bottom < info.rcMonitor.bottom { return false; }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 { return false; }
            if let Some((handle, previous, matched)) = self.identity {
                if previous == pid && handle == hwnd.0 as usize { return matched; }
            }
            let Some(name) = exe_name_for_pid(pid) else { return false; };
            let matched = name == "valorant-win64-shipping.exe";
            self.identity = Some((hwnd.0 as usize, pid, matched));
            matched
        }
    }
}
