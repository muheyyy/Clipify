//! Editor back-end for multi-track clips.
//!
//! - [`track_count`]   — how many audio streams a clip has.
//! - [`decode_track`]  — one audio stream as a 48 kHz stereo WAV, aligned to
//!                       the file's t = 0, so the editor can play every track
//!                       through its own gain node in sync with the video.
//! - [`export_mix`]    — trimmed export: video stream-copied (key-frame
//!                       accurate), all audio tracks decoded, mixed with the
//!                       editor's per-track gains and re-encoded to ONE AAC
//!                       track, so Discord & co. play exactly what you heard.

use std::path::Path;

use super::recorder::{RecorderError, HNS_PER_SECOND};

type RResult<T> = Result<T, RecorderError>;

const RATE: u32 = 48_000;

/// RIFF/WAVE wrapper for 16-bit stereo PCM.
pub fn wav_bytes(pcm: &[i16]) -> Vec<u8> {
    let data_len = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes()); // stereo
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Adds `src` (interleaved stereo i16) into `mix` at frame `at`, scaled.
pub fn mix_into(mix: &mut [f32], src: &[i16], at: i64, gain: f32) {
    let mut start = at * 2;
    let mut src = src;
    if start < 0 {
        let skip = ((-start) as usize).min(src.len());
        src = &src[skip..];
        start = 0;
    }
    let start = start as usize;
    if start >= mix.len() {
        return;
    }
    for (m, s) in mix[start..].iter_mut().zip(src) {
        *m += *s as f32 / 32768.0 * gain;
    }
}

pub fn hns_to_frame(hns: i64) -> i64 {
    // Round to nearest: AAC frame stamps (1024 / 48 kHz) are not whole
    // 100 ns ticks, so truncating would land every other block one sample
    // early.
    ((hns as i128 * RATE as i128 + HNS_PER_SECOND as i128 / 2) / HNS_PER_SECOND as i128) as i64
}

/// Where a decoded block goes: right after the previous one unless the
/// timestamp says there is a real gap/overlap (> 5 ms). Placing every block
/// exactly at its own rounded timestamp produced one-sample holes or
/// duplicates at every block edge = audible crackle.
pub fn place(expected: Option<i64>, stamped: i64) -> i64 {
    match expected {
        Some(e) if (stamped - e).abs() <= RATE as i64 / 200 => e,
        _ => stamped,
    }
}

pub fn track_count(path: &Path) -> RResult<usize> {
    imp::track_count(path)
}

pub fn decode_track(path: &Path, index: usize) -> RResult<Vec<u8>> {
    let mut pcm = Vec::new();
    imp::decode_blocks(path, index, |at, samples| {
        let end = at + samples.len();
        if pcm.len() < end { pcm.resize(end, 0); }
        pcm[at..end].copy_from_slice(samples);
        true
    })?;
    Ok(wav_bytes(&pcm))
}

/// Editor playback uses lossless pages. Silent gaps need no sample storage.
#[derive(Default)]
pub struct PreviewAudio {
    pages: Vec<Option<Box<[i16; 4096]>>>,
}
impl PreviewAudio {
    fn write(&mut self, mut at: usize, mut samples: &[i16]) {
        while !samples.is_empty() {
            let (page, offset) = (at / 4096, at % 4096);
            let n = samples.len().min(4096 - offset);
            if self.pages.len() <= page { self.pages.resize_with(page + 1, || None); }
            let slot = &mut self.pages[page];
            if slot.is_some() || samples[..n].iter().any(|&v| v != 0) {
                slot.get_or_insert_with(|| Box::new([0; 4096]))[offset..offset+n]
                    .copy_from_slice(&samples[..n]);
            }
            at += n;
            samples = &samples[n..];
        }
    }
    pub fn sample(&self, index: usize) -> i16 {
        self.pages.get(index / 4096).and_then(Option::as_ref)
            .map_or(0, |p| p[index % 4096])
    }
}
pub fn preview_audio(path: &Path, index: usize, cancelled: &std::sync::atomic::AtomicBool) -> RResult<PreviewAudio> {
    let mut audio = PreviewAudio::default();
    imp::decode_blocks(path, index, |at, samples| {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) { return false; }
        audio.write(at, samples);
        true
    })?;
    Ok(audio)
}

