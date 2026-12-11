//! One-shot PNG screenshot of the capture monitor (screenshot hotkey).
//!
//! Uses a plain GDI `BitBlt` of the monitor's desktop rectangle. That works
//! for windowed and borderless-fullscreen games (the common case today);
//! exclusive-fullscreen titles may come out black, same as most tools.

use std::path::{Path, PathBuf};

/// Captures monitor `index` (DXGI flat output order, same as the recorder)
/// and writes `Screenshot_YYYY-MM-DD_HH-MM-SS.png` into `dir`.
pub fn capture(index: u32, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = format!(
        "Screenshot_{}.png",
        chrono::Local::now().format("%Y-%m-%d_%H-%M-%S")
    );
    let path = dir.join(name);
    let (w, h, rgba) = grab(index)?;
    image::save_buffer(&path, &rgba, w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(all(windows, not(feature = "headless-sim")))]
fn monitor_rect(index: u32) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Graphics::Dxgi::*;
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let mut flat = 0u32;
        let mut ai = 0u32;
        let mut first = None;
        while let Ok(adapter) = factory.EnumAdapters1(ai) {
            let mut oi = 0u32;
            while let Ok(output) = adapter.EnumOutputs(oi) {
                if let Ok(d) = output.GetDesc() {
                    let r = d.DesktopCoordinates;
                    let rect = (r.left, r.top, r.right - r.left, r.bottom - r.top);
                    if first.is_none() {
                        first = Some(rect);
                    }
                    if flat == index {
                        return Some(rect);
                    }
                }
                flat += 1;
                oi += 1;
            }
            ai += 1;
        }
        first
    }
}

#[cfg(all(windows, not(feature = "headless-sim")))]
fn grab(index: u32) -> Result<(u32, u32, Vec<u8>), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::*;

    let (x, y, w, h) = monitor_rect(index).ok_or("no monitor found")?;
    if w <= 0 || h <= 0 {
        return Err("invalid monitor size".into());
    }
    let mut buf = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(HWND::default());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp);
        let blt = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = GetDIBits(
            mem,
            bmp,
            0,
            h as u32,
            Some(buf.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        );
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        ReleaseDC(HWND::default(), screen);
        blt.map_err(|e| format!("BitBlt: {e}"))?;
        if lines == 0 {
            return Err("GetDIBits failed".into());
        }
    }
    // BGRA -> RGBA, opaque.
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    Ok((w as u32, h as u32, buf))
}

#[cfg(any(not(windows), feature = "headless-sim"))]
fn grab(_index: u32) -> Result<(u32, u32, Vec<u8>), String> {
    let (w, h) = (320u32, 180u32);
    let mut buf = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            buf.extend_from_slice(&[(x * 255 / w) as u8, (y * 255 / h) as u8, 160, 255]);
        }
    }
    Ok((w, h, buf))
}
