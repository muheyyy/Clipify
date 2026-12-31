//! Dedicated SAR render endpoint -> one Media playback stream.
//! Chat, the microphone and the physical headset are never audio sources here.
use super::{echo, host::Controls, policy};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering::*},
        Arc,
    },
    time::{Duration, Instant},
};
use windows::Win32::{Media::Audio::*, System::Com::*};

#[derive(Default)]
pub struct Feed {
    pub enabled: AtomicBool,
    pub pid: AtomicU32,
    pub routed: AtomicU32,
    pub warning: Mutex<Option<&'static str>>,
    callbacks: AtomicU32,
    pub playing: AtomicBool,
    failed: AtomicBool,
    queue: Mutex<VecDeque<f32>>,
}
impl Feed {
    fn permit(&self, allow: bool) {
        if self.playing.swap(allow, AcqRel) && !allow {
            self.queue.lock().clear();
        }
    }
    pub fn push(&self, samples: &[f32]) {
        if !self.playing.load(Acquire) {
            return;
        }
        if let Some(mut q) = self.queue.try_lock() {
            if !self.playing.load(Acquire) {
                return;
            }
            if q.len() + samples.len() > 4800 {
                q.clear();
            }
            q.extend(samples);
        }
    }
    fn pull(&self, out: &mut [f32], width: usize) {
        self.callbacks.fetch_add(1, Relaxed);
        out.fill(0.);
        if let Some(mut q) = self.queue.try_lock() {
            if !self.playing.load(Acquire) {
                return;
            }
            for frame in out.chunks_exact_mut(width) {
                if q.len() < 2 {
                    break;
                }
                frame[0] = q.pop_front().unwrap();
                frame[1] = q.pop_front().unwrap();
            }
        }
    }
}

// Discord attachments can open Chat by themselves. Check Windows session
// metadata only, never audio samples, for a second sign of a call. Discord
// can use separate renderer processes for voice input and playback.
fn using_input(enumerator: &IMMDeviceEnumerator, client: &str) -> bool {
    unsafe {
        let Ok(endpoints) = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else {
            return false;
        };
        (0..endpoints.GetCount().unwrap_or_default()).any(|i| {
            let Ok(sessions) = endpoints
                .Item(i)
                .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
                .and_then(|manager| echo::sessions(&manager))
            else {
                return false;
            };
            sessions
                .iter()
                .any(|(pid, _)| echo::client(*pid).is_some_and(|c| c.owner == client))
        })
    }
}

#[derive(Default)]
struct CallCheck {
    last: Option<(u32, Instant, bool)>,
}
impl CallCheck {
    fn voice_pid(&mut self, now: Instant, pid: u32, probe: impl FnOnce() -> bool) -> u32 {
        if pid == 0 {
            self.last = None;
            return 0;
        }
        if let Some((old, checked, present)) = self.last {
            if old == pid && now.duration_since(checked) < Duration::from_millis(750) {
                return if present { pid } else { 0 };
            }
        }
        let present = probe();
        self.last = Some((pid, now, present));
        if present {
            pid
        } else {
            0
        }
    }
}

