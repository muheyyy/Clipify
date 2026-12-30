//! ClipFlow capture engine.
//!
//! Pipeline (all GPU resident, zero CPU readback of pixel data):
//!
//! ```text
//!  IDXGIOutputDuplication ──► ID3D11Texture2D (B8G8R8A8)
//!            │
//!            ├─► ID3D11VideoProcessor  (BGRA ➜ NV12, scale, full/limited range)
//!            │
//!            └─► IMFTransform (hardware H.264/HEVC MFT: NVENC / AMF / QSV)
//!                        │
//!                        └─► EncodedPacket ──► RollingRingBuffer (Arc<[u8]>)
//!                                                        │
//!                          Alt+C ──────────────────────► IMFSinkWriter ➜ .mp4
//! ```
//!
//! Design notes
//! * The ring buffer stores **already encoded** H.264 access units, which is why
//!   120 s of 1080p60 costs ~90 MB of RAM at 6 Mbit/s instead of ~45 GB of raw
//!   BGRA. Idle footprint (buffer disarmed) stays below 20 MB.
//! * Every frame payload lives behind an `Arc<[u8]>`, so flushing the buffer to
//!   disk is a pointer-copy snapshot: the capture thread is blocked for tens of
//!   microseconds, not milliseconds.
//! * All DXGI/D3D11 error paths funnel through [`is_device_lost`] and trigger a
//!   full, allocation-free-ish rebuild of the graphics stack while keeping the
//!   already-captured history intact.

#![allow(clippy::too_many_arguments)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Public data model (mirrored 1:1 by `src/lib/types.ts` on the frontend)
// ---------------------------------------------------------------------------

/// 100-nanosecond units: the native Media Foundation time base.
pub const HNS_PER_SECOND: i64 = 10_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EncoderVendor {
    Nvenc,
    AmdAmf,
    IntelQsv,
    MediaFoundationSoftware,
    Unavailable,
}