#[test]
fn preview_preserves_sample_offsets() {
    let mut a = PreviewAudio::default();
    a.write(0, &[0; 8192]);
    assert!(a.pages.iter().all(Option::is_none));
    a.write(4095, &[i16::MIN, 1234, i16::MAX]);
    assert_eq!(a.sample(4095), i16::MIN);
    assert_eq!(a.sample(4096), 1234);
    assert_eq!(a.sample(4097), i16::MAX);
    a.write(4096, &[0]);
    assert_eq!(a.sample(4096), 0);
    assert_eq!(a.sample(99000), 0);
}

/// Re-encode settings for size-limited exports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoEncode {
    pub bitrate: u32,
    pub width: u32,
    pub height: u32,
    /// 60 → 30 fps when the bitrate is too low for smooth high-fps video.
    pub halve_fps: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportPlan {
    /// `None` = video stream copy (lossless, key-frame accurate start).
    pub video: Option<VideoEncode>,
    /// AAC bytes per second (12000 / 16000 / 20000 / 24000).
    pub audio_bytes_per_sec: u32,
}

impl ExportPlan {
    pub const ORIGINAL: ExportPlan = ExportPlan { video: None, audio_bytes_per_sec: 24_000 };
}

/// Picks bitrate, resolution and fps so `duration` seconds fit in
/// `target_bytes` (with ~6 % head room for the container and rate control).
pub fn plan_for_target(target_bytes: u64, duration: f32, src_w: u32, src_h: u32, src_fps: u32) -> ExportPlan {
    let duration = duration.max(0.5) as f64;
    let total_bps = target_bytes as f64 * 8.0 * 0.94 / duration;
    let audio_bytes_per_sec: u32 = if total_bps > 3_000_000.0 {
        24_000
    } else if total_bps > 1_000_000.0 {
        16_000
    } else {
        12_000
    };
    let video_bps = (total_bps - audio_bytes_per_sec as f64 * 8.0).max(150_000.0);
    let max_h = if video_bps >= 8_000_000.0 {
        u32::MAX
    } else if video_bps >= 4_000_000.0 {
        1080
    } else if video_bps >= 1_800_000.0 {
        720
    } else if video_bps >= 800_000.0 {
        480
    } else {
        360
    };
    let height = src_h.min(max_h).max(2) & !1;
    let width = (((src_w as u64 * height as u64) / src_h.max(1) as u64) as u32).max(2) & !1;
    ExportPlan {
        video: Some(VideoEncode {
            bitrate: video_bps as u32,
            width,
            height,
            halve_fps: src_fps > 30 && video_bps < 3_000_000.0,
        }),
        audio_bytes_per_sec,
    }
}

/// Returns `(duration_seconds, start_seconds)`.
pub fn export_mix(source: &Path, dest: &Path, start: f32, end: f32, gains: &[f32]) -> RResult<(f32, f32)> {
    export_with(source, dest, start, end, gains, ExportPlan::ORIGINAL, &|_| {})
}

pub fn export_with(
    source: &Path,
    dest: &Path,
    start: f32,
    end: f32,
    gains: &[f32],
    plan: ExportPlan,
    progress: &dyn Fn(f32),
) -> RResult<(f32, f32)> {
    if end <= start {
        return Err(RecorderError::Other("Ende muss nach dem Start liegen".into()));
    }
    imp::export_mix(source, dest, start, end, gains, plan, progress)
}

