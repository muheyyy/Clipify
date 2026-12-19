use clipify_native::media::recorder::*;
use std::time::{Duration, Instant};

struct Trace;
impl log::Log for Trace {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        eprintln!("{}", r.args());
    }
    fn flush(&self) {}
}
#[link(name = "kernel32")]
extern "system" {
    fn AddVectoredExceptionHandler(
        first: u32,
        callback: unsafe extern "system" fn(*const *const u32) -> i32,
    ) -> usize;
    fn RtlCaptureStackBackTrace(skip: u32, count: u32, stack: *mut usize, hash: *mut u32) -> u16;
}
unsafe extern "system" fn trace(info: *const *const u32) -> i32 {
    if **info == 0xc0000005 {
        use windows::Win32::System::LibraryLoader::*;
        let mut frames = [0usize; 20];
        let n = RtlCaptureStackBackTrace(0, 20, frames.as_mut_ptr(), std::ptr::null_mut());
        for ip in &frames[..n as usize] {
            let mut module = Default::default();
            let mut name = [0u16; 512];
            if GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                windows::core::PCWSTR(*ip as _),
                &mut module,
            )
            .is_ok()
            {
                let len = GetModuleFileNameW(module, &mut name);
                eprintln!(
                    "fault {}+{:x}",
                    String::from_utf16_lossy(&name[..len as usize])
                        .rsplit('\\')
                        .next()
                        .unwrap(),
                    ip - module.0 as usize
                );
            } else {
                eprintln!("fault unmapped {ip:x}");
            }
        }
    }
    0
}
fn main() {
    unsafe {
        AddVectoredExceptionHandler(1, trace);
    }
    log::set_logger(&Trace).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let m = enumerate_monitors().into_iter().next().unwrap();
    for duplicate in [false, true] {
        let engine = CaptureEngine::new();
        let mut cfg = RecorderConfig::default();
        cfg.audio_tracks.clear();
        cfg.display_name = Some(m.name.clone());
        cfg.monitor_index = u32::MAX; // simulate a stale index after a display reorder
        cfg.prefer_duplication = duplicate;
        cfg.height = 1080;
        cfg.target_fps = 60;
        cfg.output_dir = std::env::temp_dir();
        engine.start(cfg).unwrap();
        for expected in 0..=6 {
            if expected > 0 {
                for _ in 0..3 {
                    display_changed();
                    std::thread::sleep(Duration::from_millis(55));
                }
            }
            let deadline = Instant::now() + Duration::from_secs(12);
            loop {
                let s = engine.stats();
                if s.device_resets == expected && s.buffered_seconds >= 1.0 && s.ring_frames > 0 {
                    println!(
                        "duplication={duplicate} resets={expected} frames={} {}x{}",
                        s.ring_frames, s.width, s.height
                    );
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "resets={} frames={} error={:?}",
                    s.device_resets,
                    s.ring_frames,
                    s.last_error
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        engine.stop();
    }
}