impl EncoderVendor {
    pub fn label(self) -> &'static str {
        match self {
            EncoderVendor::Nvenc => "NVIDIA NVENC",
            EncoderVendor::AmdAmf => "AMD AMF (VCE)",
            EncoderVendor::IntelQsv => "Intel Quick Sync",
            EncoderVendor::MediaFoundationSoftware => "Media Foundation (software)",
            EncoderVendor::Unavailable => "Unavailable",
        }
    }

    /// Hardware MFTs get the low-latency + async unlock treatment.
    pub fn is_hardware(self) -> bool {
        matches!(
            self,
            EncoderVendor::Nvenc | EncoderVendor::AmdAmf | EncoderVendor::IntelQsv
        )
    }

    fn from_friendly_name(name: &str) -> Self {
        let n = name.to_ascii_lowercase();
        if n.contains("nvidia") || n.contains("nvenc") {
            EncoderVendor::Nvenc
        } else if n.contains("amd") || n.contains("amf") || n.contains("radeon") {
            EncoderVendor::AmdAmf
        } else if n.contains("intel") || n.contains("quick sync") || n.contains("qsv") {
            EncoderVendor::IntelQsv
        } else {
            EncoderVendor::MediaFoundationSoftware
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncoderInfo {
    pub vendor: EncoderVendor,
    pub friendly_name: String,
    pub codec: String,
    pub hardware: bool,
    pub adapter_name: String,
    pub dedicated_vram_mb: u64,
}

impl Default for EncoderInfo {
    fn default() -> Self {
        Self {
            vendor: EncoderVendor::Unavailable,
            friendly_name: "Not initialised".into(),
            codec: "H.264".into(),
            hardware: false,
            adapter_name: "—".into(),
            dedicated_vram_mb: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Codec {
    H264,
    Hevc,
}

impl Codec {
    pub fn as_str(self) -> &'static str {
        match self {
            Codec::H264 => "H.264",
            Codec::Hevc => "HEVC",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecorderConfig {
    #[serde(default = "stretch_default")]
    pub valorant_stretch: bool,
    pub buffer_seconds: u32,
    pub target_fps: u32,
    /// 0 = native monitor resolution.
    pub width: u32,
    pub height: u32,
    pub bitrate_kbps: u32,
    pub codec: Codec,
    pub monitor_index: u32,
    #[serde(default)]
    pub monitor_id: Option<String>,
    #[serde(skip)]
    pub prefer_duplication: bool,
    #[serde(skip)]
    pub display_name: Option<String>,
    /// One entry per MP4 audio track (system, mic, specific apps…).
    pub audio_tracks: Vec<crate::media::audio::TrackSpec>,
    #[serde(default, skip_serializing)]
    pub monitor_output_device_id: String,
    pub output_dir: PathBuf,
    /// Per-game subfolder the next flush lands in (None = output root).
    pub output_subfolder: Option<String>,
}

fn stretch_default() -> bool { true }

fn stretch_candidate(enabled: bool, width: u32, height: u32) -> bool {
    // Ignore portrait displays and rounding noise at nominal 16:9.
    enabled && width >= height && (width as u64 + 2) * 9 < height as u64 * 16
}

fn target_size((w, h): (u32, u32), (width, height): (u32, u32), stretch: bool) -> (u32, u32) {
    if stretch {
        let y = if height == 0 { h } else { height };
        return (((y as u64 * 16 + 9) / 18 * 2) as u32, y & !1);
    }
    let (x, y) = match (width, height) {
        (0, 0) => (w, h),
        (0, y) if y < h => ((w as u64 * y as u64 / h as u64) as u32, y),
        (0, _) => (w, h),
        (x, 0) => (x, h),
        size => size,
    };
    (x & !1, y & !1)
}

#[test]
fn valorant_stretch_sizes_and_settings() {
    assert!(stretch_candidate(true, 2134, 1440));
    assert!(!stretch_candidate(false, 2134, 1440));
    assert!(!stretch_candidate(true, 2560, 1440));
    assert!(!stretch_candidate(true, 3440, 1440));
    assert!(!stretch_candidate(true, 1080, 1920));
    assert_eq!(target_size((2134,1440),(0,1080),true),(1920,1080));
    assert_eq!(target_size((2134,1440),(0,1080),false),(1600,1080));
    assert_eq!(target_size((2134,1440),(0,0),true),(2560,1440));
    assert_eq!(target_size((1280,960),(0,1080),true),(1920,1080));
    assert_eq!(target_size((1280,960),(0,1080),false),(1280,960));
    assert_eq!(target_size((1280,960),(0,720),true),(1280,720));
    let mut value = serde_json::to_value(RecorderConfig::default()).unwrap();
    value.as_object_mut().unwrap().remove("valorant_stretch");
    assert!(serde_json::from_value::<RecorderConfig>(value.clone()).unwrap().valorant_stretch);
    value["valorant_stretch"] = false.into();
    assert!(!serde_json::from_value::<RecorderConfig>(value).unwrap().valorant_stretch);
}

impl Default for RecorderConfig {
    fn default() -> Self {
        Self {
            valorant_stretch: stretch_default(),
            buffer_seconds: 60,
            target_fps: 60,
            width: 0,
            height: 0,
            bitrate_kbps: 12_000,
            codec: Codec::H264,
            monitor_index: 0,
            monitor_id: None,
            prefer_duplication: false,
            display_name: None,
            audio_tracks: Vec::new(),
            monitor_output_device_id: String::new(),
            output_dir: default_output_dir(),
            output_subfolder: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EngineState {
    Idle,
    Paused,
    Starting,
    Buffering,
    Flushing,
    Recovering,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineStats {
    pub state: EngineState,
    pub encoder: EncoderInfo,
    pub width: u32,
    pub height: u32,
    pub target_fps: u32,
    /// Configured encode bitrate (kbps) — shown on the HUD / deck.
    pub bitrate_kbps: u32,
    pub capture_fps: f32,
    pub buffer_seconds: u32,
    pub buffered_seconds: f32,
    pub ring_bytes: u64,
    pub ring_frames: u32,
    pub process_rss_bytes: u64,
    pub encode_ms_avg: f32,
    pub gpu_submit_ms_avg: f32,
    pub dropped_frames: u64,
    pub device_resets: u32,
    pub audio_system: bool,
    pub audio_mic: bool,
    pub audio_drift_ms: f32,
    /// `Some(reason)` when the WASAPI/AAC audio path could not produce audio
    /// (e.g. the render device is held in exclusive mode by a game). Null when
    /// audio is healthy or disabled. The UI surfaces this on the deck.
    pub audio_error: Option<String>,
    #[serde(skip)]
    pub track_health: Vec<Arc<super::audio::TrackHealth>>,
    /// Privacy mode: a game is *not* in the foreground, so the engine is
    /// dropping frames and no gameplay is accumulating in the ring buffer.
    pub privacy_active: bool,
    pub uptime_seconds: u64,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipWriteResult {
    pub path: String,
    pub file_name: String,
    pub duration_seconds: f32,
    pub size_bytes: u64,
    pub flush_ms: f32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub has_audio: bool,
    /// Names of the audio tracks in file order.
    pub audio_tracks: Vec<String>,
}

/// Anything that can go wrong in the engine. Converted to a plain `String` at
/// the IPC boundary so the frontend never has to know about HRESULTs.
#[derive(Debug, thiserror::Error)]
pub enum RecorderError {
    #[error("capture engine is not running")]
    NotRunning,
    #[error("capture engine is already running")]
    AlreadyRunning,
    #[error("no frames in the rolling buffer yet")]
    EmptyBuffer,
    #[error("no compatible hardware encoder found (need NVENC, AMD AMF or Intel QSV)")]
    NoEncoder,
    #[error("monitor index {0} does not exist")]
    NoSuchMonitor(u32),
    #[error("graphics device lost and could not be recreated: {0}")]
    DeviceLost(String),
    #[error("io error: {0}")]
    Io(String),
    #[error("windows api error: {0}")]
    Win(String),
    #[error("{0}")]
    Other(String),
}

pub type RResult<T> = Result<T, RecorderError>;

impl From<std::io::Error> for RecorderError {
    fn from(e: std::io::Error) -> Self {
        RecorderError::Io(e.to_string())
    }
}

// ---------------------------------------------------------------------------
// Rolling ring buffer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    /// Audio track index (file order).
    Audio(u8),
}

/// One encoded access unit. `data` is an `Arc<[u8]>` so a full-buffer snapshot
/// is O(n) pointer copies rather than O(bytes) memcpy.
#[derive(Clone)]
pub struct EncodedPacket {
    pub track: TrackKind,
    pub data: Arc<[u8]>,
    /// Presentation timestamp in 100 ns units on the shared engine clock.
    pub pts_hns: i64,
    pub duration_hns: i64,
    pub keyframe: bool,
    /// Bumped whenever the graphics device is recreated; the muxer never emits
    /// packets from two different generations in one file.
    pub generation: u32,
}

impl EncodedPacket {
    #[inline]
    fn heap_size(&self) -> usize {
        self.data.len() + std::mem::size_of::<EncodedPacket>()
    }
}

/// Fixed-duration FIFO of encoded packets.
///
/// Eviction is GOP aligned: we never leave a buffer whose first video packet is
/// a delta frame, otherwise the flushed MP4 would start with macro-block soup.
pub struct RollingRingBuffer {
    session: Option<(crossbeam_channel::Sender<EncodedPacket>, Arc<AtomicBool>)>,
    video: VecDeque<EncodedPacket>,
    audio: VecDeque<EncodedPacket>,
    window_hns: i64,
    hard_byte_cap: usize,
    bytes: usize,
}

impl RollingRingBuffer {
    pub fn new(window_seconds: u32, hard_byte_cap_mb: usize) -> Self {
        Self {
            session: None,
            video: VecDeque::with_capacity(window_seconds as usize * 120),
            audio: VecDeque::with_capacity(window_seconds as usize * 60),
            window_hns: window_seconds as i64 * HNS_PER_SECOND,
            hard_byte_cap: hard_byte_cap_mb * 1024 * 1024,
            bytes: 0,
        }
    }

    pub fn set_window(&mut self, window_seconds: u32) {
        self.window_hns = window_seconds as i64 * HNS_PER_SECOND;
        self.prune();
    }

    pub fn push(&mut self, pkt: EncodedPacket) {
        if let Some((tx, overflow)) = &self.session {
            if let Err(e) = tx.try_send(pkt.clone()) {
                overflow.store(e.is_full(), Ordering::Release);
                self.session = None;
            }
        }
        self.bytes += pkt.heap_size();
        match pkt.track {
            TrackKind::Video => self.video.push_back(pkt),
            TrackKind::Audio(_) => self.audio.push_back(pkt),
        }
        self.prune();
    }

    fn newest_pts(&self) -> i64 {
        self.video.back().map(|p| p.pts_hns).unwrap_or(0)
    }

    /// Drop whole GOPs from the front until the window (and the hard byte cap)
    /// is satisfied.
    fn prune(&mut self) {
        let newest = self.newest_pts();
        let cutoff = newest - self.window_hns;

        loop {
            let over_time = self
                .video
                .front()
                .map(|p| p.pts_hns < cutoff)
                .unwrap_or(false);
            let over_bytes = self.bytes > self.hard_byte_cap;
            if !(over_time || over_bytes) || self.video.len() < 2 {
                break;
            }

            // Until the next keyframe arrives the entire GOP is needed for decoding.
            if !over_bytes && !self.video.iter().skip(1).any(|p| p.keyframe) {
                break;
            }
            // Pop the leading GOP: the current key frame plus every delta frame
            // that depends on it.
            if let Some(front) = self.video.pop_front() {
                self.bytes -= front.heap_size().min(self.bytes);
            }
            while let Some(next) = self.video.front() {
                if next.keyframe {
                    break;
                }
                let p = self.video.pop_front().unwrap();
                self.bytes -= p.heap_size().min(self.bytes);
            }
        }

        // Audio is independent of GOPs, just clip to the oldest surviving video
        // timestamp minus 200 ms of lead-in so the muxer can align cleanly.
        let audio_cutoff = self
            .video
            .front()
            .map(|p| p.pts_hns - HNS_PER_SECOND / 5)
            .unwrap_or(i64::MIN);
        while let Some(front) = self.audio.front() {
            if front.pts_hns >= audio_cutoff {
                break;
            }
            let p = self.audio.pop_front().unwrap();
            self.bytes -= p.heap_size().min(self.bytes);
        }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn video_frames(&self) -> usize {
        self.video.len()
    }

    pub fn span_seconds(&self) -> f32 {
        match (self.video.front(), self.video.back()) {
            (Some(a), Some(b)) => {
                ((b.pts_hns + b.duration_hns - a.pts_hns) as f64 / HNS_PER_SECOND as f64) as f32
            }
            _ => 0.0,
        }
    }

    pub fn clear(&mut self) {
        self.session = None;
        self.video.clear();
        self.audio.clear();
        self.bytes = 0;
    }

    /// Cheap snapshot used by the Alt+C flush. Only the newest `generation`
    /// survives and the video track always starts on a key frame.
    pub fn snapshot(&self, max_seconds: Option<f32>) -> (Vec<EncodedPacket>, Vec<EncodedPacket>) {
        let generation = self.video.back().map(|p| p.generation).unwrap_or(0);
        let newest = self.newest_pts();
        let lower_bound = match max_seconds {
            Some(s) => newest - (s as f64 * HNS_PER_SECOND as f64) as i64,
            None => i64::MIN,
        };

        // Find the first key frame at or after the lower bound (walking back so
        // we keep as much history as the user asked for).
        let Some(mut start_idx) = self.video.iter().position(|p| p.generation == generation && p.keyframe) else {
            return (Vec::new(),Vec::new());
        };
        for (i, p) in self.video.iter().enumerate() {
            if p.generation == generation && p.keyframe && p.pts_hns >= lower_bound {
                start_idx = i;
                break;
            }
            if p.generation == generation && p.keyframe {
                start_idx = i; // keep the newest key frame that is still older
            }
        }

        let video: Vec<EncodedPacket> = self
            .video
            .iter()
            .skip(start_idx)
            .filter(|p| p.generation == generation)
            .cloned()
            .collect();

        let audio_start = video.first().map(|p| p.pts_hns).unwrap_or(0);
        let audio: Vec<EncodedPacket> = self
            .audio
            .iter()
            .filter(|p| p.generation == generation && p.pts_hns + p.duration_hns >= audio_start)
            .cloned()
            .collect();

        (video, audio)
    }
}

// ---------------------------------------------------------------------------
// Shared engine state
// ---------------------------------------------------------------------------

struct SharedState {
    running: AtomicBool,
    stop_requested: AtomicBool,
    pub(super) force_device_reset: AtomicBool,
    force_keyframe: AtomicBool,
    /// Set by the frontend when privacy mode is on and no game has focus: the
    /// capture thread stops feeding the encoder, so the ring can never hold
    /// desktop footage.
    privacy_gate: AtomicBool,
    generation: Arc<AtomicU32>,
    dropped_frames: AtomicU64,
    device_resets: AtomicU32,
    frames_encoded: AtomicU64,
    video_packets: AtomicU64,
    encode_ns_total: AtomicU64,
    submit_ns_total: AtomicU64,
    started_at: Mutex<Option<Instant>>,
    state: RwLock<EngineState>,
    last_error: RwLock<Option<String>>,
    encoder: RwLock<EncoderInfo>,
    dimensions: RwLock<(u32, u32)>,
    capture_fps: RwLock<f32>,
    audio_drift_ms: RwLock<f32>,
    /// QPC value that is t = 0 for video *and* every audio track.
    clock_origin: AtomicI64,
    /// Shared with the audio thread, hence the `Arc`.
    ring: Arc<Mutex<RollingRingBuffer>>,
}

#[test]
fn recovery_releases_error_lock_before_waiting_for_state() {
    let engine = CaptureEngine::new();
    let probe = engine.progress_probe();
    let shared = engine.shared.clone();
    let state = engine.shared.state.read();
    let worker = std::thread::spawn(move || shared.recover("test stall"));
    let start = std::time::Instant::now();
    while engine.shared.last_error.try_read().is_none_or(|e| e.as_deref() != Some("test stall")) {
        assert!(start.elapsed() < std::time::Duration::from_secs(3));
        std::thread::yield_now();
    }
    let ring = engine.shared.ring.lock();
    assert_eq!(probe(), (0, false));
    drop(ring);
    drop(state);
    worker.join().unwrap();
    assert_eq!(engine.stats().state, EngineState::Recovering);
}

impl SharedState {
    fn new(cfg: &RecorderConfig) -> Self {
        Self {
            running: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
            force_device_reset: AtomicBool::new(false),
            force_keyframe: AtomicBool::new(false),
            privacy_gate: AtomicBool::new(false),
            generation: Arc::new(AtomicU32::new(1)),
            dropped_frames: AtomicU64::new(0),
            device_resets: AtomicU32::new(0),
            frames_encoded: AtomicU64::new(0),
            video_packets: AtomicU64::new(0),
            encode_ns_total: AtomicU64::new(0),
            submit_ns_total: AtomicU64::new(0),
            started_at: Mutex::new(None),
            state: RwLock::new(EngineState::Idle),
            last_error: RwLock::new(None),
            encoder: RwLock::new(EncoderInfo::default()),
            dimensions: RwLock::new((0, 0)),
            capture_fps: RwLock::new(0.0),
            audio_drift_ms: RwLock::new(0.0),
            clock_origin: AtomicI64::new(0),
            ring: Arc::new(Mutex::new(RollingRingBuffer::new(
                cfg.buffer_seconds,
                ring_cap_mb(cfg.buffer_seconds, cfg.bitrate_kbps),
            ))),
        }
    }

    fn set_state(&self, s: EngineState) {
        *self.state.write() = s;
    }

    fn fail(&self, msg: impl Into<String>) {
        let msg = msg.into();
        log::error!("[clipify::recorder] {msg}");
        *self.last_error.write() = Some(msg);
        self.set_state(EngineState::Error);
    }

    fn recover(&self, msg: impl Into<String>) {
        let msg = msg.into();
        let previous = self.last_error.write().replace(msg.clone());
        if previous.as_deref() != Some(msg.as_str()) {
            log::warn!("[clipify::recorder] recovering: {msg}");
        }
        self.set_state(EngineState::Recovering);
    }

    fn begin_rebuild(&self, reason: impl Into<String>) {
        self.device_resets.fetch_add(1, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.ring.lock().clear();
        *self.capture_fps.write() = 0.0;
        self.recover(reason);
    }
}

fn ring_cap_mb(buffer_seconds: u32, bitrate_kbps: u32) -> usize {
    // 1.6x head room over the nominal bitrate covers VBV overshoot on scene
    // cuts. Clamped so a mis-typed config can never eat the machine's RAM.
    let nominal = (buffer_seconds as u64 * bitrate_kbps as u64) / 8 / 1024;
    ((nominal as f64 * 1.6) as usize).clamp(24, 1536)
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    #[test]
    fn rebuild_discards_old_frames_and_keeps_capture_recoverable() {
        let shared = SharedState::new(&RecorderConfig::default());
        shared.ring.lock().push(EncodedPacket {
            track: TrackKind::Video,
            data: Arc::from(vec![1u8].into_boxed_slice()),
            pts_hns: 0,
            duration_hns: HNS_PER_SECOND / 60,
            keyframe: true,
            generation: 1,
        });
        assert_eq!(shared.ring.lock().video_frames(), 1);
        shared.begin_rebuild("display mode changed");
        assert_eq!(*shared.state.read(), EngineState::Recovering);
        assert_eq!(shared.ring.lock().video_frames(), 0);
        assert_eq!(shared.generation.load(Ordering::Acquire), 2);
        assert_eq!(shared.device_resets.load(Ordering::Relaxed), 1);
    }
}

pub fn default_output_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile).join("Videos").join("Clipify");
        }
    }
    std::env::temp_dir().join("Clipify")
}

// ---------------------------------------------------------------------------
// CaptureEngine - the public facade used by `commands.rs`
// ---------------------------------------------------------------------------

pub struct CaptureEngine {
    shared: Arc<SharedState>,
    config: RwLock<RecorderConfig>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    audio: Mutex<Option<crate::media::audio::AudioCapture>>,
    /// Written by the audio thread: the reason audio is unavailable, if any.
    audio_error: Arc<parking_lot::Mutex<Option<String>>>,
    /// Live per-track levels (permille, 0-2000) shared with the audio threads.
    track_gains: Mutex<Vec<Arc<AtomicU32>>>,
    track_health: Mutex<Vec<Arc<super::audio::TrackHealth>>>,
    /// Set by the muxer thread once the first flush produced a valid header.
    video_format: Arc<Mutex<Option<VideoFormatHeader>>>,
}

/// Everything the muxer needs to describe the elementary stream without
/// re-negotiating with the encoder (SPS/PPS live in `sequence_header`).
#[derive(Clone, Default)]
pub struct VideoFormatHeader {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub bitrate: u32,
    pub profile: u32,
    pub codec: u8, // 0 = H.264, 1 = HEVC
    pub sequence_header: Vec<u8>,
}

impl CaptureEngine {
    pub fn new() -> Self {
        let cfg = RecorderConfig::default();
        Self {
            shared: Arc::new(SharedState::new(&cfg)),
            config: RwLock::new(cfg),
            worker: Mutex::new(None),
            audio: Mutex::new(None),
            audio_error: Arc::new(parking_lot::Mutex::new(None)),
            track_gains: Mutex::new(Vec::new()),
            track_health: Mutex::new(Vec::new()),
            video_format: Arc::new(Mutex::new(None)),
        }
    }

    pub fn config(&self) -> RecorderConfig {
        self.config.read().clone()
    }

    /// Also detects an unwound capture thread that left the running flag set.
    pub fn capture_exited(&self) -> bool {
        self.worker.lock().as_ref().is_some_and(|h| h.is_finished())
    }

    pub fn is_running(&self) -> bool {
        self.shared.running.load(Ordering::Acquire)
    }

    /// Independent of all recorder locks, including during driver teardown.
    pub fn progress_probe(&self) -> impl Fn() -> (u64, bool) + Send + 'static {
        let shared = self.shared.clone();
        move || (shared.video_packets.load(Ordering::Relaxed), shared.privacy_gate.load(Ordering::Acquire))
    }

    pub fn stats(&self) -> EngineStats {
        let cfg = self.config.read().clone();
        let (buffered_seconds, ring_bytes, ring_frames) = {
            let ring = self.shared.ring.lock();
            (ring.span_seconds(), ring.bytes() as u64, ring.video_frames() as u32)
        };
        let state = *self.shared.state.read();
        let last_error = self.shared.last_error.read().clone();
        let frames = self.shared.frames_encoded.load(Ordering::Relaxed).max(1);
        let (w, h) = *self.shared.dimensions.read();
        let track_health = self.track_health.lock().clone();
        let track_error = track_health.iter().find_map(|h| h.error.lock().clone());

        EngineStats {
            state,
            encoder: self.shared.encoder.read().clone(),
            width: w,
            height: h,
            target_fps: cfg.target_fps,
            bitrate_kbps: cfg.bitrate_kbps,
            capture_fps: *self.shared.capture_fps.read(),
            buffer_seconds: cfg.buffer_seconds,
            buffered_seconds,
            ring_bytes,
            ring_frames,
            process_rss_bytes: process_rss_bytes(),
            encode_ms_avg: (self.shared.encode_ns_total.load(Ordering::Relaxed) as f64
                / frames as f64
                / 1.0e6) as f32,
            gpu_submit_ms_avg: (self.shared.submit_ns_total.load(Ordering::Relaxed) as f64
                / frames as f64
                / 1.0e6) as f32,
            dropped_frames: self.shared.dropped_frames.load(Ordering::Relaxed),
            device_resets: self.shared.device_resets.load(Ordering::Relaxed),
            audio_system: cfg.audio_tracks.iter().any(|t| {
                !matches!(
                    t.source,
                    crate::media::audio::TrackSource::Mic
                        | crate::media::audio::TrackSource::Input { .. }
                )
            }),
            audio_mic: cfg.audio_tracks.iter().any(|t| {
                matches!(
                    t.source,
                    crate::media::audio::TrackSource::Mic
                        | crate::media::audio::TrackSource::Input { .. }
                )
            }),
            audio_drift_ms: *self.shared.audio_drift_ms.read(),
            audio_error: track_error.or_else(|| self.audio_error.lock().clone()),
            track_health,
            privacy_active: self.shared.privacy_gate.load(Ordering::Acquire),
            uptime_seconds: self
                .shared
                .started_at
                .lock()
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0),
            last_error,
        }
    }

    /// Boots the whole pipeline. Returns as soon as the first key frame has
    /// landed in the ring buffer (or after 2 s, whichever comes first) so the
    /// UI can show "armed" without lying.
    pub fn start(&self, cfg: RecorderConfig) -> RResult<EngineStats> {
        if self.is_running() {
            return Err(RecorderError::AlreadyRunning);
        }
        std::fs::create_dir_all(&cfg.output_dir)?;

        {
            let mut ring = self.shared.ring.lock();
            *ring = RollingRingBuffer::new(
                cfg.buffer_seconds,
                ring_cap_mb(cfg.buffer_seconds, cfg.bitrate_kbps),
            );
        }
        *self.config.write() = cfg.clone();
        *self.shared.last_error.write() = None;
        self.shared.stop_requested.store(false, Ordering::Release);
        self.shared.running.store(true, Ordering::Release);
        self.shared.frames_encoded.store(0, Ordering::Relaxed);
        self.shared.encode_ns_total.store(0, Ordering::Relaxed);
        self.shared.submit_ns_total.store(0, Ordering::Relaxed);
        self.shared.dropped_frames.store(0, Ordering::Relaxed);
        *self.shared.started_at.lock() = Some(Instant::now());
        self.shared.set_state(EngineState::Starting);

        // Audio first: WASAPI needs a couple of hundred ms to spin up its
        // endpoint, and starting it early keeps A/V aligned from frame zero.
        // One shared t = 0 for video and every audio track.
        self.shared.clock_origin.store(qpc_now(), Ordering::Release);

        // Audio first: WASAPI needs a couple of hundred ms to spin up its
        // endpoints, and starting it early keeps A/V aligned from frame zero.
        if !cfg.audio_tracks.is_empty() {
            log::info!("opening {} audio tracks before video capture", cfg.audio_tracks.len());
            *self.audio_error.lock() = None;
            let gains: Vec<Arc<AtomicU32>> = cfg
                .audio_tracks
                .iter()
                .map(|t| Arc::new(AtomicU32::new(t.volume.min(200) * 10)))
                .collect();
            *self.track_gains.lock() = gains.clone();
            let health: Vec<_> = cfg.audio_tracks.iter().map(|t| Arc::new(super::audio::TrackHealth::new(t.source.clone()))).collect();
            *self.track_health.lock() = health.clone();
            match crate::media::audio::AudioCapture::start(
                cfg.audio_tracks.clone(),
                gains,
                health,
                cfg.monitor_output_device_id.clone(),
                self.shared.clock_origin.load(Ordering::Acquire),
                Arc::clone(&self.shared.ring),
                Arc::clone(&self.shared.generation),
                Arc::clone(&self.audio_error),
            ) {
                Ok(a) => *self.audio.lock() = Some(a),
                Err(e) => {
                    *self.audio_error.lock() = Some(format!("audio thread could not start: {e}"));
                    log::warn!("[clipify::audio] disabled: {e}");
                }
            }
        } else {
            *self.audio_error.lock() = None;
            self.track_gains.lock().clear();
            self.track_health.lock().clear();
        }

        let shared = Arc::clone(&self.shared);
        let fmt = Arc::clone(&self.video_format);
        log::info!("starting video capture thread");
        let thread_cfg = cfg.clone();
        let handle = std::thread::Builder::new()
            .name("clipify-capture".into())
            .spawn(move || {
                // The capture thread must never be starved by the game, but it
                // must also never starve the game: "above normal" is the sweet
                // spot measured across NVENC/AMF/QSV on 6-16 core parts.
                set_thread_priority_above_normal();
                capture_thread_main(shared, thread_cfg, fmt);
            })
            .map_err(|e| RecorderError::Other(format!("failed to spawn capture thread: {e}")))?;
        *self.worker.lock() = Some(handle);

        // Wait (bounded) for the pipeline to produce its first key frame.
        let deadline = Instant::now() + Duration::from_millis(2_000);
        while Instant::now() < deadline {
            if matches!(*self.shared.state.read(), EngineState::Buffering) {
                break;
            }
            if matches!(*self.shared.state.read(), EngineState::Error) {
                let msg = self
                    .shared
                    .last_error
                    .read()
                    .clone()
                    .unwrap_or_else(|| "unknown capture failure".into());
                self.stop();
                return Err(RecorderError::Other(msg));
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        Ok(self.stats())
    }

    pub fn stop(&self) {
        self.shared.stop_requested.store(true, Ordering::Release);
        if let Some(a) = self.audio.lock().take() {
            a.stop();
        }
        if let Some(h) = self.worker.lock().take() {
            let _ = h.join();
        }
        self.shared.running.store(false, Ordering::Release);
        self.track_health.lock().clear();
        self.shared.set_state(EngineState::Idle);
        let mut ring = self.shared.ring.lock();
        ring.clear();
        ring.video.shrink_to_fit();
        ring.audio.shrink_to_fit();
    }

    pub fn set_buffer_seconds(&self, seconds: u32) {
        let seconds = seconds.clamp(5, 600);
        self.config.write().buffer_seconds = seconds;
        self.shared.ring.lock().set_window(seconds);
    }

    /// Lets the running engine follow a folder change without a full restart.
    pub fn set_output_dir(&self, dir: PathBuf) {
        self.config.write().output_dir = dir;
    }

    /// Routes Alt+C flushes into `output_dir/<sub>/` (per-game folders). The
    /// commands layer recomputes this on every save, so it can never go stale.
    pub fn set_output_subfolder(&self, sub: Option<String>) {
        self.config.write().output_subfolder = sub;
    }

    /// Privacy mode: when `gate` turns on (no game focused), the ring history
    /// is dropped and the capture thread stops feeding the encoder, so the
    /// buffer can never hold desktop footage. Turning it off resumes capture
    /// from a clean slate (next frame is forced to a key frame).
    pub fn set_privacy_gate(&self, gate: bool) {
        // Store the gate BEFORE clearing: once the capture thread sees it, it
        // stops feeding the encoder, so nothing can be pushed after the clear.
        self.shared.privacy_gate.store(gate, Ordering::Release);
        if gate {
            self.shared.ring.lock().clear();
        }
    }

    /// Live mix balance (0-100 each). The audio thread picks the new gains up
    /// on its next loop — no engine restart needed.
    pub fn set_track_volumes(&self, volumes: &[u32]) {
        for (g, v) in self.track_gains.lock().iter().zip(volumes) {
            g.store((*v).min(200) * 10, Ordering::Release);
        }
    }

    pub fn simulate_device_loss(&self) {
        self.shared
            .force_device_reset
            .store(true, Ordering::Release);
    }

    /// The Alt+C path. Target: < 50 ms wall clock for a 60 s 1080p60 buffer.
    pub fn start_session(&self) -> RResult<SessionRecording> {
        let cfg = self.config();
        let (tx, rx) = crossbeam_channel::bounded::<EncodedPacket>(512);
        let overflow = Arc::new(AtomicBool::new(false));
        let header = self.video_format.lock();
        let format = header.clone().ok_or(RecorderError::EmptyBuffer)?;
        let generation = self.shared.generation.load(Ordering::Acquire);
        let mut ring = self.shared.ring.lock();
        if ring.session.is_some() { return Err(RecorderError::AlreadyRunning); }
        if !self.is_running() || !ring.video.back().is_some_and(|p| p.generation == generation) {
            return Err(RecorderError::EmptyBuffer);
        }
        let job = std::thread::Builder::new().name("clipify-session".into()).spawn(move || {
            let mut packets = rx.into_iter().filter(|p| p.generation == generation);
            let first = packets.find(|p| p.track == TrackKind::Video && p.keyframe)
                .ok_or(RecorderError::EmptyBuffer)?;
            let base = first.pts_hns;
            let start = std::time::Instant::now();
            let file_name = format!("Recording_{}.mp4",chrono::Local::now().format("%Y-%m-%d_%H-%M-%S-%3f"));
            let path = cfg.output_dir.join(&file_name);
            let tmp = path.with_extension("partial");
            let names: Vec<_> = cfg.audio_tracks.iter().take(super::audio::MAX_TRACKS).map(|a| a.name.clone()).collect();
            let mut end = base;
            let stream = std::iter::once(first).chain(packets)
                .filter(|p| p.pts_hns >= base)
                .inspect(|p| if p.track == TrackKind::Video { end = end.max(p.pts_hns+p.duration_hns); });
            platform::write_packets(&tmp, &format, (0..names.len() as u8).collect(), base, stream)?;
            std::fs::rename(&tmp, &path)?;
            Ok(ClipWriteResult {
                path: path.to_string_lossy().into_owned(), file_name,
                duration_seconds: (end-base) as f32 / HNS_PER_SECOND as f32,
                size_bytes: std::fs::metadata(path)?.len(), flush_ms: start.elapsed().as_secs_f32()*1000.,
                width: format.width, height: format.height, fps: format.fps_num,
                has_audio: !names.is_empty(), audio_tracks: names,
            })
        })?;
        ring.session = Some((tx, overflow.clone()));
        self.shared.force_keyframe.store(true, Ordering::Release);
        Ok(SessionRecording { job, overflow })
    }

    pub fn finish_session(&self, session: SessionRecording) -> RResult<ClipWriteResult> {
        self.shared.ring.lock().session = None;
        session.job.join().map_err(|_| RecorderError::Other("Recording writer stopped".into()))?
    }

    pub fn flush_to_disk(&self, max_seconds: Option<f32>) -> RResult<ClipWriteResult> {
        if !self.is_running() {
            return Err(RecorderError::NotRunning);
        }
        let t0 = Instant::now();
        let cfg = self.config.read().clone();

        // --- critical section: pointer-copy snapshot only ---------------
        let (video, audio) = {
            let ring = self.shared.ring.lock();
            if ring.video_frames() == 0 {
                return Err(RecorderError::EmptyBuffer);
            }
            ring.snapshot(max_seconds)
        };
        // ----------------------------------------------------------------

        if video.is_empty() { return Err(RecorderError::EmptyBuffer); }
        let header = self
            .video_format
            .lock()
            .clone()
            .ok_or_else(|| RecorderError::Other("encoder header not ready yet".into()))?;

        let prev_state = *self.shared.state.read();
        self.shared.set_state(EngineState::Flushing);

        let file_name = format!(
            "Clipify_{}.mp4",
            chrono::Local::now().format("%Y-%m-%d_%H-%M-%S")
        );
        let out_dir = match &cfg.output_subfolder {
            Some(sub) => cfg.output_dir.join(sub),
            None => cfg.output_dir.clone(),
        };
        let path = out_dir.join(&file_name);
        std::fs::create_dir_all(&out_dir)?;

        let duration_hns = match (video.first(), video.last()) {
            (Some(a), Some(b)) => (b.pts_hns + b.duration_hns - a.pts_hns).max(0),
            _ => 0,
        };

        let has_audio = !audio.is_empty();
        let written = mux_packets_to_mp4(&path, &header, &video, &audio)?;
        let audio_tracks: Vec<String> = written
            .iter()
            .map(|&i| {
                cfg.audio_tracks
                    .get(i as usize)
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| format!("Spur {}", i + 1))
            })
            .collect();

        let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        self.shared.set_state(prev_state);

        Ok(ClipWriteResult {
            path: path.to_string_lossy().to_string(),
            file_name,
            duration_seconds: duration_hns as f32 / HNS_PER_SECOND as f32,
            size_bytes,
            flush_ms: t0.elapsed().as_secs_f32() * 1000.0,
            width: header.width,
            height: header.height,
            fps: cfg.target_fps,
            has_audio,
            audio_tracks,
        })
    }
}

pub struct SessionRecording {
    job: std::thread::JoinHandle<RResult<ClipWriteResult>>,
    pub overflow: Arc<AtomicBool>,
}
impl SessionRecording {
    pub fn finished(&self) -> bool { self.job.is_finished() }
}

impl Default for CaptureEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for CaptureEngine {
    fn drop(&mut self) {
        if self.is_running() {
            self.stop();
        }
    }
}

// ===========================================================================
//                        WINDOWS IMPLEMENTATION
// ===========================================================================

#[cfg(all(windows, not(feature = "headless-sim")))]
mod win {
    use super::*;
    use windows::core::{Interface, PCWSTR, PWSTR};
    use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Graphics::SizeInt32;
    use windows::Win32::Foundation::{HANDLE, HMODULE, TRUE};
    use windows::Win32::Graphics::Direct3D::{
        D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    };
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
    };
    use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

    struct WgcCapture {
        pool: Direct3D11CaptureFramePool,
        _session: GraphicsCaptureSession,
        width: u32,
        height: u32,
    }

    impl WgcCapture {
        fn create(device: &ID3D11Device, output: &IDXGIOutput) -> windows::core::Result<Self> {
            unsafe {
                let monitor = output.GetDesc()?.Monitor;
                let interop: IGraphicsCaptureItemInterop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
                let item: GraphicsCaptureItem = interop.CreateForMonitor(monitor)?;
                log::info!("WGC monitor item created");
                // Free-threaded capture can still dispatch a final callback after
                // Close and CoUninitialize. Keep the module, not the session, alive.
                static PIN: std::sync::Once = std::sync::Once::new();
                PIN.call_once(|| {
                    use windows::Win32::System::LibraryLoader::*;
                    let mut module = Default::default();
                    let _ = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_PIN,
                        windows::core::w!("GraphicsCapture.dll"), &mut module);
                });
                let size = item.Size()?;
                log::info!("creating WGC pool {}x{}",size.Width,size.Height);
                if size.Width <= 0 || size.Height <= 0 {
                    return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG));
                }
                let dxgi: IDXGIDevice = device.cast()?;
                let inspectable = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?;
                let direct3d: IDirect3DDevice = inspectable.cast()?;
                let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                    &direct3d,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    SizeInt32 { Width: size.Width, Height: size.Height },
                )?;
                log::info!("creating WGC session");
                let session = pool.CreateCaptureSession(&item)?;
                let _ = session.SetIsCursorCaptureEnabled(true);
                // Windows may keep the border if this desktop app has not been
                // granted screenshot-border access in Privacy settings.
                if let Err(e) = session.SetIsBorderRequired(false) {
                    log::warn!("[clipify::recorder] Windows did not allow borderless capture: {e}");
                }
                session.StartCapture()?;
                if session.IsBorderRequired().unwrap_or(true) {
                    log::warn!("[clipify::recorder] Windows still requires the capture border; enable desktop apps under Privacy & security > Screenshot borders");
                }
                Ok(Self { pool, _session: session, width: size.Width as u32, height: size.Height as u32 })
            }
        }
    }

    pub(super) fn hr(e: windows::core::Error) -> RecorderError {
        let message = format!("{} (0x{:08X})", e.message(), e.code().0 as u32);
        if is_device_lost(&e) {
            RecorderError::DeviceLost(message)
        } else {
            RecorderError::Win(message)
        }
    }

    /// The four HRESULTs that mean "throw everything away and start over".
    pub(super) fn is_device_lost(e: &windows::core::Error) -> bool {
        let c = e.code();
        c == DXGI_ERROR_DEVICE_REMOVED
            || c == DXGI_ERROR_DEVICE_RESET
            || c == DXGI_ERROR_ACCESS_LOST
            || c == DXGI_ERROR_DEVICE_HUNG
            || c == DXGI_ERROR_DRIVER_INTERNAL_ERROR
    }

    // -------------------------------------------------------------- clock
    pub(super) struct QpcClock {
        freq: i64,
        origin: i64,
    }

    impl QpcClock {
        pub fn new() -> Self {
            let mut freq = 0i64;
            let mut now = 0i64;
            unsafe {
                let _ = QueryPerformanceFrequency(&mut freq);
                let _ = QueryPerformanceCounter(&mut now);
            }
            Self {
                freq: if freq == 0 { 10_000_000 } else { freq },
                origin: now,
            }
        }

        /// Converts a raw QPC stamp (as handed out by DXGI/WASAPI) into engine
        /// time. Both A and V use this, which is what kills drift.
        pub fn to_hns(&self, qpc: i64) -> i64 {
            ((qpc - self.origin) as i128 * HNS_PER_SECOND as i128 / self.freq as i128) as i64
        }

        pub fn with_origin(origin: i64) -> Self {
            let mut c = Self::new();
            if origin != 0 {
                c.origin = origin;
            }
            c
        }

        pub fn now_hns(&self) -> i64 {
            let mut now = 0i64;
            unsafe {
                let _ = QueryPerformanceCounter(&mut now);
            }
            self.to_hns(now)
        }
    }

    // ------------------------------------------------------- MF lifecycle
    pub(super) struct MfSession;

    impl MfSession {
        pub fn new() -> RResult<Self> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).map_err(hr)?;
            }
            Ok(Self)
        }
    }

    impl Drop for MfSession {
        fn drop(&mut self) {
            unsafe {
                let _ = MFShutdown();
                CoUninitialize();
            }
        }
    }

    // ----------------------------------------------------- D3D11 + DXGI
    pub(super) struct GraphicsStack {
        pub device: ID3D11Device,
        pub context: ID3D11DeviceContext,
        pub duplication: Option<IDXGIOutputDuplication>,
        wgc: Option<WgcCapture>,
        pub adapter_name: String,
        pub vram_mb: u64,
        pub luid: u64,
        monitor: usize,
        pub src_width: u32,
        pub src_height: u32,
    }

    // Finish GPU work before releasing the duplication and WGC surfaces.
    impl Drop for GraphicsStack {
        fn drop(&mut self) {
            unsafe {
                self.context.ClearState();
                self.context.Flush();
            }
            drop(self.duplication.take());
            if let Some(wgc) = self.wgc.take() {
                let _ = wgc._session.Close();
                let _ = wgc.pool.Close();
            }
        }
    }
    impl GraphicsStack {
        #[cfg(test)]
        pub fn create(monitor_index: u32) -> RResult<Self> {
            Self::open(monitor_index, None, None, false)
        }
        fn open(monitor_index: u32, name: Option<&str>, pinned: Option<&str>, duplication: bool) -> RResult<Self> {
            unsafe {
                log::info!("DXGI enumerating monitor={monitor_index} display={name:?} duplication={duplication}");
                let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(hr)?;

                // Walk adapters/outputs to find the requested monitor. Index is
                // flattened across adapters so a 2-GPU laptop behaves sanely.
                let mut flat = 0u32;
                let mut adapter_idx = 0u32;
                loop {
                    let adapter: IDXGIAdapter1 = match factory.EnumAdapters1(adapter_idx) {
                        Ok(a) => a,
                        Err(_) => break,
                    };
                    let adesc = adapter.GetDesc1().map_err(hr)?;

                    // Skip the Microsoft Basic Render Driver.
                    if (adesc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                        adapter_idx += 1;
                        continue;
                    }

                    let mut output_idx = 0u32;
                    loop {
                        let output: IDXGIOutput = match adapter.EnumOutputs(output_idx) {
                            Ok(o) => o,
                            Err(_) => break,
                        };
                        if let Ok(desc) = output.GetDesc() {
                            let id = String::from_utf16_lossy(&desc.DeviceName);
                            let id = id.trim_end_matches('\0');
                            if desc.AttachedToDesktop.as_bool() && matches_monitor(
                                pinned, monitor_path(&desc.DeviceName).as_deref(),
                                name.map_or(flat == monitor_index, |n| n == id)) {
                                let r = desc.DesktopCoordinates;
                                log::info!("display {id} {}x{} vendor={:04x} device={:04x} creating D3D11",r.right-r.left,r.bottom-r.top,adesc.VendorId,adesc.DeviceId);
                                return Self::build(&adapter, &adesc, &output, duplication);
                            }
                        }
                        flat += 1;
                        output_idx += 1;
                    }
                    adapter_idx += 1;
                }
                Err(RecorderError::NoSuchMonitor(monitor_index))
            }
        }

        unsafe fn build(
            adapter: &IDXGIAdapter1,
            adesc: &DXGI_ADAPTER_DESC1,
            output: &IDXGIOutput,
            prefer_duplication: bool,
        ) -> RResult<Self> {
            let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            let mut level = D3D_FEATURE_LEVEL::default();

            D3D11CreateDevice(
                adapter,
                // Must be UNKNOWN when an adapter is supplied.
                windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut level),
                Some(&mut context),
            )
            .map_err(hr)?;

            let device = device.ok_or_else(|| RecorderError::Other("no d3d11 device".into()))?;
            let context = context.ok_or_else(|| RecorderError::Other("no d3d11 context".into()))?;

            // Desktop Duplication + MF both call into the device from several
            // threads; without this the driver will happily corrupt itself.
            let mt: ID3D11Multithread = device.cast().map_err(hr)?;
            let _ = mt.SetMultithreadProtected(TRUE);

            let duplicate = || -> windows::core::Result<IDXGIOutputDuplication> {
                log::info!("opening Desktop Duplication");
                output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)
            };
            let mut duplication = None;
            if prefer_duplication {
                duplication = Some(duplicate().map_err(hr)?);
            }
            let wgc = if duplication.is_some() { None } else {
                log::info!("opening Windows Graphics Capture");
                match WgcCapture::create(&device, output) {
                Ok(capture) => {
                    log::info!("[clipify::recorder] Windows Graphics Capture started for monitor");
                    Some(capture)
                }
                Err(e) => {
                    log::warn!("[clipify::recorder] Windows Graphics Capture unavailable; using Desktop Duplication: {e}");
                    None
                }
                }
            };
            if wgc.is_none() && duplication.is_none() {
                duplication = Some(duplicate().map_err(hr)?);
            };
            let (src_width, src_height) = if let Some(wgc) = wgc.as_ref() {
                (wgc.width, wgc.height)
            } else {
                let desc = duplication.as_ref().unwrap().GetDesc();
                (desc.ModeDesc.Width, desc.ModeDesc.Height)
            };

            let adapter_name = String::from_utf16_lossy(
                &adesc.Description[..adesc
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(adesc.Description.len())],
            );

            let _ = adapter; // adapter kept alive through `device`

            Ok(Self {
                monitor: output.GetDesc().map_err(hr)?.Monitor.0 as usize,
                src_width,
                src_height,
                device,
                context,
                duplication,
                wgc,
                adapter_name,
                luid: ((adesc.AdapterLuid.HighPart as u64) << 32) | adesc.AdapterLuid.LowPart as u64,
                vram_mb: (adesc.DedicatedVideoMemory / (1024 * 1024)) as u64,
            })
        }
    }

    // --------------------------------------------- BGRA ➜ NV12 on the GPU
    pub(super) struct ColorConverter {
        vdevice: ID3D11VideoDevice,
        vcontext: ID3D11VideoContext,
        processor: ID3D11VideoProcessor,
        enumerator: ID3D11VideoProcessorEnumerator,
        nv12: Vec<ID3D11Texture2D>,
        out_views: Vec<ID3D11VideoProcessorOutputView>,
        current: usize,
        _dst_w: u32,
        _dst_h: u32,
    }

    impl ColorConverter {
        pub fn size(&self) -> (u32, u32) {
            (self._dst_w, self._dst_h)
        }
        pub fn new(
            device: &ID3D11Device,
            context: &ID3D11DeviceContext,
            src_w: u32,
            src_h: u32,
            dst_w: u32,
            dst_h: u32,
            fps: u32,
        ) -> RResult<Self> {
            unsafe {
                let vdevice: ID3D11VideoDevice = device.cast().map_err(hr)?;
                let vcontext: ID3D11VideoContext = context.cast().map_err(hr)?;

                let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                    InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                    InputFrameRate: DXGI_RATIONAL {
                        Numerator: fps,
                        Denominator: 1,
                    },
                    InputWidth: src_w,
                    InputHeight: src_h,
                    OutputFrameRate: DXGI_RATIONAL {
                        Numerator: fps,
                        Denominator: 1,
                    },
                    OutputWidth: dst_w,
                    OutputHeight: dst_h,
                    Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
                };

                let enumerator = vdevice
                    .CreateVideoProcessorEnumerator(&content_desc)
                    .map_err(hr)?;
                let processor = vdevice.CreateVideoProcessor(&enumerator, 0).map_err(hr)?;

                // Game capture is full-range RGB going to limited-range NV12;
                // getting this wrong is the classic "washed out clip" bug.
                let in_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                    _bitfield: 0x0000_0001, // Usage = playback, RGB_Range = full
                };
                let out_cs = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                    _bitfield: 0x0000_0004, // Nominal_Range = 16-235, BT.709
                };
                vcontext.VideoProcessorSetStreamColorSpace(&processor, 0, &in_cs);
                vcontext.VideoProcessorSetOutputColorSpace(&processor, &out_cs);
                vcontext.VideoProcessorSetStreamFrameFormat(
                    &processor,
                    0,
                    D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                );

                let nv12_desc = D3D11_TEXTURE2D_DESC {
                    Width: dst_w,
                    Height: dst_h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let ovd = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                    },
                };
                let mut nv12 = Vec::with_capacity(3);
                let mut out_views = Vec::with_capacity(3);
                for _ in 0..3 {
                    let mut texture = None;
                    device.CreateTexture2D(&nv12_desc, None, Some(&mut texture)).map_err(hr)?;
                    let texture = texture.ok_or_else(|| RecorderError::Other("no nv12 texture".into()))?;
                    let mut view = None;
                    vdevice.CreateVideoProcessorOutputView(&texture, &enumerator, &ovd, Some(&mut view)).map_err(hr)?;
                    out_views.push(view.ok_or_else(|| RecorderError::Other("no vp output view".into()))?);
                    nv12.push(texture);
                }

                Ok(Self {
                    vdevice,
                    vcontext,
                    processor,
                    enumerator,
                    nv12,
                    out_views,
                    current: 2,
                    _dst_w: dst_w,
                    _dst_h: dst_h,
                })
            }
        }

        // A temporary Alt+Tab must not split an MP4 or throw away the replay.
        // Keep the 16:9 encoder and fit non-game frames inside it, without distortion.
        fn game_viewport(&self, src: (u32, u32), stretch: bool) {
            use windows::Win32::Foundation::RECT;
            let (w,h) = self.size();
            let fit = ((src.0 as u64 * h as u64 / src.1 as u64) as u32 & !1).min(w);
            let left = if stretch { 0 } else { (w-fit)/2 & !1 };
            let right = if stretch { w } else { left+fit };
            let rect = RECT {left:left as i32,top:0,right:right as i32,bottom:h as i32};
            unsafe {
                self.vcontext.VideoProcessorSetOutputBackgroundColor(&self.processor, false, &D3D11_VIDEO_COLOR::default());
                self.vcontext.VideoProcessorSetStreamDestRect(&self.processor, 0, TRUE, Some(&rect));
            }
        }

        /// One `VideoProcessorBlt` = colour convert + scale + (optional) crop.
        pub fn output(&self) -> &ID3D11Texture2D { &self.nv12[self.current] }

        pub fn convert(&mut self, src: &ID3D11Texture2D) -> RResult<()> {
            unsafe {
                let ivd = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    FourCC: 0,
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPIV {
                            MipSlice: 0,
                            ArraySlice: 0,
                        },
                    },
                };
                let mut in_view: Option<ID3D11VideoProcessorInputView> = None;
                self.vdevice
                    .CreateVideoProcessorInputView(src, &self.enumerator, &ivd, Some(&mut in_view))
                    .map_err(hr)?;
                let in_view =
                    in_view.ok_or_else(|| RecorderError::Other("no vp input view".into()))?;

                let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                    Enable: TRUE,
                    OutputIndex: 0,
                    InputFrameOrField: 0,
                    PastFrames: 0,
                    FutureFrames: 0,
                    pInputSurface: std::mem::ManuallyDrop::new(Some(in_view)),
                    ..Default::default()
                };

                let next = (self.current + 1) % self.nv12.len();
                let result =
                    self.vcontext
                        .VideoProcessorBlt(&self.processor, &self.out_views[next], 0, std::slice::from_ref(&stream));
                // The ABI struct does not release its COM fields, even on failure.
                std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
                result.map_err(hr)?;
                self.current = next;
                Ok(())
            }
        }
    }

    // ------------------------------------------------ hardware H.264 MFT
    // IMFActivate caches its transform. Shut it down on rebuild and on
    // partial initialization failures so the GPU session can be reused.
    struct Activation(IMFActivate);
    impl Drop for Activation {
        fn drop(&mut self) {
            unsafe { let _ = self.0.ShutdownObject(); }
        }
    }
    pub(super) struct HardwareEncoder {
        _activation: Option<Activation>,
        transform: IMFTransform,
        events: Option<IMFMediaEventGenerator>,
        _dxgi_manager: Option<IMFDXGIDeviceManager>,
        staging: Option<(ID3D11DeviceContext, ID3D11Texture2D)>,
        attempt: usize,
        pub info: EncoderInfo,
        pub header: VideoFormatHeader,
        async_mode: bool,
        pending_input: u32,
        pending_output: u32,
        drain_complete: bool,
        width: u32,
        height: u32,
        fps: u32,
    }

    #[cfg(test)]
    std::thread_local! {
        static FAIL_ATTEMPTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn stage(name: &'static str) -> impl FnOnce(windows::core::Error) -> RecorderError {
        move |e| {
            let error = hr(e);
            log::warn!("encoder {name}: {error}");
            error
        }
    }

    #[test]
    #[ignore = "Requires a hardware D3D11 video processor, no desktop capture"]
    fn valorant_stretch_gpu() {
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(None, windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context)).unwrap();
            let device = device.unwrap();
            let context = context.unwrap();
            let mut converter = ColorConverter::new(&device,&context,2134,1440,1920,1080,60).unwrap();
            let desc = D3D11_TEXTURE2D_DESC {
                Width:2134,Height:1440,MipLevels:1,ArraySize:1,Format:DXGI_FORMAT_B8G8R8A8_UNORM,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                SampleDesc: DXGI_SAMPLE_DESC{Count:1,Quality:0}, ..Default::default()
            };
            // White edge stripes, gray center. Cropping would remove the stripes.
            let mut pixels = vec![128u8;2134*1440*4];
            for row in pixels.chunks_exact_mut(2134*4) {
                row[..80*4].fill(255);
                row[(2134-80)*4..].fill(255);
            }
            let mut src = None;
            device.CreateTexture2D(&desc, Some(&D3D11_SUBRESOURCE_DATA {
                pSysMem:pixels.as_ptr().cast(),SysMemPitch:2134*4,SysMemSlicePitch:0
            }),Some(&mut src)).unwrap();
            let src = src.unwrap();
            let mut staging = None;
            device.CreateTexture2D(&D3D11_TEXTURE2D_DESC {
                Width:1920,Height:1080,Format:DXGI_FORMAT_NV12,BindFlags:0,
                Usage:D3D11_USAGE_STAGING,CPUAccessFlags:D3D11_CPU_ACCESS_READ.0 as u32,..desc
            },None,Some(&mut staging)).unwrap();
            let staging = staging.unwrap();
            for active in [true,false,true] {
                converter.game_viewport((2134,1440),active);
                converter.convert(&src).unwrap();
                context.CopyResource(&staging,converter.output());
                let mut data = D3D11_MAPPED_SUBRESOURCE::default();
                context.Map(&staging,0,D3D11_MAP_READ,0,Some(&mut data)).unwrap();
                let row = std::slice::from_raw_parts(data.pData.cast::<u8>().add(540*data.RowPitch as usize),1920);
                let samples = [row[20],row[180],row[960],row[1740],row[1900]];
                context.Unmap(&staging,0);
                println!("stretch={active} luma={samples:?}");
                assert!((90..170).contains(&samples[2]));
                if active { assert!(samples[0]>200 && samples[4]>200); }
                else { assert!(samples[0]<32 && samples[4]<32 && samples[1]>200 && samples[3]>200); }
            }
        }
    }

    #[test]
    #[ignore = "Windows Media Foundation synthetic session integration"]
    fn session_with_pcm_mics() {
        use crate::media::{audio, mixdown, library::preview};
        let _mf = MfSession::new().unwrap();
        let gfx = GraphicsStack::create(0).unwrap();
        let mut enc = HardwareEncoder::configure(&gfx.device,640,360,30,2000,Codec::H264,
            &gfx.adapter_name,gfx.vram_mb,None,true,0).unwrap();
        let pixels = vec![128u8;640*360*3/2];
        let desc = D3D11_TEXTURE2D_DESC {
            Width:640,Height:360,MipLevels:1,ArraySize:1,Format:DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC{Count:1,Quality:0}, ..Default::default()
        };
        let mut tex = None;
        unsafe { gfx.device.CreateTexture2D(&desc,Some(&D3D11_SUBRESOURCE_DATA{
            pSysMem:pixels.as_ptr().cast(),SysMemPitch:640,SysMemSlicePitch:0
        }),Some(&mut tex)).unwrap() };
        let tex = tex.unwrap();
        let mut packets = unsafe { audio::tones(24,0) };
        packets.extend(unsafe { audio::tones(32,1) });
        for i in 0..105 {
            enc.submit(&tex,i*333333,333333,i%30==0).unwrap();
            enc.drain(|data,pts_hns,duration_hns,keyframe| packets.push(EncodedPacket{
                data,pts_hns,duration_hns,keyframe,generation:1,track:TrackKind::Video
            })).unwrap();
        }
        packets.sort_by_key(|p|p.pts_hns);
        let engine = CaptureEngine::new();
        let dir = std::env::temp_dir().join(format!("Clipify-session-{}-{}",std::process::id(),chrono::Utc::now().timestamp_millis()));
        std::fs::create_dir(&dir).unwrap();
        {
            let mut cfg = engine.config.write();
            cfg.output_dir = dir;
            cfg.audio_tracks = ["Mic 24","Mic 32"].iter().map(|name| audio::TrackSpec {
                name:name.to_string(), source:audio::TrackSource::Mic, volume:100,noise_suppression:false,
                send_to_monitor:false,monitor_volume:100,
            }).collect();
        }
        engine.shared.running.store(true,Ordering::Release);
        *engine.video_format.lock() = Some(enc.header.clone());
        engine.shared.ring.lock().set_window(1);
        let mut before = packets.iter().find(|p|p.track==TrackKind::Video && p.keyframe).unwrap().clone();
        before.pts_hns = -333333;
        engine.shared.ring.lock().push(before);
        let session = engine.start_session().unwrap();
        for pkt in packets { engine.shared.ring.lock().push(pkt); }
        let replay = engine.flush_to_disk(None).unwrap();
        let recording = engine.finish_session(session).unwrap();
        eprintln!("session {}s replay {}s",recording.duration_seconds,replay.duration_seconds);
        assert!(recording.duration_seconds>3.0 && replay.duration_seconds<recording.duration_seconds);
        for result in [recording,replay] {
            eprintln!("checking {}",result.file_name);
            let path=Path::new(&result.path);
            assert_eq!(mixdown::track_count(path).unwrap(),2);
            for index in 0..2 {
                let wav=mixdown::decode_track(path,index).unwrap();
                assert!(wav[44..].iter().any(|b|*b!=0));
            }
            assert!(preview::Video::new(path).unwrap().frame(0.).unwrap().is_some());
        }
        engine.stop();
    }

    #[test]
    #[ignore = "requires an interactive Windows GPU session with an encoder"]
    fn encoder_paths() {
        let _mf = MfSession::new().unwrap();
        let gfx = GraphicsStack::create(0).unwrap();
        let pixels = vec![128u8;1920*1080*3/2];
        let desc = D3D11_TEXTURE2D_DESC {
            Width:1920,Height:1080,MipLevels:1,ArraySize:1,Format:DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC{Count:1,Quality:0}, ..Default::default()
        };
        let mut tex = None;
        unsafe { gfx.device.CreateTexture2D(&desc,Some(&D3D11_SUBRESOURCE_DATA{
            pSysMem:pixels.as_ptr().cast(),SysMemPitch:1920,SysMemSlicePitch:0
        }),Some(&mut tex)).unwrap() };
        let tex = tex.unwrap();
        let matched = HardwareEncoder::enumerate(Codec::H264,Some(gfx.luid)).unwrap();
        assert!(!matched.is_empty());
        eprintln!("matched adapter MFT {}",matched[0].1);
        for skip in [0,1,usize::MAX] {
            FAIL_ATTEMPTS.with(|n| n.set(skip));
            let mut enc = HardwareEncoder::create(&gfx.device,1920,1080,60,12000,Codec::H264,&gfx.adapter_name,gfx.vram_mb,gfx.luid,0).unwrap();
            eprintln!("{} -> {}",gfx.adapter_name,enc.info.friendly_name);
            assert_eq!(enc.info.hardware,skip!=usize::MAX);
            assert_eq!(enc.staging.is_some(),skip!=0);
            let mut packets = 0;
            let mut keys = 0;
            let mut sink = |p:Arc<[u8]>,_,_,key:bool| {
                assert!(!p.is_empty());
                packets += 1;
                keys += key as usize;
            };
            for i in 0..60 {
                enc.drain(&mut sink).unwrap();
                enc.submit(&tex,i*166667,166667,i==0).unwrap();
                std::thread::sleep(Duration::from_millis(16));
            }
            enc.drain(&mut sink).unwrap();
            eprintln!("{packets} packets {keys} keys");
            assert!(packets>0 && keys>0);
        }
    }

    impl HardwareEncoder {
        pub fn create(
            device: &ID3D11Device,
            width: u32,
            height: u32,
            fps: u32,
            bitrate_kbps: u32,
            codec: Codec,
            adapter_name: &str,
            vram_mb: u64,
            luid: u64,
            skip: usize,
        ) -> RResult<Self> {
            log::info!("capture GPU={adapter_name} luid={luid:016x} VRAM={vram_mb} MiB output={width}x{height} {fps}fps {bitrate_kbps}kbps requested={} skip={skip}",codec.as_str());
            let mut attempt = 0;
            let codecs: &[Codec] = if codec == Codec::Hevc { &[Codec::Hevc, Codec::H264] } else { &[Codec::H264] };
            for &kind in codecs {
                let mut candidates = Self::enumerate(kind,Some(luid)).unwrap_or_else(|e| {
                    log::warn!("MFTEnum2 adapter filter failed: {e}");
                    vec![]
                });
                if candidates.is_empty() {
                    log::warn!("no adapter-specific {} MFT, using vendor preference",kind.as_str());
                    candidates = Self::enumerate(kind,None).unwrap_or_else(|e| {
                        log::warn!("MFTEnumEx failed: {e}");
                        vec![]
                    });
                    let vendor = EncoderVendor::from_friendly_name(adapter_name);
                    candidates.sort_by_key(|(_,name)| EncoderVendor::from_friendly_name(name) != vendor);
                }
                for (act,name) in candidates {
                    for memory in [false,true] {
                        attempt += 1;
                        if attempt <= skip { continue; }
                        let path = if memory {"system NV12"} else {"D3D11"};
                        log::info!("attempt {attempt} {} {name} via {path}",kind.as_str());
                        match Self::configure(device,width,height,fps,bitrate_kbps,kind,adapter_name,vram_mb,Some((act.clone(), name.clone())),memory,attempt) {
                            Ok(enc)=>return Ok(enc),
                            Err(e @ RecorderError::DeviceLost(_))=>return Err(e),
                            Err(e)=>log::warn!("attempt {attempt} failed: {e}"),
                        }
                    }
                }
            }
            log::warn!("trying Microsoft CPU H.264 with system NV12");
            Self::configure(device,width,height,fps,bitrate_kbps,Codec::H264,adapter_name,vram_mb,None,true,0)
        }

        fn enumerate(codec: Codec, luid: Option<u64>) -> RResult<Vec<(IMFActivate,String)>> {
            unsafe {
                let subtype = match codec {
                    Codec::H264 => MFVideoFormat_H264,
                    Codec::Hevc => MFVideoFormat_HEVC,
                };

                // 1. Enumerate hardware encoders, preferring the vendor MFT that
                //    lives on the same adapter as our D3D device.
                let in_info = MFT_REGISTER_TYPE_INFO {
                    guidMajorType: MFMediaType_Video,
                    guidSubtype: MFVideoFormat_NV12,
                };
                let out_info = MFT_REGISTER_TYPE_INFO {
                    guidMajorType: MFMediaType_Video,
                    guidSubtype: subtype,
                };

                let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
                let mut count: u32 = 0;
                let flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER;
                if let Some(id) = luid {
                    let mut attrs = None;
                    MFCreateAttributes(&mut attrs,1).map_err(hr)?;
                    let attrs = attrs.ok_or(RecorderError::NoEncoder)?;
                    attrs.SetUINT64(&MFT_ENUM_ADAPTER_LUID,id).map_err(hr)?;
                    MFTEnum2(MFT_CATEGORY_VIDEO_ENCODER,flags,Some(&in_info),Some(&out_info),&attrs,&mut activates,&mut count)
                } else {
                    MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER,flags,Some(&in_info),Some(&out_info),&mut activates,&mut count)
                }.map_err(hr)?;
                let mut candidates = Vec::new();
                if !activates.is_null() {
                    let slice = std::slice::from_raw_parts_mut(activates, count as usize);
                    for act in slice.iter_mut().filter_map(Option::take) {
                        let mut name = PWSTR::null();
                        let mut len = 0u32;
                        let friendly = if act
                            .GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut name, &mut len)
                            .is_ok()
                        {
                            let s = name.to_string().unwrap_or_default();
                            windows::Win32::System::Com::CoTaskMemFree(Some(
                                name.0 as *const std::ffi::c_void,
                            ));
                            s
                        } else {
                            "Hardware Encoder".to_string()
                        };
                        candidates.push((act,friendly));
                    }
                    windows::Win32::System::Com::CoTaskMemFree(Some(
                        activates as *const std::ffi::c_void,
                    ));
                }

                Ok(candidates)
            }
        }

        fn configure(
            device: &ID3D11Device,
            width: u32,
            height: u32,
            fps: u32,
            bitrate_kbps: u32,
            codec: Codec,
            adapter_name: &str,
            vram_mb: u64,
            chosen: Option<(IMFActivate,String)>,
            memory: bool,
            attempt: usize,
        ) -> RResult<Self> {
            unsafe {
                let subtype = if codec == Codec::H264 {MFVideoFormat_H264} else {MFVideoFormat_HEVC};
                let (transform, friendly, activation) = match chosen {
                    Some((act, name)) => {
                        let guard = Activation(act);
                        let t: IMFTransform = guard.0.ActivateObject().map_err(stage("ActivateObject"))?;
                        (t, name, Some(guard))
                    }
                    None => {
                        let t: IMFTransform = windows::Win32::System::Com::CoCreateInstance(
                            &CLSID_MSH264EncoderMFT,
                            None,
                            windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
                        )
                        .map_err(stage("CPU activation"))?;
                        (t, "Microsoft H.264 Encoder MFT".to_string(), None)
                    }
                };

                // 3. Async unlock + low latency BEFORE any type negotiation.
                let attrs = transform.GetAttributes().ok();
                let mut async_mode = false;
                if let Some(a) = attrs.as_ref() {
                    if a.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) == 1 {
                        a.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1).map_err(stage("MF_TRANSFORM_ASYNC_UNLOCK"))?;
                        async_mode = true;
                    }
                    let _ = a.SetUINT32(&MF_LOW_LATENCY, 1);
                }
                let (manager, staging) = if memory {
                    let desc = D3D11_TEXTURE2D_DESC {
                        Width: width, Height: height, MipLevels: 1, ArraySize: 1,
                        Format: DXGI_FORMAT_NV12, SampleDesc: DXGI_SAMPLE_DESC {Count:1,Quality:0},
                        Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        ..Default::default()
                    };
                    let mut texture = None;
                    device.CreateTexture2D(&desc,None,Some(&mut texture)).map_err(stage("staging texture"))?;
                    (None,Some((device.GetImmediateContext().map_err(hr)?,texture.ok_or(RecorderError::NoEncoder)?)))
                } else {
                    let mut token = 0;
                    let mut manager = None;
                    MFCreateDXGIDeviceManager(&mut token,&mut manager).map_err(stage("MFCreateDXGIDeviceManager"))?;
                    let manager = manager.ok_or(RecorderError::NoEncoder)?;
                    manager.ResetDevice(device,token).map_err(stage("ResetDevice"))?;
                    transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER,manager.as_raw() as usize).map_err(stage("SET_D3D_MANAGER"))?;
                    (Some(manager),None)
                };

                // 5. Output type first - that is the MFT contract.
                let out_type = MFCreateMediaType().map_err(hr)?;
                out_type
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                    .map_err(hr)?;
                out_type.SetGUID(&MF_MT_SUBTYPE, &subtype).map_err(hr)?;
                out_type
                    .SetUINT32(&MF_MT_AVG_BITRATE, bitrate_kbps * 1000)
                    .map_err(hr)?;
                out_type
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .map_err(hr)?;
                set_attr_size(&out_type, &MF_MT_FRAME_SIZE, width, height)?;
                set_attr_ratio(&out_type, &MF_MT_FRAME_RATE, fps, 1)?;
                set_attr_ratio(&out_type, &MF_MT_PIXEL_ASPECT_RATIO, 1, 1)?;
                if codec == Codec::H264 {
                    out_type
                        .SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)
                        .map_err(hr)?;
                }
                // 1 key frame per second: fine-grained ring eviction + fast seek.
                let _ = out_type.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, fps);
                transform.SetOutputType(0, &out_type, 0).map_err(stage("SetOutputType"))?;

                // 6. Input type: NV12 straight from the video processor.
                let in_type = MFCreateMediaType().map_err(hr)?;
                in_type
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                    .map_err(hr)?;
                in_type
                    .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                    .map_err(hr)?;
                in_type
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .map_err(hr)?;
                set_attr_size(&in_type, &MF_MT_FRAME_SIZE, width, height)?;
                set_attr_ratio(&in_type, &MF_MT_FRAME_RATE, fps, 1)?;
                set_attr_ratio(&in_type, &MF_MT_PIXEL_ASPECT_RATIO, 1, 1)?;
                transform.SetInputType(0, &in_type, 0).map_err(stage("SetInputType"))?;

                // 7. Rate control - CBR keeps VBV predictable, which keeps the
                //    ring buffer's memory ceiling predictable.
                if let Ok(codec_api) = transform.cast::<ICodecAPI>() {
                    let _ = set_codec_u32(&codec_api, &CODECAPI_AVEncCommonRateControlMode, 0);
                    let _ = set_codec_u32(
                        &codec_api,
                        &CODECAPI_AVEncCommonMeanBitRate,
                        bitrate_kbps * 1000,
                    );
                    let _ = set_codec_u32(&codec_api, &CODECAPI_AVEncCommonLowLatency, 1);
                    let _ = set_codec_u32(&codec_api, &CODECAPI_AVEncMPVGOPSize, fps);
                    let _ = set_codec_u32(&codec_api, &CODECAPI_AVEncVideoMaxNumRefFrame, 1);
                }

                let events: Option<IMFMediaEventGenerator> = if async_mode {
                    transform.cast().ok()
                } else {
                    None
                };

                transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                    .map_err(stage("MFT_MESSAGE_NOTIFY_BEGIN_STREAMING"))?;
                transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                    .map_err(stage("MFT_MESSAGE_NOTIFY_START_OF_STREAM"))?;

                #[cfg(test)]
                if attempt != 0 && FAIL_ATTEMPTS.with(|n| attempt <= n.get()) {
                    return Err(RecorderError::Win("injected streaming failure".into()));
                }

                // Grab SPS/PPS for the muxer (present after type negotiation).
                let negotiated = transform.GetOutputCurrentType(0).map_err(stage("GetOutputCurrentType"))?;
                let mut sequence_header = Vec::new();
                if let Ok(size) = negotiated.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) {
                    if size > 0 {
                        sequence_header.resize(size as usize, 0u8);
                        let _ = negotiated.GetBlob(
                            &MF_MT_MPEG_SEQUENCE_HEADER,
                            &mut sequence_header,
                            None,
                        );
                    }
                }

                let hardware = activation.is_some();
                let vendor = if hardware {
                    EncoderVendor::from_friendly_name(&friendly)
                } else {
                    EncoderVendor::MediaFoundationSoftware
                };

                Ok(Self {
                    transform,
                    events,
                    _activation: activation,
                    _dxgi_manager: manager,
                    staging, attempt,
                    info: EncoderInfo {
                        vendor,
                        friendly_name: if !hardware {format!("{friendly} (CPU)")} else if memory {format!("{friendly} (system memory)")} else {friendly},
                        codec: codec.as_str().to_string(),
                        hardware,
                        adapter_name: adapter_name.to_string(),
                        dedicated_vram_mb: vram_mb,
                    },
                    header: VideoFormatHeader {
                        width,
                        height,
                        fps_num: fps,
                        fps_den: 1,
                        bitrate: bitrate_kbps * 1000,
                        profile: eAVEncH264VProfile_High.0 as u32,
                        codec: if codec == Codec::H264 { 0 } else { 1 },
                        sequence_header,
                    },
                    async_mode,
                    pending_input: 0,
                    pending_output: 0,
                    drain_complete: false,
                    width,
                    height,
                    fps,
                })
            }
        }

        /// Feeds one NV12 texture. `force_key` is used right after a device
        /// reset so the new generation always begins with an IDR.
        pub fn submit(
            &mut self,
            texture: &ID3D11Texture2D,
            pts_hns: i64,
            duration_hns: i64,
            force_key: bool,
        ) -> RResult<bool> {
            unsafe {
                if self.async_mode {
                    // Async MFTs must be driven by METransformNeedInput.
                    // Never block here: a stalled encoder must not freeze
                    // the capture thread (that also made shutdown hang).
                    self.pump_events()?;
                    if self.pending_input == 0 {
                        // The hardware MFT often posts NeedInput just after a
                        // frame boundary. Give it a short bounded chance so
                        // every other 60 fps frame is not discarded.
                        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(12);
                        while self.pending_input == 0 && std::time::Instant::now() < deadline {
                            std::thread::sleep(std::time::Duration::from_micros(500));
                            self.pump_events()?;
                        }
                        if self.pending_input == 0 { return Ok(false); }
                    }
                    self.pending_input -= 1;
                }

                let buffer = if let Some((ctx,readback)) = &self.staging {
                    let rows = self.height as usize * 3 / 2;
                    let width = self.width as usize;
                    let len = (rows * width) as u32;
                    let buf = MFCreateMemoryBuffer(len).map_err(stage("NV12 allocation"))?;
                    ctx.CopyResource(readback,texture);
                    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                    ctx.Map(readback,0,D3D11_MAP_READ,0,Some(&mut mapped)).map_err(stage("NV12 readback"))?;
                    let mut dst = std::ptr::null_mut();
                    let locked = buf.Lock(&mut dst,None,None);
                    if locked.is_ok() {
                        for row in 0..rows {
                            std::ptr::copy_nonoverlapping(mapped.pData.cast::<u8>().add(row * mapped.RowPitch as usize),dst.add(row * width),width);
                        }
                    }
                    ctx.Unmap(readback,0);
                    locked.map_err(hr)?;
                    buf.Unlock().map_err(hr)?;
                    buf.SetCurrentLength(len).map_err(hr)?;
                    buf
                } else {
                    MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false)
                        .map_err(stage("MFCreateDXGISurfaceBuffer"))?
                };

                // 2D buffers report their length lazily; the MFT needs it set.
                if let Ok(b2d) = buffer.cast::<IMF2DBuffer>() {
                    if let Ok(len) = b2d.GetContiguousLength() {
                        let _ = buffer.SetCurrentLength(len);
                    }
                }

                let sample = MFCreateSample().map_err(hr)?;
                sample.AddBuffer(&buffer).map_err(hr)?;
                sample.SetSampleTime(pts_hns).map_err(hr)?;
                sample.SetSampleDuration(duration_hns).map_err(hr)?;
                if force_key {
                    let _ = sample.SetUINT32(&MFSampleExtension_CleanPoint, 1);
                }

                match self.transform.ProcessInput(0, &sample, 0) {
                    Ok(()) => Ok(true),
                    Err(e) if e.code() == MF_E_NOTACCEPTING => Ok(false),
                    Err(e) => Err(hr(e)),
                }
            }
        }

        /// Drains every ready access unit into `sink`.
        pub fn drain(&mut self, mut sink: impl FnMut(Arc<[u8]>, i64, i64, bool)) -> RResult<()> {
            unsafe {
                if self.async_mode {
                    self.pump_events()?;
                }

                loop {
                    // Async MFTs may only be asked for output after a
                    // METransformHaveOutput event (else E_UNEXPECTED).
                    if self.async_mode {
                        if self.pending_output == 0 {
                            return Ok(());
                        }
                        self.pending_output -= 1;
                    }
                    let mut status = 0u32;
                    let info = self.transform.GetOutputStreamInfo(0).map_err(stage("GetOutputStreamInfo"))?;
                    let caller = if info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 == 0 {
                        let sample = MFCreateSample().map_err(hr)?;
                        let buffer = MFCreateMemoryBuffer(info.cbSize.max(1)).map_err(stage("output allocation"))?;
                        sample.AddBuffer(&buffer).map_err(hr)?;
                        Some(sample)
                    } else {None};
                    let mut out = [MFT_OUTPUT_DATA_BUFFER {
                        dwStreamID: 0,
                        pSample: std::mem::ManuallyDrop::new(caller),
                        dwStatus: 0,
                        pEvents: std::mem::ManuallyDrop::new(None),
                    }];

                    let result = self.transform.ProcessOutput(0, &mut out, &mut status);
                    let sample = std::mem::ManuallyDrop::take(&mut out[0].pSample);
                    std::mem::ManuallyDrop::drop(&mut out[0].pEvents);
                    match result {
                        Ok(()) => {}
                        Err(e)
                            if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT
                                || e.code() == MF_E_TRANSFORM_STREAM_CHANGE =>
                        {
                            if e.code() == MF_E_TRANSFORM_STREAM_CHANGE {
                                self.renegotiate_output()?;
                                continue;
                            }
                            return Ok(());
                        }
                        Err(e) => return Err(hr(e)),
                    }

                    let sample = match sample {
                        Some(s) => s,
                        None => return Ok(()),
                    };

                    let pts = sample.GetSampleTime().unwrap_or(0);
                    let dur = sample
                        .GetSampleDuration()
                        .unwrap_or(HNS_PER_SECOND / self.fps.max(1) as i64);
                    let keyframe =
                        sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) == 1;

                    let buffer = sample.ConvertToContiguousBuffer().map_err(hr)?;
                    let mut ptr: *mut u8 = std::ptr::null_mut();
                    let mut max_len = 0u32;
                    let mut cur_len = 0u32;
                    buffer
                        .Lock(&mut ptr, Some(&mut max_len), Some(&mut cur_len))
                        .map_err(hr)?;
                    let payload = Arc::<[u8]>::from(std::slice::from_raw_parts(ptr, cur_len as usize));
                    let _ = buffer.Unlock();

                    sink(payload, pts, dur, keyframe);
                }
            }
        }

        /// Async MFT event pump: collects every queued event without waiting.
        unsafe fn pump_events(&mut self) -> RResult<()> {
            let Some(gen) = self.events.clone() else {
                self.pending_input = 1;
                return Ok(());
            };

            let flags = MF_EVENT_FLAG_NO_WAIT.0 as u32;
            loop {
                let evt = match gen.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(flags)) {
                    Ok(e) => e,
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                    Err(e) if e.code() == MF_E_MULTIPLE_SUBSCRIBERS => return Ok(()),
                    Err(e) => return Err(hr(e)),
                };
                let kind = evt.GetType().map_err(hr)?;
                evt.GetStatus().map_err(hr)?.ok().map_err(stage("async event"))?;
                match me_transform_need_input_or(kind) {
                    EventKind::NeedInput => self.pending_input += 1,
                    EventKind::HaveOutput => self.pending_output += 1,
                    EventKind::DrainComplete => self.drain_complete = true,
                    EventKind::Other => {}
                }
            }
        }

        unsafe fn renegotiate_output(&mut self) -> RResult<()> {
            let available = self.transform.GetOutputAvailableType(0, 0).map_err(hr)?;
            self.transform.SetOutputType(0, &available, 0).map_err(hr)?;
            if let Ok(size) = available.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) {
                if size > 0 {
                    let mut hdr = vec![0u8; size as usize];
                    if available
                        .GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut hdr, None)
                        .is_ok()
                    {
                        self.header.sequence_header = hdr;
                    }
                }
            }
            Ok(())
        }

        pub fn flush(&mut self) {
            self.pending_input = 0;
            self.pending_output = 0;
            unsafe {
                let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            }
        }

        pub fn dimensions(&self) -> (u32, u32) {
            (self.width, self.height)
        }
    }

    impl Drop for HardwareEncoder {
        fn drop(&mut self) {
            unsafe {
                let _ = self
                    .transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
                // NVIDIA can still have callbacks queued on RTWorkQ. Keep the
                // transform and D3D manager alive until the last output returns.
                if self.async_mode && self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0).is_ok() {
                    let deadline = Instant::now() + Duration::from_millis(750);
                    while !self.drain_complete && Instant::now() < deadline {
                        if self.drain(|_,_,_,_| {}).is_err() { break; }
                        if !self.drain_complete { std::thread::sleep(Duration::from_millis(2)); }
                    }
                }
                if !self.drain_complete {
                    if self.async_mode { log::warn!("encoder drain incomplete, flushing"); }
                    self.flush();
                } else {
                    log::info!("encoder drain complete");
                }
                let _ = self
                    .transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            }
        }
    }

    pub(super) enum EventKind {
        NeedInput,
        HaveOutput,
        DrainComplete,
        Other,
    }

    fn me_transform_need_input_or(kind: u32) -> EventKind {
        const NEED_INPUT: u32 = 601; // METransformNeedInput
        const HAVE_OUTPUT: u32 = 602; // METransformHaveOutput
        const DRAIN_COMPLETE: u32 = 603; // METransformDrainComplete
        match kind {
            NEED_INPUT => EventKind::NeedInput,
            HAVE_OUTPUT => EventKind::HaveOutput,
            DRAIN_COMPLETE => EventKind::DrainComplete,
            _ => EventKind::Other,
        }
    }

    // ------------------------------------------------------ MF attr helpers
    pub(super) fn set_attr_size(
        t: &IMFMediaType,
        key: &windows::core::GUID,
        w: u32,
        h: u32,
    ) -> RResult<()> {
        unsafe { t.SetUINT64(key, ((w as u64) << 32) | h as u64).map_err(hr) }
    }

    pub(super) fn set_attr_ratio(
        t: &IMFMediaType,
        key: &windows::core::GUID,
        num: u32,
        den: u32,
    ) -> RResult<()> {
        unsafe {
            t.SetUINT64(key, ((num as u64) << 32) | den as u64)
                .map_err(hr)
        }
    }

    unsafe fn set_codec_u32(
        api: &ICodecAPI,
        key: &windows::core::GUID,
        value: u32,
    ) -> windows::core::Result<()> {
        let v = windows::core::VARIANT::from(value);
        api.SetValue(key, &v)
    }

    // ------------------------------------------------------------- muxing
    /// Remuxes ring-buffer packets into a fragmented-friendly MP4 with a
    /// pass-through sink writer (no re-encode, ~1 GB/s effective throughput).
    pub(super) fn mux(
        path: &Path,
        header: &VideoFormatHeader,
        video: &[EncodedPacket],
        audio: &[EncodedPacket],
    ) -> RResult<Vec<u8>> {
        let mut indices: Vec<_> = audio.iter().filter_map(|p| match p.track {
            TrackKind::Audio(i) => Some(i), _ => None,
        }).collect();
        indices.sort_unstable();
        indices.dedup();
        write_packets(path, header, indices, video.first().map_or(0, |p| p.pts_hns), video.iter().chain(audio).cloned())
    }

    pub(super) fn write_packets(
        path: &Path, header: &VideoFormatHeader, indices: Vec<u8>,
        base_pts: i64, packets: impl Iterator<Item=EncodedPacket>,
    ) -> RResult<Vec<u8>> {
        unsafe {
            let _session = MfSession::new()?;
            let wide: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            let attrs = {
                let mut a: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut a, 6).map_err(hr)?;
                a.ok_or_else(|| RecorderError::Other("no sink attributes".into()))?
            };
            attrs
                .SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)
                .map_err(hr)?;
            // We are writing already-encoded samples; throttling would only add
            // latency to the Alt+C path.
            let _ = attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1);
            let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 0);
            let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);

            let writer =
                MFCreateSinkWriterFromURL(PCWSTR(wide.as_ptr()), None, &attrs).map_err(hr)?;

            // ---- video stream (pass-through) ----
            let subtype = if header.codec == 0 {
                MFVideoFormat_H264
            } else {
                MFVideoFormat_HEVC
            };
            let vtype = MFCreateMediaType().map_err(hr)?;
            vtype
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(hr)?;
            vtype.SetGUID(&MF_MT_SUBTYPE, &subtype).map_err(hr)?;
            vtype
                .SetUINT32(&MF_MT_AVG_BITRATE, header.bitrate)
                .map_err(hr)?;
            vtype
                .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .map_err(hr)?;
            set_attr_size(&vtype, &MF_MT_FRAME_SIZE, header.width, header.height)?;
            set_attr_ratio(&vtype, &MF_MT_FRAME_RATE, header.fps_num, header.fps_den)?;
            set_attr_ratio(&vtype, &MF_MT_PIXEL_ASPECT_RATIO, 1, 1)?;
            if !header.sequence_header.is_empty() {
                let _ = vtype.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &header.sequence_header);
            }
            if header.codec == 0 {
                let _ = vtype.SetUINT32(&MF_MT_MPEG2_PROFILE, header.profile);
            }
            let vstream = writer.AddStream(&vtype).map_err(hr)?;
            // Identical in/out type ⇒ the sink writer inserts no transform.
            writer
                .SetInputMediaType(vstream, &vtype, None)
                .map_err(hr)?;

            // ---- audio streams (AAC pass-through), one per track ----
            let mut astreams: Vec<(u8, u32)> = Vec::new();
            for &idx in &indices {
                let atype = MFCreateMediaType().map_err(hr)?;
                atype
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                    .map_err(hr)?;
                atype
                    .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)
                    .map_err(hr)?;
                atype
                    .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)
                    .map_err(hr)?;
                atype.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(hr)?;
                atype
                    .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)
                    .map_err(hr)?;
                atype
                    .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)
                    .map_err(hr)?;
                atype.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0).map_err(hr)?;
                atype
                    .SetUINT32(
                        &MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION,
                        0x29, // AAC-LC L2
                    )
                    .map_err(hr)?;
                let s = writer.AddStream(&atype).map_err(hr)?;
                writer.SetInputMediaType(s, &atype, None).map_err(hr)?;
                astreams.push((idx, s));
            }

            writer.BeginWriting().map_err(hr)?;

            for pkt in packets {
                let stream = match pkt.track {
                    TrackKind::Video => vstream,
                    TrackKind::Audio(i) => astreams.iter().find(|(idx,_)| *idx == i)
                        .ok_or_else(||RecorderError::Other("Unexpected audio stream".into()))?.1,
                };
                let sample = make_sample(
                    &pkt.data,
                    (pkt.pts_hns - base_pts).max(0),
                    pkt.duration_hns,
                    pkt.keyframe,
                )?;
                writer.WriteSample(stream, &sample).map_err(hr)?;
            }

            writer.Finalize().map_err(hr)?;
            Ok(indices)
        }
    }

    unsafe fn make_sample(data: &[u8], pts: i64, dur: i64, keyframe: bool) -> RResult<IMFSample> {
        let buffer = MFCreateMemoryBuffer(data.len() as u32).map_err(hr)?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        buffer.Lock(&mut ptr, None, None).map_err(hr)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
        buffer.Unlock().map_err(hr)?;
        buffer.SetCurrentLength(data.len() as u32).map_err(hr)?;

        let sample = MFCreateSample().map_err(hr)?;
        sample.AddBuffer(&buffer).map_err(hr)?;
        sample.SetSampleTime(pts).map_err(hr)?;
        sample.SetSampleDuration(dur).map_err(hr)?;
        if keyframe {
            let _ = sample.SetUINT32(&MFSampleExtension_CleanPoint, 1);
        }
        Ok(sample)
    }

    // -------------------------------------------------------------- misc
    pub(super) fn rss_bytes() -> u64 {
        unsafe {
            let mut pmc = PROCESS_MEMORY_COUNTERS::default();
            let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, size).is_ok() {
                pmc.WorkingSetSize as u64
            } else {
                0
            }
        }
    }

    pub(super) fn boost_thread() {
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
        }
        // MMCSS "Capture" class prevents the scheduler from parking us while a
        // full-screen game hogs the CPU.
        unsafe {
            let mut task_index = 0u32;
            let class: Vec<u16> = "Capture\0".encode_utf16().collect();
            let h: HANDLE = AvSetMmThreadCharacteristicsW(PCWSTR(class.as_ptr()), &mut task_index)
                .unwrap_or_default();
            let _ = h; // released implicitly at process exit
        }
    }

    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;

    // ------------------------------------------------------- capture loop
    pub(super) fn capture_loop(
        shared: Arc<SharedState>,
        cfg: RecorderConfig,
        fmt: Arc<Mutex<Option<VideoFormatHeader>>>,
    ) {
        log::info!("initializing Media Foundation");
        let _session = match MfSession::new() {
            Ok(s) => s,
            Err(e) => {
                shared.fail(format!("Media Foundation unavailable: {e}"));
                return;
            }
        };

        let clock = QpcClock::with_origin(shared.clock_origin.load(Ordering::Acquire));
        let mut backoff_ms = 40u64;
        let mut encoder_failures = 0u32;
        let mut skip = 0;
        let mut fallback_level = 0u32;

        let mut duplicate = cfg.prefer_duplication;
        let mut game = crate::foreground::ValorantWindow::default();
        let mut epoch = display_epoch();
        'outer: while !shared.stop_requested.load(Ordering::Acquire) {
            if epoch != display_epoch() {
                epoch = display_epoch();
                skip = 0;
                fallback_level = 0;
                duplicate = cfg.prefer_duplication;
                std::thread::sleep(Duration::from_millis(450));
                if epoch != display_epoch() || shared.stop_requested.load(Ordering::Acquire) { continue; }
            }
            // ---------------- build (or rebuild) the graphics stack -------
            let gfx = match GraphicsStack::open(cfg.monitor_index, cfg.display_name.as_deref(), cfg.monitor_id.as_deref(), duplicate) {
                Ok(g) => g,
                Err(e) => {
                    shared.recover(format!("capture device: {e}"));
                    std::thread::sleep(Duration::from_millis(backoff_ms));
                    backoff_ms = (backoff_ms * 2).min(2_000);
                    continue 'outer;
                }
            };

            // Only a narrow fullscreen VALORANT source can request a wider canvas.
            let fallback_height = match fallback_level {
                0 => cfg.height,
                1 => 720,
                _ => 480,
            };
            let fallback_width = if fallback_level == 0 { cfg.width } else { 0 };
            let source = (gfx.src_width, gfx.src_height);
            let candidate = stretch_candidate(cfg.valorant_stretch,source.0,source.1);
            let wide_canvas = candidate && game.active_on(gfx.monitor);
            let mut stretched = wide_canvas;
            let (dst_w, dst_h) = target_size(source,(fallback_width,fallback_height),wide_canvas);
            if wide_canvas { log::info!("VALORANT stretch to screen active: {}x{} -> {dst_w}x{dst_h}", source.0,source.1); }

            log::info!("creating video processor {}x{} -> {dst_w}x{dst_h}",gfx.src_width,gfx.src_height);
            let mut converter = match ColorConverter::new(
                &gfx.device,
                &gfx.context,
                gfx.src_width,
                gfx.src_height,
                dst_w,
                dst_h,
                cfg.target_fps,
            ) {
                Ok(c) => c,
                Err(e) => {
                    shared.recover(format!("video processor: {e}"));
                    std::thread::sleep(Duration::from_millis(backoff_ms));
                    backoff_ms = (backoff_ms * 2).min(2_000);
                    continue 'outer;
                }
            };

            if wide_canvas { converter.game_viewport(source, true); }
            let mut check_game = Instant::now();

            let mut encoder = match HardwareEncoder::create(
                &gfx.device,
                dst_w,
                dst_h,
                cfg.target_fps,
                cfg.bitrate_kbps,
                cfg.codec,
                &gfx.adapter_name,
                gfx.vram_mb,
                gfx.luid, skip,
            ) {
                Ok(e) => e,
                Err(e) => {
                    shared.recover(format!("encoder: {e}"));
                    skip = 0;
                    encoder_failures += 1;
                    if encoder_failures >= 3 && fallback_level < 2 {
                        fallback_level += 1;
                        encoder_failures = 0;
                        log::warn!("[clipify::recorder] encoder rejected the display mode; retrying at a lower resolution (level {fallback_level})");
                    }
                    std::thread::sleep(Duration::from_millis(backoff_ms));
                    backoff_ms = (backoff_ms * 2).min(2_000);
                    continue 'outer;
                }
            };

            log::info!("selected {} codec={} hardware={} async={}",encoder.info.friendly_name,encoder.info.codec,encoder.info.hardware,encoder.async_mode);
            *shared.encoder.write() = encoder.info.clone();
            *shared.dimensions.write() = encoder.dimensions();
            *fmt.lock() = Some(encoder.header.clone());
            *shared.last_error.write() = None;
            encoder_failures = 0;
            shared.set_state(EngineState::Buffering);
            log::info!(
                "[clipify::recorder] capture ready: {}x{} -> {}x{}, {} fps, {}",
                gfx.src_width,
                gfx.src_height,
                dst_w,
                dst_h,
                cfg.target_fps,
                gfx.adapter_name
            );
            backoff_ms = 40;

            let generation = shared.generation.load(Ordering::Acquire);
            let frame_interval = Duration::from_secs_f64(1.0 / cfg.target_fps.max(1) as f64);
            let frame_hns = HNS_PER_SECOND / cfg.target_fps.max(1) as i64;

            let mut next_deadline = Instant::now();
            let mut force_key = true;
            let mut was_gated = false;
            // True once `converter.nv12` holds a valid frame that can be
            // re-encoded when the desktop did not change.
            let mut have_frame = false;
            let mut fps_window = Instant::now();
            let mut fps_frames = 0u32;
            let mut consecutive_acquire_errors = 0u32;
            let mut consecutive_pipeline_errors = 0u32;
            let mut wgc_empty_frames = 0u32;
            let mut first_packet = true;
            let mut last_output = Instant::now();

            // ---------------------------- steady-state capture ------------
            loop {
                if shared.stop_requested.load(Ordering::Acquire) {
                    break 'outer;
                }

                if epoch != display_epoch() {
                    shared.begin_rebuild("Windows display configuration changed");
                    continue 'outer;
                }
                if candidate && check_game.elapsed() >= Duration::from_millis(250) {
                    check_game = Instant::now();
                    let active = game.active_on(gfx.monitor);
                    if active && !wide_canvas {
                        // A game can take focus after the resolution-change notification.
                        shared.begin_rebuild("VALORANT entered fullscreen, switching to 16:9");
                        continue 'outer;
                    }
                    if stretched != active {
                        converter.game_viewport(source, active);
                        stretched = active;
                        log::info!("VALORANT stretch to screen active={active}");
                    }
                }
                // A static desktop still emits repeated frames. Intentional
                // privacy pauses must never be treated as a stalled encoder.
                if shared.privacy_gate.load(Ordering::Acquire) {
                    last_output = Instant::now();
                } else if last_output.elapsed() >= Duration::from_secs(10) {
                    if !have_frame && gfx.wgc.is_some() { duplicate = true; }
                    else { skip = encoder.attempt; }
                    shared.begin_rebuild("no encoded video for 10 seconds");
                    continue 'outer;
                }
                if shared.force_device_reset.swap(false, Ordering::AcqRel) {
                    shared.begin_rebuild("simulated device reset requested via IPC");
                    continue 'outer;
                }

                // Frame pacing: sleep to the deadline, then spin the last 1 ms
                // for jitter under 0.3 ms without burning a whole core.
                let now = Instant::now();
                if now < next_deadline {
                    let remaining = next_deadline - now;
                    if remaining > Duration::from_millis(2) {
                        std::thread::sleep(remaining - Duration::from_millis(1));
                    }
                    while Instant::now() < next_deadline {
                        std::hint::spin_loop();
                    }
                }
                next_deadline += frame_interval;
                if Instant::now() > next_deadline + frame_interval * 4 {
                    // We fell badly behind (machine suspended, GPU stalled):
                    // resync rather than trying to catch up frame by frame.
                    next_deadline = Instant::now() + frame_interval;
                    shared.dropped_frames.fetch_add(1, Ordering::Relaxed);
                }

                let submit_start = Instant::now();
                let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut resource: Option<IDXGIResource> = None;

                let mut texture: Option<ID3D11Texture2D> = None;
                let mut frame_acquired = false;
                // Keep the WinRT frame alive until conversion has finished.
                let mut wgc_frame = None;
                if let Some(wgc) = gfx.wgc.as_ref() {
                    match wgc.pool.TryGetNextFrame() {
                        Ok(frame) => {
                            wgc_empty_frames = 0;
                            if let Ok(size) = frame.ContentSize() {
                                if (size.Width, size.Height) != (gfx.src_width as i32, gfx.src_height as i32) {
                                    shared.begin_rebuild(format!("capture resized to {}x{}",size.Width,size.Height));
                                    std::thread::sleep(Duration::from_millis(250));
                                    continue 'outer;
                                }
                            }
                            let surface = frame.Surface();
                            match surface.and_then(|s| s.cast::<IDirect3DDxgiInterfaceAccess>())
                                .and_then(|access| unsafe { access.GetInterface::<ID3D11Texture2D>() }) {
                                Ok(t) => {
                                    texture = Some(t);
                                    wgc_frame = Some(frame);
                                }
                                Err(e) => {
                                    log::warn!("[clipify::recorder] WGC surface unavailable; switching to Desktop Duplication: {e}");
                                    duplicate = true;
                                    shared.begin_rebuild("WGC surface unavailable");
                                    continue 'outer;
                                }
                            }
                        }
                        Err(_) => {
                            wgc_empty_frames += 1;
                            if wgc_empty_frames >= cfg.target_fps.max(1) * 5 {
                                log::warn!("[clipify::recorder] WGC produced no frames for five seconds; switching to Desktop Duplication");
                                duplicate = true;
                                shared.begin_rebuild("WGC startup timed out");
                                continue 'outer;
                            }
                        }
                    }
                }

                let acquire = if gfx.wgc.is_none() {
                    let Some(duplication) = gfx.duplication.as_ref() else {
                        shared.begin_rebuild("WGC stopped and Desktop Duplication is unavailable");
                        continue 'outer;
                    };
                    Some(unsafe { duplication.AcquireNextFrame(0, &mut frame_info, &mut resource) })
                } else {
                    None
                };
                match acquire {
                    None => {}
                    Some(Ok(())) => {
                        frame_acquired = true;
                        consecutive_acquire_errors = 0;
                        if let Some(res) = resource.as_ref() {
                            match res.cast::<ID3D11Texture2D>() {
                                Ok(t) => texture = Some(t),
                                Err(e) => {
                                    log::warn!("[clipflow] frame cast failed: {e}");
                                }
                            }
                        }
                    }
                    Some(Err(e)) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                        consecutive_acquire_errors = 0;
                        // Nothing changed on screen. The duplication surface
                        // is only valid between Acquire/ReleaseFrame, so we
                        // re-encode the last *converted* NV12 frame instead
                        // to keep the timeline constant-frame-rate.
                    }
                    Some(Err(e)) if is_device_lost(&e) => {
                        shared
                            .begin_rebuild(format!("display capture lost during mode switch: {e}"));
                        continue 'outer;
                    }
                    Some(Err(e)) => {
                        consecutive_acquire_errors += 1;
                        shared.dropped_frames.fetch_add(1, Ordering::Relaxed);
                        if consecutive_acquire_errors >= 10 {
                            shared.begin_rebuild(format!("display capture repeatedly failed: {e}"));
                            continue 'outer;
                        }
                        log::warn!("[clipify::recorder] acquire error: {e}");
                        continue;
                    }
                }

                if let Some(t) = texture.as_ref() {
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    unsafe { t.GetDesc(&mut desc) };
                    if desc.Width != gfx.src_width || desc.Height != gfx.src_height {
                        if frame_acquired {
                            let _ = unsafe { gfx.duplication.as_ref().unwrap().ReleaseFrame() };
                        }
                        shared.begin_rebuild(format!(
                            "display size changed from {}x{} to {}x{}",
                            gfx.src_width, gfx.src_height, desc.Width, desc.Height
                        ));
                        continue 'outer;
                    }
                }

                if texture.is_some() || have_frame {
                    // Privacy mode: no game is focused, so this frame is dropped
                    // before the encoder — the ring can never hold desktop
                    // footage. When the gate lifts, the next frame is forced to
                    // a key frame so the buffer restarts cleanly.
                    if shared.privacy_gate.load(Ordering::Acquire) {
                        was_gated = true;
                    } else if let Some(Err(e)) = texture.as_ref().map(|t| converter.convert(t)) {
                        if matches!(e, RecorderError::DeviceLost(_)) {
                            if frame_acquired {
                                let _ = unsafe { gfx.duplication.as_ref().unwrap().ReleaseFrame() };
                            }
                            shared.begin_rebuild(format!(
                                "video processor lost during display switch: {e}"
                            ));
                            continue 'outer;
                        }
                        log::warn!("[clipify::recorder] color convert failed: {e}");
                        shared.dropped_frames.fetch_add(1, Ordering::Relaxed);
                        consecutive_pipeline_errors += 1;
                        if consecutive_pipeline_errors >= 10 {
                            if frame_acquired {
                                let _ = unsafe { gfx.duplication.as_ref().unwrap().ReleaseFrame() };
                            }
                            shared.begin_rebuild(format!("video processor repeatedly failed: {e}"));
                            continue 'outer;
                        }
                    } else {
                        have_frame = true;
                        if was_gated {
                            force_key = true;
                            was_gated = false;
                        }
                        let pts = clock.now_hns();
                        let submit_ns = submit_start.elapsed().as_nanos() as u64;
                        let encode_start = Instant::now();

                        // Async MFTs may need their previous output consumed
                        // before they issue the next NeedInput event.
                        let ring = Arc::clone(&shared.ring);
                        let mut on_video = |payload: Arc<[u8]>, pts, dur, key| {
                            if first_packet {
                                log::info!("first encoded packet {} bytes, keyframe={key}",payload.len());
                                first_packet = false;
                            }
                            last_output = Instant::now();
                            ring.lock().push(EncodedPacket {
                                track: TrackKind::Video,
                                data: payload,
                                pts_hns: pts,
                                duration_hns: dur,
                                keyframe: key,
                                generation,
                            });
                            shared.video_packets.fetch_add(1, Ordering::Relaxed);
                        };
                        if let Err(e) = encoder.drain(&mut on_video) {
                            if frame_acquired {
                                let _ = unsafe { gfx.duplication.as_ref().unwrap().ReleaseFrame() };
                            }
                            if !matches!(e, RecorderError::DeviceLost(_)) {
                                skip = encoder.attempt;
                            }
                            shared.begin_rebuild(format!("encoder pre-drain failed: {e}"));
                            continue 'outer;
                        }

                        if shared.force_keyframe.swap(false,Ordering::AcqRel) {
                            force_key = true;
                            unsafe {
                                if let Ok(api) = encoder.transform.cast::<ICodecAPI>() {
                                    let _ = set_codec_u32(&api, &CODECAPI_AVEncVideoForceKeyFrame, 1);
                                }
                            }
                        }
                        let submit_succeeded = match encoder.submit(converter.output(), pts, frame_hns, force_key) {
                            Err(e) => {
                            if matches!(e, RecorderError::DeviceLost(_)) {
                                if frame_acquired {
                                    let _ = unsafe { gfx.duplication.as_ref().unwrap().ReleaseFrame() };
                                }
                                shared.begin_rebuild(format!(
                                    "encoder lost during display switch: {e}"
                                ));
                                continue 'outer;
                            }
                            log::warn!("[clipify::recorder] encoder submit failed: {e}");
                            shared.dropped_frames.fetch_add(1, Ordering::Relaxed);
                            consecutive_pipeline_errors += 1;
                            if consecutive_pipeline_errors >= 10 {
                                if frame_acquired {
                                    let _ = unsafe { gfx.duplication.as_ref().unwrap().ReleaseFrame() };
                                }
                                skip = encoder.attempt;
                                shared.begin_rebuild(format!("encoder repeatedly failed: {e}"));
                                continue 'outer;
                            }
                                false
                            }
                            Ok(accepted) => {
                                if accepted { force_key = false; }
                                accepted
                            }
                        };
                        if !submit_succeeded {
                            shared.dropped_frames.fetch_add(1, Ordering::Relaxed);
                        }

                        let drain = encoder.drain(on_video);
                        if let Err(e) = drain {
                            if matches!(e, RecorderError::DeviceLost(_)) {
                                if frame_acquired {
                                    let _ = unsafe { gfx.duplication.as_ref().unwrap().ReleaseFrame() };
                                }
                                shared.begin_rebuild(format!(
                                    "encoder drain lost during display switch: {e}"
                                ));
                                continue 'outer;
                            }
                            log::warn!("[clipify::recorder] encoder drain failed: {e}");
                            consecutive_pipeline_errors += 1;
                            if consecutive_pipeline_errors >= 10 {
                                if frame_acquired {
                                    let _ = unsafe { gfx.duplication.as_ref().unwrap().ReleaseFrame() };
                                }
                                skip = encoder.attempt;
                                shared
                                    .begin_rebuild(format!("encoder drain repeatedly failed: {e}"));
                                continue 'outer;
                            }
                        } else if submit_succeeded {
                            consecutive_pipeline_errors = 0;
                        }

                        if submit_succeeded {

                            shared.frames_encoded.fetch_add(1, Ordering::Relaxed);
                            fps_frames += 1;
                        }
                        shared
                            .encode_ns_total
                            .fetch_add(encode_start.elapsed().as_nanos() as u64, Ordering::Relaxed);
                        shared
                            .submit_ns_total
                            .fetch_add(submit_ns, Ordering::Relaxed);
                    }
                }

                // Release only after a successful AcquireNextFrame.
                if frame_acquired {
                    if let Err(e) = unsafe { gfx.duplication.as_ref().unwrap().ReleaseFrame() } {
                        if is_device_lost(&e) {
                            shared.begin_rebuild(format!(
                                "display capture lost while releasing frame: {e}"
                            ));
                            continue 'outer;
                        }
                        log::warn!("[clipify::recorder] release frame failed: {e}");
                    }
                }
                drop(wgc_frame);

                if fps_window.elapsed() >= Duration::from_millis(500) {
                    *shared.capture_fps.write() =
                        fps_frames as f32 / fps_window.elapsed().as_secs_f32();
                    fps_frames = 0;
                    fps_window = Instant::now();
                }
            }
        }

        shared.set_state(EngineState::Idle);
        shared.running.store(false, Ordering::Release);
    }
}

