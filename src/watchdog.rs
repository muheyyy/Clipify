use std::{
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

static ENABLED: AtomicBool = AtomicBool::new(false);
pub fn enable(on: bool) {
    ENABLED.store(on, Ordering::Release);
}

fn parent() -> Option<u32> {
    std::env::args_os().find_map(|s| s.to_str()?.strip_prefix("--watchdog-parent=")?.parse().ok())
}
pub fn restarted() -> bool {
    parent().is_some()
}

pub fn wait_for_parent() {
    use windows::Win32::{Foundation::CloseHandle, System::Threading::*};
    let Some(pid) = parent() else { return };
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, 10000);
            let _ = CloseHandle(handle);
        }
    }
}

struct Watch {
    last: Instant,
    since: Instant,
    packets: Option<u64>,
    retry: bool,
    healthy: Duration,
}

impl Watch {
    fn new(now: Instant, retry: bool) -> Self {
        Self {
            last: now,
            since: now,
            packets: None,
            retry,
            healthy: Duration::ZERO,
        }
    }
    fn poll(&mut self, now: Instant, sample: Option<u64>) -> bool {
        let elapsed = now - self.last;
        self.last = now;
        // Sleep/resume and privacy pauses get a fresh timeout.
        if elapsed > Duration::from_secs(5) || sample.is_none() || self.packets.is_none() {
            self.since = now;
            self.healthy = Duration::ZERO;
        } else if sample != self.packets {
            self.since = now;
            self.healthy += elapsed;
            if self.healthy >= Duration::from_secs(120) {
                self.retry = false;
            }
        } else {
            self.healthy = Duration::ZERO;
        }
        self.packets = sample;
        now - self.since >= Duration::from_secs(30)
    }
}

pub fn spawn(probe: impl Fn() -> (u64, bool) + Send + 'static) {
    std::thread::spawn(move || {
        let mut watch = Watch::new(Instant::now(), restarted());
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let (packets, paused) = probe();
            let active = ENABLED.load(Ordering::Acquire) && !paused;
            if !watch.poll(Instant::now(), active.then_some(packets)) {
                continue;
            }
            if !ENABLED.load(Ordering::Acquire) || probe() != (packets, false) {
                continue;
            }
            let mode = if watch.retry {
                "--safe-mode"
            } else {
                "--start-recording"
            };
            super::log(&format!(
                "watchdog: no video packets for 30s, restarting {mode}"
            ));
            let child = std::env::current_exe().and_then(|exe| {
                Command::new(exe)
                    .arg(format!("--watchdog-parent={}", std::process::id()))
                    .arg(mode)
                    .spawn()
            });
            match child {
                Err(e) => {
                    super::log(&format!("watchdog: restart failed: {e}"));
                    watch.since = Instant::now();
                }
                Ok(_) => {
                    // A driver may be blocked in teardown. Never join it here.
                    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
                    unsafe {
                        let _ = TerminateProcess(GetCurrentProcess(), 1);
                    }
                    std::process::exit(1);
                }
            }
        }
    });
}

#[test]
fn watchdog_stall_pause_sleep_and_restart_limit() {
    let t = Instant::now();
    let mut w = Watch::new(t, true);
    let at = |s| t + Duration::from_secs(s);
    for i in 0..60 {
        assert!(!w.poll(at(i), None));
    }
    for i in 60..90 {
        assert!(!w.poll(at(i), Some(1)));
    }
    assert!(!w.poll(at(500), Some(1)));
    for i in 501..530 {
        assert!(!w.poll(at(i), Some(1)));
    }
    assert!(w.poll(at(530), Some(1)) && w.retry);
    for i in 531..652 {
        assert!(!w.poll(at(i), Some(i)));
    }
    assert!(!w.retry);
}
