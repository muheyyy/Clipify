use super::imp::*;
use super::*;
use windows::Win32::Media::MediaFoundation::*;
pub struct Video {
    reader: IMFSourceReader,
    _mf: Mf,
    w: usize,
    h: usize,
    last: f32,
}
impl Video {
    pub fn new(path: &Path) -> RResult<Self> {
        let _mf = Mf::enter()?;
        unsafe {
            let reader = open_reader(path, false)?;
            let id = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(err)?;
            reader.SetStreamSelection(id, true).map_err(err)?;
            let rgb = MFCreateMediaType().map_err(err)?;
            rgb.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(err)?;
            rgb.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(err)?;
            reader.SetCurrentMediaType(id, None, &rgb).map_err(err)?;
            let size = reader
                .GetCurrentMediaType(id)
                .map_err(err)?
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map_err(err)?;
            Ok(Self {
                reader,
                _mf,
                w: (size >> 32) as usize,
                h: size as u32 as usize,
                last: -1.,
            })
        }
    }
    pub fn frame(&mut self, at: f32) -> RResult<Option<eframe::egui::ColorImage>> {
        unsafe {
            if at < self.last - 0.045 || at > self.last + 0.65 {
                let pos = windows::core::PROPVARIANT::from((at * 1e7) as i64);
                self.reader
                    .SetCurrentPosition(&windows::core::GUID::zeroed(), &pos)
                    .map_err(err)?;
                self.last = -1.;
            }
            if self.last >= at {
                return Ok(None);
            }
            loop {
                let (mut flags, mut ts, mut sample) = (0, 0, None);
                self.reader
                    .ReadSample(
                        MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut sample),
                    )
                    .map_err(err)?;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(None);
                }
                let Some(s) = sample else { continue };
                self.last = ts as f32 / 1e7;
                if self.last + 0.012 < at {
                    continue;
                }
                let b = s.ConvertToContiguousBuffer().map_err(err)?;
                let (mut ptr, mut len) = (std::ptr::null_mut(), 0);
                let (w, h) = (self.w, self.h);
                if w == 0 || h == 0 || w > 16384 || h > 16384 {
                    return Err(RecorderError::Other("Invalid dimensions".into()));
                }
                let step = w.div_ceil(1120);
                let mut pixels = Vec::with_capacity((w / step) * (h / step));
                b.Lock(&mut ptr, None, Some(&mut len)).map_err(err)?;
                if !ptr.is_null() && len as usize >= w * h * 4 {
                    let bytes = std::slice::from_raw_parts(ptr, len as usize);
                    for y in 0..h / step {
                        for x in 0..w / step {
                            let i = (y * w + x) * 4 * step;
                            pixels.push(eframe::egui::Color32::from_rgb(
                                bytes[i + 2],
                                bytes[i + 1],
                                bytes[i],
                            ));
                        }
                    }
                }
                b.Unlock().map_err(err)?;
                if pixels.is_empty() {
                    return Err(RecorderError::Other("Empty video frame".into()));
                }
                return Ok(Some(eframe::egui::ColorImage {
                    size: [w / step, h / step],
                    pixels,
                }));
            }
        }
    }
}
