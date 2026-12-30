use super::*;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32};
const N: usize = 480;
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub(super) layout: super::layout::Layout,
    pub discord_video: bool,
    pub echo_guard: bool,
    pub playback_defaults: bool,
    pub recover_steam: bool,
    pub input: String,
    pub output: String,
    pub denoise: bool,
    pub gate: bool,
    pub threshold: i32,
    pub compress: bool,
    pub gain: i32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            layout: Default::default(),
            input: String::new(),
            output: String::new(),
            echo_guard: true,
            playback_defaults: true,
            recover_steam: true,
            discord_video: true,
            denoise: true,
            gate: true,
            threshold: -52,
            compress: true,
            gain: 0,
        }
    }
}
#[derive(Default)]
pub struct Voice {
    pub echo_status: AtomicU32,
    pub settings: Mutex<Settings>,
    pub mute: AtomicBool,
    pub connected: AtomicBool,
    pub signal: AtomicU32,
    pub raw: AtomicU32,
    pub test: AtomicU32,
    pub error: Mutex<String>,
    pub samples: Mutex<VecDeque<f32>>,
}
pub fn level(samples: &[f32]) -> u32 {
    (samples.iter().fold(0f32, |a, x| a.max(x.abs())) * 10000.).round() as u32
}
struct Processor {
    neural: Box<nnnoiseless::DenoiseState<'static>>,
    frame: [f32; N],
    n: usize,
    hold: u8,
    gate: f32,
    reduction: f32,
}
impl Default for Processor {
    fn default() -> Self {
        Self {
            neural: nnnoiseless::DenoiseState::new(),
            frame: [0.; N],
            n: 0,
            hold: 0,
            gate: 0.,
            reduction: 1.,
        }
    }
}
impl Processor {
    fn process(&mut self, cfg: &Settings) -> [f32; N] {
        let mut out = [0.; N];
        if cfg.denoise {
            for x in &mut self.frame {
                *x *= 32767.;
            }
            self.neural.process_frame(&mut out, &self.frame);
            for x in &mut out {
                *x /= 32767.;
            }
        } else {
            out = self.frame;
        }
        let gain = 10f32.powf(cfg.gain.clamp(-24, 24) as f32 / 20.);
        let peak = out.iter().fold(0f32, |a, x| a.max(x.abs())) * gain;
        if !cfg.gate || peak > 10f32.powf(cfg.threshold.clamp(-80, -10) as f32 / 20.) {
            self.hold = 16;
        } else {
            self.hold = self.hold.saturating_sub(1);
        }
        let target = if self.hold > 0 { 1. } else { 0. };
        let comp = if cfg.compress && peak > 0.25 {
            (0.25 / peak).powf(0.75)
        } else {
            1.
        };
        for x in &mut out {
            self.gate += (target - self.gate) * if target > self.gate { 0.025 } else { 0.001 };
            self.reduction +=
                (comp - self.reduction) * if comp < self.reduction { 0.02 } else { 0.00025 };
            *x = (*x * gain * self.gate * self.reduction).clamp(-0.98, 0.98);
        }
        out
    }
    fn input(&mut self, sample: f32, v: &Voice) {
        self.frame[self.n] = sample;
        self.n += 1;
        if self.n != N {
            return;
        }
        self.n = 0;
        v.raw.fetch_max(level(&self.frame), Relaxed);
        let cfg = v.settings.lock().clone();
        let mut out = self.process(&cfg);
        if v.mute.load(Relaxed) {
            out.fill(0.)
        }
        v.signal.fetch_max(level(&out), Relaxed);
        let mut q = v.samples.lock();
        if q.len() > N * 5 {
            let n = q.len() - N;
            q.drain(..n);
        }
        q.extend(out);
    }
}
pub fn open(v: Arc<Voice>) -> Result<cpal::Stream, String> {
    let input = v.settings.lock().input.clone();
    if input.is_empty() || input.to_lowercase().contains("clipify") {
        return Err("Select a physical microphone.".into());
    }
    let mut devices = cpal::default_host()
        .input_devices()
        .map_err(|e| e.to_string())?
        .filter(|d| d.name().ok().as_ref() == Some(&input));
    let dev = devices
        .next()
        .ok_or("Microphone disconnected. Choose another input.")?;
    if devices.next().is_some() {
        return Err("Choose a uniquely named microphone.".into());
    }
    let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
    let mut converter = super::convert::Input::new(&cfg)?;
    let format = cfg.sample_format();
    let mut dsp = Processor::default();
    let fault = v.clone();
    let sound = v.clone();
    v.samples.lock().clear();
    let stream = dev
        .build_input_stream_raw(
            &cfg.config(),
            format,
            move |data, _| {
                super::convert::dispatch!(
                    format,
                    T,
                    converter.feed(data.as_slice::<T>().unwrap(), |s| dsp.input(s, &sound))
                )
            },
            move |e| {
                fault.connected.store(false, Relaxed);
                *fault.error.lock() = e.to_string();
            },
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    v.connected.store(true, Relaxed);
    v.error.lock().clear();
    Ok(stream)
}
pub const TEST: usize = 48000 * 4;
pub struct Playback {
    buffer: Vec<f32>,
    cursor: usize,
    primed: bool,
}
impl Default for Playback {
    fn default() -> Self {
        Self {
            buffer: vec![0.; TEST],
            cursor: 0,
            primed: false,
        }
    }
}
impl Playback {
    pub fn pull(&mut self, v: &Voice, mic: &mut [f32], monitor: &mut [f32]) {
        let mut q = v.samples.lock();
        if q.len() >= N * 2 {
            self.primed = true;
        }
        if q.len() < mic.len() {
            self.primed = false;
        }
        if self.primed {
            for x in mic.iter_mut() {
                *x = q.pop_front().unwrap_or_default();
            }
        }
        drop(q);
        if v.mute.load(Relaxed) || !v.connected.load(Relaxed) {
            mic.fill(0.);
        }
        let state = v.test.load(Relaxed);
        if state == 0 {
            self.cursor = 0;
            return;
        }
        if state == 1 {
            self.cursor = 0;
            v.test.store(2, Relaxed);
        }
        for (frame, x) in monitor.chunks_exact_mut(2).zip(mic.iter()) {
            if self.cursor < TEST {
                self.buffer[self.cursor] = *x
            } else {
                let y = self.buffer[self.cursor - TEST] * 0.55;
                frame[0] += y;
                frame[1] += y;
            }
            self.cursor += 1;
            if self.cursor == TEST {
                v.test.store(3, Relaxed);
            }
            if self.cursor == TEST * 2 {
                v.test.store(0, Relaxed);
                self.cursor = 0;
                break;
            }
        }
    }
}
#[test]
fn dynamics() {
    let mut p = Processor::default();
    let mut cfg = Settings {
        denoise: false,
        ..Default::default()
    };
    p.frame.fill(0.0001);
    assert_eq!(level(&p.process(&cfg)), 0);
    p.frame.fill(0.8);
    let y = p.process(&cfg);
    assert!(y[N - 1] > 0.25 && y[N - 1] < 0.5);
    cfg.compress = false;
    for _ in 0..50 {
        p.process(&cfg);
    }
    assert!(p.process(&cfg)[N - 1] > 0.78);
    cfg.denoise = true;
    p.frame.fill(0.);
    assert!(p.process(&cfg).iter().all(|v| v.is_finite()));
}
#[test]
fn monitor_isolation() {
    let v = Voice::default();
    v.connected.store(true, Relaxed);
    v.samples.lock().extend(vec![0.4; N * 2]);
    let mut p = Playback::default();
    let mut mic = [0.; 240];
    let mut headphones = [0.6; 480];
    p.pull(&v, &mut mic, &mut headphones);
    assert_eq!(mic, [0.4; 240]);
    assert_eq!(headphones, [0.6; 480]);
    v.mute.store(true, Relaxed);
    p.pull(&v, &mut mic, &mut headphones);
    assert_eq!(mic, [0.; 240]);
}
