use super::Job;
use std::{
    sync::{atomic::AtomicBool, mpsc::*},
    time::{Duration, Instant},
};
pub static PAUSED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Detector {
    controller: Option<Instant>,
    playing: Option<Instant>,
    #[cfg(windows)]
    media: Option<windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager>,
}
impl Detector {
    fn decide(
        &mut self,
        now: Instant,
        limit: Duration,
        input: Duration,
        controller: bool,
        playing: bool,
        locked: bool,
    ) -> bool {
        if controller {
            self.controller = Some(now);
        }
        if playing {
            self.playing = Some(now);
        }
        locked
            || (input >= limit
                && !self
                    .controller
                    .is_some_and(|t| now.duration_since(t) < limit)
                && !self
                    .playing
                    .is_some_and(|t| now.duration_since(t) < Duration::from_secs(60)))
    }
    #[cfg(not(windows))]
    fn poll(&mut self, _: u16) -> bool {
        false
    }
}
pub fn monitor(jobs: Sender<Job>, mut cfg: Option<u16>) -> Sender<Option<u16>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        #[cfg(windows)]
        let initialized = unsafe {
            windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
            )
        }
        .is_ok();
        let mut detector = Detector::default();
        let mut paused = false;
        loop {
            let next = cfg.is_some_and(|m| detector.poll(m));
            if next != paused {
                if jobs.send(Job::Idle(next)).is_err() {
                    break;
                }
                paused = next;
            }
            match rx.recv_timeout(Duration::from_secs(if cfg.is_some() { 1 } else { 3600 })) {
                Ok(v) => {
                    cfg = v;
                    detector = Detector::default();
                }
                Err(RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        drop(detector);
        #[cfg(windows)]
        if initialized {
            unsafe { windows::Win32::System::WinRT::RoUninitialize() }
        }
    });
    tx
}
#[cfg(windows)]
mod sensors {
    use super::*;
    use windows::{
        core::{Result, PWSTR},
        Media::Control::{
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        Win32::{
            Foundation::RECT,
            Graphics::Gdi::*,
            Media::Audio::{Endpoints::IAudioMeterInformation, *},
            System::{Com::*, RemoteDesktop::*, SystemInformation::GetTickCount64},
            UI::{
                Input::{KeyboardAndMouse::*, XboxController::*},
                WindowsAndMessaging::*,
            },
        },
    };
    fn locked() -> bool {
        unsafe {
            let mut p = PWSTR::null();
            let mut size = 0;
            if WTSQuerySessionInformationW(
                WTS_CURRENT_SERVER_HANDLE,
                WTS_CURRENT_SESSION,
                WTSSessionInfoEx,
                &mut p,
                &mut size,
            )
            .is_err()
                || p.is_null()
            {
                return false;
            }
            let value = (size as usize) >= size_of::<WTSINFOEXW>() && {
                let i = &*p.0.cast::<WTSINFOEXW>();
                i.Level == 1 && i.Data.WTSInfoExLevel1.SessionFlags == 0
            };
            WTSFreeMemory(p.0.cast());
            value
        }
    }
    fn input() -> Option<Duration> {
        unsafe {
            let mut li = LASTINPUTINFO {
                cbSize: size_of::<LASTINPUTINFO>() as u32,
                ..Default::default()
            };
            if !GetLastInputInfo(&mut li).as_bool() {
                return None;
            }
            let elapsed = (GetTickCount64() as u32).wrapping_sub(li.dwTime);
            Some(Duration::from_millis(elapsed as u64))
        }
    }
    fn controller() -> bool {
        (0..4).any(|i| unsafe {
            let mut s = XINPUT_STATE::default();
            if XInputGetState(i, &mut s) != 0 {
                return false;
            }
            let g = s.Gamepad;
            g.wButtons.0 != 0
                || g.bLeftTrigger > 30
                || g.bRightTrigger > 30
                || [g.sThumbLX, g.sThumbLY, g.sThumbRX, g.sThumbRY]
                    .iter()
                    .any(|a| a.unsigned_abs() > 9000)
        })
    }
    fn fullscreen() -> bool {
        unsafe {
            let h = GetForegroundWindow();
            if h == GetShellWindow() || h == GetDesktopWindow() {
                return false;
            }
            let mut name = [0u16; 128];
            let n = GetClassNameW(h, &mut name);
            if matches!(
                String::from_utf16_lossy(&name[..n as usize]).as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd"
            ) {
                return false;
            }
            let mut r = RECT::default();
            let mut m = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetWindowRect(h, &mut r).is_ok()
                && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONULL), &mut m).as_bool()
                && r.left <= m.rcMonitor.left
                && r.top <= m.rcMonitor.top
                && r.right >= m.rcMonitor.right
                && r.bottom >= m.rcMonitor.bottom
        }
    }
    fn audio() -> Result<bool> {
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let devices = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..devices.GetCount()? {
                if let Ok(meter) = devices
                    .Item(i)
                    .and_then(|d| d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None))
                {
                    if meter.GetPeakValue().unwrap_or_default() > 0.001 {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        }
    }
    impl Detector {
        fn media(&mut self) -> Result<bool> {
            if self.media.is_none() {
                self.media = Some(Manager::RequestAsync()?.get()?);
            }
            let sessions = self.media.as_ref().unwrap().GetSessions()?;
            Ok((0..sessions.Size()?).any(|i| {
                sessions
                    .GetAt(i)
                    .and_then(|s| s.GetPlaybackInfo()?.PlaybackStatus())
                    .ok()
                    == Some(Status::Playing)
            }))
        }
        pub(super) fn poll(&mut self, m: u16) -> bool {
            if locked() {
                return true;
            }
            let Some(elapsed) = input() else { return false };
            let limit = Duration::from_secs(m.clamp(1, 1440) as u64 * 60);
            let pad = controller();
            let playing = elapsed + Duration::from_secs(60) >= limit
                && (fullscreen()
                    || self.media().unwrap_or_else(|_| {
                        self.media = None;
                        false
                    })
                    || audio().unwrap_or(false));
            self.decide(Instant::now(), limit, elapsed, pad, playing, false)
        }
    }
    #[test]
    #[ignore]
    fn live_sensors() {
        unsafe {
            use windows::Win32::System::WinRT::*;
            RoInitialize(RO_INIT_MULTITHREADED).unwrap();
            println!(
                "input {:?} lock {} controller {} fullscreen {} media {:?} audio {:?}",
                input(),
                locked(),
                controller(),
                fullscreen(),
                Detector::default().media(),
                audio()
            );
            assert!(input().is_some());
            RoUninitialize();
        }
    }
}
#[test]
fn smart_idle() {
    let mut d = Detector::default();
    let t = Instant::now();
    let l = Duration::from_secs(1800);
    assert!(!d.decide(t, l, l - Duration::from_secs(1), false, false, false));
    assert!(d.decide(t, l, l, false, false, false));
    assert!(!d.decide(t, l, l, false, true, false));
    assert!(!d.decide(t + Duration::from_secs(59), l, l, false, false, false));
    assert!(d.decide(t + Duration::from_secs(60), l, l, false, false, false));
    assert!(!d.decide(t + l, l, l, true, false, false));
    assert!(!d.decide(t + l + Duration::from_secs(90), l, l, false, false, false));
    assert!(d.decide(t + l, l, l, true, true, true));
    assert!(!d.decide(t + l, l, Duration::ZERO, false, false, false));
}