// ===========================================================================
//                  CROSS-PLATFORM / SIMULATION IMPLEMENTATION
// ===========================================================================
//
// Compiled on non-Windows hosts (or with `--features headless-sim`) so the IPC
// surface, ring-buffer logic and the entire UI remain testable off-Windows.

#[cfg(any(not(windows), feature = "headless-sim"))]
mod sim {
    use super::*;

    pub(super) fn rss_bytes() -> u64 {
        18 * 1024 * 1024
    }

    pub(super) fn boost_thread() {}

    pub(super) fn write_packets(path:&Path, _: &VideoFormatHeader, indices:Vec<u8>, _:i64,
        packets:impl Iterator<Item=EncodedPacket>) -> RResult<Vec<u8>> {
        use std::io::Write;
        let mut file = std::fs::File::create(path)?;
        for pkt in packets { file.write_all(&pkt.data)?; }
        Ok(indices)
    }

    pub(super) fn mux(
        path: &Path,
        header: &VideoFormatHeader,
        video: &[EncodedPacket],
        _audio: &[EncodedPacket],
    ) -> RResult<Vec<u8>> {
        // Emit a structurally valid (if tiny) file so downstream code paths -
        // metadata scan, trimming, deletion - all still exercise real IO.
        let mut bytes = Vec::with_capacity(1024 + video.len() * 32);
        bytes.extend_from_slice(&[
            0x00, 0x00, 0x00, 0x18, b'f', b't', b'y', b'p', b'i', b's', b'o', b'm', 0x00, 0x00,
            0x02, 0x00, b'i', b's', b'o', b'm', b'i', b's', b'o', b'2',
        ]);
        bytes.extend_from_slice(&header.sequence_header);
        for p in video {
            bytes.extend_from_slice(&p.data);
        }
        std::fs::write(path, bytes)?;
        Ok(_audio
            .iter()
            .filter_map(|p| match p.track {
                TrackKind::Audio(i) => Some(i),
                _ => None,
            })
            .fold(Vec::new(), |mut v, i| {
                if !v.contains(&i) {
                    v.push(i)
                }
                v
            }))
    }

