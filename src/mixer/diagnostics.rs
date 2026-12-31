use super::*;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::fmt::Write as _;
use windows::{
    core::{Interface, HSTRING, PCWSTR},
    Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        System::Com::*,
    },
};

static EVENTS: std::sync::Mutex<std::collections::VecDeque<String>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
pub(super) fn event(message: String) {
    if let Ok(mut log) = EVENTS.lock() {
        if log.len() == 48 {
            log.pop_front();
        }
        log.push_back(format!(
            "{} {}",
            chrono::Local::now().format("%H:%M:%S%.3f"),
            message
        ));
    }
}
#[derive(Default)]
pub(super) struct Reports {
    running: Option<Receiver<Result<PathBuf, String>>>,
    saved: Option<PathBuf>,
    error: String,
}
impl Preview {
    pub(super) fn audio_reports(&mut self, ui: &mut Ui) {
        let mut start = None;
        let reports = &mut self.reports;
        if let Some(rx) = &reports.running {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                result => {
                    reports.running = None;
                    match result.unwrap_or_else(|_| {
                        Err("Audio check stopped. Try Save audio report.".into())
                    }) {
                        Ok(path) => {
                            reports.saved = Some(path);
                            open(&home().join("Diagnostics"));
                        }
                        Err(e) => reports.error = e,
                    }
                }
            }
        }
        ui.horizontal_wrapped(|ui|{
            if reports.running.is_some(){
                ui.spinner();ui.label("Checking audio… Keep the headset connected.");
            } else {
                if ui.button("Save audio report").on_hover_text("Save a local text file with device names, playback formats, levels and Discord routing. No audio or messages.").clicked(){start=Some(false);}
                if ui.add_enabled(self.ready && !self.muted[1] && self.volumes[1]>0,Button::new("Test Chat & save")).on_hover_text("Plays two quiet tones, direct then through Chat. Measures headset loopback levels only. Keep other audio quiet.").on_disabled_hover_text("Connect the headset and unmute Chat first.").clicked(){start=Some(true);}
                if let Some(p)=&reports.saved{
                    ui.label("Saved");
                    if ui.link(p.file_name().unwrap().to_string_lossy()).on_hover_text(p.display().to_string()).clicked(){open(p.parent().unwrap());}
                }else{note(ui,"Test plays two tones. Only a local text report is saved.");}
            }
        });
        if !reports.error.is_empty() {
            ui.colored_label(rgb(ORANGE), &reports.error);
        }
        if let Some(test) = start {
            let info = Info {
                output: self.output.clone(),
                channel_mode: format!(
                    "{} | virtual playback channels: {}",
                    self.processing.layout.label(),
                    self.host
                        .as_ref()
                        .map(|(c, ..)| c.width.load(Relaxed))
                        .unwrap_or_default()
                ),
                mode: self
                    .host
                    .as_ref()
                    .map(|(c, ..)| {
                        if c.stereo.load(Relaxed) {
                            "Windows shared stereo (48 kHz)"
                        } else {
                            match c.channels.load(Relaxed) {
                                0 => "Starting",
                                1 => "Mono",
                                2 => "Stereo",
                                _ => "Multichannel output",
                            }
                        }
                    })
                    .unwrap_or("Disconnected"),
                volumes: self.volumes,
                muted: self.muted,
                active: self.plan.active,
                ready: self.ready,
                guard: self.processing.echo_guard,
                guard_status: self.voice.echo_status.load(Relaxed),
                video: self.processing.discord_video,
                relay: self.snapshot.routed_video_pid != 0,
            };
            let (tx, rx) = channel();
            reports.running = Some(rx);
            reports.error.clear();
            reports.saved = None;
            thread::spawn(move || {
                let _ = tx.send(
                    save(&home().join("Diagnostics"), &collect(&info, test))
                        .map_err(|e| format!("Could not save report: {e}")),
                );
            });
        }
    }
}

