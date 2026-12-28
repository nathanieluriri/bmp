//! Capture what this computer is playing, for a PC that acts as a source.
//!
//! WASAPI hands out the mix of an output endpoint when an *input* stream is opened
//! on it. It is shared mode like everything else here, so nothing the user hears
//! changes. No data arrives while nothing plays.
//!
//! When they ask for silence here ([`crate::quiet`]), the capture moves away from the
//! endpoint first, because some drivers mute their loopback with the speakers.

use bmp_common::BmpResult;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Receives interleaved 48 kHz stereo. Runs on the OS capture thread.
pub type OnPcm = Box<dyn FnMut(&[f32]) + Send>;

/// Whether this computer can be heard while it is captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Local {
    Audible,
    Silent,
    /// Silence was asked for, but on this output it would silence the capture too.
    Refused,
}

/// What becomes of the captured sound, which decides whether this computer may be silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Live,
    /// Nobody hears it at the moment.
    Away,
    Ended,
}

/// How long the other side may be gone before this computer is heard again. A hiccup
/// of the Wi-Fi is no reason to play aloud.
const GRACE: std::time::Duration = std::time::Duration::from_secs(5);

/// Whether somebody hears the sound elsewhere, give or take [`GRACE`].
#[derive(Default)]
struct Heeded(Option<std::time::Instant>);

impl Heeded {
    fn now(&mut self, link: Link, now: std::time::Instant) -> bool {
        if link == Link::Live {
            self.0 = Some(now);
        }
        self.0.is_some_and(|last| now - last < GRACE)
    }
}

/// What the capture thread shares with the outside.
#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// Zero when silence is not wanted. Every request is a new number, so asking
    /// again after a refusal is noticed.
    quiet_request: AtomicU32,
    local: AtomicU8,
    error: Mutex<Option<String>>,
}

/// A running capture. Dropping it stops the capture.
pub struct Loopback {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Loopback {
    /// `idle` runs every 20 ms on the control thread, whether or not audio flows. The
    /// capture ends with [`Link::Ended`].
    pub fn start(on_pcm: OnPcm, idle: impl FnMut() -> Link + Send + 'static) -> BmpResult<Self> {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("bmp-loopback".into())
            .spawn(move || run(on_pcm, idle, &s))?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Why nothing is being captured, if that is the case.
    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().ok().and_then(|e| e.clone())
    }

    /// Silence this computer's own output until told otherwise or stopped.
    pub fn set_quiet(&self, on: bool) {
        static REQUESTS: AtomicU32 = AtomicU32::new(1);
        let request = if on { REQUESTS.fetch_add(1, Ordering::Relaxed) } else { 0 };
        self.shared.quiet_request.store(request, Ordering::Relaxed);
    }

