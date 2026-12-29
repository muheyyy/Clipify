//! SAR 0.14 driver ABI, based on the public driver/docs/behavior.md appendix A.
//! No ASIO DLL or registry redirection. Audio runs on the playback device clock.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering::*},
        Arc,
    },
};
use windows_sys::{
    core::GUID,
    Win32::{
        Devices::DeviceAndDriverInstallation::*,
        Foundation::*,
        Storage::FileSystem::FILE_FLAG_OVERLAPPED,
        System::{Threading::*, IO::*},
    },
};
const CLASS: GUID = GUID::from_u128(0xc16e8d6c_c4cc_4c76_b11c_79b8414ea968);
const AREA: u32 = 4 * 1024 * 1024;
const PERIOD: usize = 240;
fn path() -> Option<String> {
    unsafe {
        let mut size = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut size, &CLASS, null(), 0) != 0 || size < 2 {
            return None;
        }
        let mut buf = vec![0u16; size as usize];
        if CM_Get_Device_Interface_ListW(&CLASS, null(), buf.as_mut_ptr(), size, 0) != 0 {
            return None;
        }
        buf.split(|x| *x == 0)
            .map(String::from_utf16_lossy)
            .find(|s| {
                s.to_ascii_lowercase()
                    .ends_with(r"\{0eb287d4-6c04-4926-ae19-3c066a4c3f3a}")
            })
    }
}
pub fn installed() -> bool {
    path().is_some()
}
#[repr(C)]
struct Endpoint {
    kind: u32,
    index: u32,
    channels: u32,
    id: [u16; 64],
    name: [u16; 64],
}
fn wide(s: &str) -> [u16; 64] {
    let mut v = [0; 64];
    for (dst, c) in v.iter_mut().take(63).zip(s.encode_utf16()) {
        *dst = c
    }
    v
}
fn event() -> io::Result<OwnedHandle> {
    let e = unsafe { CreateEventW(null(), 1, 0, null()) };
    if e.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(e) })
}
// The overlapped operation owns its buffers until completion, including cancellation.
fn request<I, O>(
    file: &File,
    code: u32,
    input: &I,
    output: &mut O,
    stop: &AtomicBool,
) -> io::Result<u32> {
    let e = event()?;
    let h = file.as_raw_handle();
    let mut n = 0;
    unsafe {
        let mut ov: OVERLAPPED = std::mem::zeroed();
        ov.hEvent = e.as_raw_handle();
        let inp = if size_of::<I>() == 0 {
            null()
        } else {
            std::ptr::from_ref(input).cast()
        };
        let out = if size_of::<O>() == 0 {
            null_mut()
        } else {
            std::ptr::from_mut(output).cast()
        };
        if DeviceIoControl(
            h,
            code,
            inp,
            size_of::<I>() as _,
            out,
            size_of::<O>() as _,
            &mut n,
            &mut ov,
        ) == 0
        {
            if GetLastError() != ERROR_IO_PENDING {
                return Err(io::Error::last_os_error());
            }
            while WaitForSingleObject(ov.hEvent, 100) == WAIT_TIMEOUT {
                if stop.load(Acquire) {
                    CancelIoEx(h, &ov);
                    break;
                }
            }
            if GetOverlappedResult(h, &ov, &mut n, 1) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(n)
}
#[derive(Default)]
pub struct Controls {
    pub video: super::video::Feed,
    pub voice: Arc<super::voice::Voice>,
    pub stereo: AtomicBool,
    pub width: AtomicU32,
    pub ticks: AtomicU32,
    pub rate: AtomicU32,
    pub channels: AtomicU32,
    pub gain: [AtomicU32; 3],
    pub peak: [AtomicU32; 3],
    pub stop: AtomicBool,
}
type Notice = (u32, OwnedHandle);
type Events = Arc<parking_lot::Mutex<[Option<Notice>; 5]>>;
impl Controls {
    fn fault(&self, reason: String) {
        if !self.stop.swap(true, AcqRel) {
            super::diagnostics::event(reason);
        }
    }
}
fn notify(file: Arc<File>, ctl: Arc<Controls>, events: Events) {
    while !ctl.stop.load(Acquire) {
        let mut items = [[0u64; 2]; 16];
        let bytes = match request(&file, 0x0022c00c, &(), &mut items, &ctl.stop) {
            Ok(bytes) => bytes,
            Err(e) => {
                ctl.fault(format!("SAR notifications stopped: {e}"));
                break;
            }
        };
        for [handle, data] in items.into_iter().take(bytes as usize / 16) {
            if handle == 0 || handle == u64::MAX {
                continue;
            }
            let event = unsafe { OwnedHandle::from_raw_handle(handle as _) };
            let idx = (data >> 32) as usize;
            if idx < 5 {
                events.lock()[idx] = Some((data as u32, event));
            }
        }
    }
}
struct Mixer {
    preview: super::voice::Playback,
    enabled: Arc<AtomicBool>,
    _file: Arc<File>,
    base: usize,
    events: Events,
    ctl: Arc<Controls>,
    width: usize,
    block: [f32; PERIOD * 8],
    cursor: usize,
    headroom: f32,
}
fn valid_range(off: usize, len: usize, pos: usize, ch: usize) -> bool {
    matches!(ch, 1 | 2 | 6 | 8)
        && off % 65536 == 0
        && off + len <= AREA as usize
        && len >= PERIOD * ch * 2
        && pos < len
        && len % (ch * 2) == 0
        && pos % (ch * 2) == 0
}
// Keep voice monitoring out of the game/media path. Only combine at the
// physical output. SAR capture tracks and Video stay upstream of this sum.
#[derive(Default, Clone, Copy)]
struct Bus {
    program: f32,
    monitor: f32,
}
impl Bus {
    fn add(&mut self, channel: usize, sample: f32) {
        match channel {
            0 | 2 => self.program += sample,
            1 => self.monitor += sample,
            _ => {}
        }
    }
    fn headphones(self) -> f32 {
        self.program + self.monitor
    }
}
#[test]
fn separate_program_and_private_monitor() {
    let mut bus = Bus::default();
    for (i, s) in [0.125, 0.25, 0.5, 1., 1.].into_iter().enumerate() {
        bus.add(i, s);
    }
    assert_eq!(bus.program, 0.625);
    assert_eq!(bus.headphones(), 0.875);
}
// Look ahead within the existing 5 ms block. Link both channels and
// leave ordinary playback untouched. Never apply this to the recorded tracks.
fn protect_output(data: &mut [f32], gain: &mut f32, width: usize) {
    let frames = data.len() / width;
    let mut floor = *gain;
    let mut slope = (1. - *gain) * 0.05 / frames as f32;
    for (i, pair) in data.chunks_exact(width).enumerate() {
        let peak = pair.iter().fold(0f32, |a, x| a.max(x.abs()));
        if peak > 1. {
            floor = floor.min(1. / peak);
            slope = slope.min((1. / peak - *gain) / (i + 1) as f32);
        }
    }
    if slope == 0. && *gain == 1. {
        return;
    }
    if slope > 0. && *gain > 0.99999 {
        *gain = 1.;
        return;
    }
    let start = *gain;
    for (i, pair) in data.chunks_exact_mut(width).enumerate() {
        let peak = pair.iter().fold(0f32, |a, x| a.max(x.abs()));
        let target = (start + slope * (i + 1) as f32).max(floor);
        *gain = target.min(1. / peak.max(1.));
        for v in pair {
            *v *= *gain;
        }
    }
}
#[test]
fn clean_playback_and_linked_overload() {
    let mut gain = 1.;
    let mut clean = [0.6, -0.5, 0.98, 0.2];
    let original = clean;
    protect_output(&mut clean, &mut gain, 2);
    assert_eq!(clean, original);
    let mut loud = [2., -1., 0.4, -0.2, 3., -1.5];
    protect_output(&mut loud, &mut gain, 2);
    for p in loud.chunks_exact(2) {
        assert!(p[0] <= 1. && p[0] > 0.);
        assert_eq!(p[0], -2. * p[1]);
    }
    for _ in 0..300 {
        protect_output(&mut [0.2, 0.1], &mut gain, 2);
    }
    assert!(gain > 0.999);
}
impl Mixer {
    fn refill(&mut self) {
        self.block.fill(0.);
        let mut buses = [Bus::default(); PERIOD * 8];
        let width = self.width;
        self.cursor = 0;
        let v = &self.ctl.voice;
        let mut mic = [0f32; PERIOD];
        if self.enabled.load(Acquire) {
            let mut preview = [0.; PERIOD * 2];
            self.preview.pull(v, &mut mic, &mut preview);
            for (dst, src) in self
                .block
                .chunks_exact_mut(width)
                .zip(preview.chunks_exact(2))
            {
                dst[..2].copy_from_slice(src);
            }
        }
        for i in 0..5 {
            // The Arc<File> keeps the driver's shared section alive throughout the callback.
            let reg = |k: usize| unsafe {
                &*((self.base + AREA as usize + i * 28 + k * 4) as *const AtomicU32)
            };
            let gen = reg(0).load(Acquire);
            if gen & 1 == 0 {
                continue;
            }
            let pos = reg(1).load(Acquire) as usize;
            let off = reg(3).load(Relaxed) as usize;
            let len = reg(4).load(Relaxed) as usize;
            let count = reg(5).load(Relaxed);
            let ch = reg(6).load(Relaxed) as usize;
            if !valid_range(off, len, pos, ch) || (i >= 3 && ch > 2) {
                continue;
            }
            let mut samples = [0f32; PERIOD * 8];
            let mut peak = 0f32;
            for frame in 0..PERIOD {
                for side in 0..ch {
                    let p = self.base + off + (pos + 2 * (frame * ch + side)) % len;
                    if i == 3 {
                        let x = mic[frame];
                        unsafe {
                            std::ptr::write_volatile(
                                p as *mut i16,
                                (x.clamp(-1., 1.) * 32767.) as i16,
                            );
                        }
                        if ch == 1 {
                            break;
                        }
                        continue;
                    }
                    let v = unsafe { std::ptr::read_volatile(p as *const i16) } as f32 / 32768.;
                    samples[frame * ch + side] = v;
                    peak = peak.max(v.abs());
                }
            }
            if reg(0).load(Acquire) != gen {
                continue;
            }
            let end = pos + PERIOD * ch * 2;
            reg(1).store((end % len) as u32, Release);
            if count != 0 && (end >= len || (count == 2 && pos < len / 2 && end >= len / 2)) {
                if let Some((generation, e)) = &self.events.lock()[i] {
                    if generation >> 1 == gen >> 1 {
                        unsafe {
                            SetEvent(e.as_raw_handle());
                        }
                    }
                }
            }
            if i == 3 {
                continue;
            }
            if i == 4 {
                if ch == 1 {
                    for k in (0..PERIOD).rev() {
                        let v = samples[k];
                        samples[2 * k] = v;
                        samples[2 * k + 1] = v;
                    }
                }
                self.ctl.video.push(&samples[..PERIOD * 2]);
                continue;
            }
            self.ctl.peak[i].fetch_max((peak * 10000.) as u32, Relaxed);
            let gain = self.ctl.gain[i].load(Relaxed) as f32 / 100.;
            for (dst, src) in buses
                .chunks_exact_mut(width)
                .zip(samples[..PERIOD * ch].chunks_exact(ch))
            {
                if ch == width {
                    for (bus, &v) in dst.iter_mut().zip(src) {
                        bus.add(i, v * gain);
                    }
                } else {
                    for (bus, v) in dst.iter_mut().zip(super::layout::map(src, width)) {
                        bus.add(i, v * gain);
                    }
                }
            }
        }
        for (out, bus) in self.block[..PERIOD * width].iter_mut().zip(buses) {
            *out += bus.headphones();
        }
        protect_output(&mut self.block[..PERIOD * width], &mut self.headroom, width);
    }
    fn render(&mut self, buf: &mut [f32]) {
        for sample in buf {
            if self.cursor == PERIOD * self.width {
                self.refill()
            }
            *sample = self.block[self.cursor].clamp(-1., 1.);
            self.cursor += 1;
        }
    }
}
pub fn run(
    output: String,
    ctl: Arc<Controls>,
    ready: std::sync::mpsc::Sender<String>,
) -> Result<(), String> {
    let err = |e: io::Error| e.to_string();
    use windows::Win32::System::WinRT::*;
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    let _apartment = Apartment;
    // Closing a SAR handle starts asynchronous Windows endpoint removal.
    // Wait until the old devices have disappeared before reusing their slots.
    let mut cleared = 0;
    for _ in 0..40 {
        if ctl.stop.load(Acquire) {
            return Ok(());
        }
        if super::list_audio_devices()
            .iter()
            .any(|d| super::policy::mixer_slot(d).is_some())
        {
            cleared = 0;
        } else {
            cleared += 1;
            if cleared >= 3 {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if cleared < 3 {
        return Err("Waiting for previous Mixer devices to close.".into());
    }
    let defaults = super::policy::Defaults::capture()?;
    let mut devices = cpal::default_host()
        .output_devices()
        .map_err(|e| e.to_string())?
        .filter(|d| d.name().ok().as_ref() == Some(&output));
    let dev = devices
        .next()
        .ok_or("Select a connected headphone or speaker output")?;
    if devices.next().is_some() || output.to_lowercase().contains("clipify") {
        return Err("Select a uniquely named physical device".into());
    }
    let config = dev.default_output_config().map_err(|e| e.to_string())?;
    let width = ctl.voice.settings.lock().layout.width(config.channels());
    ctl.width.store(width as u32, Release);
    super::diagnostics::event(format!(
        "Requested {} channels for Gaming, Chat and Media. Headset: {} channels",
        width,
        config.channels()
    ));
    let mut converter = super::convert::Output::new(&config)?;
    let format = config.sample_format();
    ctl.rate.store(config.sample_rate().0, Relaxed);
    ctl.channels.store(config.channels().into(), Relaxed);
    let file = Arc::new(
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .open(path().ok_or("SAR driver unavailable")?)
            .map_err(err)?,
    );
    let mut layout = [0u64; 2];
    let n = request(
        &file,
        0x0022c007,
        // Keep the known-good SAR buffer parameters independent of endpoint count.
        &[AREA, PERIOD as u32 * 2, 48000, 2, 4],
        &mut layout,
        &ctl.stop,
    )
    .map_err(err)?;
    if n != 16
        || layout[0] == 0
        || layout[0] % 4096 != 0
        || layout[1] as u32 != AREA + 65536
        || layout[1] >> 32 != AREA as u64
    {
        return Err("Unexpected SAR shared memory layout".into());
    }
    for (i, label) in super::NAMES
        .iter()
        .chain(["Microphone", "Video"].iter())
        .enumerate()
    {
        let ep = Endpoint {
            kind: if i == 3 { 1 } else { 2 },
            index: i as u32,
            channels: if i < 3 { width as u32 } else { 2 },
            // Preserve the microphone's original Windows identity while compacting SAR indices.
            id: wide(&format!("ClipifyMixer{}", super::policy::ENDPOINT_IDS[i])),
            name: wide(&format!("⭐ Clipify {label}")),
        };
        request(&file, 0x0022c00b, &ep, &mut (), &ctl.stop).map_err(err)?;
        if ctl.stop.load(Acquire) {
            return Ok(());
        }
    }
    let events = Events::default();
    let enabled = Arc::new(AtomicBool::new(false));
    let make_mixer = || Mixer {
        preview: Default::default(),
        enabled: enabled.clone(),
        _file: file.clone(),
        base: layout[0] as usize,
        events: events.clone(),
        ctl: ctl.clone(),
        width,
        block: [0.; PERIOD * 8],
        headroom: 1.,
        cursor: PERIOD * width,
    };
    let stereo = if width == 2 && config.channels() > 2 {
        let id = super::list_audio_devices()
            .into_iter()
            .find(|d| d.kind == "render" && d.name == output)
            .map(|d| d.id);
        id.and_then(|id| {
            let mut mixer = make_mixer();
            let fault = ctl.clone();
            match super::stereo::open(
                id,
                move |buf| {
                    mixer.ctl.ticks.fetch_add(1, Relaxed);
                    mixer.render(buf)
                },
                move |e| fault.fault(format!("Stereo output lost: {e}")),
            ) {
                Ok(stream) => {
                    ctl.stereo.store(true, Release);
                    super::diagnostics::event("Windows shared stereo active".into());
                    Some(stream)
                }
                Err(e) => {
                    super::diagnostics::event(format!("Stereo declined, using front L/R: {e}"));
                    None
                }
            }
        })
    } else {
        None
    };
    let stream = if stereo.is_none() {
        let mut mixer = make_mixer();
        let fault = ctl.clone();
        let stream = dev
            .build_output_stream_raw(
                &config.config(),
                format,
                move |buf, _| {
                    mixer.ctl.ticks.fetch_add(1, Relaxed);
                    if format == cpal::SampleFormat::F32
                        && config.channels() as usize == width
                        && config.sample_rate().0 == 48000
                    {
                        mixer.render(buf.as_slice_mut::<f32>().unwrap());
                        return;
                    }
                    super::convert::dispatch!(
                        format,
                        T,
                        converter.render_layout(buf.as_slice_mut::<T>().unwrap(), width, || {
                            let mut frame = [0.; 8];
                            mixer.render(&mut frame[..width]);
                            frame
                        })
                    )
                },
                move |e| fault.fault(format!("Headset stream lost: {e}")),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Some(stream)
    } else {
        None
    };
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if ctl.stop.load(Acquire) {
            return Ok(());
        }
        if !defaults.unchanged() {
            defaults.restore()?;
        }
    }
    if !defaults.unchanged() {
        return Err("Playback default changed during setup. Outputs stopped.".into());
    }
    if let Err(e) = super::policy::upgrade_names() {
        log::warn!("Clipify device labels: {e}");
    }
    let c = ctl.clone();
    let worker = std::thread::spawn(move || notify(file, c, events));
    enabled.store(true, Release);
    let _ = ready.send("Waiting for Windows audio devices…".into());
    let mut last = None;
    let mut input = None;
    let mut retry = std::time::Instant::now();
    let mut heartbeat = std::time::Instant::now();
    let mut ticks = ctl.ticks.load(Relaxed);
    let mut guard = super::echo::Guard::default();
    let mut relay = super::video::Relay::default();
    let mut check = std::time::Instant::now();
    while !ctl.stop.load(Acquire) {
        let v = &ctl.voice;
        let progress = ctl.ticks.load(Relaxed);
        if progress != ticks {
            ticks = progress;
            heartbeat = std::time::Instant::now();
        } else if heartbeat.elapsed() > std::time::Duration::from_secs(5) {
            ctl.fault("Headset callbacks stalled for 5 seconds".into());
            break;
        }
        if std::time::Instant::now() >= check {
            let enabled = v.settings.lock().echo_guard;
            let state = match guard.update(&output, enabled) {
                Ok(active) => u32::from(active),
                Err(e) => {
                    if v.echo_status.load(Relaxed) != 2 {
                        log::warn!("Discord Echo Guard: {e}");
                    }
                    2
                }
            };
            v.echo_status.store(state, Relaxed);
            check = std::time::Instant::now()
                + std::time::Duration::from_millis(if state == 2 { 2500 } else { 500 });
        }
        relay.tick(&ctl);
        let name = v.settings.lock().input.clone();
        if last.as_ref() != Some(&name)
            || (!name.is_empty()
                && !v.connected.load(Relaxed)
                && std::time::Instant::now() >= retry)
        {
            v.connected.store(false, Relaxed);
            v.test.store(0, Relaxed);
            drop(input.take());
            last = Some(name);
            match super::voice::open(v.clone()) {
                Ok(s) => input = Some(s),
                Err(e) => *v.error.lock() = e,
            }
            retry = std::time::Instant::now() + std::time::Duration::from_secs(3);
        }
        std::thread::sleep(std::time::Duration::from_millis(100))
    }
    drop(relay);
    drop(guard);
    ctl.voice.echo_status.store(0, Relaxed);
    drop(input);
    ctl.voice.connected.store(false, Relaxed);
    ctl.voice.test.store(0, Relaxed);
    drop(stream);
    drop(stereo);
    let _ = worker.join();
    Ok(())
}
#[test]
fn sar_layout() {
    assert_eq!(size_of::<Endpoint>(), 268);
    assert!(valid_range(0, 1920, 1800, 2));
    assert!(!valid_range(AREA as usize, 1920, 0, 2));
    assert!(!valid_range(0, 1920, 1920, 2));
    assert!(!valid_range(0, 1920, 0, 0))
}
#[test]
#[ignore]
fn live_outputs() {
    assert!(installed(), "SAR not detected");
    let host = cpal::default_host();
    let devices = super::list_audio_devices();
    for dev in host.output_devices().unwrap() {
        let name = dev.name().unwrap();
        println!(
            "{} {:?} match={} default={}",
            name,
            dev.default_output_config().map(|c| (
                c.channels(),
                c.sample_rate().0,
                c.sample_format()
            )),
            devices.iter().any(|d| d.name == name),
            devices.iter().any(|d| d.name == name && d.is_default)
        );
    }
}
#[test]
#[ignore]
fn live_three() {
    unsafe {
        windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        )
        .unwrap();
    }
    let defaults = super::policy::Defaults::capture().unwrap();
    let name = std::env::var("MIXER_TEST_DEVICE").unwrap();
    let ctl = Arc::new(Controls::default());
    let control = ctl.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || run(name, control, tx));
    if rx.recv_timeout(std::time::Duration::from_secs(12)).is_err() {
        ctl.stop.store(true, Release);
        panic!("host failed {:?}", worker.join())
    }
    std::thread::sleep(std::time::Duration::from_secs(3));
    let devices = super::list_audio_devices();
    for d in &devices {
        if d.name.contains("Clipify") || d.is_default {
            println!("device {} default={}", d.name, d.is_default)
        }
    }
    let policy = super::policy::Policy::open().unwrap();
    assert!(defaults.unchanged(), "Windows changed a default");
    let pid = std::process::id();
    let mut passed = 0;
    for (i, label) in super::NAMES.iter().enumerate() {
        let Some(dev) = cpal::default_host().output_devices().unwrap().find(|d| {
            super::display_name(&d.name().unwrap_or_default()).contains(&format!("Clipify {label}"))
        }) else {
            continue;
        };
        let device = devices
            .iter()
            .find(|d| d.name == dev.name().unwrap())
            .unwrap();
        let dev = super::routing::test_default(&policy, pid, label, &device.id);
        let config = dev.default_output_config().unwrap();
        let mut tick = 0;
        let stream = dev
            .build_output_stream(
                &config.into(),
                move |b: &mut [f32], _| {
                    for f in b.chunks_mut(2) {
                        tick = (tick + 1) % 96;
                        f.fill(if tick < 48 { 0.12 } else { -0.12 });
                    }
                },
                |e| println!("playback error {e}"),
                None,
            )
            .unwrap();
        for peak in &ctl.peak {
            peak.store(0, Relaxed);
        }
        stream.play().unwrap();
        let mut peaks = [0; 3];
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            for k in 0..3 {
                peaks[k] = peaks[k].max(ctl.peak[k].swap(0, Relaxed))
            }
        }
        println!("{label} peaks {peaks:?}");
        if peaks[i] > 0 && peaks.iter().filter(|v| **v > 0).count() == 1 {
            passed += 1
        }
        drop(stream);
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    ctl.stop.store(true, Release);
    worker.join().unwrap().unwrap();
    assert_eq!(passed, 3)
}
#[test]
fn microphone_isolated_from_playback() {
    let mut memory = vec![0u32; (AREA as usize + 65536) / 4];
    let base = memory.as_mut_ptr() as usize;
    let ctl = Arc::new(Controls::default());
    let v = &ctl.voice;
    v.connected.store(true, Relaxed);
    v.samples.lock().extend(vec![0.25; 1920]);
    for i in [0, 3] {
        let reg = AREA as usize / 4 + i * 7;
        memory[reg..reg + 7].copy_from_slice(&[1, 0, 0, i as u32 * 65536, 4096, 0, 2]);
    }
    memory[..1024].fill(0x40004000);
    let mut m = Mixer {
        preview: Default::default(),
        enabled: Arc::new(AtomicBool::new(true)),
        _file: Arc::new(File::open("Cargo.toml").unwrap()),
        base,
        events: Default::default(),
        ctl: ctl.clone(),
        width: 2,
        block: [0.; PERIOD * 8],
        headroom: 1.,
        cursor: 0,
    };
    for k in 0..3 {
        v.mute.store(k == 2, Relaxed);
        m.refill();
        let sample = |i: usize| memory[i * 65536 / 4 + k * PERIOD] as i16;
        assert_eq!(sample(3), if k == 2 { 0 } else { 8191 });
        assert!(m.block.iter().all(|x| *x == 0.));
    }
}
#[test]
#[ignore]
fn capture_mic() {
    let mut streams = Vec::new();
    {
        let name = "Clipify Microphone";
        let dev = cpal::default_host()
            .input_devices()
            .unwrap()
            .find(|d| super::display_name(&d.name().unwrap_or_default()).contains(name))
            .expect("virtual input missing");
        let cfg = dev.default_input_config().unwrap();
        println!("{name} {cfg:?}");
        let stats = Arc::new([AtomicU32::new(0), AtomicU32::new(0)]);
        let c = stats.clone();
        let s = dev
            .build_input_stream(
                &cfg.into(),
                move |data: &[f32], _| {
                    c[0].fetch_add(data.len() as u32, Relaxed);
                    c[1].fetch_max(super::voice::level(data), Relaxed);
                },
                move |e| eprintln!("{e}"),
                None,
            )
            .unwrap();
        s.play().unwrap();
        streams.push((s, stats, name));
    }
    std::thread::sleep(std::time::Duration::from_secs(3));
    for (_, stats, name) in streams {
        println!(
            "{name} samples={} peak={}",
            stats[0].load(Relaxed),
            stats[1].load(Relaxed)
        );
        assert!(stats[0].load(Relaxed) > 48000);
    }
}

// Exercise the running preview. Never change system defaults or write audio to disk.
#[test]
#[ignore]
fn media_window_cycle() {
    use std::{thread::sleep, time::Duration};
    use windows::{
        core::w,
        Win32::{
            Foundation::{LPARAM, WPARAM},
            UI::WindowsAndMessaging::*,
        },
    };
    let output = std::env::var("MIXER_TEST_DEVICE").unwrap();
    let devices = super::list_audio_devices();
    let ids = super::setup::slots(&devices);
    assert_eq!(super::setup::missing(&ids, 4), "");
    let media = devices.iter().find(|d| d.id == ids[2]).unwrap();
    let get = |name: &str| {
        cpal::default_host()
            .output_devices()
            .unwrap()
            .find(|d| d.name().unwrap_or_default() == name)
            .unwrap()
    };
    let speaker = get(&output);
    let channel = get(&media.name);
    println!("Testing {} -> {}", media.name, output);
    let tone = Arc::new(AtomicU32::new(0));
    let mut taps = vec![];
    let mut readings = vec![];
    for d in [&channel, &speaker] {
        let format = d.default_output_config().unwrap();
        assert_eq!((format.sample_rate().0, format.channels()), (48000, 2));
        let stats = Arc::new(AtomicU32::new(0));
        let meter = stats.clone();
        let mut i = 0usize;
        let mut cs = 0.;
        let mut sn = 0.;
        let tap = d
            .build_input_stream(
                &format.into(),
                move |data: &[f32], _| {
                    for f in data.chunks_exact(2) {
                        let angle = std::f32::consts::TAU * 997. * i as f32 / 48000.;
                        cs += angle.cos() * f[0];
                        sn += angle.sin() * f[0];
                        i += 1;
                        if i == 4800 {
                            meter.fetch_max(
                                ((cs * cs + sn * sn).sqrt() / 2400. * 100000.) as u32,
                                Relaxed,
                            );
                            i = 0;
                            cs = 0.;
                            sn = 0.;
                        }
                    }
                },
                |e| println!("loopback error {e}"),
                None,
            )
            .unwrap();
        tap.play().unwrap();
        taps.push(tap);
        readings.push(stats);
    }
    let gain = tone.clone();
    let mut phase = 0f32;
    let stream = channel
        .build_output_stream(
            &channel.default_output_config().unwrap().into(),
            move |b: &mut [f32], _| {
                for f in b.chunks_exact_mut(2) {
                    phase = (phase + 997. / 48000.).fract();
                    f.fill(
                        (phase * std::f32::consts::TAU).sin() * gain.load(Relaxed) as f32 * 0.00001,
                    );
                }
            },
            |e| println!("tone error {e}"),
            None,
        )
        .unwrap();
    stream.play().unwrap();
    unsafe {
        let h = FindWindowW(None, w!("Clipify Mixer · Preview")).unwrap();
        let tray = FindWindowW(w!("STATIC"), w!("Clipify.StreamMix.Tray")).unwrap();
        let restore =
            || PostMessageW(tray, WM_APP + 10, WPARAM(1), LPARAM(WM_LBUTTONUP as isize)).unwrap();
        let mut success = true;
        for state in ["open", "minimized", "hidden", "reopened"] {
            match state {
                "minimized" => {
                    let _ = ShowWindowAsync(h, SW_MINIMIZE);
                }
                "hidden" => {
                    restore();
                    sleep(Duration::from_millis(450));
                    PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
                }
                "reopened" => restore(),
                _ => {}
            }
            sleep(Duration::from_millis(750));
            let visible = IsWindowVisible(h).as_bool();
            let minimized = IsIconic(h).as_bool();
            success &= match state {
                "minimized" => minimized,
                "hidden" => !visible,
                _ => visible && !minimized,
            };
            for m in &readings {
                m.store(0, Relaxed);
            }
            tone.store(1500, Relaxed);
            sleep(Duration::from_millis(if state == "open" {
                1800
            } else {
                800
            }));
            tone.store(0, Relaxed);
            let measured: Vec<_> = readings.iter().map(|m| m.load(Relaxed)).collect();
            println!("{state} visible={visible} minimized={minimized} Media and headset 997Hz levels x100000: {measured:?}");
            success &= measured.iter().all(|n| *n > 25);
        }
        assert!(success, "check states and levels above");
    }
}

#[test]
#[ignore]
fn live_gaming_meter() {
    check_channel_meter(0);
}
#[test]
#[ignore]
fn live_media_meter() {
    check_channel_meter(2);
}
#[test]
#[ignore = "Plays a short quiet test tone on the live Chat device"]
fn live_chat_meter() {
    check_channel_meter(1);
}
#[cfg(test)]
fn check_channel_meter(channel: usize) {
    let devices = super::list_audio_devices();
    let media = &super::setup::slots(&devices)[channel];
    let name = &devices.iter().find(|d| &d.id == media).unwrap().name;
    let device = cpal::default_host()
        .output_devices()
        .unwrap()
        .find(|d| d.name().as_ref().ok() == Some(name))
        .unwrap();
    let cfg: cpal::StreamConfig = device.default_output_config().unwrap().into();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let mut samples = Vec::with_capacity(PERIOD * 2);
    let mut sent = false;
    let tap = device
        .build_input_stream(
            &cfg,
            move |data: &[f32], _| {
                if sent {
                    return;
                }
                for &x in data {
                    samples.push(x);
                    if samples.len() == PERIOD * 2 {
                        let amp = |freq: f32| {
                            let (mut c, mut s) = (0f32, 0f32);
                            for (i, p) in samples.chunks_exact(2).enumerate() {
                                let phase = i as f32 * std::f32::consts::TAU * freq / 48000.;
                                c += phase.cos() * p[0];
                                s += phase.sin() * p[0];
                            }
                            c.hypot(s) * 2. / PERIOD as f32
                        };
                        if amp(1000.) > 0.009 && amp(1000.) > amp(1400.) * 4. {
                            let _ = tx.try_send(std::mem::take(&mut samples));
                            sent = true;
                            return;
                        }
                        samples.clear();
                    }
                }
            },
            |e| println!("{e}"),
            None,
        )
        .unwrap();
    let mut tick = 0;
    let tone = device
        .build_output_stream(
            &cfg,
            move |data: &mut [f32], _| {
                for pair in data.chunks_exact_mut(2) {
                    pair.fill((tick as f32 * std::f32::consts::TAU / 48.).sin() * 0.015);
                    tick = (tick + 1) % 48;
                }
            },
            |e| println!("{e}"),
            None,
        )
        .unwrap();
    tap.play().unwrap();
    tone.play().unwrap();
    let data = rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    drop(tone);
    drop(tap);
    // Replay one observed 5ms block through the same SAR reader and egui fader as the running build.
    let mut memory = vec![0u32; (AREA as usize + 65536) / 4];
    let reg = AREA as usize / 4 + channel * 7;
    memory[reg..reg + 7].copy_from_slice(&[1, 0, 0, 0, 4096, 0, 2]);
    for (dst, pair) in memory.iter_mut().zip(data.chunks_exact(2)) {
        *dst = ((pair[0] * 32767.) as i16 as u16 as u32)
            | (((pair[1] * 32767.) as i16 as u16 as u32) << 16);
    }
    let ctl = Arc::new(Controls::default());
    ctl.gain[channel].store(75, Relaxed);
    let mut m = Mixer {
        preview: Default::default(),
        enabled: Arc::new(AtomicBool::new(true)),
        _file: Arc::new(File::open("Cargo.toml").unwrap()),
        base: memory.as_mut_ptr() as usize,
        events: Default::default(),
        ctl: ctl.clone(),
        width: 2,
        block: [0.; PERIOD * 8],
        headroom: 1.,
        cursor: 0,
    };
    m.refill();
    assert!(m.block.iter().any(|x| x.abs() > 0.005));
    let peak = ctl.peak[channel].swap(0, Relaxed);
    if channel == 2 {
        super::console::verify_media_meter(peak);
    } else {
        assert!(peak > 0);
        assert!(ctl
            .peak
            .iter()
            .enumerate()
            .all(|(i, p)| i == channel || p.load(Relaxed) == 0));
        for (frame, x) in m.block.iter().zip(data.iter()) {
            assert!((*frame - *x * 0.75).abs() < 0.0001);
        }
    }
}

#[test]
#[ignore = "Plays low-level multitone on live headset and Chat, measures loopback levels only"]
fn live_fidelity() {
    const HZ: [usize; 8] = [170, 370, 970, 2110, 4090, 7390, 11930, 15970];
    const N: usize = 4800;
    let devices = super::list_audio_devices();
    let ids = super::setup::slots(&devices);
    let chat = devices.iter().find(|d| d.id == ids[1]).unwrap();
    let get = |name: &str| {
        cpal::default_host()
            .output_devices()
            .unwrap()
            .find(|d| d.name().unwrap_or_default() == name)
            .unwrap()
    };
    let phones = get(&std::env::var("MIXER_TEST_DEVICE").unwrap());
    let channel = get(&chat.name);
    let cfg = |d: &cpal::Device| {
        let c = d.default_output_config().unwrap();
        println!(
            "{} {:?} {} Hz {}ch",
            d.name().unwrap(),
            c.sample_format(),
            c.sample_rate().0,
            c.channels()
        );
        assert_eq!((c.sample_rate().0, c.channels()), (48000, 2));
        c.config()
    };
    let output = cfg(&phones);
    let table: Vec<_> = (0..N)
        .map(|i| HZ.map(|f| (std::f64::consts::TAU * (f * i) as f64 / N as f64).sin_cos()))
        .collect();
    let wave: Vec<_> = table
        .iter()
        .map(|row| row.iter().map(|x| x.0).sum::<f64>() as f32 * 0.004)
        .collect();
    let measure = |d: &cpal::Device| {
        let (tx, rx) = std::sync::mpsc::sync_channel(32);
        let mut power = [(0f64, 0f64); 8];
        let mut index = 0;
        let refs = table.clone();
        let tap = phones
            .build_input_stream(
                &output,
                move |data: &[f32], _| {
                    for pair in data.chunks_exact(2) {
                        for (p, r) in power.iter_mut().zip(refs[index]) {
                            p.0 += pair[0] as f64 * r.0;
                            p.1 += pair[0] as f64 * r.1;
                        }
                        index += 1;
                        if index == N {
                            let _ = tx.try_send(power.map(|(x, y)| x.hypot(y) * 2. / N as f64));
                            power.fill((0., 0.));
                            index = 0;
                        }
                    }
                },
                |e| println!("{e}"),
                None,
            )
            .unwrap();
        let samples = wave.clone();
        let mut i = 0;
        let play = d
            .build_output_stream(
                &cfg(d),
                move |data: &mut [f32], _| {
                    for frame in data.chunks_exact_mut(2) {
                        frame.fill(samples[i]);
                        i = (i + 1) % N;
                    }
                },
                |e| println!("{e}"),
                None,
            )
            .unwrap();
        tap.play().unwrap();
        play.play().unwrap();
        let rows: Vec<_> = (0..18)
            .map(|_| rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap())
            .skip(4)
            .collect();
        drop(play);
        drop(tap);
        let levels: [f64; 8] = std::array::from_fn(|k| {
            let mut v: Vec<_> = rows.iter().map(|r| r[k]).collect();
            v.sort_by(f64::total_cmp);
            v[7]
        });
        println!("Median amplitudes {levels:.6?}");
        levels
    };
    let a = measure(&phones);
    let b = measure(&channel);
    let delta: [f64; 8] = std::array::from_fn(|k| 20. * (b[k] / a[k]).log10());
    println!("Hz {HZ:?} Chat minus direct dB {delta:.3?}");
    assert!(a.iter().chain(&b).all(|x| *x > 0.0001));
    assert!(delta.iter().all(|d| (d - delta[2]).abs() < 0.5));
}

#[test]
#[ignore = "Requires exclusive SAR host ownership"]
fn live_layouts() {
    use super::layout::Layout;
    use std::{thread::sleep, time::Duration};
    assert!(std::env::var("CLIPIFY_TEST_LAYOUTS").is_ok());
    let name = std::env::var("MIXER_TEST_DEVICE").unwrap();
    let mutex: Vec<u16> = "Local\\ClipifyMixerPreview\0".encode_utf16().collect();
    let handle = unsafe { CreateMutexW(null(), 0, mutex.as_ptr()) };
    assert!(!handle.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS);
    let _hold = unsafe { OwnedHandle::from_raw_handle(handle) };
    for mode in [Layout::Surround51, Layout::Surround71] {
        if std::env::var("CLIPIFY_TEST_LAYOUTS").as_deref() == Ok("8") && mode == Layout::Surround51
        {
            continue;
        }
        let width = mode.width(2);
        let ctl = Arc::new(Controls::default());
        ctl.voice.settings.lock().layout = mode;
        ctl.voice.settings.lock().echo_guard = false;
        for g in &ctl.gain {
            g.store(100, Relaxed);
        }
        let c = ctl.clone();
        let out = name.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || run(out, c, tx));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rx.recv_timeout(Duration::from_secs(18)).unwrap();
            sleep(Duration::from_secs(3));
            super::policy::upgrade_names().unwrap();
            sleep(Duration::from_secs(1));
            let devices = super::list_audio_devices();
            let ids = super::setup::slots(&devices);
            for d in &devices {
                if let Some(i) = super::policy::mixer_slot(d) {
                    println!("Slot {i}: {} {}", d.name, d.id);
                }
            }
            for (i, id) in ids[..3].iter().enumerate() {
                let d = devices.iter().find(|d| d.id == *id).unwrap();
                assert_eq!(
                    devices
                        .iter()
                        .filter(|v| v.kind == "render" && v.name == d.name)
                        .count(),
                    1
                );
                let dev = cpal::default_host()
                    .output_devices()
                    .unwrap()
                    .find(|v| v.name().ok().as_ref() == Some(&d.name))
                    .unwrap();
                let config = dev.default_output_config().unwrap();
                println!(
                    "{}: {} ch, {} Hz",
                    d.name,
                    config.channels(),
                    config.sample_rate().0
                );
                assert_eq!(config.channels() as usize, width);
                let mut tick = 0;
                let stream = dev
                    .build_output_stream(
                        &config.into(),
                        move |data: &mut [f32], _| {
                            for frame in data.chunks_exact_mut(width) {
                                frame.fill(0.);
                                frame[width - 1] =
                                    (tick as f32 * std::f32::consts::TAU / 48.).sin() * 0.008;
                                tick = (tick + 1) % 48;
                            }
                        },
                        |e| println!("{e}"),
                        None,
                    )
                    .unwrap();
                ctl.peak[i].store(0, Relaxed);
                stream.play().unwrap();
                sleep(Duration::from_millis(450));
                let peak = ctl.peak[i].load(Relaxed);
                println!("last channel meter {peak}");
                assert!(peak > 40);
            }
        }));
        ctl.stop.store(true, Release);
        worker.join().unwrap().unwrap();
        result.unwrap();
        sleep(Duration::from_millis(1200));
    }
}
