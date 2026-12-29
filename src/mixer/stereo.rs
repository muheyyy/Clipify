//! Request stereo in shared mode. The Windows audio engine handles the
//! endpoint's channel matrix without changing the user's speaker settings.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering::*},
        mpsc, Arc,
    },
    thread,
    time::Duration,
};
use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{Media::Audio::*, System::Com::*},
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

pub(super) struct Stream(Arc<AtomicBool>, Option<thread::JoinHandle<()>>);
impl Drop for Stream {
    fn drop(&mut self) {
        self.0.store(true, Release);
        if let Some(h) = self.1.take() {
            let _ = h.join();
        }
    }
}
pub(super) fn open(
    id: String,
    mut render: impl FnMut(&mut [f32]) + Send + 'static,
    failed: impl FnOnce(String) + Send + 'static,
) -> Result<Stream, String> {
    let quit = Arc::new(AtomicBool::new(false));
    let stop = quit.clone();
    let (tx, rx) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("Clipify stereo".into())
        .spawn(move || {
            let mut started = false;
            let result = unsafe {
                let init = CoInitializeEx(None, COINIT_MULTITHREADED).ok();
                let ready = init.is_ok();
                let result = (|| -> windows::core::Result<()> {
                    init?;
                    let e: IMMDeviceEnumerator =
                        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                    let id = HSTRING::from(id);
                    let device = e.GetDevice(PCWSTR(id.as_ptr()))?;
                    let raw = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
                    if raw.is_null() {
                        return Err(windows::core::Error::from_win32());
                    }
                    let event = OwnedHandle::from_raw_handle(raw);
                    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                    let fmt = WAVEFORMATEX {
                        wFormatTag: 3,
                        nChannels: 2,
                        nSamplesPerSec: 48000,
                        nAvgBytesPerSec: 384000,
                        nBlockAlign: 8,
                        wBitsPerSample: 32,
                        cbSize: 0,
                    };
                    client.Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                        300000,
                        0,
                        &fmt,
                        None,
                    )?;
                    client.SetEventHandle(windows::Win32::Foundation::HANDLE(
                        event.as_raw_handle(),
                    ))?;
                    let output: IAudioRenderClient = client.GetService()?;
                    let size = client.GetBufferSize()?;
                    if size == 0 {
                        return Err(windows::core::Error::new(
                            windows::core::HRESULT(-1),
                            "Empty stereo buffer",
                        ));
                    }
                    let _ = output.GetBuffer(size)?;
                    output.ReleaseBuffer(size, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
                    client.Start()?;
                    while !stop.load(Acquire) {
                        if WaitForSingleObject(event.as_raw_handle(), 1500) != 0 {
                            return Err(windows::core::Error::new(
                                windows::core::HRESULT(-1),
                                "Stereo callback timeout",
                            ));
                        }
                        let n = size.saturating_sub(client.GetCurrentPadding()?);
                        if n == 0 {
                            continue;
                        }
                        let buf = output.GetBuffer(n)?;
                        // WASAPI owns n interleaved stereo frames until ReleaseBuffer.
                        // Initialize the writable region before borrowing it as f32.
                        std::ptr::write_bytes(buf, 0, n as usize * 8);
                        render(std::slice::from_raw_parts_mut(
                            buf.cast::<f32>(),
                            n as usize * 2,
                        ));
                        output.ReleaseBuffer(n, 0)?;
                        if !started {
                            started = true;
                            let _ = tx.send(Ok(()));
                        }
                    }
                    let _ = client.Stop();
                    Ok(())
                })();
                if ready {
                    CoUninitialize();
                }
                result
            };
            if let Err(e) = result {
                if !started {
                    let _ = tx.send(Err(e.to_string()));
                } else if !stop.load(Acquire) {
                    failed(e.to_string());
                }
            }
        })
        .map_err(|e| e.to_string())?;
    let stream = Stream(quit, Some(handle));
    rx.recv_timeout(Duration::from_secs(4))
        .map_err(|_| "Stereo stream did not start")??;
    Ok(stream)
}
#[test]
#[ignore = "Live silent stereo negotiation on selected output"]
fn live_shared_stereo() {
    let name = std::env::var("MIXER_TEST_DEVICE").unwrap();
    let id = super::list_audio_devices()
        .into_iter()
        .find(|d| d.kind == "render" && d.name == name)
        .unwrap()
        .id;
    let (tx, rx) = mpsc::channel();
    let stream = open(
        id,
        move |data| {
            data.fill(0.);
            let _ = tx.send(data.len());
        },
        |e| panic!("{e}"),
    )
    .unwrap();
    for _ in 0..10 {
        assert!(rx.recv_timeout(Duration::from_secs(1)).unwrap() > 0);
    }
    drop(stream);
}