/// Export that fits into `target_bytes` (Discord-style size presets).
/// Stream copy first; only when that is too big the video is re-encoded,
/// with one corrective second pass if the encoder overshoots.
/// Returns `(duration_seconds, start_seconds, re_encoded)`.
pub fn export_sized(
    source: &Path,
    dest: &Path,
    start: f32,
    end: f32,
    gains: &[f32],
    target_bytes: Option<u64>,
    progress: &dyn Fn(f32),
) -> RResult<(f32, f32, bool)> {
    let Some(target) = target_bytes else {
        let (d, s) = export_with(source, dest, start, end, gains, ExportPlan::ORIGINAL, progress)?;
        return Ok((d, s, false));
    };
    // Cheap estimate: does the lossless copy fit?
    let src_size = std::fs::metadata(source).map(|m| m.len()).unwrap_or(u64::MAX);
    let (src_w, src_h, src_fps, src_dur) = imp::video_info(source)?;
    let est = (src_size as f64 * ((end - start) as f64 / src_dur.max(0.1) as f64)) as u64;
    if est < target * 9 / 10 {
        let (d, s) = export_with(source, dest, start, end, gains, ExportPlan::ORIGINAL, progress)?;
        if std::fs::metadata(dest).map(|m| m.len()).unwrap_or(u64::MAX) <= target {
            return Ok((d, s, false));
        }
    }
    let mut plan = plan_for_target(target, end - start, src_w, src_h, src_fps);
    for attempt in 0..2 {
        let (d, s) = export_with(source, dest, start, end, gains, plan, &|p| {
            progress(if attempt == 0 { p } else { 0.5 + p * 0.5 })
        })?;
        let size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
        if size <= target || attempt == 1 {
            if size > target {
                log::warn!("[clipify::export] {size} B > target {target} B after retry");
            }
            return Ok((d, s, true));
        }
        if let Some(v) = plan.video.as_mut() {
            v.bitrate = ((v.bitrate as f64) * (target as f64 / size as f64) * 0.92) as u32;
        }
    }
    unreachable!()
}

