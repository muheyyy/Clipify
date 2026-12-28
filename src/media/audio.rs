//! Multi-track audio capture.
//!
//! Every configured track runs on its own thread with its own AAC encoder and
//! pushes packets tagged `TrackKind::Audio(index)` into the shared ring, so a
//! saved clip contains one MP4 audio stream per track (SteelSeries-style).
//!
//! Sources per track:
//! - `System`  — everything the PC plays, *except Clipify itself* (process
//!               loopback in exclude mode), falling back to classic endpoint
//!               loopback on Windows builds without process loopback.
//! - `Mic`     — the default capture device.
//! - `Apps`    — only the listed executables (process loopback, include mode,
//!               whole process tree). Apps that are not running yet are picked
//!               up automatically every two seconds.
//!
//! Timeline: all tracks and the video share one QPC origin (`origin_qpc`), so
//! frame `n` of every track sits at `n / 48 kHz` seconds after that origin.
//! Packets are placed by their device QPC stamp; silence (loopback delivers no
//! packets at all while nothing plays) is filled with zeros, so tracks stay
//! continuous and in sync with the video for the whole buffer.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use crossbeam_channel::{bounded, Sender, Receiver};

use super::recorder::{EncodedPacket, RecorderError, RollingRingBuffer, TrackKind, HNS_PER_SECOND};

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;
pub const AAC_BYTES_PER_SECOND: u32 = 24_000; // 192 kbit/s stereo
/// Hard upper bound; the MP4 stays playable everywhere with a handful.
pub const MAX_TRACKS: usize = 6;
type StreamPacket = (usize, i64, Vec<f32>);

fn stream_mix_at(queues: &mut [VecDeque<(i64, Vec<f32>)>], at: i64) -> [f32; 2] {
    let mut out = [0.0f32; 2];
    for q in queues {
        while q.front().is_some_and(|(pos, samples)| *pos + (samples.len() / 2) as i64 <= at) {
            q.pop_front();
        }
        if let Some((pos, samples)) = q.front() {
            if at >= *pos {
                let offset = (at - *pos) as usize * 2;
                if offset + 1 < samples.len() {
                    out[0] += samples[offset];
                    out[1] += samples[offset + 1];
                }
            }
        }
    }
    [out[0].clamp(-1.0, 1.0), out[1].clamp(-1.0, 1.0)]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum TrackSource {
    System,
    Device { device_id: String },
    Mic,
    Input { device_id: String },
    Apps { apps: Vec<String> },
}

/// One track handed to the capture engine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackSpec {
    pub name: String,
    pub source: TrackSource,
    /// 0-200 (%), applied live.
    pub volume: u32,
    #[serde(default)]
    pub noise_suppression: bool,
    #[serde(default = "default_true")]
    pub send_to_stream: bool,
    #[serde(default = "default_100")]
    pub stream_volume: u32,
    #[serde(default = "default_true")]
    pub send_to_monitor: bool,
    #[serde(default = "default_100")]
    pub monitor_volume: u32,
}

fn default_true() -> bool { true }
fn default_100() -> u32 { 100 }

#[derive(Debug)]
pub struct TrackHealth {
    #[cfg(test)]
    fail_next: AtomicBool,
    #[cfg(test)]
    stall_aac: AtomicBool,
    pub source: TrackSource,
    peak: AtomicU32,
    pub error: Mutex<Option<String>>,
}

impl TrackHealth {
    pub fn new(source: TrackSource) -> Self {
        Self {
            #[cfg(test)]
            fail_next: AtomicBool::new(false),
            #[cfg(test)]
            stall_aac: AtomicBool::new(false),
            source, peak: AtomicU32::new(0), error: Mutex::new(None)
        }
    }

    fn measure(&self, pcm: &[i16]) {
        let peak = pcm.iter().map(|s| s.unsigned_abs() as u32).max().unwrap_or(0);
        // Hold short transients across UI redraws, then decay about 36 dB/s.
        let prior = self.peak.load(Ordering::Relaxed);
        self.peak.store(peak.max(prior * 915 / 1000), Ordering::Relaxed);
    }

    pub fn db(&self) -> f32 {
        let level = self.peak.load(Ordering::Relaxed) as f32 / 32768.0;
        (20.0 * level.log10()).clamp(-60.0, 0.0)
    }
}

pub struct AudioCapture {
    stop: Arc<AtomicBool>,
    handles: Vec<std::thread::JoinHandle<()>>,
}

impl AudioCapture {
    /// `gains` holds one permille gain per track (0-2000), shared with the
    /// threads so volume changes apply without a restart. `status` receives a
    /// human-readable reason whenever a source cannot be opened.
    pub fn start(
        tracks: Vec<TrackSpec>,
        gains: Vec<Arc<AtomicU32>>,
        health: Vec<Arc<TrackHealth>>,
        streamer_output_device_id: String,
        monitor_output_device_id: String,
        origin_qpc: i64,
        ring: Arc<Mutex<RollingRingBuffer>>,
        generation: Arc<AtomicU32>,
        status: Arc<Mutex<Option<String>>>,
    ) -> Result<Self, RecorderError> {
        let stop = Arc::new(AtomicBool::new(false));
        let mut handles = Vec::new();
        let stream_target = streamer_output_device_id.clone();
        let monitor_target = monitor_output_device_id.clone();
        let default_render = list_audio_devices().into_iter()
            .find(|d| d.kind == "render" && d.is_default)
            .map(|d| d.id);
        let stream_tx = if streamer_output_device_id.is_empty() {
            None
        } else {
            let (tx, rx) = bounded::<StreamPacket>(128);
            let stop_c = Arc::clone(&stop);
            let status_c = Arc::clone(&status);
            handles.push(std::thread::Builder::new()
                .name("clipify-stream-mix".into())
                .spawn(move || imp::run_stream_mix(streamer_output_device_id, rx, origin_qpc, stop_c, status_c))
                .map_err(|e| RecorderError::Other(format!("stream mix thread: {e}")))?);
            Some(tx)
        };
        let monitor_tx = if monitor_output_device_id.is_empty() || monitor_output_device_id == stream_target {
            None
        } else {
            let (tx, rx) = bounded::<StreamPacket>(128);
            let stop_c = Arc::clone(&stop);
            let status_c = Arc::clone(&status);
            handles.push(std::thread::Builder::new()
                .name("clipify-personal-mix".into())
                .spawn(move || imp::run_stream_mix(monitor_output_device_id, rx, origin_qpc, stop_c, status_c))
                .map_err(|e| RecorderError::Other(format!("personal mix thread: {e}")))?);
            Some(tx)
        };
        for (i, (spec, gain)) in tracks.into_iter().zip(gains).enumerate().take(MAX_TRACKS) {
            let stop_c = Arc::clone(&stop);
            let ring_c = Arc::clone(&ring);
            let gen_c = Arc::clone(&generation);
            let status_c = Arc::clone(&health[i]);
            let feeds_itself = matches!(&spec.source, TrackSource::Device { device_id } if device_id == &stream_target)
                || matches!(&spec.source, TrackSource::System if default_render.as_deref() == Some(stream_target.as_str()));
            let monitor_feeds_itself = matches!(&spec.source, TrackSource::Device { device_id } if device_id == &monitor_target)
                || matches!(&spec.source, TrackSource::System if default_render.as_deref() == Some(monitor_target.as_str()));
            let stream_c = if spec.send_to_stream && !feeds_itself { stream_tx.clone() } else { None };
            let monitor_c = if spec.send_to_monitor && !monitor_feeds_itself { monitor_tx.clone() } else { None };
            let h = std::thread::Builder::new()
                .name(format!("clipify-audio-{i}"))
                .spawn(move || {
                    imp::run_track(i as u8, spec, gain, origin_qpc, stop_c, ring_c, gen_c, status_c, stream_c, monitor_c);
                })
                .map_err(|e| RecorderError::Other(format!("audio thread: {e}")))?;
            handles.push(h);
        }
        Ok(Self { stop, handles })
    }

