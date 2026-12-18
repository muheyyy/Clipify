use std::{
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{w, PCWSTR},
    Win32::{Foundation::*, Graphics::Gdi::*, Media::Audio::*, UI::WindowsAndMessaging::*},
};

fn wave(volume: u8) -> Vec<u8> {
    let mut wav=b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\0\0\0".to_vec();
    let env = |t: f64, attack: f64, end: f64, peak: f64| {
        if t < 0. || t >= end {
            return 0.;
        }
        let k = if t < attack {
            t / attack
        } else {
            (end - t) / (end - attack)
        };
        0.0001 * (peak / 0.0001).powf(k)
    };
    for n in 0..11520 {
        let t = n as f64 / 48000.;
        let tick = (std::f64::consts::TAU * 880. * t).sin().signum() * env(t, 0.004, 0.07, 0.06);
        let ping =
            (std::f64::consts::TAU * 1318.5 * (t - 0.05)).sin() * env(t - 0.05, 0.01, 0.17, 0.05);
        wav.extend((((tick + ping) * 32767. * volume.min(100) as f64 / 100.) as i16).to_le_bytes());
    }
    let size = wav.len() as u32;
    wav[4..8].copy_from_slice(&(size - 8).to_le_bytes());
    wav[40..44].copy_from_slice(&(size - 44).to_le_bytes());
    wav
}

static LATEST: AtomicUsize = AtomicUsize::new(0);
pub fn show(volume: u8, de: bool, preview: bool) {
    if volume > 0 {
        let _ = thread::Builder::new().spawn(move || {
            let bytes = wave(volume);
            // Synchronous playback keeps the buffer alive on this short-lived thread.
            unsafe {
                let _ = PlaySoundW(
                    PCWSTR(bytes.as_ptr().cast()),
                    None,
                    SND_MEMORY | SND_SYNC | SND_NODEFAULT,
                );
            }
        });
    }

    let text = match (de, preview) {
        (true, true) => "Tonvorschau",
        (false, true) => "Sound preview",
        (true, false) => "Clip gespeichert",
        _ => "Clip saved",
    };
    notify(text);
}

pub fn interrupted(de: bool) {
    notify(if de {
        "Aufnahme unterbrochen · Neustart…"
    } else {
        "Recording stopped · Restarting…"
    });
}

pub fn notify(text: &'static str) {
    let id = LATEST.fetch_add(1, Ordering::Relaxed) + 1;
    let _ = thread::Builder::new().spawn(move || unsafe {
        if let Err(e) = popup(text, id) {
            super::log(&format!("Save notification: {e}"));
        }
    });
}

unsafe fn popup(text: &str, id: usize) -> windows::core::Result<()> {
    let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    GetMonitorInfoW(monitor, &mut info).ok()?;
    let (width, height) = (if text.len() > 20 { 410 } else { 224 }, 60);
    const SS_BITMAP: u32 = 0x000e;
    let hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
        w!("STATIC"),
        None,
        WS_POPUP | WINDOW_STYLE(SS_BITMAP),
        info.rcWork.right - width - 24,
        info.rcWork.top + 24,
        width,
        height,
        None,
        None,
        None,
        None,
    )?;
    let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
    let screen = GetDC(None);
    let dc = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, width, height);
    ReleaseDC(None, screen);
    let old = SelectObject(dc, bmp);
    let bg = CreateSolidBrush(COLORREF(0x211916));
    FillRect(
        dc,
        &RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        },
        bg,
    );
    let _ = DeleteObject(bg);
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    for (x, color) in [(45, 0xfcc871), (34, 0xfee8c5)] {
        let b = CreateSolidBrush(COLORREF(color));
        let prev = SelectObject(dc, b);
        let _ = Polygon(
            dc,
            &[
                POINT { x: 20, y: 15 },
                POINT { x, y: 30 },
                POINT { x: 20, y: 45 },
            ],
        );
        SelectObject(dc, prev);
        let _ = DeleteObject(b);
    }
    SelectObject(dc, pen);
    let font = CreateFontW(-19, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI"));
    let prev = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(0xffffff));
    let _ = TextOutW(dc, 59, 17, &text.encode_utf16().collect::<Vec<_>>());
    SelectObject(dc, prev);
    let _ = DeleteObject(font);
    SelectObject(dc, old);
    let _ = DeleteDC(dc);
    SendMessageW(hwnd, STM_SETIMAGE, WPARAM(0), LPARAM(bmp.0 as _));
    let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, 26, 26);
    if SetWindowRgn(hwnd, region, false) == 0 {
        let _ = DeleteObject(region);
    }
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    let start = Instant::now();
    while LATEST.load(Ordering::Relaxed) == id {
        let t = start.elapsed().as_secs_f32();
        if t >= 1.55 {
            break;
        }
        let alpha = (t / 0.12).min(1.).min((1.55 - t) / 0.42);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (alpha * 255.) as u8, LWA_ALPHA);
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
        thread::sleep(Duration::from_millis(if t > 0.12 && t < 1.05 {
            65
        } else {
            16
        }));
    }
    let _ = DestroyWindow(hwnd);
    let _ = DeleteObject(bmp);
    Ok(())
}

#[test]
fn confirmation_volume() {
    let peak = |v| {
        wave(v)[44..]
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]).abs())
            .max()
            .unwrap()
    };
    assert_eq!(wave(100).len(), 44 + 11520 * 2);
    assert_eq!(peak(0), 0);
    assert!(peak(100) > 1800);
    assert!((peak(50) * 2 - peak(100)).abs() <= 1);
}