struct Devices {
    enumerator: IMMDeviceEnumerator,
    chat: IAudioSessionManager2,
    video: IAudioSessionManager2,
    media: String,
}
impl Devices {
    fn open() -> Result<Self, String> {
        let devices = super::list_audio_devices();
        let find = |slot| {
            let mut candidates = devices
                .iter()
                .filter(|d| policy::mixer_slot(d) == Some(slot));
            let d = candidates.next().ok_or("Waiting for Clipify devices")?;
            if candidates.next().is_some() {
                return Err("Ambiguous Clipify device");
            }
            Ok(d)
        };
        let e: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(|e| e.to_string())?;
        let manager = |slot| -> Result<_, String> {
            echo::manager(&e, &find(slot)?.id).map_err(|e| e.to_string())
        };
        Ok(Self {
            chat: manager(1)?,
            video: manager(4)?,
            media: find(2)?.name.clone(),
            enumerator: e,
        })
    }
    fn active(&self) -> Result<(u32, bool), String> {
        let chat = echo::sessions(&self.chat).map_err(|e| e.to_string())?;
        let mut ids = chat
            .iter()
            .map(|(pid, _)| *pid)
            .filter(|pid| echo::discord(*pid));
        let Some(pid) = ids.next() else {
            return Ok((0, false));
        };
        if ids.any(|id| id != pid) {
            return Err("Multiple Discord clients on Chat".into());
        }
        let video = echo::sessions(&self.video).map_err(|e| e.to_string())?;
        if !video.is_empty() && !only_discord(pid, video.iter().map(|(id, _)| *id)) {
            return Err("Unexpected app on Clipify Video".into());
        }
        Ok((pid, !video.is_empty()))
    }
}
fn only_discord(pid: u32, mut sessions: impl Iterator<Item = u32>) -> bool {
    pid != 0 && sessions.next() == Some(pid) && sessions.all(|id| id == pid)
}
fn stream(name: &str, ctl: &Arc<Controls>) -> Result<cpal::Stream, String> {
    let mut devices = cpal::default_host()
        .output_devices()
        .map_err(|e| e.to_string())?
        .filter(|d| d.name().ok().as_deref() == Some(name));
    let dev = devices.next().ok_or("Missing Media")?;
    if devices.next().is_some() {
        return Err("Ambiguous Media".into());
    }
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let width = cfg.channels() as usize;
    if !matches!(width, 2 | 6 | 8)
        || cfg.sample_rate().0 != 48000
        || cfg.sample_format() != cpal::SampleFormat::F32
    {
        return Err("Media must be 48 kHz stereo, 5.1 or 7.1".into());
    }
    let audio = ctl.clone();
    let err = ctl.clone();
    ctl.video.queue.lock().reserve(4800);
    let s = dev
        .build_output_stream(
            &cfg.into(),
            move |out: &mut [f32], _| audio.video.pull(out, width),
            move |_| err.video.failed.store(true, Release),
            None,
        )
        .map_err(|e| e.to_string())?;
    s.play().map_err(|e| e.to_string())?;
    Ok(s)
}
// Require stable Chat both before and after the Windows default changes.
// A Discord client using Default can move its call along with the video.
#[derive(Default)]
struct Link {
    candidate: u32,
    since: Option<Instant>,
    confirmed: Option<Instant>,
    lost: Option<(u32, Instant)>,
}
impl Link {
    fn observe(&mut self, now: Instant, pid: u32, routed: u32) -> (u32, bool) {
        if pid != self.candidate {
            if self.candidate != 0 && self.candidate == routed && pid == 0 {
                self.lost = Some((self.candidate, now));
            }
            self.candidate = pid;
            self.since = Some(now);
            self.confirmed = None;
        }
        if pid == 0
            || self.lost.is_some_and(|(old, time)| {
                old == pid && now.duration_since(time) < Duration::from_secs(15)
            })
        {
            self.confirmed = None;
            return (0, false);
        }
        if self
            .since
            .is_none_or(|t| now.duration_since(t) < Duration::from_millis(800))
        {
            return (0, false);
        }
        if pid != routed {
            self.confirmed = None;
            return (pid, false);
        }
        let start = *self.confirmed.get_or_insert(now);
        (pid, now.duration_since(start) >= Duration::from_millis(600))
    }
}
#[derive(Default)]
pub struct Relay {
    devices: Option<Devices>,
    output: Option<cpal::Stream>,
    retry: Option<Instant>,
    link: Link,
    call: CallCheck,
    last_callback: Option<(u32, Instant)>,
}
impl Relay {
    pub fn tick(&mut self, ctl: &Arc<Controls>) {
        let feed = &ctl.video;
        if !feed.enabled.load(Acquire) || ctl.voice.echo_status.load(Acquire) == 2 {
            *feed.warning.lock() = None;
            feed.permit(false);
            feed.pid.store(0, Release);
            *self = Self::default();
            return;
        }
        if self.retry.is_some_and(|t| t > Instant::now()) {
            return;
        }
        if let Err(e) = self.update(ctl) {
            feed.permit(false);
            feed.pid.store(0, Release);
            self.output = None;
            self.devices = None;
            self.link = Link::default();
            self.call = CallCheck::default();
            self.last_callback = None;
            *feed.warning.lock() = Some(match e.as_str() {
                "Multiple Discord clients on Chat" => {
                    "Multiple Discord clients on Chat. Relay paused."
                }
                "Unexpected app on Clipify Video" => {
                    "Another app is on Clipify Video. Relay paused."
                }
                _ => "Video relay unavailable. Retrying with normal Chat routing.",
            });
            self.retry = Some(Instant::now() + Duration::from_secs(3));
            log::warn!("Discord video relay: {e}");
        }
    }
    fn update(&mut self, ctl: &Arc<Controls>) -> Result<(), String> {
        if self.devices.is_none() {
            self.devices = Some(Devices::open()?);
        }
        let d = self.devices.as_ref().unwrap();
        let (pid, allowed) = d.active()?;
        let feed = &ctl.video;
        if feed.failed.swap(false, AcqRel) {
            return Err("Media stream disconnected".into());
        }
        *feed.warning.lock() = None;
        let now = Instant::now();
        let voice = self.call.voice_pid(now, pid, || {
            echo::client(pid).is_some_and(|client| using_input(&d.enumerator, &client.owner))
        });
        let (pid, confirmed) = self.link.observe(now, voice, feed.routed.load(Acquire));
        if pid == 0 {
            self.last_callback = None;
            feed.permit(false);
            feed.pid.store(0, Release);
            self.output = None;
            return Ok(());
        }
        if self.output.is_none() {
            self.output = Some(stream(&d.media, ctl)?);
        }
        let count = feed.callbacks.load(Acquire);
        match self.last_callback {
            Some((n, t)) if n == count && now.duration_since(t) > Duration::from_secs(2) => {
                return Err("Media callback stalled".into())
            }
            Some((n, _)) if n == count => {}
            _ => self.last_callback = Some((count, now)),
        }
        feed.pid.store(pid, Release);
        feed.permit(confirmed && allowed);
        Ok(())
    }
}
#[test]
fn video_excludes_missing_or_unrelated_sessions() {
    assert!(only_discord(7, [7].into_iter()));
    assert!(!only_discord(7, [].into_iter()));
    assert!(!only_discord(7, [7, 9].into_iter()));
    assert!(!only_discord(0, [0].into_iter()));
}
#[test]
fn video_queue_bounded_and_cleared_on_call_loss() {
    let f = Feed::default();
    f.permit(true);
    for _ in 0..50 {
        f.push(&[0.5; 480])
    }
    assert!(f.queue.lock().len() <= 4800);
    let mut out = [0.; 10];
    f.pull(&mut out, 2);
    assert_eq!(out, [0.5; 10]);
    f.permit(false);
    f.push(&[1.; 10]);
    f.permit(true);
    f.pull(&mut out, 2);
    assert_eq!(out, [0.; 10]);
}

