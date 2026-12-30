use super::{Context, Event};
use std::sync::mpsc::*;
use windows::{
    core::*,
    Win32::UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
const TRAY: u32 = WM_APP + 10;
const READD: u32 = WM_APP + 11;
const SHOW: u32 = WM_APP + 12;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const MENU: u32 = WM_APP + 13;
#[cfg(test)]
const OWNER: PCWSTR = w!("Clipify.Native.Tray.Test");
#[cfg(not(test))]
const OWNER: PCWSTR = w!("Clipify.Native.Tray.030");

// Called from a foreground Mixer click. Let the recorder restore itself
// even when its only visible entry is the tray icon.
pub fn back_to_clipify() -> std::result::Result<(), String> {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("STATIC"), OWNER) {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                let _ = AllowSetForegroundWindow(pid);
            }
            return PostMessageW(hwnd, SHOW, WPARAM(0), LPARAM(0)).map_err(|e| e.to_string());
        }
    }
    let mut exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if exe.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("clipify-mixer-preview")) {
        exe.set_file_name("clipify-native.exe");
    }
    std::process::Command::new(exe).spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn existing() -> bool {
    unsafe {
        if let Ok(h) = FindWindowW(w!("STATIC"), OWNER) {
            return PostMessageW(h, SHOW, WPARAM(0), LPARAM(0)).is_ok();
        }
        false
    }
}

unsafe extern "system" fn explorer(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    created: usize,
) -> LRESULT {
    // Explorer can send callbacks directly to the window procedure. Only
    // handling queued messages in GetMessage misses those clicks.
    if msg == WM_DISPLAYCHANGE {
        clipify_native::media::recorder::display_changed();
    }
    if msg == TRAY {
        let event = l.0 as u32 & 0xffff;
        let action = match event {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK | NIN_SELECT | NIN_KEYSELECT => SHOW,
            WM_RBUTTONUP | WM_CONTEXTMENU => MENU,
            _ => return LRESULT(0),
        };
        let _ = PostMessageW(h, action, WPARAM(0), LPARAM(0));
        return LRESULT(0);
    }
    if msg != 0 && msg as usize == created {
        let _ = PostMessageW(h, READD, WPARAM(0), LPARAM(0));
    }
    DefSubclassProc(h, msg, w, l)
}

#[cfg(not(test))]
const MIXER_OWNER: PCWSTR = w!("Clipify.StreamMix.Tray");
#[cfg(test)]
const MIXER_OWNER: PCWSTR = w!("Clipify.StreamMix.Tray.Test");
const UPDATE_QUIT:u32=WM_APP+14;

pub fn mixer_pid() -> Option<u32> {
    unsafe {
        let hwnd = FindWindowW(w!("STATIC"), MIXER_OWNER).ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

#[test]
fn mixer_update_shutdown(){
    use std::{process::Command,time::Duration};
    if std::env::var_os("CLIPIFY_TEST_UPDATE_TRAY").is_some(){
        let (tx,rx)=channel();
        let _tray=mixer_tray(tx,Context::default(),0);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(8)),Ok(Event::Tray(4))));
        return;
    }
    let mut child=Command::new(std::env::current_exe().unwrap())
        .args(["--exact","shell::mixer_update_shutdown"])
        .env("CLIPIFY_TEST_UPDATE_TRAY","yes").spawn().unwrap();
    for _ in 0..100{
        if unsafe{FindWindowW(w!("STATIC"),MIXER_OWNER)}.is_ok(){break;}
        std::thread::sleep(Duration::from_millis(40));
    }
    let stopped=stop_mixer_for_update();
    assert!(child.wait().unwrap().success());
    assert_eq!(stopped,Ok(true));
    assert_eq!(stop_mixer_for_update(),Ok(false));
    let mut replacement = Command::new(std::env::current_exe().unwrap());
    replacement.args(["--exact","shell::mixer_update_shutdown"])
        .env("CLIPIFY_TEST_UPDATE_TRAY","yes");
    let new_pid = super::updates::start_mixer_and_wait(&mut replacement).unwrap();
    assert_eq!(mixer_pid(), Some(new_pid));
    assert_eq!(stop_mixer_for_update(), Ok(true));
}

