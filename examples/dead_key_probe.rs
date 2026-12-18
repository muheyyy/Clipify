use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

struct Probe(bool);
impl eframe::App for Probe {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.0 {
            let RawWindowHandle::Win32(handle) = frame.window_handle().unwrap().as_raw() else {unreachable!()};
            for message in [WM_DEADCHAR, WM_SYSDEADCHAR] {
                unsafe { SendMessageW(HWND(handle.hwnd.get() as _), message, WPARAM(94), LPARAM(1)); }
            }
            self.0 = true;
            ctx.request_repaint();
        } else {
            eprintln!("Both orphaned dead keys handled");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
fn main() -> eframe::Result {
    eframe::run_native("Clipify keyboard test", eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([180.,80.]),
        ..Default::default()
    }, Box::new(|_|Ok(Box::new(Probe(false)))))
}
