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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Sound {
    Classic,
    LevelUp,
    Notification07,
    Notification051,
    Notification017,
}

impl Sound {
    pub const ALL: [Self; 5] = [
        Self::Classic,
        Self::LevelUp,
        Self::Notification07,
        Self::Notification051,
        Self::Notification017,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Sage",
            Self::LevelUp => "Phoenix",
            Self::Notification07 => "Waylay",
            Self::Notification051 => "Jett",
            Self::Notification017 => "Tejo",
        }
    }
    fn render(self, volume: u8) -> Option<Vec<u8>> {
        let data: &'static [u8] = match self {
            Self::Classic => return Some(wave(volume)),
            Self::LevelUp => include_bytes!("../assets/sounds/level-up-289723.mp3"),
            Self::Notification07 => {
                include_bytes!("../assets/sounds/universfield-new-notification-07-210334.mp3")
            }
            Self::Notification051 => {
                include_bytes!("../assets/sounds/universfield-new-notification-051-494246.mp3")
            }
            Self::Notification017 => {
                include_bytes!("../assets/sounds/universfield-new-notification-017-352293.mp3")
            }
        };
        mp3_wave(data, volume)
    }
}

fn mp3_wave(data: &'static [u8], volume: u8) -> Option<Vec<u8>> {
    use rodio::Source;
    let decoder = rodio::Decoder::new_mp3(std::io::Cursor::new(data)).ok()?;
    let channels = decoder.channels();
    let rate = decoder.sample_rate();
    if !(1..=2).contains(&channels) || !(8000..=48000).contains(&rate) {
        return None;
    }
    let align = channels * 2;
    let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0".to_vec();
    bytes.extend(channels.to_le_bytes());
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * u32::from(align)).to_le_bytes());
    bytes.extend(align.to_le_bytes());
    bytes.extend(b"\x10\0data\0\0\0\0");
    let max_samples = rate as usize * channels as usize * 10;
    for sample in decoder.take(max_samples + 1) {
        let value = i32::from(sample) * i32::from(volume.min(100)) / 100;
        bytes.extend((value as i16).to_le_bytes());
    }
    let size = bytes.len() as u32;
    if size <= 44 || bytes.len() > 44 + max_samples * 2 {
        return None;
    }
    bytes[4..8].copy_from_slice(&(size - 8).to_le_bytes());
    bytes[40..44].copy_from_slice(&(size - 44).to_le_bytes());
    Some(bytes)
}

#[test]
fn five_clip_sounds() {
    assert_eq!(
        Sound::ALL.map(Sound::label),
        ["Sage", "Phoenix", "Waylay", "Jett", "Tejo"]
    );
    let mut unique = std::collections::HashSet::new();
    for sound in Sound::ALL {
        let full = sound.render(100).expect(sound.label());
        assert!(full[44..].iter().any(|b| *b != 0));
        let half = sound.render(50).unwrap();
        for (a, b) in full[44..].chunks_exact(2).zip(half[44..].chunks_exact(2)) {
            assert_eq!(
                i16::from_le_bytes([a[0], a[1]]) / 2,
                i16::from_le_bytes([b[0], b[1]])
            );
        }
        assert!(sound.render(0).unwrap()[44..].iter().all(|x| *x == 0));
        assert!(unique.insert(full));
    }
    assert_eq!(unique.len(), 5);
    assert!(mp3_wave(b"invalid", 100).is_none());
}

static LATEST: AtomicUsize = AtomicUsize::new(0);
pub fn show(volume: u8, de: bool, preview: bool, sound: Sound) {
    if volume > 0 {
        let _ = thread::Builder::new().spawn(move || {
            let bytes = sound.render(volume).unwrap_or_else(|| wave(volume));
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

// The toast also runs when the main window is hidden.
static APPEARANCE: parking_lot::Mutex<Option<super::themes::Appearance>> =
    parking_lot::Mutex::new(None);

pub(super) fn set_appearance(style: super::themes::Appearance) {
    *APPEARANCE.lock() = Some(style);
}

// Paint once per notification. The layered window handles the fade.
fn glass_pixels(style: super::themes::Appearance, width: i32, height: i32) -> Vec<u32> {
    use super::Color32;
    let (base, panel, _, _) = style.theme.palette();
    let [r, g, b] = style.accent;
    let tint = Color32::from_rgb(r, g, b);
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        let v = y as f32 / (height - 1) as f32;
        let row = panel
            .lerp_to_gamma(base, v * 0.48)
            .lerp_to_gamma(Color32::WHITE, 0.12 * (1. - v).powi(4));
        for x in 0..width {
            let dx = (x - 32) as f32;
            let dy = (y - height / 2) as f32;
            let halo = 0.26 / (1. + dx * dx / 1750. + dy * dy / 1050.);
            let mut color = row.lerp_to_gamma(tint, halo);
            let edge_x = (13 - x.min(width - 1 - x)).max(0) as f32;
            let edge_y = (13 - y.min(height - 1 - y)).max(0) as f32;
            if edge_x * edge_x + edge_y * edge_y > 144. {
                color = color
                    .lerp_to_gamma(tint, 0.43)
                    .lerp_to_gamma(Color32::WHITE, 0.24 * (1. - v));
            } else if (5..=7).contains(&x) && dy.abs() < 12. {
                color = tint;
            }
            pixels.push(u32::from_le_bytes([color.b(), color.g(), color.r(), 0]));
        }
    }
    pixels
}

#[test]
fn toast_follows_theme_and_accent() {
    let mut style = super::themes::Appearance::from_pref(&super::Pref::default());
    style.theme = super::themes::Theme::Slate;
    style.accent = [247, 136, 68];
    let dark = glass_pixels(style, 224, 60);
    assert_eq!(dark[30 * 224 + 6], 0xf78844);
    assert_ne!(dark[224 * 3 + 100], dark[224 * 56 + 100]);
    style.theme = super::themes::Theme::Light;
    assert_ne!(
        dark[224 * 30 + 100],
        glass_pixels(style, 224, 60)[224 * 30 + 100]
    );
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
    let style = (*APPEARANCE.lock())
        .unwrap_or_else(|| super::themes::Appearance::from_pref(&super::Pref::default()));
    let pixels = glass_pixels(style, width, height);
    let bitmap_info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    SetDIBitsToDevice(
        dc,
        0,
        0,
        width as _,
        height as _,
        0,
        0,
        0,
        height as _,
        pixels.as_ptr().cast(),
        &bitmap_info,
        DIB_RGB_COLORS,
    );
    // Shared resource 1 contains the same 32px artwork used by the tray.
    if let Ok(icon) = LoadIconW(
        windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default(),
        PCWSTR(1usize as _),
    ) {
        let _ = DrawIconEx(dc, 16, 14, icon, 32, 32, 0, None, DI_NORMAL);
    }
    let font = CreateFontW(-19, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI"));
    let prev = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(
        dc,
        COLORREF(if style.theme == super::themes::Theme::Light {
            0x302117
        } else {
            0xffffff
        }),
    );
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