    pub fn stop(self) {
        self.stop.store(true, Ordering::Release);
        for h in self.handles {
            let _ = h.join();
        }
    }
}

/// An app that is currently producing (or registered to produce) sound.
#[derive(Debug, Clone, Serialize)]
pub struct AudioApp {
    pub pid: u32,
    pub exe: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub is_default: bool,
}

pub fn list_audio_devices() -> Vec<AudioDevice> {
    imp::list_audio_devices()
}

/// Apps with an audio session on the default render device, for the track
/// editor's app picker. Never fails: worst case an empty list.
pub fn list_audio_apps() -> Vec<AudioApp> {
    imp::list_audio_apps()
}

// ---------------------------------------------------------------------------
// Windows implementation
// ---------------------------------------------------------------------------

#[cfg(all(windows, not(feature = "headless-sim")))]
mod imp {
    use super::*;
    use windows::core::{implement, Interface, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Media::Audio::*;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

    const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: windows::core::GUID =
        windows::core::GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
    /// Frames of slack before a stalled (silent) source is padded with zeros.
    const LATENCY_FRAMES: i64 = SAMPLE_RATE as i64 / 10; // 100 ms
    const FRAME: i64 = 1024; // AAC-LC frame
    /// Timestamp error that forces a re-alignment (40 ms).
    const RESYNC_FRAMES: i64 = SAMPLE_RATE as i64 / 25;
    /// No packets for this long = the endpoint is idle (pad silence).
    const IDLE_MS: u64 = 60;

    struct NoiseSuppressor {
        state: Box<nnnoiseless::DenoiseState<'static>>,
        pending: Vec<f32>,
        ready: VecDeque<f32>,
    }

    impl NoiseSuppressor {
        fn new() -> Self {
            let mut ready = VecDeque::new();
            ready.resize(nnnoiseless::DenoiseState::FRAME_SIZE, 0.0);
            Self { state: nnnoiseless::DenoiseState::new(), pending: Vec::new(), ready }
        }

        fn process(&mut self, stereo: &mut [f32]) {
            const N: usize = nnnoiseless::DenoiseState::FRAME_SIZE;
            self.pending.extend(stereo.chunks_exact(2).map(|p| (p[0] + p[1]) * 16383.5));
            while self.pending.len() >= N {
                let mut output = [0.0f32; N];
                self.state.process_frame(&mut output, &self.pending[..N]);
                self.pending.drain(..N);
                self.ready.extend(output.iter().map(|s| (s / 32767.0).clamp(-1.0, 1.0)));
            }
            for pair in stereo.chunks_exact_mut(2) {
                let v = self.ready.pop_front().unwrap_or(0.0);
                pair[0] = v;
                pair[1] = v;
            }
        }
    }

    // ------------------------------------------------------------- endpoint

    struct Endpoint {
        client: IAudioClient,
        capture: IAudioCaptureClient,
        channels: u32,
        rate: u32,
        float: bool,
        bits: u32,
        event: Option<HANDLE>,
    }

    impl Drop for Endpoint {
        fn drop(&mut self) {
            unsafe {
                let _ = self.client.Stop();
                if let Some(e) = self.event.take() {
                    let _ = CloseHandle(e);
                }
            }
        }
    }

    fn desired_format() -> WAVEFORMATEX {
        WAVEFORMATEX {
            wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
            nChannels: CHANNELS as u16,
            nSamplesPerSec: SAMPLE_RATE,
            nAvgBytesPerSec: SAMPLE_RATE * CHANNELS * 4,
            nBlockAlign: (CHANNELS * 4) as u16,
            wBitsPerSample: 32,
            cbSize: 0,
        }
    }

    /// Classic default-device endpoint (render loopback or microphone).
    unsafe fn open_device(loopback: bool, device_id: Option<&str>) -> windows::core::Result<Endpoint> {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = if let Some(id) = device_id {
            let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
            enumerator.GetDevice(PCWSTR(wide.as_ptr()))?
        } else {
            enumerator.GetDefaultAudioEndpoint(if loopback { eRender } else { eCapture }, eConsole)?
        };
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let base = if loopback { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };

        // Ask Windows to convert to 48 kHz float stereo for us…
        let want = desired_format();
        let flags = base
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &want, None)
            .is_ok()
        {
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            return Ok(Endpoint {
                client,
                capture,
                channels: CHANNELS,
                rate: SAMPLE_RATE,
                float: true,
                bits: 32,
                event: None,
            });
        }

        // …otherwise take the mix format and convert ourselves.
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let mix = client.GetMixFormat()?;
        let wf = *mix;
        let subtype = if wf.wFormatTag == 0xFFFE && wf.cbSize >= 22 {
            let ext = mix as *const WAVEFORMATEXTENSIBLE;
            let guid = std::ptr::addr_of!((*ext).SubFormat).read_unaligned();
            if guid == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT { 3 }
            else if guid == MFAudioFormat_PCM { 1 } else { 0 }
        } else {
            wf.wFormatTag
        };
        let float = subtype == 3;
        if !matches!((subtype, wf.wBitsPerSample), (1, 16 | 24 | 32) | (3, 32))
            || wf.nChannels == 0 || wf.nSamplesPerSec == 0
            || u32::from(wf.nBlockAlign) != u32::from(wf.nChannels) * u32::from(wf.wBitsPerSample / 8) {
            CoTaskMemFree(Some(mix as *const std::ffi::c_void));
            return Err(windows::core::Error::from_hresult(AUDCLNT_E_UNSUPPORTED_FORMAT));
        }
        let r = client.Initialize(AUDCLNT_SHAREMODE_SHARED, base, 1_000_000, 0, mix, None);
        CoTaskMemFree(Some(mix as *const std::ffi::c_void));
        r?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok(Endpoint {
            client,
            capture,
            channels: wf.nChannels as u32,
            rate: wf.nSamplesPerSec,
            float,
            bits: wf.wBitsPerSample as u32,
            event: None,
        })
    }