#[test]
fn discord_requires_confirmed_chat_and_recovers_after_restart() {
    let mut link = Link::default();
    let start = Instant::now();
    let mut check = |ms, pid, ack| link.observe(start + Duration::from_millis(ms), pid, ack);
    assert_eq!(check(0, 12, 0), (0, false));
    assert_eq!(check(900, 12, 0), (12, false));
    assert_eq!(check(1000, 12, 12), (12, false));
    assert_eq!(check(1700, 12, 12), (12, true));
    assert_eq!(check(1800, 0, 12), (0, false));
    assert_eq!(check(2000, 12, 0), (0, false));
    assert_eq!(check(4000, 12, 0), (0, false));
    assert_eq!(check(4200, 13, 12), (0, false));
    assert_eq!(check(5100, 13, 12), (13, false));
    assert_eq!(check(5200, 13, 13), (13, false));
    assert_eq!(check(5900, 13, 13), (13, true));
    assert_eq!(check(6000, 13, 0), (13, false));
}

#[test]
fn stereo_relay_front_only_without_losing_frames() {
    for width in [6, 8] {
        let f = Feed::default();
        f.permit(true);
        f.push(&[0.1, 0.2, 0.3, 0.4]);
        let mut data = vec![1.; width * 2];
        f.pull(&mut data, width);
        assert_eq!(&data[..2], &[0.1, 0.2]);
        assert_eq!(&data[width..width + 2], &[0.3, 0.4]);
        for frame in data.chunks_exact(width) {
            assert!(frame[2..].iter().all(|v| *v == 0.));
        }
    }
}

#[test]
fn discord_playback_without_call_never_switches_after_cooldown() {
    let start = Instant::now();
    let mut call = CallCheck::default();
    let mut link = Link::default();
    let mut probes = 0;
    for step in 0..400 {
        let now = start + Duration::from_millis(step * 100);
        let voice = call.voice_pid(now, 12, || {
            probes += 1;
            false
        });
        assert_eq!(link.observe(now, voice, 0), (0, false));
    }
    assert!(probes <= 51);
    // A real call can start in the same process, then end during a video.
    let mut step = |ms, input, routed| {
        let now = start + Duration::from_millis(ms);
        let voice = call.voice_pid(now, 12, || input);
        link.observe(now, voice, routed)
    };
    assert_eq!(step(40000, true, 0), (0, false));
    assert_eq!(step(40900, true, 0), (12, false));
    assert_eq!(step(41000, true, 12), (12, false));
    assert_eq!(step(41700, true, 12), (12, true));
    assert_eq!(step(42600, false, 12), (0, false));
    assert_eq!(step(60900, false, 0), (0, false));
    assert_eq!(step(61900, false, 0), (0, false));
}