    pub(super) fn capture_loop(
        shared: Arc<SharedState>,
        cfg: RecorderConfig,
        fmt: Arc<Mutex<Option<VideoFormatHeader>>>,
    ) {
        let w = if cfg.width == 0 { 1920 } else { cfg.width };
        let h = if cfg.height == 0 { 1080 } else { cfg.height };

        *shared.encoder.write() = EncoderInfo {
            vendor: EncoderVendor::MediaFoundationSoftware,
            friendly_name: "Synthetic pipeline (headless-sim)".into(),
            codec: cfg.codec.as_str().into(),
            hardware: false,
            adapter_name: "Virtual Adapter".into(),
            dedicated_vram_mb: 0,
        };
        *shared.dimensions.write() = (w, h);
        *fmt.lock() = Some(VideoFormatHeader {
            width: w,
            height: h,
            fps_num: cfg.target_fps,
            fps_den: 1,
            bitrate: cfg.bitrate_kbps * 1000,
            profile: 100,
            codec: 0,
            sequence_header: vec![0, 0, 0, 1, 0x67, 0x64, 0x00, 0x2A],
        });
        shared.set_state(EngineState::Buffering);

        let frame_hns = HNS_PER_SECOND / cfg.target_fps.max(1) as i64;
        let bytes_per_frame =
            (cfg.bitrate_kbps as usize * 1000 / 8) / cfg.target_fps.max(1) as usize;
        let interval = Duration::from_secs_f64(1.0 / cfg.target_fps.max(1) as f64);
        let mut pts = 0i64;
        let mut n = 0u64;
        let mut was_gated = false;
        let generation = shared.generation.load(Ordering::Acquire);
        let start = Instant::now();

        while !shared.stop_requested.load(Ordering::Acquire) {
            // Privacy mode: no game focused → nothing enters the ring buffer.
            if shared.privacy_gate.load(Ordering::Acquire) {
                was_gated = true;
                std::thread::sleep(interval);
                continue;
            }
            // Resuming from a gate: restart the GOP cadence so the buffer
            // begins on a key frame again.
            if was_gated {
                was_gated = false;
                n = 0;
            }
            let key = n % cfg.target_fps.max(1) as u64 == 0;
            let size = if key {
                bytes_per_frame * 6
            } else {
                bytes_per_frame
            };
            let pkt = EncodedPacket {
                track: TrackKind::Video,
                data: Arc::from(vec![(n % 251) as u8; size.max(64)].into_boxed_slice()),
                pts_hns: pts,
                duration_hns: frame_hns,
                keyframe: key,
                generation,
            };
            shared.ring.lock().push(pkt);
            shared.frames_encoded.fetch_add(1, Ordering::Relaxed);
            shared.video_packets.fetch_add(1, Ordering::Relaxed);
            shared
                .encode_ns_total
                .fetch_add(1_400_000, Ordering::Relaxed);
            shared.submit_ns_total.fetch_add(300_000, Ordering::Relaxed);
            pts += frame_hns;
            n += 1;
            if n % 30 == 0 {
                *shared.capture_fps.write() = n as f32 / start.elapsed().as_secs_f32().max(0.001);
            }
            std::thread::sleep(interval);
        }

        shared.set_state(EngineState::Idle);
        shared.running.store(false, Ordering::Release);
    }
}