pub fn stop_mixer_for_update() -> std::result::Result<bool,String> {
    use windows::Win32::{Foundation::{CloseHandle,WAIT_OBJECT_0},System::Threading::*};
    unsafe{
        let Ok(hwnd)=FindWindowW(w!("STATIC"),MIXER_OWNER) else {return Ok(false)};
        let mut pid=0;
        GetWindowThreadProcessId(hwnd,Some(&mut pid));
        let handle=OpenProcess(PROCESS_SYNCHRONIZE,false,pid).map_err(|e|format!("Cannot wait for Mixer: {e}"))?;
        let sent=PostMessageW(hwnd,UPDATE_QUIT,WPARAM(0),LPARAM(0)).is_ok();
        let stopped=sent && WaitForSingleObject(handle,15000)==WAIT_OBJECT_0;
        let _=CloseHandle(handle);
        if stopped {Ok(true)}else{Err("Mixer did not exit. Update stopped.".into())}
    }
}
const MIXER_ICON:usize=2;
// winit sets ICON_SMALL for the title bar. Explorer requests ICON_BIG separately.
pub fn mixer_taskbar_icon(main:isize) {
    unsafe {
        let Ok(module)=windows::Win32::System::LibraryLoader::GetModuleHandleW(None) else{return};
        // LR_SHARED keeps the resource alive for the lifetime of the window.
        match LoadImageW(module,PCWSTR(MIXER_ICON as _),IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),GetSystemMetrics(SM_CYICON),LR_SHARED) {
            Ok(icon)=>{
                let hwnd=HWND(main as _);
                let _=SendMessageW(hwnd,WM_SETICON,WPARAM(ICON_BIG as usize),LPARAM(icon.0 as isize));
            }
            Err(e)=>super::log(&format!("Mixer taskbar icon: {e}")),
        }
    }
}
pub fn show_mixer(setup:bool) -> bool {
    unsafe { FindWindowW(w!("STATIC"), MIXER_OWNER).is_ok_and(|h| PostMessageW(h,SHOW,WPARAM(setup as usize),LPARAM(0)).is_ok()) }
}
unsafe fn menu(h: HWND, de: bool, mixer:bool) -> Result<i32> {
    let m = CreatePopupMenu()?;
    let result = (|| {
        if mixer {
            AppendMenuW(m, MF_STRING,1,w!("Open Clipify Mixer"))?;
            SetMenuDefaultItem(m,1,0)?;
            AppendMenuW(m,MF_SEPARATOR,0,None)?;
            AppendMenuW(m,MF_STRING,4,w!("Quit Mixer and restore routes"))?;
        }else{
        AppendMenuW(
            m,
            MF_STRING,
            1,
            if de {
                w!("Clipify öffnen")
            } else {
                w!("Open Clipify")
            },
        )?;
        SetMenuDefaultItem(m, 1, 0)?;
        AppendMenuW(
            m,
            MF_STRING,
            2,
            if de {
                w!("&Einstellungen")
            } else {
                w!("&Settings")
            },
        )?;
        AppendMenuW(
            m,
            MF_STRING,
            3,
            if de {
                w!("Clip speichern")
            } else {
                w!("Save clip")
            },
        )?;
        AppendMenuW(m, MF_SEPARATOR, 0, None)?;
        AppendMenuW(
            m,
            MF_STRING,
            4,
            if de {
                w!("&Beenden")
            } else {
                w!("&Quit Clipify")
            },
        )?;
        }
        let mut p = Default::default();
        GetCursorPos(&mut p)?;
        let _ = SetForegroundWindow(h);
        let choice = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            p.x,
            p.y,
            0,
            h,
            None,
        )
        .0;
        let _ = PostMessageW(h, WM_NULL, WPARAM(0), LPARAM(0));

        Ok(choice)
    })();
    let _ = DestroyMenu(m);
    result
}

use std::sync::{
    atomic::{AtomicIsize, Ordering},
    Arc,
};
pub struct Tray {
    tx: Sender<(u32, bool, bool)>,
    owner: Arc<AtomicIsize>,
}
impl Tray {
    pub fn send(
        &self,
        config: (u32, bool, bool),
    ) -> std::result::Result<(), SendError<(u32, bool, bool)>> {
        self.tx.send(config)
    }
    pub fn available(&self) -> bool {
        self.owner.load(Ordering::Acquire) != 0
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        let raw = self.owner.swap(0, Ordering::AcqRel);
        if raw != 0 {
            let icon = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as _,
                hWnd: HWND(raw as _),
                uID: 1,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &icon);
            }
        }
    }
}