#[cfg(all(windows, not(feature = "headless-sim")))]
mod imp {
    use super::*;
    use windows::core::PCWSTR;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    struct Mf;
    impl Mf {
        fn enter() -> RResult<Self> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).map_err(err)?;
            }
            Ok(Mf)
        }
    }
    impl Drop for Mf {
        fn drop(&mut self) {
            unsafe {
                let _ = MFShutdown();
                CoUninitialize();
            }
        }
    }

    fn err(e: windows::core::Error) -> RecorderError {
        RecorderError::Win(format!("{} (0x{:08X})", e.message(), e.code().0 as u32))
    }

    fn wide(p: &Path) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    unsafe fn open_reader(path: &Path) -> RResult<IMFSourceReader> {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 2).map_err(err)?;
        let attrs = attrs.ok_or_else(|| RecorderError::Other("reader attrs".into()))?;
        let w = wide(path);
        MFCreateSourceReaderFromURL(PCWSTR(w.as_ptr()), &attrs).map_err(err)
    }

    /// (video stream, audio streams in file order)
    ///
    /// The MPEG-4 source enumerates tracks in *reverse* container order
    /// (verified: video = trak 1 shows up as the last stream). Our files
    /// always put video first, so when video is enumerated after the audio
    /// streams the audio list is reversed back into file order.
    unsafe fn streams(reader: &IMFSourceReader) -> (Option<u32>, Vec<u32>) {
        let mut video = None;
        let mut audio: Vec<u32> = Vec::new();
        for i in 0..32u32 {
            let Ok(t) = reader.GetNativeMediaType(i, 0) else { break };
            match t.GetGUID(&MF_MT_MAJOR_TYPE) {
                Ok(m) if m == MFMediaType_Video && video.is_none() => video = Some(i),
                Ok(m) if m == MFMediaType_Audio => audio.push(i),
                _ => {}
            }
        }
        if let (Some(v), Some(&a)) = (video, audio.first()) {
            if v > a {
                audio.reverse();
            }
        }
        (video, audio)
    }

    unsafe fn pcm_type() -> RResult<IMFMediaType> {
        let t = MFCreateMediaType().map_err(err)?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(err)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).map_err(err)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE).map_err(err)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(err)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(err)?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4).map_err(err)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 4).map_err(err)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1).map_err(err)?;
        Ok(t)
    }

    unsafe fn aac_type(bytes_per_sec: u32) -> RResult<IMFMediaType> {
        let t = MFCreateMediaType().map_err(err)?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(err)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC).map_err(err)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE).map_err(err)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(err)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(err)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_sec).map_err(err)?;
        t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0).map_err(err)?;
        t.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29).map_err(err)?;
        Ok(t)
    }

    unsafe fn sample_pcm(sample: &IMFSample) -> RResult<Vec<i16>> {
        let buf = sample.ConvertToContiguousBuffer().map_err(err)?;
        let mut p: *mut u8 = std::ptr::null_mut();
        let mut len = 0u32;
        buf.Lock(&mut p, None, Some(&mut len)).map_err(err)?;
        let out = std::slice::from_raw_parts(p as *const i16, len as usize / 2).to_vec();
        let _ = buf.Unlock();
        Ok(out)
    }

    /// Reads one selected stream; returns false at end of stream.
    unsafe fn read(
        reader: &IMFSourceReader,
        stream: u32,
    ) -> RResult<Option<(u32, i64, Option<IMFSample>)>> {
        let mut idx = 0u32;
        let mut flags = 0u32;
        let mut ts = 0i64;
        let mut sample: Option<IMFSample> = None;
        reader
            .ReadSample(stream, 0, Some(&mut idx), Some(&mut flags), Some(&mut ts), Some(&mut sample))
            .map_err(err)?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(None);
        }
        Ok(Some((idx, ts, sample)))
    }

    pub(super) fn track_count(path: &Path) -> RResult<usize> {
        let _mf = Mf::enter()?;
        unsafe {
            let reader = open_reader(path)?;
            Ok(streams(&reader).1.len())
        }
    }

    pub(super) fn decode_blocks(path: &Path, index: usize, mut block: impl FnMut(usize, &[i16]) -> bool) -> RResult<()> {
        let _mf = Mf::enter()?;
        unsafe {
            let reader = open_reader(path)?;
            let (_, audio) = streams(&reader);
            let stream = *audio
                .get(index)
                .ok_or_else(|| RecorderError::Other(format!("Tonspur {} fehlt", index + 1)))?;
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(err)?;
            reader.SetStreamSelection(stream, true).map_err(err)?;
            reader
                .SetCurrentMediaType(stream, None, &pcm_type()?)
                .map_err(err)?;

            // Place every decoded block at its timestamp so the WAV lines up
            // with the video's t = 0 (and gaps stay gaps).
            let mut next: Option<i64> = None;
            while let Some((_, ts, sample)) = read(&reader, stream)? {
                let Some(sample) = sample else { continue };
                let data = sample_pcm(&sample)?;
                let frame = place(next, hns_to_frame(ts).max(0));
                next = Some(frame + (data.len() / 2) as i64);
                let at = (frame * 2) as usize;
                if !block(at, &data) { break; }
            }
            Ok(())
        }
    }

    /// (width, height, fps, duration_seconds) of the first video stream.
    pub(super) fn video_info(path: &Path) -> RResult<(u32, u32, u32, f32)> {
        let _mf = Mf::enter()?;
        unsafe {
            let reader = open_reader(path)?;
            let (video, _) = streams(&reader);
            let video = video.ok_or_else(|| RecorderError::Other("kein Videostream".into()))?;
            let t = reader.GetNativeMediaType(video, 0).map_err(err)?;
            let size = t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or((1920u64 << 32) | 1080);
            let rate = t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or((60u64 << 32) | 1);
            let (num, den) = ((rate >> 32) as u32, (rate & 0xFFFF_FFFF) as u32);
            let dur = reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok()
                .and_then(|v| windows::Win32::System::Com::StructuredStorage::PropVariantToInt64(&v).ok())
                .map(|h| h as f32 / HNS_PER_SECOND as f32)
                .unwrap_or(0.0);
            Ok(((size >> 32) as u32, (size & 0xFFFF_FFFF) as u32, if den > 0 { num / den } else { num }, dur))
        }
    }

    fn size_u64(w: u32, h: u32) -> u64 {
        ((w as u64) << 32) | h as u64
    }

    pub(super) fn export_mix(
        source: &Path,
        dest: &Path,
        start: f32,
        end: f32,
        gains: &[f32],
        plan: ExportPlan,
        progress: &dyn Fn(f32),
    ) -> RResult<(f32, f32)> {
        let _mf = Mf::enter()?;
        unsafe {
            let reader = {
                let mut attrs: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut attrs, 3).map_err(err)?;
                let attrs = attrs.ok_or_else(|| RecorderError::Other("reader attrs".into()))?;
                if plan.video.is_some() {
                    // Decoder + scaler + NV12 conversion inside the reader.
                    attrs
                        .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
                        .map_err(err)?;
                }
                let w = wide(source);
                MFCreateSourceReaderFromURL(PCWSTR(w.as_ptr()), &attrs).map_err(err)?
            };
            let (video, audio) = streams(&reader);
            let video = video.ok_or_else(|| RecorderError::Other("kein Videostream".into()))?;
            let mixed: Vec<(u32, f32)> = audio
                .iter()
                .enumerate()
                .map(|(i, s)| (*s, gains.get(i).copied().unwrap_or(1.0).clamp(0.0, 4.0)))
                .collect();

            // ---- sink ----
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 4).map_err(err)?;
            let attrs = attrs.ok_or_else(|| RecorderError::Other("sink attrs".into()))?;
            attrs
                .SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)
                .map_err(err)?;
            let _ = attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1);
            let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
            let w = wide(dest);
            let writer = MFCreateSinkWriterFromURL(PCWSTR(w.as_ptr()), None, &attrs).map_err(err)?;

            let native = reader.GetNativeMediaType(video, 0).map_err(err)?;
            let rate = native.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or((60u64 << 32) | 1);
            let v_out = match plan.video {
                None => {
                    let s = writer.AddStream(&native).map_err(err)?;
                    writer.SetInputMediaType(s, &native, None).map_err(err)?;
                    s
                }
                Some(v) => {
                    let out_rate = if v.halve_fps {
                        let (n, d) = ((rate >> 32) as u32, (rate & 0xFFFF_FFFF) as u32);
                        ((n as u64) << 32) | (d.max(1) as u64 * 2)
                    } else {
                        rate
                    };
                    // Reader output: scaled NV12.
                    let raw = MFCreateMediaType().map_err(err)?;
                    raw.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(err)?;
                    raw.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(err)?;
                    raw.SetUINT64(&MF_MT_FRAME_SIZE, size_u64(v.width, v.height)).map_err(err)?;
                    raw.SetUINT64(&MF_MT_FRAME_RATE, rate).map_err(err)?;
                    raw.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, size_u64(1, 1)).map_err(err)?;
                    raw.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(err)?;
                    reader.SetCurrentMediaType(video, None, &raw).map_err(err)?;

                    let enc = MFCreateMediaType().map_err(err)?;
                    enc.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(err)?;
                    enc.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).map_err(err)?;
                    enc.SetUINT32(&MF_MT_AVG_BITRATE, v.bitrate).map_err(err)?;
                    enc.SetUINT64(&MF_MT_FRAME_SIZE, size_u64(v.width, v.height)).map_err(err)?;
                    enc.SetUINT64(&MF_MT_FRAME_RATE, out_rate).map_err(err)?;
                    enc.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, size_u64(1, 1)).map_err(err)?;
                    enc.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(err)?;
                    enc.SetUINT32(&MF_MT_MPEG2_PROFILE, 77).map_err(err)?; // Main
                    let s = writer.AddStream(&enc).map_err(err)?;

                    let input = MFCreateMediaType().map_err(err)?;
                    input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(err)?;
                    input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(err)?;
                    input.SetUINT64(&MF_MT_FRAME_SIZE, size_u64(v.width, v.height)).map_err(err)?;
                    input.SetUINT64(&MF_MT_FRAME_RATE, out_rate).map_err(err)?;
                    input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, size_u64(1, 1)).map_err(err)?;
                    input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(err)?;
                    writer.SetInputMediaType(s, &input, None).map_err(err)?;
                    s
                }
            };
            let a_out = if mixed.is_empty() {
                None
            } else {
                let s = writer.AddStream(&aac_type(plan.audio_bytes_per_sec)?).map_err(err)?;
                writer.SetInputMediaType(s, &pcm_type()?, None).map_err(err)?;
                Some(s)
            };
            writer.BeginWriting().map_err(err)?;

            // ---- pass 1: video ----
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(err)?;
            reader.SetStreamSelection(video, true).map_err(err)?;
            let start_hns = (start.max(0.0) as f64 * HNS_PER_SECOND as f64) as i64;
            let end_hns = (end as f64 * HNS_PER_SECOND as f64) as i64;
            reader
                .SetCurrentPosition(
                    &windows::core::GUID::zeroed(),
                    &windows::core::PROPVARIANT::from(start_hns),
                )
                .map_err(err)?;
            let reencode = plan.video.is_some();
            let halve = plan.video.map(|v| v.halve_fps).unwrap_or(false);
            let mut base: Option<i64> = if reencode { Some(start_hns) } else { None };
            let mut last_end = start_hns;
            let mut n = 0u64;
            let span = (end_hns - start_hns).max(1) as f32;
            let video_share = if reencode { 0.9 } else { 0.5 };
            while let Some((_, ts, sample)) = read(&reader, video)? {
                let Some(sample) = sample else { continue };
                if ts > end_hns {
                    break;
                }
                // Re-encoding decodes from the key frame before `start`;
                // those lead-in frames are dropped (frame-accurate start).
                if reencode && ts < start_hns {
                    continue;
                }
                let dur = sample.GetSampleDuration().unwrap_or(HNS_PER_SECOND / 60);
                n += 1;
                if halve && n % 2 == 0 {
                    last_end = ts + dur;
                    continue;
                }
                let b = *base.get_or_insert(ts);
                sample.SetSampleTime((ts - b).max(0)).map_err(err)?;
                if halve {
                    sample.SetSampleDuration(dur * 2).map_err(err)?;
                }
                last_end = ts + if halve { dur * 2 } else { dur };
                writer.WriteSample(v_out, &sample).map_err(err)?;
                if n % 15 == 0 {
                    progress(((ts - start_hns) as f32 / span).clamp(0.0, 1.0) * video_share);
                }
            }
            let base = base.unwrap_or(start_hns);

            // ---- pass 2: decode every track, mix with gains, encode once ----
            if let Some(a_out) = a_out {
                let frames = hns_to_frame(last_end - base).max(0) as usize;
                let mut mix = vec![0.0f32; frames * 2];
                for &(stream, gain) in &mixed {
                    if gain <= 0.0 {
                        continue;
                    }
                    reader
                        .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                        .map_err(err)?;
                    reader.SetStreamSelection(stream, true).map_err(err)?;
                    reader.SetCurrentMediaType(stream, None, &pcm_type()?).map_err(err)?;
                    reader
                        .SetCurrentPosition(
                            &windows::core::GUID::zeroed(),
                            &windows::core::PROPVARIANT::from(base),
                        )
                        .map_err(err)?;
                    let mut next: Option<i64> = None;
                    while let Some((_, ts, sample)) = read(&reader, stream)? {
                        let Some(sample) = sample else { continue };
                        if ts >= last_end {
                            break;
                        }
                        let data = sample_pcm(&sample)?;
                        let frame = place(next, hns_to_frame(ts - base));
                        next = Some(frame + (data.len() / 2) as i64);
                        mix_into(&mut mix, &data, frame, gain);
                    }
                }
                const CHUNK: usize = 1024;
                let mut frame = 0usize;
                while frame < frames {
                    let n = CHUNK.min(frames - frame);
                    let pcm: Vec<i16> = mix[frame * 2..(frame + n) * 2]
                        .iter()
                        .map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16)
                        .collect();
                    let bytes = pcm.len() * 2;
                    let buffer = MFCreateMemoryBuffer(bytes as u32).map_err(err)?;
                    let mut p: *mut u8 = std::ptr::null_mut();
                    buffer.Lock(&mut p, None, None).map_err(err)?;
                    std::ptr::copy_nonoverlapping(pcm.as_ptr() as *const u8, p, bytes);
                    buffer.Unlock().map_err(err)?;
                    buffer.SetCurrentLength(bytes as u32).map_err(err)?;
                    let sample = MFCreateSample().map_err(err)?;
                    sample.AddBuffer(&buffer).map_err(err)?;
                    sample
                        .SetSampleTime(frame as i64 * HNS_PER_SECOND / RATE as i64)
                        .map_err(err)?;
                    sample
                        .SetSampleDuration(n as i64 * HNS_PER_SECOND / RATE as i64)
                        .map_err(err)?;
                    writer.WriteSample(a_out, &sample).map_err(err)?;
                    frame += n;
                }
            }

            writer.Finalize().map_err(err)?;
            progress(1.0);
            let duration = (last_end - base).max(0) as f32 / HNS_PER_SECOND as f32;
            Ok((duration, base as f32 / HNS_PER_SECOND as f32))
        }
    }
}