// ---------------------------------------------------------------------------
// Platform dispatch
// ---------------------------------------------------------------------------

#[cfg(any(not(windows), feature = "headless-sim"))]
use sim as platform;
#[cfg(all(windows, not(feature = "headless-sim")))]
use win as platform;

fn capture_thread_main(
    shared: Arc<SharedState>,
    cfg: RecorderConfig,
    fmt: Arc<Mutex<Option<VideoFormatHeader>>>,
) {
    platform::capture_loop(shared, cfg, fmt);
}

fn mux_packets_to_mp4(
    path: &Path,
    header: &VideoFormatHeader,
    video: &[EncodedPacket],
    audio: &[EncodedPacket],
) -> RResult<Vec<u8>> {
    platform::mux(path, header, video, audio)
}

fn qpc_now() -> i64 {
    #[cfg(windows)]
    unsafe {
        let mut now = 0i64;
        let _ = windows::Win32::System::Performance::QueryPerformanceCounter(&mut now);
        now
    }
    #[cfg(not(windows))]
    0
}

pub fn process_rss_bytes() -> u64 {
    platform::rss_bytes()
}

fn set_thread_priority_above_normal() {
    platform::boost_thread();
}

// ---------------------------------------------------------------------------
// Monitor enumeration (used by the settings panel)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub device_id: Option<String>,
    pub index: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub primary: bool,
    pub adapter: String,
}