fn save(dir: &std::path::Path, report: &str) -> std::io::Result<PathBuf> {
    use std::io::Write;
    fs::create_dir_all(dir)?;
    let path = dir.join(format!(
        "Clipify-Audio-{}.txt",
        chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")
    ));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)?;
    file.write_all(report.as_bytes())?;
    file.flush()?;
    Ok(path)
}
#[derive(Default)]
struct Info {
    channel_mode: String,
    mode: &'static str,
    output: String,
    volumes: [u32; 3],
    muted: [bool; 3],
    active: bool,
    ready: bool,
    guard: bool,
    guard_status: u32,
    video: bool,
    relay: bool,
}

fn inspect(
    dev: &AudioDevice,
    enumerator: &IMMDeviceEnumerator,
    s: &mut String,
) -> windows::core::Result<()> {
    unsafe {
        let id = HSTRING::from(&dev.id);
        let ep = enumerator.GetDevice(PCWSTR(id.as_ptr()))?;
        let audio: IAudioClient = ep.Activate(CLSCTX_ALL, None)?;
        if let Ok(fmt) = audio.GetMixFormat() {
            if !fmt.is_null() {
                if (*fmt).wFormatTag == 0xfffe && (*fmt).cbSize >= 22 {
                    let mask = (*(fmt as *const WAVEFORMATEXTENSIBLE)).dwChannelMask;
                    let _ = writeln!(s, "  Windows channel mask 0x{mask:X}");
                }
                CoTaskMemFree(Some(fmt.cast()));
            }
        }
        if let Ok(v) = ep.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
            let _ = writeln!(
                s,
                "  Windows level {:.1}% | mute {}",
                100. * v.GetMasterVolumeLevelScalar()?,
                v.GetMute()?.as_bool()
            );
        }
        let effects = ep
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&PKEY_AudioEndpoint_Disable_SysFx))
            .ok()
            .and_then(|x| u32::try_from(&x).ok());
        let _ = writeln!(
            s,
            "  Windows system effects: {}",
            match effects {
                Some(1) => "disabled",
                Some(0) => "allowed",
                _ => "unknown",
            }
        );
        let mgr = echo::manager(enumerator, &dev.id)?;
        let mut count = 0;
        for (pid, session) in echo::sessions(&mgr)? {
            let label = if pid == std::process::id() {
                "Mixer"
            } else if let Some(c) = echo::client(pid) {
                c.name
            } else {
                continue;
            };
            count += 1;
            if let Ok(v) = session.cast::<ISimpleAudioVolume>() {
                let _ = writeln!(
                    s,
                    "  Active {label} (PID {pid}): {:.1}% | mute {}",
                    100. * v.GetMasterVolume()?,
                    v.GetMute()?.as_bool()
                );
            }
        }
        if count == 0 {
            s.push_str("  No active Discord or Mixer session\n");
        }
        Ok(())
    }
}
fn collect(info: &Info, test: bool) -> String {
    let mut s=format!("Clipify {} | Audio diagnostics | {}\nHost ready {} | routing {} | Echo Guard {} (status {}, 0 standby, 1 active, 2 error) | Video {} | relay assigned {}\nOutput: {}\n",env!("CARGO_PKG_VERSION"),chrono::Local::now(),info.ready,info.active,info.guard,info.guard_status,info.video,info.relay,info.output);
    let _ = writeln!(s, "Playback path: {} | {}", info.mode, info.channel_mode);
    for (i, label) in NAMES.iter().enumerate() {
        let _ = writeln!(s, "{label}: {}% | mute {}", info.volumes[i], info.muted[i]);
    }
    let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    {
        let enumerator: windows::core::Result<IMMDeviceEnumerator> =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
        let devices = list_audio_devices();
        for line in super::detector::running_clients() { let _ = writeln!(s, "{line}"); }
        let slots = setup::slots(&devices);
        let _ = writeln!(
            s,
            "Missing mixer devices: {} (blank means none)",
            setup::missing(&slots, 4)
        );
        let outputs = cpal::default_host()
            .output_devices()
            .map(|d| d.collect::<Vec<_>>())
            .unwrap_or_default();
        let find = |name: &str| {
            let mut it = outputs
                .iter()
                .filter(|d| d.name().ok().as_deref() == Some(name));
            let d = it.next()?;
            it.next().is_none().then_some(d)
        };
        let mut chat = None;
        for d in devices.iter().filter(|d| d.kind == "render") {
            let slot = policy::mixer_slot(d);
            if slot == Some(1) {
                chat = find(&d.name);
            }
            if slot.is_none() && d.name != info.output && !d.is_default {
                continue;
            }
            let _ = writeln!(
                s,
                "\n{} | default {} | selected {}",
                d.name,
                d.is_default,
                d.name == info.output
            );
            match find(&d.name).and_then(|v| v.default_output_config().ok()) {
                Some(c) => {
                    let _ = writeln!(
                        s,
                        "  {} Hz | {} channels | {:?}",
                        c.sample_rate().0,
                        c.channels(),
                        c.sample_format()
                    );
                }
                None => s.push_str("  Format unknown or duplicate name\n"),
            }
            if let Err(e) = enumerator
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|e| inspect(d, e, &mut s))
            {
                let _ = writeln!(s, "  Windows session check failed: {e}");
            }
        }
        if test {
            s.push_str("\nHeadset loopback | quiet reference tones | front channels\n");
            let result = match (find(&info.output), chat) {
                (Some(phones), Some(chat)) if !info.output.to_lowercase().contains("clipify") => {
                    compare(phones, chat, info.volumes[1], &mut s)
                }
                _ => Err("Selected headset or Chat unavailable or ambiguous".into()),
            };
            if let Err(e) = result {
                let _ = writeln!(s, "Test incomplete: {e}");
            }
        } else {
            s.push_str("\nSnapshot only. No test tones played.\n");
        }
    }
    s.push_str("\nRecent Mixer device events (current run)\n");
    if let Ok(log) = EVENTS.lock() {
        for item in log.iter() {
            let _ = writeln!(s, "{item}");
        }
    }
    if initialized {
        unsafe { CoUninitialize() }
    }
    s
}
const HZ: [usize; 8] = [170, 370, 1000, 2110, 4090, 7390, 11930, 15970];
fn measure(phones: &cpal::Device, source: &cpal::Device) -> Result<[[f64; 8]; 2], String> {
    let err = |e: cpal::DefaultStreamConfigError| e.to_string();
    let input = phones.default_output_config().map_err(err)?;
    let output = source.default_output_config().map_err(err)?;
    for cfg in [&input, &output] {
        if cfg.sample_format() != cpal::SampleFormat::F32
            || cfg.channels() == 0
            || !(8000..=192000).contains(&cfg.sample_rate().0)
        {
            return Err("Comparison needs floating-point Windows shared audio. Device details included above.".into());
        }
    }
    let n = input.sample_rate().0 as usize / 10;
    let m = output.sample_rate().0 as usize / 10;
    let limit = n.min(m) * 5;
    let refs: Vec<_> = (0..n)
        .map(|i| HZ.map(|f| (std::f64::consts::TAU * (f * i) as f64 / n as f64).sin_cos()))
        .collect();
    let wave: Vec<_> = (0..m)
        .map(|i| {
            HZ.iter()
                .filter(|f| **f < limit)
                .map(|f| (std::f64::consts::TAU * (f * i) as f64 / m as f64).sin())
                .sum::<f64>() as f32
                * 0.004
        })
        .collect();
    let (tx, rx) = std::sync::mpsc::sync_channel(24);
    let mut power = [[(0f64, 0f64); 8]; 2];
    let mut index = 0;
    let channels = input.channels() as usize;
    let tap = phones
        .build_input_stream(
            &input.config(),
            move |data: &[f32], _| {
                for frame in data.chunks_exact(channels) {
                    for (acc, &sample) in power.iter_mut().zip(frame.iter()) {
                        for (p, r) in acc.iter_mut().zip(refs[index]) {
                            p.0 += sample as f64 * r.0;
                            p.1 += sample as f64 * r.1;
                        }
                    }
                    index += 1;
                    if index == n {
                        let _ = tx.try_send(
                            power.map(|side| side.map(|(x, y)| x.hypot(y) * 2. / n as f64)),
                        );
                        power.fill([(0., 0.); 8]);
                        index = 0;
                    }
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| format!("Loopback: {e}"))?;
    let channels = output.channels() as usize;
    let mut i = 0;
    let play = source
        .build_output_stream(
            &output.config(),
            move |data: &mut [f32], _| {
                for frame in data.chunks_exact_mut(channels) {
                    frame.fill(0.);
                    if i < 20 * m {
                        frame[..channels.min(2)].fill(wave[i % m]);
                        i += 1;
                    }
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| format!("Playback: {e}"))?;
    tap.play().map_err(|e| e.to_string())?;
    play.play().map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(4);
    for j in 0..18 {
        let row = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| "No stable headset loopback signal")?;
        if j >= 4 {
            rows.push(row);
        }
    }
    drop(play);
    drop(tap);
    Ok(std::array::from_fn(|side| {
        std::array::from_fn(|k| {
            let mut v: Vec<_> = rows.iter().map(|r| r[side][k]).collect();
            v.sort_by(f64::total_cmp);
            v[7]
        })
    }))
}
fn compare(
    phones: &cpal::Device,
    chat: &cpal::Device,
    gain: u32,
    s: &mut String,
) -> Result<(), String> {
    let a = measure(phones, phones)?;
    let b = measure(phones, chat)?;
    let nyquist = phones
        .default_output_config()
        .map_err(|e| e.to_string())?
        .sample_rate()
        .0
        / 2;
    let _ = writeln!(
        s,
        "Chat fader {}% | Other playback can affect these results.",
        gain
    );
    for side in 0..2 {
        let a = a[side];
        let b = b[side];
        let reference = delta(a[2], b[2]);
        let _=writeln!(s,"{}: Hz | direct peak dBFS | Chat peak dBFS | delta dB | corrected for fader dB | relative to 1 kHz dB",["Left","Right"][side]);
        for (i, hz) in HZ.iter().enumerate() {
            if *hz >= nyquist as usize || gain == 0 {
                let _ = writeln!(s, "{hz} | unavailable");
                continue;
            }
            if let Some(d) = delta(a[i], b[i]) {
                let normalized = reference
                    .map(|r| format!("{:.2}", d - r))
                    .unwrap_or_else(|| "unknown".into());
                let _ = writeln!(
                    s,
                    "{hz} | {:.2} | {:.2} | {d:.2} | {:.2} | {normalized}",
                    20. * a[i].log10(),
                    20. * b[i].log10(),
                    d - 20. * (gain as f64 / 100.).log10()
                );
            } else {
                let _ = writeln!(
                    s,
                    "{hz} | insufficient signal (direct {:.6}, Chat {:.6})",
                    a[i], b[i]
                );
            }
        }
    }
    Ok(())
}
#[test]
fn report_round_trip() {
    let dir = std::env::temp_dir().join("Clipify-report-test");
    let file = save(&dir, "Clipify ⭐ Chat").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "Clipify ⭐ Chat");
    fs::remove_file(file).unwrap();
}
#[test]
#[ignore = "Live headset test, plays two quiet tones"]
fn report_live() {
    let info = Info {
        output: std::env::var("MIXER_TEST_DEVICE").unwrap(),
        volumes: [75, 76, 75],
        ..Default::default()
    };
    let s = collect(&info, true);
    println!("{s}");
    assert!(s.contains("15970 |") && !s.contains("incomplete"));
}

fn delta(a: f64, b: f64) -> Option<f64> {
    (a.is_finite() && b.is_finite() && a >= 0.00005 && b >= 0.00005).then(|| 20. * (b / a).log10())
}
#[test]
fn separates_gain_from_tone_loss() {
    let reference = delta(0.004, 0.003).unwrap();
    assert!((reference + 2.499).abs() < 0.001);
    assert!((delta(0.002, 0.00075).unwrap() - reference + 6.021).abs() < 0.001);
    assert!(delta(0., 0.002).is_none());
}