#[cfg(any(not(windows), feature = "headless-sim"))]
mod imp {
    use super::*;

    pub(super) fn track_count(_path: &Path) -> RResult<usize> {
        Ok(2)
    }

    pub(super) fn decode_blocks(_path: &Path, _index: usize, mut block: impl FnMut(usize, &[i16]) -> bool) -> RResult<()> {
        block(0, &vec![0i16; RATE as usize * 2]);
        Ok(())
    }

    pub(super) fn video_info(_path: &Path) -> RResult<(u32, u32, u32, f32)> {
        Ok((1920, 1080, 60, 60.0))
    }

    pub(super) fn export_mix(
        source: &Path,
        dest: &Path,
        start: f32,
        end: f32,
        _gains: &[f32],
        _plan: ExportPlan,
        progress: &dyn Fn(f32),
    ) -> RResult<(f32, f32)> {
        std::fs::copy(source, dest)?;
        progress(1.0);
        Ok((end - start, start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_is_well_formed() {
        let w = wav_bytes(&[0, 1, 2, 3]);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 8);
        assert_eq!(w.len(), 44 + 8);
    }

    #[test]
    fn mix_respects_offset_and_gain() {
        let mut mix = vec![0.0f32; 8]; // 4 stereo frames
        mix_into(&mut mix, &[16384, 16384, 16384, 16384], 1, 2.0);
        assert_eq!(mix[0], 0.0);
        assert!((mix[2] - 1.0).abs() < 1e-6);
        assert!((mix[4] - 1.0).abs() < 1e-6);
        assert_eq!(mix[6], 0.0);
    }

    #[test]
    fn blocks_stay_contiguous_despite_rounding() {
        // 1024-frame AAC blocks: stamps are 213333.33 hns apart.
        let mut next = None;
        for i in 0..50i64 {
            let ts = i * 1024 * HNS_PER_SECOND / 48_000;
            let f = place(next, hns_to_frame(ts));
            assert_eq!(f, i * 1024);
            next = Some(f + 1024);
        }
        // A real 100 ms gap is kept.
        assert_eq!(place(Some(1024), 1024 + 4800), 1024 + 4800);
    }

    #[test]
    fn size_plans_fit_discord_presets() {
        // 30 s of 1080p60 into 10 MB: ~2.4 Mbit/s video → 720p, 30 fps.
        let p = plan_for_target(10 * 1024 * 1024, 30.0, 1920, 1080, 60);
        let v = p.video.unwrap();
        assert_eq!((v.width, v.height), (1280, 720));
        assert!(v.halve_fps);
        let total = (v.bitrate as f64 + p.audio_bytes_per_sec as f64 * 8.0) * 30.0 / 8.0;
        assert!(total < 10.0 * 1024.0 * 1024.0);
        // 100 MB keeps full resolution and fps.
        let v = plan_for_target(100 * 1024 * 1024, 30.0, 1920, 1080, 60).video.unwrap();
        assert_eq!((v.width, v.height, v.halve_fps), (1920, 1080, false));
        // Long clip, tiny budget: still sane, never zero.
        let v = plan_for_target(10 * 1024 * 1024, 600.0, 2560, 1440, 144).video.unwrap();
        assert_eq!(v.height, 360);
        assert!(v.bitrate >= 100_000 && v.width % 2 == 0);
    }

    #[test]
    fn mix_clips_negative_offsets() {
        let mut mix = vec![0.0f32; 4];
        mix_into(&mut mix, &[100, 100, 200, 200], -1, 1.0);
        assert!((mix[0] - 200.0 / 32768.0).abs() < 1e-6);
        assert_eq!(mix[2], 0.0);
    }
}

#[test]
#[ignore = "Reads a local recording from CLIPIFY_SAMPLE"]
fn preview_is_lossless() {
    let path=std::path::PathBuf::from(std::env::var_os("CLIPIFY_SAMPLE").unwrap());
    let tracks=track_count(&path).unwrap();
    assert!(tracks > 0);
    for index in 0..tracks {
        let wav=decode_track(&path,index).unwrap();
        let audio=preview_audio(&path,index,&std::sync::atomic::AtomicBool::new(false)).unwrap();
        for (i,pair) in wav[44..].chunks_exact(2).enumerate() {
            assert_eq!(audio.sample(i),i16::from_le_bytes([pair[0],pair[1]]));
        }
    }
    println!("Verified {tracks} tracks");
}