static DISPLAY_EPOCH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn display_changed() { DISPLAY_EPOCH.fetch_add(1, Ordering::Release); }
pub fn display_epoch() -> u32 { DISPLAY_EPOCH.load(Ordering::Acquire) }

// Never fall back to a reused display number while the pinned screen is absent.
fn matches_monitor(pinned: Option<&str>, current: Option<&str>, legacy: bool) -> bool {
    pinned.map_or(legacy, |id| current == Some(id))
}

impl RecorderConfig {
    pub fn selected_monitor(&self, m: &MonitorInfo) -> bool {
        matches_monitor(self.monitor_id.as_deref(), m.device_id.as_deref(),
            self.display_name.as_ref().map_or(self.monitor_index == m.index, |n| n == &m.name))
    }

    pub fn select_monitor(&mut self, m: &MonitorInfo) {
        self.monitor_index = m.index;
        self.monitor_id = m.device_id.clone();
        self.display_name = Some(m.name.clone());
    }

    pub fn refresh_monitor(&mut self, monitors: &[MonitorInfo]) {
        if let Some(m) = monitors.iter().find(|m| self.selected_monitor(m)) {
            self.select_monitor(m);
        }
    }
}

#[cfg(all(windows, not(feature = "headless-sim")))]
fn monitor_path(name: &[u16; 32]) -> Option<String> {
    use windows::Win32::Devices::Display::*;
    fn text(s: &[u16]) -> String {
        String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap_or_default()).to_ascii_lowercase()
    }
    let (mut n, mut m) = (0, 0);
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m).ok().ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), None).ok().ok()?;
        for path in paths.iter().take(n as usize) {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of_val(&source) as u32,
                adapterId: path.sourceInfo.adapterId, id: path.sourceInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut source.header) != 0 || text(&source.viewGdiDeviceName) != text(name) {
                continue;
            }
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: size_of_val(&target) as u32,
                adapterId: path.targetInfo.adapterId, id: path.targetInfo.id,
            };
            let result = DisplayConfigGetDeviceInfo(&mut target.header);
            #[cfg(test)]
            println!("display {} target {} result {} path present {}",text(name),path.targetInfo.id,result,target.monitorDevicePath[0]!=0);
            if result == 0 {
                let id = text(&target.monitorDevicePath);
                if !id.is_empty() { return Some(id); }
            }
            // Some drivers expose a connector but no monitor device interface.
            let mut adapter = DISPLAYCONFIG_ADAPTER_NAME::default();
            adapter.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
                size: size_of_val(&adapter) as u32,
                adapterId: path.targetInfo.adapterId, id: 0,
            };
            if DisplayConfigGetDeviceInfo(&mut adapter.header) == 0 {
                let gpu = text(&adapter.adapterDevicePath);
                if !gpu.is_empty() { return Some(format!("connector:{gpu}:{}",path.targetInfo.id)); }
            }
        }
    }
    None
}