    pub fn local(&self) -> Local {
        match self.shared.local.load(Ordering::Relaxed) {
            1 => Local::Silent,
            2 => Local::Refused,
            _ => Local::Audible,
        }
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

const POLL: std::time::Duration = std::time::Duration::from_millis(20);

#[cfg(not(feature = "device"))]
fn run(_: OnPcm, _: impl FnMut() -> Link, shared: &Shared) {
    let _ = (POLL, &shared.quiet_request, &shared.local, &shared.stop);
    if let Ok(mut e) = shared.error.lock() {
        *e = Some("this build cannot capture audio".into());
    }
}

#[cfg(feature = "device")]
fn run(mut on_pcm: OnPcm, mut idle: impl FnMut() -> Link, shared: &Shared) {
    use crate::quiet::{Endpoint, Heard, Mute, Quiet};
    use cpal::traits::StreamTrait;
    let heard = Arc::new(AtomicU8::new(0));
    let ear = heard.clone();
    let on_pcm: OnPcm = Box::new(move |pcm| {
        let sound = pcm.iter().any(|s| s.abs() > 1e-4);
        ear.fetch_max(1 + sound as u8, Ordering::Relaxed);
        on_pcm(pcm);
    });
    let on_pcm = Arc::new(Mutex::new(on_pcm));
    let watch = crate::devices::DefaultWatch::spawn();
    let mut quiet: Option<Quiet<Endpoint>> = None;
    // The request that `quiet` stands for. None when it has to be looked at afresh.
    let mut answered = None;
    // The request for which the capture of programs has failed. A new one tries again.
    let mut hopeless = None;
    let mut heeded = Heeded::default();
    let mut heard_there = false;
    let wish = |heard: bool| if heard { shared.quiet_request.load(Ordering::Relaxed) } else { 0 };
    crate::quiet::give_back();
    while !shared.stop.load(Ordering::Relaxed) {
        let broken = Arc::new(AtomicBool::new(false));
        let request = wish(heard_there);
        let mut by_hand = Endpoint::default_output();
        let mut opened = Err(String::new());
        if hopeless != Some(request) && (request != 0 || by_hand.get() == Some(true)) {
            opened = open_process_tap(on_pcm.clone(), broken.clone());
            if let Err(e) = &opened {
                log::info!("bmp: capturing the output instead of the programs: {e}");
                hopeless = Some(request);
            }
        }
        let programs = opened.is_ok();
        if !programs {
            opened = open(on_pcm.clone(), broken.clone());
        }
        if let Ok(mut e) = shared.error.lock() {
            *e = opened.as_ref().err().cloned();
        }
        if opened.is_err() {
            // Without an output at all nothing is known about the capture of programs.
            hopeless = None;
        }
        let mut name = opened.as_ref().map(|o| o.1.clone()).unwrap_or_default();
        let since = std::time::Instant::now();
        let mut ticks = 0u32;
        let mut last_packet = None;
        while !shared.stop.load(Ordering::Relaxed) {
            std::thread::sleep(POLL);
            let link = idle();
            if link == Link::Ended {
                shared.stop.store(true, Ordering::Relaxed);
                break;
            }
            ticks = ticks.wrapping_add(1);
            let now = std::time::Instant::now();
            heard_there = heeded.now(link, now);
            let request = wish(heard_there);
            let muted = || ticks.is_multiple_of(10) && by_hand.get() == Some(true);
            if opened.is_ok() && !programs && hopeless != Some(request) && (request != 0 || muted())
            {
                break;
            }
            let moved = watch.current().filter(|n| *n != name);
            if let (true, Some(n)) = (programs, &moved) {
                // Programs are captured wherever they play, so only the mute moves.
                name.clone_from(n);
                by_hand = Endpoint::default_output();
                answered = None;
            }
            if answered != Some(request) && opened.is_ok() {
                answered = Some(request);
                // The old one gives its mute back before a new one looks at it.
                drop(quiet.take());
                quiet = (request != 0).then(|| Quiet::new(Endpoint::default_output(), now));
            }
            let heard = match heard.swap(0, Ordering::Relaxed) {
                0 => Heard::Nothing,
                1 => Heard::Silence,
                _ => Heard::Sound,
            };
            if heard != Heard::Nothing {
                last_packet = Some(now);
            }
            let local = quiet.as_mut().map_or(0, |q| {
                q.tick(now, heard);
                if q.refused() || q.deaf() { 2 } else { q.silent() as u8 }
            });
            shared.local.store(local, Ordering::Relaxed);
            if programs && quiet.as_ref().is_some_and(|q| q.deaf()) {
                hopeless = Some(request);
                answered = None;
                break;
            }
            // It delivers zeros while nothing plays, so no packets at all means it died.
            let died = programs && (now - last_packet.unwrap_or(since)).as_secs() >= 3;
            if died || broken.load(Ordering::Relaxed) {
                answered = None;
                if programs && (last_packet.is_none() || since.elapsed().as_secs() < 2) {
                    hopeless = Some(request);
                }
                break;
            }
            let give_up = match &opened {
                Ok(_) => !programs && moved.is_some(),
                Err(_) => since.elapsed().as_secs() >= 2,
            };
            if give_up {
                answered = None;
                break;
            }
        }
        if let Ok((Tap::Output(stream), _)) = &opened {
            let _ = stream.pause();
        }
    }
    drop(quiet);
    shared.local.store(0, Ordering::Relaxed);
}

#[cfg(feature = "device")]
enum Tap {
    Output(cpal::Stream),
    #[cfg(windows)]
    Processes(#[allow(dead_code)] crate::process_tap::ProcessTap),
}

/// The name is of the output that has to be muted.
#[cfg(feature = "device")]
fn open_process_tap(
    on_pcm: Arc<Mutex<OnPcm>>,
    broken: Arc<AtomicBool>,
) -> Result<(Tap, String), String> {
    #[cfg(windows)]
    {
        use cpal::traits::{DeviceTrait, HostTrait};
        let output = cpal::default_host()
            .default_output_device()
            .ok_or("this computer has no audio output to capture")?;
        let tap = crate::process_tap::ProcessTap::start(on_pcm, broken)?;
        Ok((Tap::Processes(tap), output.name().unwrap_or_default()))
    }
    #[cfg(not(windows))]
    {
        let _ = (on_pcm, broken);
        Err("only on Windows".into())
    }
}

#[cfg(feature = "device")]
fn open(
    on_pcm: Arc<Mutex<OnPcm>>,
    broken: Arc<AtomicBool>,
) -> Result<(Tap, String), String> {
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
    Ok((Tap::Output(stream), name))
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
    fn the_computer_is_only_silent_while_somebody_hears_it() {
        let mut heeded = Heeded::default();
        let start = std::time::Instant::now();
        let at = |s| start + std::time::Duration::from_secs(s);
        assert!(!heeded.now(Link::Away, at(0)), "it has never connected");
        assert!(heeded.now(Link::Live, at(1)));
        assert!(heeded.now(Link::Away, at(4)), "a hiccup");
        assert!(!heeded.now(Link::Away, at(7)));
        assert!(heeded.now(Link::Live, at(60)), "it is back");
    }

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
        let l = Loopback::start(Box::new(|_| {}), || Link::Live).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(l.error().is_some());
    }
}
