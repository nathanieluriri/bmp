//! Capture what every other program plays, before it reaches any output.
//!
//! The loopback of an output can come from its driver, and some drivers mute that
//! copy together with the speakers. Windows 10 2004 and later can also hand out the
//! mix of a set of processes. That never passes through the driver, so the output
//! can be muted without silencing it. BMP asks for everything but itself.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::core::{implement, Interface, PROPVARIANT};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use crate::loopback::OnPcm;

const RATE: u32 = bmp_common::STANDARD_SAMPLE_RATE;
const CHANNELS: u16 = 2;
const FRAME: u16 = CHANNELS * 4;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const VT_BLOB: u16 = 65;
/// In units of 100 ns.
const BUFFER: i64 = 1_000_000;
const ANSWER: Duration = Duration::from_secs(1);

/// A running capture. Dropping it stops the capture.
pub struct ProcessTap {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ProcessTap {
    /// `broken` is set when the capture ends by itself.
    pub fn start(on_pcm: Arc<Mutex<OnPcm>>, broken: Arc<AtomicBool>) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready, answer) = mpsc::channel();
        let halt = stop.clone();
        let thread = std::thread::Builder::new()
            .name("bmp-process-tap".into())
            .spawn(move || {
                // SAFETY: COM is initialised on this thread for as long as its objects
                // live, and every one of them stays on this thread.
                unsafe {
                    let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                    match Client::open() {
                        Ok(client) => {
                            let _ = ready.send(Ok(()));
                            if let Err(e) = client.pump(&halt, &on_pcm) {
                                log::warn!("bmp: process capture: {e}");
                                broken.store(true, Ordering::Relaxed);
                            }
                        }
                        Err(e) => {
                            let _ = ready.send(Err(e.to_string()));
                        }
                    }
                    if com {
                        CoUninitialize();
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let tap = Self {
            stop,
            thread: Some(thread),
        };
        answer
            .recv_timeout(ANSWER * 2)
            .unwrap_or_else(|_| Err("Windows did not answer".into()))?;
        Ok(tap)
    }
}

impl Drop for ProcessTap {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done {
    fn ActivateCompleted(
        &self,
        _: Option<&IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// A PROPVARIANT that holds a VT_BLOB, which the safe type cannot express.
#[repr(C)]
struct Blob {
    vt: u16,
    reserved: [u16; 3],
    size: u32,
    data: *const AUDIOCLIENT_ACTIVATION_PARAMS,
}

struct Client {
    audio: IAudioClient,
    capture: IAudioCaptureClient,
    filled: HANDLE,
}

impl Client {
    unsafe fn open() -> windows::core::Result<Self> {
        let params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: std::process::id(),
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        let blob = Blob {
            vt: VT_BLOB,
            reserved: [0; 3],
            size: std::mem::size_of_val(&params) as u32,
            data: &params,
        };
        const _: () = assert!(std::mem::size_of::<Blob>() == std::mem::size_of::<PROPVARIANT>());
        let (done, answer) = mpsc::channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Done(done).into();
        let asked = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(std::ptr::from_ref(&blob).cast()),
            &handler,
        )?;
        let timeout = || windows::core::Error::from(windows::Win32::Foundation::E_FAIL);
        answer.recv_timeout(ANSWER).map_err(|_| timeout())?;
        let (mut result, mut found) = (windows::core::HRESULT(0), None);
        asked.GetActivateResult(&mut result, &mut found)?;
        result.ok()?;
        let audio: IAudioClient = found.ok_or_else(timeout)?.cast()?;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
            nChannels: CHANNELS,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * FRAME as u32,
            nBlockAlign: FRAME,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        audio.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            BUFFER,
            0,
            &format,
            None,
        )?;
        let capture = audio.GetService()?;
        let filled = CreateEventW(None, false, false, None)?;
        let client = Self {
            audio,
            capture,
            filled,
        };
        client.audio.SetEventHandle(filled)?;
        client.audio.Start()?;
        Ok(client)
    }

    unsafe fn pump(&self, stop: &AtomicBool, on_pcm: &Mutex<OnPcm>) -> windows::core::Result<()> {
        let mut pcm = Vec::new();
        while !stop.load(Ordering::Relaxed) {
            if WaitForSingleObject(self.filled, 50) != WAIT_OBJECT_0 {
                continue;
            }
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let samples = frames as usize * CHANNELS as usize;
                pcm.clear();
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    pcm.resize(samples, 0.0);
                } else {
                    // SAFETY: Windows filled this many frames in the format asked for.
                    pcm.extend_from_slice(std::slice::from_raw_parts(data.cast::<f32>(), samples));
                }
                self.capture.ReleaseBuffer(frames)?;
                if let Ok(mut f) = on_pcm.lock() {
                    f(&pcm);
                }
            }
        }
        Ok(())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: both are owned by this and used by nobody else.
        unsafe {
            let _ = self.audio.Stop();
            let _ = CloseHandle(self.filled);
        }
    }
}
