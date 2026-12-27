//! Capture what this computer is playing, for a PC that acts as a source.
//!
//! WASAPI hands out the mix of an output endpoint when an *input* stream is opened
//! on it. It is shared mode like everything else here, so nothing the user hears
//! changes. No data arrives while nothing plays.

use bmp_common::BmpResult;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Receives interleaved 48 kHz stereo. Runs on the OS capture thread.
pub type OnPcm = Box<dyn FnMut(&[f32]) + Send>;

/// A running capture. Dropping it stops the capture.
pub struct Loopback {
    stop: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl Loopback {
    /// `idle` runs every 20 ms on the control thread, whether or not audio flows.
    pub fn start(on_pcm: OnPcm, idle: impl FnMut() + Send + 'static) -> BmpResult<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let error = Arc::new(Mutex::new(None));
        let (s, e) = (stop.clone(), error.clone());
        let thread = std::thread::Builder::new()
            .name("bmp-loopback".into())
            .spawn(move || run(on_pcm, idle, &s, &e))?;
        Ok(Self {
            stop,
            error,
            thread: Some(thread),
        })
    }

    /// Why nothing is being captured, if that is the case.
    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|e| e.clone())
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

const POLL: std::time::Duration = std::time::Duration::from_millis(20);

#[cfg(not(feature = "device"))]
fn run(_: OnPcm, _: impl FnMut(), _: &AtomicBool, error: &Mutex<Option<String>>) {
    let _ = POLL;
    if let Ok(mut e) = error.lock() {
        *e = Some("this build cannot capture audio".into());
    }
}

#[cfg(feature = "device")]
fn run(on_pcm: OnPcm, mut idle: impl FnMut(), stop: &AtomicBool, error: &Mutex<Option<String>>) {
    use cpal::traits::StreamTrait;
    let on_pcm = Arc::new(Mutex::new(on_pcm));
    let watch = crate::devices::DefaultWatch::spawn();
    while !stop.load(Ordering::Relaxed) {
        let broken = Arc::new(AtomicBool::new(false));
        let opened = open(on_pcm.clone(), broken.clone());
        if let Ok(mut e) = error.lock() {
            *e = opened.as_ref().err().cloned();
        }
        let name = opened.as_ref().map(|o| o.1.clone()).unwrap_or_default();
        let retry = std::time::Instant::now();
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(POLL);
            idle();
            let moved = watch.current().is_some_and(|n| n != name);
            let give_up = match &opened {
                Ok(_) => broken.load(Ordering::Relaxed) || moved,
                Err(_) => retry.elapsed().as_secs() >= 2,
            };
            if give_up {
                break;
            }
        }
        if let Ok((stream, _)) = opened {
            let _ = stream.pause();
        }
    }
}

#[cfg(feature = "device")]
fn open(
    on_pcm: Arc<Mutex<OnPcm>>,
    broken: Arc<AtomicBool>,
) -> Result<(cpal::Stream, String), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("this computer has no audio output to capture")?;
    let name = device.name().unwrap_or_default();
    let cfg = device.default_output_config().map_err(|e| e.to_string())?;
    let channels = cfg.channels() as usize;
    let mut shape = Shape::new(cfg.sample_rate().0, channels);
    let mut deliver = move |data: &[f32]| {
        let pcm = shape.convert(data);
        if let Ok(mut f) = on_pcm.lock() {
            f(&pcm);
        }
    };
    let on_error = move |e: cpal::StreamError| {
        log::warn!("bmp: loopback capture: {e}");
        broken.store(true, Ordering::Relaxed);
    };
    let format = cfg.sample_format();
    let cfg: cpal::StreamConfig = cfg.into();
    let stream = match format {
        cpal::SampleFormat::I16 => device.build_input_stream(
            &cfg,
            move |d: &[i16], _: &_| deliver(&bmp_common::s16_to_f32(d)),
            on_error,
            None,
        ),
        _ => device.build_input_stream(&cfg, move |d: &[f32], _: &_| deliver(d), on_error, None),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, name))
}

/// Any device layout to canonical stereo.
#[cfg_attr(not(feature = "device"), allow(dead_code))]
struct Shape {
    channels: usize,
    resampler: crate::resample::Resampler,
}

#[cfg_attr(not(feature = "device"), allow(dead_code))]
impl Shape {
    fn new(rate: u32, channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            resampler: crate::resample::Resampler::new(rate, bmp_common::STANDARD_SAMPLE_RATE),
        }
    }

    fn convert(&mut self, data: &[f32]) -> Vec<f32> {
        // ITU downmix weight for the centre and the surrounds.
        const SIDE: f32 = 0.707;
        let stereo: Vec<f32> = match self.channels {
            1 => data.iter().flat_map(|&s| [s, s]).collect(),
            2 => data.to_vec(),
            n if n >= 6 => data
                .chunks_exact(n)
                .flat_map(|f| {
                    let c = f[2] * SIDE;
                    [f[0] + c + f[4] * SIDE, f[1] + c + f[5] * SIDE]
                })
                .collect(),
            n => data.chunks_exact(n).flat_map(|f| [f[0], f[1]]).collect(),
        };
        self.resampler.process(&stereo, 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layout_becomes_stereo() {
        assert_eq!(Shape::new(48_000, 1).convert(&[0.5, 0.25]), [0.5, 0.5, 0.25, 0.25]);
        assert_eq!(Shape::new(48_000, 2).convert(&[0.5, 0.25]), [0.5, 0.25]);
        let surround = Shape::new(48_000, 6).convert(&[0.1, 0.2, 1.0, 9.0, 0.0, 0.0]);
        assert!((surround[0] - 0.807).abs() < 1e-6, "{surround:?}");
        assert!((surround[1] - 0.907).abs() < 1e-6);
    }

    #[test]
    fn another_rate_is_converted() {
        let mut s = Shape::new(44_100, 2);
        let n: usize = (0..100).map(|_| s.convert(&[0.3; 882]).len() / 2).sum();
        assert!((n as i64 - 48_000).abs() < 100, "{n} frames");
    }

    #[test]
    fn a_machine_without_audio_reports_why() {
        if crate::devices::default_device().is_some() {
            return;
        }
        let l = Loopback::start(Box::new(|_| {}), || {}).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(l.error().is_some());
    }
}