#[test]
fn display_reconnect_keeps_target() {
    let display = |index, id: &str| MonitorInfo {
        device_id: Some(id.into()), index, name: format!("DISPLAY{}", index + 1),
        width: 1920, height: 1080, refresh_hz: 60, primary: index == 0, adapter: "GPU".into(),
    };
    let mut cfg = RecorderConfig::default();
    cfg.refresh_monitor(&[display(0,"A"), display(1,"B")]);
    cfg.refresh_monitor(&[]);
    let other = display(0,"B");
    cfg.refresh_monitor(std::slice::from_ref(&other));
    assert!(!cfg.selected_monitor(&other));
    assert!(!matches_monitor(Some("A"), None, true));
    let mut cfg: RecorderConfig = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
    let mut returned = display(1,"A");
    returned.width = 1280;
    cfg.refresh_monitor(&[other.clone(), returned.clone()]);
    assert_eq!(cfg.monitor_index, 1);
    assert!(cfg.selected_monitor(&returned));
    cfg.select_monitor(&other);
    assert!(cfg.selected_monitor(&other));
}

#[test]
#[ignore]
fn live_monitor_ids() {
    let monitors = enumerate_monitors();
    assert!(!monitors.is_empty());
    let mut ids = std::collections::HashSet::new();
    println!("monitors {:?}", monitors.iter().map(|m| &m.name).collect::<Vec<_>>());
    for m in &monitors {
        assert!(ids.insert(m.device_id.as_deref().expect("missing display path")));
    }
    println!("{} distinct monitor IDs",ids.len());
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    #[cfg(all(windows, not(feature = "headless-sim")))]
    {
        use windows::Win32::Graphics::Dxgi::*;
        let mut out = Vec::new();
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
                return out;
            };
            let mut flat = 0u32;
            let mut ai = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(ai) {
                let Ok(adesc) = adapter.GetDesc1() else {
                    ai += 1;
                    continue;
                };
                let adapter_name = String::from_utf16_lossy(
                    &adesc.Description[..adesc
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(adesc.Description.len())],
                );
                let mut oi = 0u32;
                while let Ok(output) = adapter.EnumOutputs(oi) {
                    if let Ok(odesc) = output.GetDesc() {
                        if !odesc.AttachedToDesktop.as_bool() {
                            flat += 1;
                            oi += 1;
                            continue;
                        }
                        let r = odesc.DesktopCoordinates;
                        out.push(MonitorInfo {
                            device_id: monitor_path(&odesc.DeviceName),
                            index: flat,
                            name: String::from_utf16_lossy(
                                &odesc.DeviceName[..odesc
                                    .DeviceName
                                    .iter()
                                    .position(|&c| c == 0)
                                    .unwrap_or(odesc.DeviceName.len())],
                            ),
                            width: (r.right - r.left) as u32,
                            height: (r.bottom - r.top) as u32,
                            refresh_hz: 0,
                            primary: r.left == 0 && r.top == 0,
                            adapter: adapter_name.clone(),
                        });
                    }
                    flat += 1;
                    oi += 1;
                }
                ai += 1;
            }
        }
        out
    }

    #[cfg(any(not(windows), feature = "headless-sim"))]
    {
        vec![MonitorInfo {
            device_id: None,
            index: 0,
            name: "\\\\.\\DISPLAY1 (virtual)".into(),
            width: 1920,
            height: 1080,
            refresh_hz: 60,
            primary: true,
            adapter: "Virtual Adapter".into(),
        }]
    }
}
