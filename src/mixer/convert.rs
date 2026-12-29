//! Device clock conversion. Virtual cables and voice processing always run at 48 kHz.
use cpal::{FromSample, Sample, SampleFormat, SupportedStreamConfig};
const RATE: u32 = 48000;
const PHASES: usize = 256;

// Only formats exposed by CPAL's WASAPI backend.
macro_rules! dispatch {
    ($format:expr,$ty:ident,$code:expr) => {{
        use cpal::SampleFormat::*;
        match $format {
            F32 => {
                type $ty = f32;
                $code
            }
            I16 => {
                type $ty = i16;
                $code
            }
            I32 => {
                type $ty = i32;
                $code
            }
            I64 => {
                type $ty = i64;
                $code
            }
            U8 => {
                type $ty = u8;
                $code
            }
            _ => unreachable!("validated WASAPI format"),
        }
    }};
}
pub(super) use dispatch;
fn validate(cfg: &SupportedStreamConfig) -> Result<(), String> {
    use SampleFormat::*;
    if cfg.channels() == 0
        || !(8000..=384000).contains(&cfg.sample_rate().0)
        || !matches!(cfg.sample_format(), F32 | I16 | I32 | I64 | U8)
    {
        return Err(format!(
            "Unsupported audio format: {} channels, {} Hz, {:?}",
            cfg.channels(),
            cfg.sample_rate().0,
            cfg.sample_format()
        ));
    }
    Ok(())
}