    #[implement(IActivateAudioInterfaceCompletionHandler, windows::Win32::System::Com::IAgileObject)]
    struct ActivationDone {
        event: isize,
    }

    impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationDone_Impl {
        fn ActivateCompleted(
            &self,
            _op: Option<&IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            unsafe { SetEvent(HANDLE(self.event as *mut _)) }
        }
    }

    impl windows::Win32::System::Com::IAgileObject_Impl for ActivationDone_Impl {}

    /// Raw layout of `AUDIOCLIENT_ACTIVATION_PARAMS` (process loopback arm).
    #[repr(C)]
    struct ActivationParams {
        activation_type: i32, // AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK = 1
        target_pid: u32,
        mode: i32, // 0 = include target tree, 1 = exclude target tree
    }

    /// Raw `PROPVARIANT` holding a VT_BLOB (x64 layout, 24 bytes).
    #[repr(C)]
    struct BlobVariant {
        vt: u16,
        r1: u16,
        r2: u16,
        r3: u16,
        cb: u32,
        _pad: u32,
        data: *const u8,
    }

    /// Process loopback (Windows 10 2004+): capture one process tree, or
    /// everything *except* one process tree.
    unsafe fn open_process(pid: u32, exclude: bool) -> windows::core::Result<Endpoint> {
        let params = ActivationParams {
            activation_type: 1,
            target_pid: pid,
            mode: if exclude { 1 } else { 0 },
        };
        let blob = BlobVariant {
            vt: 65, // VT_BLOB
            r1: 0,
            r2: 0,
            r3: 0,
            cb: std::mem::size_of::<ActivationParams>() as u32,
            _pad: 0,
            data: &params as *const _ as *const u8,
        };
        let done = CreateEventW(None, false, false, None)?;
        let handler: IActivateAudioInterfaceCompletionHandler =
            ActivationDone { event: done.0 as isize }.into();
        let path: Vec<u16> = "VAD\\Process_Loopback\0".encode_utf16().collect();
        let op = ActivateAudioInterfaceAsync(
            PCWSTR(path.as_ptr()),
            &IAudioClient::IID,
            Some(&blob as *const _ as *const windows::core::PROPVARIANT),
            &handler,
        );
        let op = match op {
            Ok(op) => op,
            Err(e) => {
                let _ = CloseHandle(done);
                return Err(e);
            }
        };
        WaitForSingleObject(done, 5_000);
        let _ = CloseHandle(done);

        let mut hr = windows::core::HRESULT(0);
        let mut unk: Option<windows::core::IUnknown> = None;
        op.GetActivateResult(&mut hr, &mut unk)?;
        hr.ok()?;
        let client: IAudioClient = unk
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?
            .cast()?;

        let want = desired_format();
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            1_000_000,
            0,
            &want,
            None,
        )?;
        // Event mode is mandatory for process loopback; we still poll.
        let event = CreateEventW(None, false, false, None)?;
        client.SetEventHandle(event)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok(Endpoint {
            client,
            capture,
            channels: CHANNELS,
            rate: SAMPLE_RATE,
            float: true,
            bits: 32,
            event: Some(event),
        })
    }

    // -------------------------------------------------------------- sources

    struct Source {
        ep: Endpoint,
        /// Interleaved stereo f32 covering frames `[end - len/2, end)`.
        buf: Vec<f32>,
        end: i64,
        /// For app sources: which process tree this follows.
        pid: Option<u32>,
        exe: Option<String>,
        /// Aligned to the shared timeline yet (first packet / after a gap).
        synced: bool,
        local_clock: bool,
        last_accepted: std::time::Instant,
        /// When the endpoint last delivered a packet.
        last_data: std::time::Instant,
    }

    impl Source {
        fn start(&self) -> i64 {
            self.end - (self.buf.len() / CHANNELS as usize) as i64
        }

        fn pad_to(&mut self, frame: i64) {
            if frame > self.end {
                // A clock jump is a discontinuity, not a request for hours of silence.
                if frame.abs_diff(self.end) > SAMPLE_RATE as u64 {
                    self.buf.clear();
                    self.end = frame;
                    return;
                }
                let n = (frame - self.end) as usize * CHANNELS as usize;
                self.buf.extend(std::iter::repeat(0.0).take(n));
                self.end = frame;
            }
        }

        /// Drops everything before `frame`.
        fn consume_to(&mut self, frame: i64) {
            let drop = ((frame - self.start()).max(0) as usize * CHANNELS as usize).min(self.buf.len());
            self.buf.drain(..drop);
        }

        /// Pulls every pending packet, placing it on the shared timeline.
        unsafe fn drain(&mut self, clock: &Clock, mic: bool) -> bool {
            let mut alive = true;
            loop {
                let packet = match self.ep.capture.GetNextPacketSize() {
                    Ok(p) => p,
                    Err(e) => {
                        log::warn!("WASAPI GetNextPacketSize failed: {e}");
                        alive = false;
                        break;
                    }
                };
                if packet == 0 {
                    break;
                }
                let mut data: *mut u8 = std::ptr::null_mut();
                let mut frames = 0u32;
                let mut flags = 0u32;
                let mut qpc_hns = 0u64;
                if let Err(e) = self
                    .ep
                    .capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut qpc_hns))
                {
                    log::warn!("WASAPI GetBuffer failed: {e}");
                    alive = false;
                    break;
                }
                let mut stereo = Vec::with_capacity(frames as usize * 2);
                let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
                let n = frames as usize * self.ep.channels as usize;
                if silent || data.is_null() {
                    stereo.resize(frames as usize * 2, 0.0);
                } else if self.ep.float && self.ep.bits == 32 {
                    downmix(std::slice::from_raw_parts(data as *const f32, n), self.ep.channels, &mut stereo);
                } else {
                    let bytes = std::slice::from_raw_parts(data, n * (self.ep.bits / 8) as usize);
                    integer_pcm(bytes, self.ep.bits, self.ep.channels, &mut stereo);
                }
                let _ = self.ep.capture.ReleaseBuffer(frames);
                if self.ep.rate != SAMPLE_RATE {
                    stereo = resample(&stereo, self.ep.rate);
                }

                // Audio is appended as one continuous stream. The device
                // timestamp is only used to align the first packet and to
                // re-align after a real gap (discontinuity flag, or > 40 ms
                // off). Re-aligning every packet turned normal timestamp
                // jitter into tiny silence inserts / sample drops, which is
                // exactly what crackling sounds like.
                self.last_data = std::time::Instant::now();
                let got = (stereo.len() / 2) as i64;
                let discont = (flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32) != 0;
                if mic || qpc_hns != 0 {
                    let stamped = clock.hns_to_frame(qpc_hns as i64);
                    let mut at = stamped;
                    {
                        let invalid = qpc_hns == 0 || flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0;
                        let local = clock.now_frame() - got;
                        if !self.local_clock && invalid_audio_time(stamped, local, invalid) {
                            log::warn!("{} timestamp invalid (offset {} ms), using recorder clock", if mic {"microphone"} else {"playback"}, (stamped-local) / 48);
                            self.local_clock = true;
                        }
                        // Anchor once per stream, then count samples to avoid arrival jitter.
                        if self.local_clock { at = local; }
                    }
                    let err = at - self.end;
                    if !self.synced || (discont && !self.local_clock) || err.abs() > RESYNC_FRAMES {
                        self.synced = true;
                        if err > 0 {
                            self.pad_to(at);
                        } else if err < 0 {
                            if at + got <= self.end {
                                continue; // already covered
                            }
                            let skip = (self.end - at) as usize * 2;
                            stereo.drain(..skip.min(stereo.len()));
                        }
                    }
                }
                self.end += (stereo.len() / 2) as i64;
                if got > 0 { self.last_accepted = self.last_data; }
                self.buf.extend_from_slice(&stereo);
            }
            alive
        }
    }

    // WASAPI uses little-endian PCM. Valid bits in a wider container
    // (e.g. 24 in 32) are left-aligned, so scale by the container width.
    fn integer_pcm(bytes: &[u8], bits: u32, channels: u32, stereo: &mut Vec<f32>) {
        let samples: Vec<f32> = bytes.chunks_exact((bits / 8) as usize).map(|s| {
            let mut word = [0; 4];
            word[4-s.len()..].copy_from_slice(s);
            i32::from_le_bytes(word) as f32 / 2147483648.0
        }).collect();
        downmix(&samples, channels, stereo);
    }

    /// Any channel layout ➜ interleaved stereo.
    fn downmix(src: &[f32], channels: u32, out: &mut Vec<f32>) {
        match channels {
            1 => src.iter().for_each(|s| {
                out.push(*s);
                out.push(*s);
            }),
            2 => out.extend_from_slice(src),
            n => {
                for f in src.chunks_exact(n as usize) {
                    let c = f.get(2).copied().unwrap_or(0.0) * 0.707;
                    out.push((f[0] + c + f.get(4).copied().unwrap_or(0.0) * 0.707).clamp(-1.0, 1.0));
                    out.push((f[1] + c + f.get(5).copied().unwrap_or(0.0) * 0.707).clamp(-1.0, 1.0));
                }
            }
        }
    }

    /// Linear stereo resampler for the rare mix-format fallback path.
    fn resample(src: &[f32], from: u32) -> Vec<f32> {
        let n_in = src.len() / 2;
        if n_in == 0 || from == 0 {
            return Vec::new();
        }
        let n_out = (n_in as u64 * SAMPLE_RATE as u64 / from as u64) as usize;
        let mut out = Vec::with_capacity(n_out * 2);
        for i in 0..n_out {
            let pos = i as f64 * from as f64 / SAMPLE_RATE as f64;
            let a = (pos as usize).min(n_in - 1);
            let b = (a + 1).min(n_in - 1);
            let t = (pos - a as f64) as f32;
            for ch in 0..2 {
                out.push(src[a * 2 + ch] * (1.0 - t) + src[b * 2 + ch] * t);
            }
        }
        out
    }

    fn invalid_audio_time(stamped: i64, local: i64, invalid: bool) -> bool {
        invalid || stamped.abs_diff(local) > LATENCY_FRAMES as u64
    }

    #[test]
    fn audio_clock_bounds() {
        let now = 9_000_000_000;
        assert!(invalid_audio_time(now - 8_854_437_000, now, false));
        assert!(invalid_audio_time(now + 26_563_311_216, now, false));
        assert!(invalid_audio_time(now + 48000, now, false));
        assert!(invalid_audio_time(now, now, true));
        assert!(!invalid_audio_time(now - 480, now, false));
    }

    struct Clock {
        freq: i64,
        origin: i64,
    }

    impl Clock {
        fn now_frame(&self) -> i64 {
            let mut now = 0i64;
            unsafe {
                let _ = QueryPerformanceCounter(&mut now);
            }
            ((now - self.origin) as i128 * SAMPLE_RATE as i128 / self.freq as i128) as i64
        }

        /// WASAPI's `u64QPCPosition` is already in 100 ns units.
        fn hns_to_frame(&self, hns: i64) -> i64 {
            let origin_hns = (self.origin as i128 * HNS_PER_SECOND as i128 / self.freq as i128) as i64;
            ((hns - origin_hns) as i128 * SAMPLE_RATE as i128 / HNS_PER_SECOND as i128) as i64
        }
    }

    // -------------------------------------------------------------- helpers

    /// Root PIDs (parent is not the same exe) of every running `exe`.
    pub(super) fn find_roots(exe: &str) -> Vec<u32> {
        use windows::Win32::System::Diagnostics::ToolHelp::*;
        let want = exe.to_ascii_lowercase();
        let mut all: Vec<(u32, u32, String)> = Vec::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return Vec::new();
            };
            let mut e = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    let name = String::from_utf16_lossy(&e.szExeFile[..len]).to_ascii_lowercase();
                    all.push((e.th32ProcessID, e.th32ParentProcessID, name));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        let pids: Vec<u32> = all.iter().filter(|p| p.2 == want).map(|p| p.0).collect();
        all.iter()
            .filter(|p| p.2 == want && !pids.contains(&p.1))
            .map(|p| p.0)
            .collect()
    }

    pub(super) fn exe_of(pid: u32) -> Option<String> {
        use windows::Win32::System::Diagnostics::ToolHelp::*;
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut e = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut found = None;
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    if e.th32ProcessID == pid {
                        let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                        found = Some(String::from_utf16_lossy(&e.szExeFile[..len]));
                        break;
                    }
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
            found
        }
    }

    pub(super) fn list_audio_apps() -> Vec<AudioApp> {
        let mut out: Vec<AudioApp> = Vec::new();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let result = (|| -> windows::core::Result<()> {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
                for d in 0..devices.GetCount()? {
                    let Ok(device) = devices.Item(d) else { continue };
                    let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
                    let Ok(sessions) = mgr.GetSessionEnumerator() else { continue };
                    for i in 0..sessions.GetCount()? {
                        let Ok(ctl) = sessions.GetSession(i) else { continue };
                        let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
                        let Ok(pid) = ctl2.GetProcessId() else { continue };
                        if pid == 0 || pid == std::process::id() { continue; }
                        let Some(exe) = exe_of(pid) else { continue };
                        let title = exe.trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
                        if !out.iter().any(|a| a.exe.eq_ignore_ascii_case(&exe)) {
                            out.push(AudioApp { exe, title, pid });
                        }
                    }
                }
                Ok(())
            })();
            if let Err(e) = result {
                log::warn!("[clipify::audio] session list: {e}");
            }
            CoUninitialize();
        }
        out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        out
    }

    pub(super) fn list_audio_devices() -> Vec<AudioDevice> {
        let mut out = Vec::new();
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let result = (|| -> windows::core::Result<()> {
                let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let key = PROPERTYKEY {
                    fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
                    pid: 14,
                };
                for (flow, kind) in [(eRender, "render"), (eCapture, "capture")] {
                    let Ok(devices) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { continue };
                    let default_id = enumerator.GetDefaultAudioEndpoint(flow, eConsole)
                        .ok()
                        .and_then(|d| d.GetId().ok())
                        .map(|p| {
                            let text = p.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(p.0 as *const std::ffi::c_void));
                            text
                        });
                    for i in 0..devices.GetCount()? {
                        let Ok(device) = devices.Item(i) else { continue };
                        let Ok(id) = device.GetId() else { continue };
                        let id_text = id.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(id.0 as *const std::ffi::c_void));
                        let Ok(store) = device.OpenPropertyStore(STGM_READ) else { continue };
                        let Ok(value) = store.GetValue(&key) else { continue };
                        let Ok(name_ptr) = PropVariantToStringAlloc(&value) else { continue };
                        let name = name_ptr.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(name_ptr.0 as *const std::ffi::c_void));
                        if !id_text.is_empty() {
                            let is_default = default_id.as_deref() == Some(id_text.as_str());
                            out.push(AudioDevice { id: id_text, name, kind: kind.into(), is_default });
                        }
                    }
                }
                Ok(())
            })();
            if let Err(e) = result { log::warn!("[clipify::audio] device list: {e}"); }
            if initialized { CoUninitialize(); }
        }
        out.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        out
    }

    pub(super) fn run_stream_mix(
        device_id: String,
        rx: Receiver<StreamPacket>,
        origin_qpc: i64,
        stop: Arc<AtomicBool>,
        status: Arc<Mutex<Option<String>>>,
    ) {
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let result = (|| -> windows::core::Result<()> {
                let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let wide: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
                let device = enumerator.GetDevice(PCWSTR(wide.as_ptr()))?;
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                let format = desired_format();
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    1_000_000,
                    0,
                    &format,
                    None,
                )?;
                let render: IAudioRenderClient = client.GetService()?;
                let capacity = client.GetBufferSize()?;
                let mut freq = 0i64;
                let _ = QueryPerformanceFrequency(&mut freq);
                let clock = Clock { freq: if freq == 0 { HNS_PER_SECOND } else { freq }, origin: origin_qpc };
                let mut cursor = (clock.now_frame() - LATENCY_FRAMES).max(0);
                let mut queues: Vec<VecDeque<(i64, Vec<f32>)>> = (0..MAX_TRACKS).map(|_| VecDeque::new()).collect();
                client.Start()?;
                while !stop.load(Ordering::Acquire) {
                    for (track, pos, samples) in rx.try_iter() {
                        if let Some(q) = queues.get_mut(track) {
                            q.push_back((pos, samples));
                            while q.len() > 12 { q.pop_front(); }
                        }
                    }
                    let target = (clock.now_frame() - LATENCY_FRAMES).max(0);
                    if (target - cursor).abs() > SAMPLE_RATE as i64 / 4 { cursor = target; }
                    let available = capacity.saturating_sub(client.GetCurrentPadding()?);
                    let n = available.min(480);
                    if n == 0 {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    let buffer = render.GetBuffer(n)?;
                    let output = std::slice::from_raw_parts_mut(buffer as *mut f32, n as usize * 2);
                    for frame in 0..n as usize {
                        let at = cursor + frame as i64;
                        let [left, right] = stream_mix_at(&mut queues, at);
                        output[frame * 2] = left;
                        output[frame * 2 + 1] = right;
                    }
                    render.ReleaseBuffer(n, 0)?;
                    cursor += n as i64;
                }
                let _ = client.Stop();
                Ok(())
            })();
            if let Err(e) = result {
                let msg = format!("Stream-Ausgang nicht verfügbar: {e}");
                log::warn!("[clipify::audio] {msg}");
                *status.lock() = Some(msg);
            }
            if initialized { CoUninitialize(); }
        }
    }

    // ------------------------------------------------------------ AAC (MFT)

    struct AacEncoder {
        transform: IMFTransform,
    }

    impl AacEncoder {
        unsafe fn new() -> windows::core::Result<Self> {
            let transform: IMFTransform = CoCreateInstance(
                &AACMFTEncoder,
                None,
                windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
            )?;
            let in_type = MFCreateMediaType()?;
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            in_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SAMPLE_RATE)?;
            in_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
            in_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            in_type.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, CHANNELS * 2)?;
            in_type.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, SAMPLE_RATE * CHANNELS * 2)?;

            let out_type = MFCreateMediaType()?;
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            out_type.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SAMPLE_RATE)?;
            out_type.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
            out_type.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            out_type.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_SECOND)?;
            out_type.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            out_type.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;

            transform.SetOutputType(0, &out_type, 0)?;
            transform.SetInputType(0, &in_type, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self { transform })
        }

        unsafe fn encode(
            &self,
            pcm: &[i16],
            pts_hns: i64,
            mut sink: impl FnMut(Vec<u8>, i64, i64),
        ) -> windows::core::Result<()> {
            let bytes = pcm.len() * 2;
            let buffer = MFCreateMemoryBuffer(bytes as u32)?;
            let mut ptr: *mut u8 = std::ptr::null_mut();
            buffer.Lock(&mut ptr, None, None)?;
            std::ptr::copy_nonoverlapping(pcm.as_ptr() as *const u8, ptr, bytes);
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes as u32)?;

            let duration =
                (pcm.len() as i64 / CHANNELS as i64) * HNS_PER_SECOND / SAMPLE_RATE as i64;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(pts_hns)?;
            sample.SetSampleDuration(duration)?;
            self.transform.ProcessInput(0, &sample, 0)?;

            loop {
                let mut status = 0u32;
                let info = self.transform.GetOutputStreamInfo(0)?;
                let out_buffer = MFCreateMemoryBuffer(info.cbSize.max(4096))?;
                let out_sample = MFCreateSample()?;
                out_sample.AddBuffer(&out_buffer)?;
                let mut out = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: std::mem::ManuallyDrop::new(Some(out_sample.clone())),
                    dwStatus: 0,
                    pEvents: std::mem::ManuallyDrop::new(None),
                }];
                let result = self.transform.ProcessOutput(0, &mut out, &mut status);
                std::mem::ManuallyDrop::drop(&mut out[0].pSample);
                std::mem::ManuallyDrop::drop(&mut out[0].pEvents);
                match result {
                    Ok(()) => {}
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    Err(e) => return Err(e),
                }
                let t = out_sample.GetSampleTime().unwrap_or(pts_hns);
                let d = out_sample.GetSampleDuration().unwrap_or(duration);
                let contiguous = out_sample.ConvertToContiguousBuffer()?;
                let mut p: *mut u8 = std::ptr::null_mut();
                let mut cur = 0u32;
                contiguous.Lock(&mut p, None, Some(&mut cur))?;
                let payload = std::slice::from_raw_parts(p, cur as usize).to_vec();
                let _ = contiguous.Unlock();
                if !payload.is_empty() {
                    sink(payload, t, d);
                }

            }
        }
    }

    #[test]
    fn signed_integer_mic_formats() {
        for bits in [16,24,32] {
            let samples = [-1i32 << 31, -1 << 30, 0, 1 << 30, 0x7fff0000];
            let mut raw = Vec::new();
            for value in samples {
                raw.extend_from_slice(&value.to_le_bytes()[4-bits as usize/8..]);
            }
            let mut out = vec![];
            integer_pcm(&raw,bits,1,&mut out);
            assert_eq!(out,vec![-1.,-1.,-0.5,-0.5,0.,0.,0.5,0.5,32767./32768.,32767./32768.]);
        }
        let mut out = vec![];
        integer_pcm(&[1,0,0,255,255,255],24,2,&mut out);
        assert_eq!(out,vec![1./8388608.,-1./8388608.]);
    }

    #[cfg(test)]
    pub(crate) unsafe fn tones(bits: u32, index:u8) -> Vec<EncodedPacket> {
        let enc = AacEncoder::new().unwrap();
        let mut packets = vec![];
        for block in 0..160 {
            let mut raw = Vec::new();
            for i in 0..1024 {
                let phase = (block*1024+i) as f32 * (0.05 + index as f32*0.03);
                let value = (phase.sin()*1073741824.) as i32;
                raw.extend_from_slice(&value.to_le_bytes()[4-bits as usize/8..]);
            }
            let mut stereo = vec![];
            integer_pcm(&raw,bits,1,&mut stereo);
            let pcm: Vec<_> = stereo.into_iter().map(|s| (s*32767.) as i16).collect();
            enc.encode(&pcm,block*1024*HNS_PER_SECOND/48000,|data,t,d| {
                packets.push(EncodedPacket {track:TrackKind::Audio(index),pts_hns:t,duration_hns:d,
                    data:data.into(),generation:1,keyframe:true});
            }).unwrap();
        }
        packets
    }

    // ---------------------------------------------------------- track loop

    fn label(spec: &TrackSpec) -> String {
        format!("Tonspur \"{}\"", spec.name)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_track(
        index: u8,
        spec: TrackSpec,
        gain: Arc<AtomicU32>,
        origin_qpc: i64,
        stop: Arc<AtomicBool>,
        ring: Arc<Mutex<RollingRingBuffer>>,
        generation: Arc<AtomicU32>,
        health: Arc<TrackHealth>,
        stream: Option<Sender<StreamPacket>>,
        monitor: Option<Sender<StreamPacket>>,
    ) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            if MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_err() {
                *health.error.lock() = Some("Media Foundation failed to start".into());
                CoUninitialize();
                return;
            }
            let mut freq = 0i64;
            let _ = QueryPerformanceFrequency(&mut freq);
            let clock = Clock {
                freq: if freq == 0 { HNS_PER_SECOND } else { freq },
                origin: origin_qpc,
            };

            let mut sources: Vec<Source> = Vec::new();
            let mut encoder: Option<AacEncoder> = None;
            // Next frame to encode. Starts slightly in the past so the first
            // packets line up with the first video frame.
            let mut pos = (clock.now_frame() - LATENCY_FRAMES).max(0) / FRAME * FRAME;
            let mut last_scan: Option<std::time::Instant> = None;
            let mic = matches!(spec.source, TrackSource::Mic | TrackSource::Input { .. });
            let mut aac_failed = false;
            let mut first_packet = true;
            let mut last_output = std::time::Instant::now();
            let mut force_local = false;
            let mut pcm: Vec<i16> = Vec::with_capacity(FRAME as usize * 2);
            let mut mix: Vec<f32> = vec![0.0; FRAME as usize * 2];
            let mut denoiser = if spec.noise_suppression && matches!(spec.source, TrackSource::Mic | TrackSource::Input { .. }) {
                Some(NoiseSuppressor::new())
            } else { None };

            while !stop.load(Ordering::Acquire) {
                let interval = match spec.source {
                    TrackSource::Apps { .. } => 2,
                    _ => 1,
                };
                if last_scan.map_or(true, |t| t.elapsed().as_secs() >= interval) {
                    last_scan = Some(std::time::Instant::now());
                    let mut problem: Option<String> = None;
                    let now = clock.now_frame();
                    let add = |ep: Endpoint, pid: Option<u32>, exe: Option<String>, sources: &mut Vec<Source>| {
                        if mic {
                            log::info!("mic track {} opened: default={} rate={} channels={} bits={} float={}",index+1,matches!(spec.source,TrackSource::Mic),ep.rate,ep.channels,ep.bits,ep.float);
                        }
                        let mut s = Source {
                            ep,
                            buf: Vec::new(),
                            end: pos,
                            pid,
                            exe,
                            synced: false,
                            local_clock: force_local,
                            last_accepted: std::time::Instant::now(),
                            last_data: std::time::Instant::now(),
                        };
                        // Data from a freshly opened stream represents "now".
                        s.pad_to(now - 480);
                        sources.push(s);
                    };
                    match &spec.source {
                        TrackSource::System if sources.is_empty() => {
                            match open_process(std::process::id(), true) {
                                Ok(ep) => add(ep, None, None, &mut sources),
                                Err(_) => match open_device(true, None) {
                                    Ok(ep) => add(ep, None, None, &mut sources),
                                    Err(e) => problem = Some(format!("{}: PC-Sound nicht verfügbar ({e})", label(&spec))),
                                },
                            }
                        }
                        TrackSource::Device { device_id } if sources.is_empty() => match open_device(true, Some(device_id)) {
                            Ok(ep) => add(ep, None, None, &mut sources),
                            Err(e) => problem = Some(format!("{}: Audioausgang nicht verfügbar ({e})", label(&spec))),
                        },
                        TrackSource::Mic if sources.is_empty() => match open_device(false, None) {
                            Ok(ep) => add(ep, None, None, &mut sources),
                            Err(e) => problem = Some(format!("{}: kein Mikrofon ({e})", label(&spec))),
                        },
                        TrackSource::Input { device_id } if sources.is_empty() => match open_device(false, Some(device_id)) {
                            Ok(ep) => add(ep, None, None, &mut sources),
                            Err(e) => problem = Some(format!("{}: Audioeingang nicht verfügbar ({e})", label(&spec))),
                        },
                        TrackSource::Apps { apps } => {
                            // Drop sources whose process went away.
                            sources.retain(|s| {
                                let (Some(pid), Some(exe)) = (s.pid, s.exe.as_ref()) else { return true };
                                find_roots(exe).contains(&pid)
                            });
                            for exe in apps {
                                for pid in find_roots(exe) {
                                    if sources.iter().any(|s| s.pid == Some(pid)) {
                                        continue;
                                    }
                                    let opened = open_process(pid, false);
                                    log::debug!("[clipify::audio] {exe} pid {pid}: {:?}", opened.as_ref().err());
                                    match opened {
                                        Ok(ep) => add(ep, Some(pid), Some(exe.to_ascii_lowercase()), &mut sources),
                                        Err(e) => {
                                            problem = Some(format!(
                                                "{}: {exe} kann nicht aufgenommen werden ({e}) – benötigt Windows 10 2004 oder neuer",
                                                label(&spec)
                                            ))
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    if encoder.is_none() {
                        match AacEncoder::new() {
                            Ok(e) => encoder = Some(e),
                            Err(e) => problem = Some(format!("AAC-Encoder nicht verfügbar: {e}")),
                        }
                    }
                    let mut status = health.error.lock();
                    if problem.is_some() || !aac_failed {
                        if *status != problem {
                            if let Some(msg) = &problem { log::warn!("track {}: {msg}",index+1); }
                            *status = problem;
                        }
                    }
                }

                // Pull data; fill silence once a source is LATENCY behind.
                let now = clock.now_frame();
                let target = now - LATENCY_FRAMES;
                sources.retain_mut(|s| {
                    let alive = s.drain(&clock, mic);
                    // Loopback endpoints send nothing while nothing plays.
                    // Only then fill with silence, so a briefly late packet
                    // never gets cut against padding.
                    if s.last_data.elapsed() >= std::time::Duration::from_millis(IDLE_MS) {
                        s.pad_to(target);
                        s.synced = false;
                    }
                    if s.end > now + SAMPLE_RATE as i64 {
                        // Clock went haywire (device change); resync.
                        s.buf.clear();
                        s.end = pos;
                        s.pad_to(target);
                    }
                    alive
                });

                if mic {
                    let timeout = std::time::Duration::from_secs(3);
                    if let Some(s) = sources.first() {
                        let reason = if s.last_data.elapsed() >= timeout {
                            Some("no microphone packets")
                        } else if s.last_accepted.elapsed() >= timeout {
                            Some("microphone packets outside timeline")
                        } else if last_output.elapsed() >= timeout {
                            Some("no microphone AAC output")
                        } else { None };
                        if let Some(reason) = reason {
                            let msg = format!("{}: {reason}, reconnecting", spec.name);
                            log::warn!("{msg}");
                            *health.error.lock() = Some(msg);
                            health.peak.store(0, Ordering::Relaxed);
                            sources.clear();
                            encoder = None;
                            aac_failed = true;
                            force_local = true;
                            last_scan = Some(std::time::Instant::now());
                            last_output = std::time::Instant::now();
                            pos = pos.max(target / FRAME * FRAME);
                        }
                    } else {
                        last_output = std::time::Instant::now();
                    }
                }
                let available = sources.iter().map(|s| s.end).min().unwrap_or(target);
                let g = gain.load(Ordering::Acquire) as f32 * 0.001;

                while available - pos >= FRAME {
                    if let Some(enc) = encoder.as_ref() {
                        mix.iter_mut().for_each(|m| *m = 0.0);
                        for s in &sources {
                            let off = (pos - s.start()) as usize * 2;
                            if let Some(chunk) = s.buf.get(off..off + FRAME as usize * 2) {
                                for (m, v) in mix.iter_mut().zip(chunk) {
                                    *m += *v;
                                }
                            }
                        }
                        if let Some(denoiser) = denoiser.as_mut() { denoiser.process(&mut mix); }
                        pcm.clear();
                        pcm.extend(mix.iter().map(|v| ((v * g).clamp(-1.0, 1.0) * 32767.0) as i16));
                        if let Some(tx) = &stream {
                            let stream_gain = if g == 0.0 { 0.0 } else { spec.stream_volume.min(200) as f32 / 100.0 };
                            let samples = mix.iter().map(|s| (*s * stream_gain).clamp(-1.0, 1.0)).collect();
                            let _ = tx.try_send((index as usize, pos, samples));
                        }
                        if let Some(tx) = &monitor {
                            let monitor_gain = if g == 0.0 { 0.0 } else { spec.monitor_volume.min(200) as f32 / 100.0 };
                            let samples = mix.iter().map(|s| (*s * monitor_gain).clamp(-1.0, 1.0)).collect();
                            let _ = tx.try_send((index as usize, pos, samples));
                        }
                        let pts = pos * HNS_PER_SECOND / SAMPLE_RATE as i64;
                        let gen = generation.load(Ordering::Acquire);
                        if mic { health.measure(&pcm); }
                        let mut encode = || enc.encode(&pcm, pts, |payload, t, d| {
                            #[cfg(test)]
                            if health.stall_aac.load(Ordering::Relaxed) { return; }
                            if payload.is_empty() { return; }
                            last_output = std::time::Instant::now();
                            if first_packet || aac_failed {
                                log::info!("track {} AAC output ready", index+1);
                                first_packet = false;
                                if aac_failed && (!sources.is_empty() || matches!(spec.source,TrackSource::Apps{..})) {
                                    aac_failed = false;
                                    *health.error.lock() = None;
                                }
                            }
                            ring.lock().push(EncodedPacket {
                                track: TrackKind::Audio(index),
                                data: Arc::from(payload.into_boxed_slice()),
                                pts_hns: t,
                                duration_hns: d,
                                keyframe: true,
                                generation: gen,
                            });
                        });
                        #[cfg(test)]
                        let result = if health.fail_next.swap(false,Ordering::Relaxed) {
                            Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))
                        } else { encode() };
                        #[cfg(not(test))]
                        let result = encode();
                        if let Err(e) = result {
                            let msg = format!("{}: AAC failed ({e}), retrying",spec.name);
                            if !aac_failed { log::warn!("track {}: {msg}",index+1); }
                            *health.error.lock() = Some(msg);
                            aac_failed = true;
                            health.peak.store(0,Ordering::Relaxed);
                            encoder = None; // recreate on next scan, never spin per frame
                        }
                    }
                    pos += FRAME;
                }
                for s in sources.iter_mut() {
                    s.consume_to(pos);
                }

                std::thread::sleep(std::time::Duration::from_millis(8));
            }

            drop(sources);
            drop(encoder);
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

#[cfg(all(test,windows,not(feature="headless-sim")))]
pub(crate) use imp::tones;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mic_meter_peaks_decay_and_silence() {
        let meter = TrackHealth::new(TrackSource::Mic);
        assert_eq!(meter.db(),-60.);
        meter.measure(&[0,-16384]);
        assert!((meter.db()+6.02).abs()<0.01);
        meter.measure(&[i16::MIN]);
        assert_eq!(meter.db(),0.);
        for _ in 0..100 { meter.measure(&[0]); }
        assert_eq!(meter.db(),-60.);
    }

    #[cfg(all(windows,not(feature="headless-sim")))]
    #[test]
    #[ignore="requires a live Windows microphone, stores no audio files"]
    fn live_microphone_reconnect() {
        use std::time::{Duration,Instant};
        let source = std::env::var("CLIPIFY_TEST_MIC").map(|device_id| TrackSource::Input { device_id }).unwrap_or(TrackSource::Mic);
        let health = Arc::new(TrackHealth::new(source.clone()));
        let spec = TrackSpec { source, name:"Test".into(),volume:100,noise_suppression:false,
            send_to_monitor:false,monitor_volume:100,send_to_stream:false,stream_volume:100 };
        let mut origin = 0;
        unsafe { windows::Win32::System::Performance::QueryPerformanceCounter(&mut origin).unwrap(); }
        let ring = Arc::new(Mutex::new(RollingRingBuffer::new(10,16)));
        let capture = AudioCapture::start(vec![spec],vec![Arc::new(AtomicU32::new(1000))],vec![health.clone()],
            String::new(),String::new(),origin,ring.clone(),
            Arc::new(AtomicU32::new(1)),Arc::new(Mutex::new(None))).unwrap();
        let until = Instant::now()+Duration::from_secs(9);
        let mut observed = false;
        let mut before = 0;
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
            let bytes = ring.lock().bytes();
            if before == 0 && bytes > 2000 {
                before = bytes;
                health.stall_aac.store(true,Ordering::Relaxed);
            }
            let err = health.error.lock().clone();
            if err.as_deref().is_some_and(|s| s.contains("no microphone AAC output")) {
                observed = true;
                health.stall_aac.store(false,Ordering::Relaxed);
            }
            if observed && err.is_none() && bytes > before + 2000 { break; }
        }
        capture.stop();
        assert!(before > 0 && observed && health.error.lock().is_none());
        assert!(ring.lock().bytes() > before + 2000);
    }

    #[cfg(all(windows,not(feature="headless-sim")))]
    #[test]
    #[ignore="requires Windows AAC encoder"]
    fn aac_failure_retries() {
        use std::time::{Duration,Instant};
        let source = TrackSource::Apps { apps: vec![] };
        let health = Arc::new(TrackHealth::new(source.clone()));
        health.fail_next.store(true,Ordering::Relaxed);
        let spec = TrackSpec { source, name:"Test".into(),volume:100,noise_suppression:false,
            send_to_monitor:false,monitor_volume:100,send_to_stream:false,stream_volume:100 };
        let mut origin = 0;
        unsafe { windows::Win32::System::Performance::QueryPerformanceCounter(&mut origin).unwrap(); }
        let capture = AudioCapture::start(vec![spec],vec![Arc::new(AtomicU32::new(1000))],vec![health.clone()],
            String::new(),String::new(),origin,Arc::new(Mutex::new(RollingRingBuffer::new(5,16))),
            Arc::new(AtomicU32::new(1)),Arc::new(Mutex::new(None))).unwrap();
        let deadline = Instant::now()+Duration::from_secs(6);
        let mut observed = false;
        while Instant::now() < deadline {
            let err = health.error.lock().clone();
            if err.as_deref().is_some_and(|s|s.contains("AAC failed")) { observed=true; }
            if observed && err.is_none() { break; }
            std::thread::sleep(Duration::from_millis(40));
        }
        capture.stop();
        assert!(observed && health.error.lock().is_none());
    }

    #[test]
    fn stream_mix_aligns_channels_and_releases_old_audio() {
        let mut queues = vec![VecDeque::from([(10, vec![0.25, 0.5, 0.5, 0.25])]),
                              VecDeque::from([(11, vec![0.5, 0.25])])];
        assert_eq!(stream_mix_at(&mut queues, 9), [0.0, 0.0]);
        assert_eq!(stream_mix_at(&mut queues, 10), [0.25, 0.5]);
        assert_eq!(stream_mix_at(&mut queues, 11), [1.0, 0.5]);
        assert_eq!(stream_mix_at(&mut queues, 12), [0.0, 0.0]);
        assert!(queues.iter().all(VecDeque::is_empty));
    }
}

// ---------------------------------------------------------------------------
// Non-Windows stub
// ---------------------------------------------------------------------------

#[cfg(any(not(windows), feature = "headless-sim"))]
mod imp {
    use super::*;

    pub(super) fn run_stream_mix(
        _device_id: String,
        _rx: Receiver<StreamPacket>,
        _origin_qpc: i64,
        stop: Arc<AtomicBool>,
        _status: Arc<Mutex<Option<String>>>,
    ) {
        while !stop.load(Ordering::Acquire) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub(super) fn list_audio_devices() -> Vec<AudioDevice> {
        vec![
            AudioDevice { id: "sonar-game".into(), name: "SteelSeries Sonar - Gaming".into(), kind: "render".into(), is_default: true },
            AudioDevice { id: "sonar-chat".into(), name: "SteelSeries Sonar - Chat".into(), kind: "render".into(), is_default: false },
            AudioDevice { id: "sonar-mic".into(), name: "SteelSeries Sonar - Microphone".into(), kind: "capture".into(), is_default: true },
            AudioDevice { id: "sonar-stream".into(), name: "SteelSeries Sonar - Stream".into(), kind: "capture".into(), is_default: false },
        ]
    }

    pub(super) fn list_audio_apps() -> Vec<AudioApp> {
        vec![
            AudioApp { exe: "discord.exe".into(), title: "discord".into(), pid: 0 },
            AudioApp { exe: "spotify.exe".into(), title: "spotify".into(), pid: 0 },
        ]
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_track(
        index: u8,
        _spec: TrackSpec,
        _gain: Arc<AtomicU32>,
        _origin_qpc: i64,
        stop: Arc<AtomicBool>,
        ring: Arc<Mutex<RollingRingBuffer>>,
        generation: Arc<AtomicU32>,
        _status: Arc<TrackHealth>,
        _stream: Option<Sender<StreamPacket>>,
        _monitor: Option<Sender<StreamPacket>>,
    ) {
        // 21.3 ms AAC frames of silence keep the muxer path exercised.
        let frame_hns = 1024 * HNS_PER_SECOND / SAMPLE_RATE as i64;
        let mut pts = 0i64;
        while !stop.load(Ordering::Acquire) {
            ring.lock().push(EncodedPacket {
                track: TrackKind::Audio(index),
                data: Arc::from(vec![0u8; 384].into_boxed_slice()),
                pts_hns: pts,
                duration_hns: frame_hns,
                keyframe: true,
                generation: generation.load(Ordering::Acquire),
            });
            pts += frame_hns;
            std::thread::sleep(std::time::Duration::from_millis(21));
        }
    }
}