pub fn start(out: Sender<Event>, ctx: Context, jobs: Sender<super::Job>, main: isize) -> Tray {
    start_tray(out,ctx,Some(jobs),main)
}
pub fn mixer_tray(out:Sender<Event>,ctx:Context,main:isize)->Tray{
    start_tray(out,ctx,None,main)
}
fn start_tray(out: Sender<Event>, ctx: Context, jobs: Option<Sender<super::Job>>, main: isize) -> Tray {
    let mixer=jobs.is_none();
    let (tx, rx) = channel::<(u32, bool, bool)>();
    let tray = Tray {
        tx,
        owner: Arc::new(AtomicIsize::new(0)),
    };
    let owner = tray.owner.clone();
    std::thread::spawn(move || unsafe {
        let Ok(h) = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            if mixer{MIXER_OWNER}else{OWNER},
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        ) else {
            return;
        };
        let mut icon = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as _,
            hWnd: h,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: LoadIconW(
                windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default(),
                PCWSTR((if mixer{MIXER_ICON}else{1usize}) as _),
            )
            .unwrap_or_default(),
            ..Default::default()
        };
        let tip=if mixer{"Clipify Mixer"}else{"Clipify"};
        for (i, v) in tip.encode_utf16().enumerate() {
            icon.szTip[i] = v;
        }
        let created = RegisterWindowMessageW(w!("TaskbarCreated"));
        let hooked = SetWindowSubclass(h, Some(explorer), 1, created as usize).as_bool();
        let mut registered = Shell_NotifyIconW(NIM_ADD, &icon).as_bool();
        if registered {
            owner.store(h.0 as _, Ordering::Release);
        }
        let mut retry = std::time::Instant::now();
        let mut de = false;
        SetTimer(h, 1, 300, None);
        let mut group = false;
        let mut active = 0;
        let mut id = 1;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match rx.try_recv() {
                Ok((key, g, language)) => {
                    de = language;
                    group = g;
                    if active != key {
                        let next = 3 - id;
                        if RegisterHotKey(
                            h,
                            next,
                            HOT_KEY_MODIFIERS((key >> 8) & 15) | MOD_NOREPEAT,
                            key & 255,
                        )
                        .is_ok()
                        {
                            if active != 0 {
                                let _ = UnregisterHotKey(h, id);
                            }
                            id = next;
                            active = key;
                        } else {
                            let _ = out.send(Event::Conflict(key, active));
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => break,
                _ => {}
            }
            if registered && retry.elapsed().as_secs() >= 10 {
                registered = Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool();
                if registered {
                    retry = std::time::Instant::now();
                }
            }
            if msg.message == READD || (!registered && retry.elapsed().as_secs() >= 3) {
                registered = Shell_NotifyIconW(NIM_ADD, &icon).as_bool()
                    || Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool();
                owner.store(if registered { h.0 as isize } else { 0 }, Ordering::Release);
                retry = std::time::Instant::now();
            }
            let action = match msg.message {
                UPDATE_QUIT if mixer => 4,
                WM_HOTKEY if msg.wParam.0 == id as usize => 3,
                SHOW if mixer && msg.wParam.0==1 => 5,
                SHOW => 1,
                MENU => menu(h, de,mixer).unwrap_or_default(),
                TRAY if !hooked => match msg.lParam.0 as u32 & 0xffff {
                    WM_LBUTTONUP => 1,
                    WM_RBUTTONUP | WM_CONTEXTMENU => menu(h, de,mixer).unwrap_or_default(),
                    _ => 0,
                },
                _ => 0,
            };
            match action {
                1 | 2 | 4 | 5 => {
                    let _ = out.send(Event::Tray(action));
                    let window = HWND(main as _);
                    let _ = ShowWindowAsync(
                        window,
                        if IsIconic(window).as_bool() {
                            SW_RESTORE
                        } else {
                            SW_SHOW
                        },
                    );
                    ctx.request_repaint();
                }
                3 => {
                    if let Some(jobs)=&jobs{let _ = jobs.send(super::Job::Save(super::foreground::activity(), group));}
                    ctx.request_repaint();
                }
                _ => {}
            }
            DispatchMessageW(&msg);
        }
        owner.store(0, Ordering::Release);
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon);
        if active != 0 {
            let _ = UnregisterHotKey(h, id);
        }
        let _ = DestroyWindow(h);
    });
    tray
}