// Integer phase survives callback boundaries. Precompute windowed sinc kernels
// outside the audio thread, narrowing the passband before decimation.
struct Filter<const C: usize> {
    src: u32,
    dst: u32,
    phase: u32,
    weights: Vec<f32>,
    history: Vec<[f32; C]>,
    pos: usize,
    taps: usize,
}
impl<const C: usize> Filter<C> {
    fn new(src: u32, dst: u32) -> Self {
        let ratio = (dst as f64 / src as f64).min(1.);
        let taps = if src == dst {
            0
        } else {
            2 * (32. / ratio).ceil() as usize
        };
        let cutoff = ratio * 0.93;
        let mut weights = Vec::with_capacity(taps * PHASES);
        if taps > 0 {
            for p in 0..PHASES {
                let base = weights.len();
                for i in 0..taps {
                    let x = i as f64 - taps as f64 / 2. + p as f64 / PHASES as f64;
                    let a = std::f64::consts::PI * x;
                    let window = 0.42
                        + 0.5 * (2. * a / taps as f64).cos()
                        + 0.08 * (4. * a / taps as f64).cos();
                    let sinc = if x == 0. {
                        cutoff
                    } else {
                        (a * cutoff).sin() / a
                    };
                    weights.push((window * sinc) as f32);
                }
                let sum = weights[base..].iter().sum::<f32>();
                for w in &mut weights[base..] {
                    *w /= sum;
                }
            }
        }
        Self {
            src,
            dst,
            phase: 0,
            weights,
            history: vec![[0.; C]; 2 * taps],
            pos: 0,
            taps,
        }
    }
    fn push(&mut self, frame: [f32; C]) {
        self.pos = if self.pos == 0 {
            self.taps - 1
        } else {
            self.pos - 1
        };
        self.history[self.pos] = frame;
        self.history[self.pos + self.taps] = frame;
    }
    fn next(&mut self) -> [f32; C] {
        let base = self.phase as usize * PHASES / self.dst as usize * self.taps;
        self.phase += self.src;
        let mut out = [0.; C];
        for (frame, &w) in self.history[self.pos..self.pos + self.taps]
            .iter()
            .zip(&self.weights[base..])
        {
            for c in 0..C {
                out[c] += frame[c] * w;
            }
        }
        out
    }
}
pub(super) struct Output {
    channels: usize,
    filter: Filter<8>,
}
impl Output {
    pub fn new(cfg: &SupportedStreamConfig) -> Result<Self, String> {
        validate(cfg)?;
        let mut filter = Filter::new(RATE, cfg.sample_rate().0);
        filter.phase = filter.dst;
        Ok(Self {
            channels: cfg.channels() as usize,
            filter,
        })
    }
    #[cfg(test)]
    pub fn render<T: Sample + FromSample<f32>>(
        &mut self,
        buf: &mut [T],
        mut read: impl FnMut() -> [f32; 2],
    ) {
        self.render_layout(buf, 2, || {
            let mut result = [0.; 8];
            result[..2].copy_from_slice(&read());
            result
        })
    }
    pub fn render_layout<T: Sample + FromSample<f32>>(
        &mut self,
        buf: &mut [T],
        width: usize,
        mut read: impl FnMut() -> [f32; 8],
    ) {
        let f = &mut self.filter;
        for frame in buf.chunks_exact_mut(self.channels) {
            let raw = if f.taps == 0 {
                read()
            } else {
                while f.phase >= f.dst {
                    f.phase -= f.dst;
                    f.push(read());
                }
                f.next()
            };
            let mapped = super::layout::map(&raw[..width], self.channels);
            let sample = |v: f32| T::from_sample(v.clamp(-1., 1.));
            if self.channels == 1 {
                frame[0] = sample((mapped[0] + mapped[1]) * 0.5)
            } else {
                for (i, dst) in frame.iter_mut().enumerate() {
                    *dst = sample(mapped.get(i).copied().unwrap_or_default());
                }
            }
        }
    }
}
pub(super) struct Input {
    channels: usize,
    filter: Filter<1>,
}
impl Input {
    pub fn new(cfg: &SupportedStreamConfig) -> Result<Self, String> {
        validate(cfg)?;
        Ok(Self {
            channels: cfg.channels() as usize,
            filter: Filter::new(cfg.sample_rate().0, RATE),
        })
    }
    pub fn feed<T: Sample>(&mut self, data: &[T], mut emit: impl FnMut(f32))
    where
        f32: FromSample<T>,
    {
        let f = &mut self.filter;
        for frame in data.chunks_exact(self.channels) {
            let mono =
                frame.iter().map(|&s| s.to_sample::<f32>()).sum::<f32>() / self.channels as f32;
            if f.taps == 0 {
                emit(mono);
                continue;
            }
            f.push([mono]);
            while f.phase < f.dst {
                emit(f.next()[0].clamp(-1., 1.));
            }
            f.phase -= f.dst;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use cpal::{SampleRate, SupportedBufferSize};
    fn cfg(rate: u32, ch: u16, fmt: SampleFormat) -> SupportedStreamConfig {
        SupportedStreamConfig::new(ch, SampleRate(rate), SupportedBufferSize::Unknown, fmt)
    }
    fn tone(i: usize, rate: u32, hz: f64) -> f32 {
        (0.6 * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32
    }
    fn check(samples: &[f32], rate: u32) {
        let s = &samples[samples.len() / 4..];
        let cycles = s.windows(2).filter(|v| v[0] <= 0. && v[1] > 0.).count() as f64;
        assert!((cycles - 997. * s.len() as f64 / rate as f64).abs() < 1.1);
        let rms = (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt();
        assert!((rms - 0.424).abs() < 0.01, "{rate}: {rms}");
    }
    #[test]
    fn preserves_surround_at_different_clocks() {
        for n in [6, 8] {
            for rate in [44100, 48000, 96000] {
                let mut out = Output::new(&cfg(rate, n as u16, SampleFormat::F32)).unwrap();
                let mut b = vec![0.; n * rate as usize / 10];
                let mut i = 0;
                out.render_layout(&mut b, n, || {
                    let mut f = [0.; 8];
                    f[n - 1] = tone(i, RATE, 997.);
                    i += 1;
                    f
                });
                assert!(b
                    .chunks_exact(n)
                    .all(|f| f[..n - 1].iter().all(|x| *x == 0.)));
                check(
                    &b.chunks_exact(n).map(|f| f[n - 1]).collect::<Vec<_>>(),
                    rate,
                );
            }
        }
    }
    #[test]
    fn output_clock_and_surround() {
        for (rate, ch) in [
            (8000, 1),
            (32000, 2),
            (44100, 6),
            (48000, 8),
            (88200, 4),
            (96000, 8),
            (192000, 2),
            (384000, 2),
        ] {
            let mut out = Output::new(&cfg(rate, ch, SampleFormat::F32)).unwrap();
            let ch = ch as usize;
            let mut data = vec![f32::NAN; rate as usize / 5 * ch];
            let mut i = 0;
            for b in data.chunks_mut(137 * ch) {
                out.render(b, || {
                    let x = tone(i, RATE, 997.);
                    i += 1;
                    [x, if ch == 1 { x } else { -x }]
                });
            }
            assert!(i.abs_diff(9600) <= (RATE / rate) as usize, "{i} at {rate}");
            let mut left = Vec::new();
            for f in data.chunks_exact(ch) {
                left.push(f[0]);
                if ch > 1 {
                    assert_eq!(f[0], -f[1]);
                    assert!(f[2..].iter().all(|&x| x == 0.));
                }
            }
            check(&left, rate);
        }
    }
    #[test]
    fn mic_packet_boundaries() {
        for rate in [8000, 16000, 22050, 44100, 48000, 96000, 192000, 384000] {
            let mut mic = Input::new(&cfg(rate, 4, SampleFormat::I16)).unwrap();
            let data: Vec<_> = (0..rate as usize / 5)
                .flat_map(|i| [i16::from_sample(tone(i, rate, 997.)); 4])
                .collect();
            let mut out = Vec::new();
            for chunk in data.chunks(4 * 73) {
                mic.feed(chunk, |x| out.push(x));
            }
            assert_eq!(out.len(), 9600);
            check(&out, RATE);
        }
    }
    #[test]
    fn reject_aliases() {
        let mut mic = Input::new(&cfg(96000, 1, SampleFormat::F32)).unwrap();
        let data: Vec<_> = (0..9600).map(|i| tone(i, 96000, 31000.)).collect();
        let mut out = Vec::new();
        mic.feed(&data, |x| out.push(x));
        assert!(out[256..].iter().all(|x| x.abs() < 0.001));
    }
    #[test]
    fn mono_and_integer_silence() {
        let mut out = Output::new(&cfg(RATE, 1, SampleFormat::I16)).unwrap();
        let mut b = [0i16; 2];
        out.render(&mut b, || [1., 0.]);
        assert_eq!(b, [16384; 2]);
        let mut out = Output::new(&cfg(RATE, 8, SampleFormat::U8)).unwrap();
        let mut b = [0u8; 8];
        out.render(&mut b, || [-1., 1.]);
        assert_eq!(b, [0, 255, 128, 128, 128, 128, 128, 128]);
        assert!(Output::new(&cfg(0, 0, SampleFormat::F32)).is_err());
    }
}
#[test]
#[ignore = "Plays a quiet test tone on a specified multichannel device"]
fn live_surround_loopback() {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    unsafe {
        windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        )
        .unwrap();
    }
    let name = std::env::var("MIXER_TEST_DEVICE").unwrap();
    let dev = cpal::default_host()
        .output_devices()
        .unwrap()
        .find(|d| d.name().ok().as_ref() == Some(&name))
        .unwrap();
    let cfg = dev.default_output_config().unwrap();
    assert!(cfg.channels() > 2 && cfg.sample_rate().0 != RATE);
    assert_eq!(cfg.sample_format(), SampleFormat::F32);
    let mut output = Output::new(&cfg).unwrap();
    let mut input = Input::new(&cfg).unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let (mut n, mut re, mut im) = (0, 0f64, 0f64);
    let mut i = 0;
    let stream = dev
        .build_output_stream_raw(
            &cfg.config(),
            cfg.sample_format(),
            move |data, _| {
                dispatch!(
                    data.sample_format(),
                    T,
                    output.render(data.as_slice_mut::<T>().unwrap(), || {
                        let s = if i < 24000 {
                            0.002 * (std::f32::consts::TAU * (i % 48) as f32 / 48.).sin()
                        } else {
                            0.
                        };
                        i += 1;
                        [s, s]
                    })
                )
            },
            |e| eprintln!("{e}"),
            None,
        )
        .unwrap();

    stream.play().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(80));
    let dev = cpal::default_host()
        .output_devices()
        .unwrap()
        .find(|d| d.name().ok().as_ref() == Some(&name))
        .unwrap();
    let tap = dev
        .build_input_stream_raw(
            &cfg.config(),
            cfg.sample_format(),
            move |data, _| {
                dispatch!(
                    data.sample_format(),
                    T,
                    input.feed(data.as_slice::<T>().unwrap(), |s| {
                        let phase = n as f64 * std::f64::consts::TAU * 1000. / RATE as f64;
                        re += s as f64 * phase.cos();
                        im += s as f64 * phase.sin();
                        n += 1;
                        if n == 4800 {
                            let amp = re.hypot(im) / 2400.;
                            if amp > 0.00015 {
                                let _ = tx.try_send(amp);
                            }
                            n = 0;
                            re = 0.;
                            im = 0.;
                        }
                    })
                )
            },
            |e| eprintln!("{e}"),
            None,
        )
        .unwrap();
    tap.play().unwrap();

    let amp = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    println!("{name} {:?} 1 kHz loopback amplitude {amp}", cfg);
}