use std::cell::Cell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
thread_local! {static PICK:Cell<Option<u32>>=const{Cell::new(None)};}
pub fn shortcut(key: u32) -> String {
    let mut parts = Vec::new();
    for (flag, name) in [(2, "Ctrl"), (1, "Alt"), (4, "Shift"), (8, "Win")] {
        if key >> 8 & flag != 0 {
            parts.push(name.to_string())
        }
    }
    let vk = key & 255;
    let mut buf = [0u16; 64];
    let scan = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX) };
    let n = unsafe {
        GetKeyNameTextW(
            (((scan & 255) << 16) | if scan > 255 { 1 << 24 } else { 0 }) as i32,
            &mut buf,
        )
    };
    parts.push(if (112..=135).contains(&vk) {
        format!("F{}", vk - 111)
    } else if n > 0 {
        String::from_utf16_lossy(&buf[..n as usize])
    } else {
        format!("VK {vk}")
    });
    parts.join(" + ")
}
unsafe extern "system" fn capture(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_KILLFOCUS || msg == WM_NCDESTROY {
        PICK.set(None);
        let _ = RemoveWindowSubclass(h, Some(capture), id);
    }
    if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let vk = w.0 as u32;
        if matches!(vk,16..=18|91|92|160..=165) || l.0 & (1 << 30) != 0 {
            return LRESULT(0);
        }
        let mut code = vk;
        for (key, mask) in [(17, 2), (18, 1), (16, 4), (91, 8), (92, 8)] {
            if GetKeyState(key) < 0 {
                code |= mask << 8;
            }
        }
        PICK.set(if code == 27 {
            None
        } else {
            Some(if code <= 12 { code | 0x10000 } else { code })
        });
        let _ = RemoveWindowSubclass(h, Some(capture), id);
        return LRESULT(0);
    }
    DefSubclassProc(h, msg, w, l)
}
pub fn picking() -> bool {
    PICK.get() == Some(0)
}
pub fn take_key() -> Option<u32> {
    let k = PICK.get().filter(|v| *v != 0);
    if k.is_some() {
        PICK.set(None)
    }
    k
}
pub fn listen(on: bool) {
    unsafe {
        let h = GetActiveWindow();
        if on && !h.is_invalid() && SetWindowSubclass(h, Some(capture), 77, 0).as_bool() {
            PICK.set(Some(0));
        } else {
            PICK.set(None);
            let _ = RemoveWindowSubclass(h, Some(capture), 77);
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "Uses a local Windows message window and briefly registers a test shortcut"]
fn shortcut_rebind() {
    unsafe {
        let h = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("Clipify shortcut test"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert!(SetWindowSubclass(h, Some(capture), 77, 0).as_bool());
        PICK.set(Some(0));
        SendMessageW(h, WM_KEYDOWN, WPARAM(0x4b), LPARAM(0));
        assert_eq!(take_key().unwrap() & 255, 0x4b);
        assert_eq!(shortcut(0x677), "Ctrl + Shift + F8");
        let mods = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
        RegisterHotKey(h, 1, mods, 0x86).unwrap();
        assert!(RegisterHotKey(h, 2, mods, 0x86).is_err());
        UnregisterHotKey(h, 1).unwrap();
        DestroyWindow(h).unwrap();
    }
}

pub fn theme_caption(frame: &eframe::Frame, theme: super::themes::Theme) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Graphics::Dwm::*;
    let Ok(handle) = frame.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return false;
    };
    let h = HWND(raw.hwnd.get() as _);
    let light = theme == super::themes::Theme::Light;
    let [r, g, b, _] = theme.bar().to_array();
    for (attr, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!light)),
        (DWMWA_CAPTION_COLOR, u32::from_le_bytes([r, g, b, 0])),
        (DWMWA_TEXT_COLOR, if light { 0x151515 } else { 0xffffff }),
        (DWMWA_BORDER_COLOR, if light { 0xdedede } else { 0x181818 }),
    ] {
        if let Err(err) =
            unsafe { DwmSetWindowAttribute(h, attr, (&value as *const u32).cast(), 4) }
        {
            super::log(&format!("Title bar attribute {}: {err}", attr.0));
        }
    }
    true
}

#[cfg(test)]
#[test]
#[ignore = "Creates an isolated tray icon and hidden test window"]
fn tray_restore() {
    use std::time::Duration;
    unsafe {
        let target = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Clipify restore fixture"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let (out, rx) = channel();
        let (jobs, _) = channel();
        let tray = start(out, Context::default(), jobs, target.0 as _);
        for _ in 0..60 {
            if tray.available() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let h = FindWindowW(w!("STATIC"), OWNER).unwrap();
        for event in [WM_LBUTTONUP, NIN_KEYSELECT, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
            let _ = ShowWindow(target, SW_HIDE);
            if event == NIN_KEYSELECT {
                PostMessageW(h, TRAY, WPARAM(1), LPARAM(event as _)).unwrap();
            } else {
                SendMessageW(h, TRAY, WPARAM(1), LPARAM(event as _));
            }
            assert!(matches!(
                rx.recv_timeout(Duration::from_secs(2)),
                Ok(Event::Tray(1))
            ));
            for _ in 0..50 {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                if IsWindowVisible(target).as_bool() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(IsWindowVisible(target).as_bool());
        }
        drop(tray);
        DestroyWindow(target).unwrap();
    }
}
