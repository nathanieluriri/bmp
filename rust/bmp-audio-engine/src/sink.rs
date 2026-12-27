//! Output sinks: the only place this crate talks to an audio backend.
//!
//! A sink owns *timing*. It calls [`RenderStream::fill`] from whatever context
//! its backend gives it (a WASAPI callback thread, a file-rendering loop, a
//! simulated clock) and never from a socket or a UI thread. That split is what
//! lets the exact same mixing path be verified headlessly: a [`FileSink`] asks
//! for blocks on demand and writes them to a WAV, so a test can assert on the
//! bytes that would have reached the headphones.
//!
//! `SinkCounters` is updated from the callback with atomics only, so status can
//! be polled at any time without ever blocking audio.

use crate::devices::DeviceInfo;
use crate::wav::WavData;
use bmp_common::{BmpError, BmpResult, PcmFormat, FRAMES_PER_PACKET};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Whatever a sink pulls rendered audio from.
///
/// Implemented in [`crate::engine`]; the trait exists so sinks do not have to be
/// generic and so a sink can own its producer across a thread boundary.
pub trait RenderStream: Send {
    /// Fill `out` (interleaved f32) with audio, zero-filling whatever is not yet
    /// available. Returns the number of per-channel *frames* that carried real
    /// audio, which is how underruns are accounted.
    fn fill(&mut self, out: &mut [f32]) -> usize;

    /// Channel count of `out`, so sinks can size their blocks.
    fn channels(&self) -> usize {
        bmp_common::STANDARD_CHANNELS as usize
    }
}

/// Sink status as reported to the UI.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SinkStats {
    pub device: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub running: bool,
    /// Callback invocations since start.
    pub blocks: u64,
    /// Frames of real (non-silent) audio delivered.
    pub frames: u64,
    /// Frames padded with silence because the graph had nothing ready.
    pub silence_frames: u64,
    /// Blocks that needed padding, i.e. audible dropouts.
    pub underrun_blocks: u64,
}

impl SinkStats {
    /// Percentage of blocks that underran, for the "audio is stable" report.
    pub fn underrun_percent(&self) -> f64 {
        if self.blocks == 0 {
            0.0
        } else {
            self.underrun_blocks as f64 * 100.0 / self.blocks as f64
        }
    }
}

/// Atomics a sink writes from its callback.
#[derive(Debug, Default)]
pub struct SinkCounters {
    blocks: AtomicU64,
    frames: AtomicU64,
    silence_frames: AtomicU64,
    underrun_blocks: AtomicU64,
    running: AtomicBool,
}

impl SinkCounters {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Called once per callback. `real_frames` is what the graph produced.
    pub fn note_block(&self, real_frames: usize, total_frames: usize) {
        self.blocks.fetch_add(1, Ordering::Relaxed);
        self.frames.fetch_add(real_frames as u64, Ordering::Relaxed);
        let silence = total_frames.saturating_sub(real_frames);
        if silence > 0 {
            self.silence_frames.fetch_add(silence as u64, Ordering::Relaxed);
            self.underrun_blocks.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn set_running(&self, running: bool) {
        self.running.store(running, Ordering::Relaxed);
    }

    pub fn running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }

    pub fn underruns(&self) -> u64 {
        self.underrun_blocks.load(Ordering::Relaxed)
    }

    pub fn blocks(&self) -> u64 {
        self.blocks.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self, device: &str, format: PcmFormat) -> SinkStats {
        SinkStats {
            device: device.to_string(),
            sample_rate: format.sample_rate,
            channels: format.channels,
            running: self.running(),
            blocks: self.blocks(),
            frames: self.frames(),
            silence_frames: self.silence_frames.load(Ordering::Relaxed),
            underrun_blocks: self.underruns(),
        }
    }
}

/// An audio output the engine can render into.
pub trait AudioSink: Send {
    /// Format the engine must supply, after any final resampling.
    fn format(&self) -> PcmFormat;

    /// Endpoint name shown in the hub UI.
    fn device_name(&self) -> String;

    fn counters(&self) -> Arc<SinkCounters>;

    /// Frames the backend prefers per callback.
    fn block_frames(&self) -> usize {
        FRAMES_PER_PACKET
    }

    /// `false` for sinks that render on demand (files): the engine then mixes
    /// inline instead of feeding a lock-free ring from a pump thread.
    fn paces_realtime(&self) -> bool {
        true
    }

    /// Begin playback. The sink takes the producer and calls it from its own
    /// context; it must not hold it while returning an error.
    fn start(&mut self, stream: Box<dyn RenderStream>) -> BmpResult<()>;

    fn stop(&mut self) -> BmpResult<()>;

    /// Pull `frames` of audio out of an on-demand sink. Clock-driven sinks pull
    /// audio themselves, so the default refuses rather than lying about it.
    fn render_frames(&mut self, frames: usize) -> BmpResult<usize> {
        let _ = frames;
        Err(BmpError::Unsupported(
            "this sink is clock-driven; it pulls audio from its own callback",
        ))
    }

    /// Samples an on-demand sink has captured so far.
    fn samples(&self) -> Vec<f32> {
        Vec::new()
    }

    /// Stop an on-demand sink and take its rendered WAV.
    fn finish_file(&mut self) -> Option<BmpResult<WavData>> {
        None
    }

    fn stats(&self) -> SinkStats {
        self.counters()
            .snapshot(&self.device_name(), self.format())
    }
}

/// Drive `stream` into `out`, accounting for padding.
pub(crate) fn deliver(
    stream: &mut dyn RenderStream,
    counters: &SinkCounters,
    out: &mut [f32],
    channels: usize,
) {
    let ch = channels.max(1);
    let total = out.len() / ch;
    out[..total * ch].fill(0.0);
    let real = stream.fill(&mut out[..total * ch]);
    counters.note_block(real.min(total), total);
}

// ---------------------------------------------------------------------------
// FileSink
// ---------------------------------------------------------------------------

/// Deterministic sink: renders on demand into memory and (optionally) a WAV.
///
/// This is what makes Milestone 1 verifiable without hardware, and what the CLI
/// uses for `bmp wav` to prove the signal chain end to end.
pub struct FileSink {
    format: PcmFormat,
    path: Option<std::path::PathBuf>,
    stream: Option<Box<dyn RenderStream>>,
    /// Shared so a caller can keep reading the render after the sink has been
    /// moved into an [`crate::engine::AudioEngine`].
    collected: Arc<Mutex<Vec<f32>>>,
    counters: Arc<SinkCounters>,
}

impl FileSink {
    /// Render into memory only.
    pub fn memory(format: PcmFormat) -> Self {
        Self {
            format,
            path: None,
            stream: None,
            collected: Arc::new(Mutex::new(Vec::new())),
            counters: SinkCounters::new(),
        }
    }

    /// Render into memory and write `path` on [`FileSink::finish`].
    pub fn to_wav(path: impl Into<std::path::PathBuf>, format: PcmFormat) -> Self {
        let mut s = Self::memory(format);
        s.path = Some(path.into());
        s
    }

    /// Handle on the sample buffer, for readers that outlive the sink.
    pub fn buffer(&self) -> Arc<Mutex<Vec<f32>>> {
        self.collected.clone()
    }

    /// Pull `ms` of audio. Returns the number of frames collected in total.
    pub fn render_ms(&mut self, ms: u64) -> BmpResult<usize> {
        let frames = self.format.frames_of_ms(ms);
        self.render_frames(frames)
    }

    fn push(&self, samples: &[f32]) {
        if let Ok(mut v) = self.collected.lock() {
            v.extend_from_slice(samples);
        }
    }

    /// Stop, write the file if one was configured, and hand back the audio.
    pub fn finish(&mut self) -> BmpResult<WavData> {
        self.stop()?;
        let samples = self.take_samples();
        let data = WavData {
            format: self.format,
            samples,
        };
        if let Some(p) = self.path.clone() {
            crate::wav::write_wav(&p, data.format, &data.samples)?;
        }
        Ok(data)
    }

    /// Everything rendered so far, taken out of the sink.
    pub fn take_samples(&mut self) -> Vec<f32> {
        self.collected
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default()
    }

    pub fn frames(&self) -> usize {
        self.collected
            .lock()
            .map(|v| v.len() / self.format.channels as usize)
            .unwrap_or(0)
    }
}

impl AudioSink for FileSink {
    fn format(&self) -> PcmFormat {
        self.format
    }

    fn device_name(&self) -> String {
        self.path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "memory".into())
    }

    fn counters(&self) -> Arc<SinkCounters> {
        self.counters.clone()
    }

    /// Ask the graph for exactly `frames` per-channel frames.
    fn render_frames(&mut self, frames: usize) -> BmpResult<usize> {
        // Take the producer for the duration of the render: it is the only way
        // to hold it mutably while the sink itself stays borrowable.
        let mut stream = self
            .stream
            .take()
            .ok_or(BmpError::Protocol("FileSink::render before start"))?;
        let ch = self.format.channels as usize;
        let counters = self.counters.clone();
        let mut buf = vec![0.0f32; ch * frames.max(1).min(4_096)];
        let mut done = 0usize;
        while done < frames {
            let n = (frames - done).min(buf.len() / ch);
            buf[..n * ch].fill(0.0);
            let real = stream.fill(&mut buf[..n * ch]);
            counters.note_block(real.min(n), n);
            self.push(&buf[..n * ch]);
            done += n;
        }
        self.stream = Some(stream);
        Ok(self.frames())
    }

    fn samples(&self) -> Vec<f32> {
        self.collected.lock().map(|v| v.clone()).unwrap_or_default()
    }

    fn finish_file(&mut self) -> Option<BmpResult<WavData>> {
        Some(self.finish())
    }

    fn paces_realtime(&self) -> bool {
        false
    }

    fn start(&mut self, stream: Box<dyn RenderStream>) -> BmpResult<()> {
        self.stream = Some(stream);
        self.counters.set_running(true);
        Ok(())
    }

    fn stop(&mut self) -> BmpResult<()> {
        self.stream = None;
        self.counters.set_running(false);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// HostSink
// ---------------------------------------------------------------------------

/// A sink whose clock lives outside Rust: the host asks for each block. Android
/// uses it from an `AudioTrack` thread, whose blocking write is the clock.
pub struct HostSink {
    format: PcmFormat,
    stream: Arc<Mutex<Option<Box<dyn RenderStream>>>>,
    counters: Arc<SinkCounters>,
}

/// The host's end of a [`HostSink`].
#[derive(Clone)]
pub struct HostPull {
    stream: Arc<Mutex<Option<Box<dyn RenderStream>>>>,
    counters: Arc<SinkCounters>,
}

impl HostPull {
    /// Fill `out` (interleaved stereo). `false` once the engine has stopped.
    pub fn render(&self, out: &mut [f32]) -> bool {
        out.fill(0.0);
        let mut stream = self.stream.lock().unwrap_or_else(|p| p.into_inner());
        let Some(s) = stream.as_mut() else {
            return false;
        };
        let frames = out.len() / s.channels();
        s.fill(out);
        self.counters.note_block(frames, frames);
        true
    }
}

impl HostSink {
    pub fn new(format: PcmFormat) -> (Self, HostPull) {
        let stream = Arc::new(Mutex::new(None));
        let counters = SinkCounters::new();
        let pull = HostPull {
            stream: stream.clone(),
            counters: counters.clone(),
        };
        (Self { format, stream, counters }, pull)
    }

    fn set(&self, stream: Option<Box<dyn RenderStream>>) {
        self.counters.set_running(stream.is_some());
        *self.stream.lock().unwrap_or_else(|p| p.into_inner()) = stream;
    }
}

impl AudioSink for HostSink {
    fn format(&self) -> PcmFormat {
        self.format
    }

    fn device_name(&self) -> String {
        "This device".into()
    }

    fn counters(&self) -> Arc<SinkCounters> {
        self.counters.clone()
    }

    fn paces_realtime(&self) -> bool {
        false
    }

    fn start(&mut self, stream: Box<dyn RenderStream>) -> BmpResult<()> {
        self.set(Some(stream));
        Ok(())
    }

    fn stop(&mut self) -> BmpResult<()> {
        self.set(None);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// NullSink
// ---------------------------------------------------------------------------

/// A sink with no hardware: a thread that consumes blocks on a strict clock.
///
/// Used to exercise the real-time path (pump thread -> SPSC ring -> callback)
/// exactly as WASAPI would, and to prove the engine keeps the ring filled when
/// the mix is starved or saturated.
pub struct NullSink {
    format: PcmFormat,
    counters: Arc<SinkCounters>,
    block: usize,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl NullSink {
    pub fn new() -> Self {
        Self::with_format(PcmFormat::standard())
    }

    pub fn with_format(format: PcmFormat) -> Self {
        Self {
            format,
            counters: SinkCounters::new(),
            block: FRAMES_PER_PACKET,
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
        }
    }

    /// Override the callback size, e.g. 256 frames like a small ASIO buffer.
    pub fn with_block(mut self, frames: usize) -> Self {
        self.block = frames.max(1);
        self
    }

    pub fn is_live(&self) -> bool {
        self.thread.is_some()
    }
}

impl Default for NullSink {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioSink for NullSink {
    fn format(&self) -> PcmFormat {
        self.format
    }

    fn device_name(&self) -> String {
        "null-sink".into()
    }

    fn counters(&self) -> Arc<SinkCounters> {
        self.counters.clone()
    }

    fn block_frames(&self) -> usize {
        self.block
    }

    fn start(&mut self, mut stream: Box<dyn RenderStream>) -> BmpResult<()> {
        if self.thread.is_some() {
            return Err(BmpError::Protocol("null sink already started"));
        }
        let counters = self.counters.clone();
        let stop = self.stop.clone();
        let ch = self.format.channels as usize;
        let block = self.block;
        let tick = std::time::Duration::from_micros(
            (block as u64 * 1_000_000) / self.format.sample_rate as u64,
        );
        let handle = std::thread::Builder::new()
            .name("bmp-null-sink".into())
            .spawn(move || {
                let mut buf = vec![0.0f32; block * ch];
                counters.set_running(true);
                while !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(tick);
                    deliver(stream.as_mut(), &counters, &mut buf, ch);
                }
                counters.set_running(false);
            });
        self.thread = Some(handle.map_err(|e| BmpError::Io(e))?);
        Ok(())
    }

    fn stop(&mut self) -> BmpResult<()> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.counters.set_running(false);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Device sink (cpal / WASAPI / ALSA / CoreAudio)
// ---------------------------------------------------------------------------

#[cfg(feature = "device")]
mod cpal_sink {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    /// Sample width the backend actually wants, decided at open time.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Wire {
        F32,
        I16,
    }

    pub struct CpalSink {
        device: cpal::Device,
        info: DeviceInfo,
        format: PcmFormat,
        wire: Wire,
        counters: Arc<SinkCounters>,
        /// Output callback buffer. `Default` normally; a small `Specific` period
        /// in low-latency mode (always inside the device's advertised range, so
        /// the stream still opens). This is the sink's own share of end-to-end lag.
        buffer_size: cpal::BufferSize,
        stream: Option<cpal::Stream>,
    }

    // SAFETY: `cpal::Stream` is an opaque handle to a host-managed callback
    // (WASAPI/ALSA/CoreAudio run the data callback on their own thread). The
    // engine only ever builds, plays, pauses and drops it from the single thread
    // that owns the sink, and never shares it across threads concurrently, so
    // moving the sink between owning threads is sound.
    unsafe impl Send for CpalSink {}

    impl CpalSink {
        /// Open a device by name (or the system default) and negotiate a format.
        ///
        /// `low_latency` shrinks the requested callback period toward the device's
        /// advertised minimum so the sink stops holding a full default period of
        /// audio, at the cost of less slack for the mix thread. It never asks for a
        /// period the device cannot run: the value is clamped to the reported range,
        /// and devices that advertise no concrete range keep `BufferSize::Default`.
        pub fn open(target: Option<&DeviceInfo>, low_latency: bool) -> BmpResult<Self> {
            let host = cpal::default_host();
            let device = match target {
                Some(t) => host
                    .output_devices()
                    .ok()
                    .and_then(|mut it| {
                        it.find(|d| d.name().ok().as_deref() == Some(t.name.as_str()))
                    })
                    .or_else(|| host.default_output_device())
                    .ok_or(BmpError::Unsupported("no matching output device"))?,
                None => host
                    .default_output_device()
                    .ok_or(BmpError::Unsupported("system has no default output device"))?,
            };
            let name = device.name().unwrap_or_else(|_| "unknown".into());
            let default = device
                .default_output_config()
                .map_err(|_| BmpError::Unsupported("device has no default output config"))?;
            let channels = default.channels();
            let rate = default.sample_rate().0;
            let buffer_size = if low_latency {
                match default.buffer_size() {
                    cpal::SupportedBufferSize::Range { min, max } => {
                        // ~5 ms of frames at the device rate, lifted to the device
                        // floor and capped at its ceiling so it stays supported.
                        let want = (rate / 200).max(1);
                        let chosen = want.max(*min).min(*max);
                        if chosen > 0 {
                            cpal::BufferSize::Fixed(chosen)
                        } else {
                            cpal::BufferSize::Default
                        }
                    }
                    cpal::SupportedBufferSize::Unknown => cpal::BufferSize::Default,
                }
            } else {
                cpal::BufferSize::Default
            };
            let wire = match default.sample_format() {
                cpal::SampleFormat::F32 => Wire::F32,
                cpal::SampleFormat::I16 => Wire::I16,
                other => {
                    // WASAPI shared mode is float in practice; anything else we
                    // cannot feed directly.
                    log::warn!("bmp: unsupported device sample format {other:?}, trying f32");
                    Wire::F32
                }
            };
            let info = DeviceInfo {
                id: name.clone(),
                name: name.clone(),
                is_default: true,
                channels,
                sample_rates: vec![rate],
                backend: host.id().name().to_string(),
            };
            Ok(Self {
                device,
                info,
                format: PcmFormat {
                    sample_rate: rate,
                    channels,
                    format: match wire {
                        Wire::F32 => bmp_common::SampleFormat::F32,
                        Wire::I16 => bmp_common::SampleFormat::S16Le,
                    },
                },
                wire,
                counters: SinkCounters::new(),
                buffer_size,
                stream: None,
            })
        }

        pub fn info(&self) -> &DeviceInfo {
            &self.info
        }

        fn config(&self) -> cpal::StreamConfig {
            cpal::StreamConfig {
                channels: self.format.channels,
                sample_rate: cpal::SampleRate(self.format.sample_rate),
                buffer_size: self.buffer_size,
            }
        }

        fn on_error(counters: Arc<SinkCounters>, name: String) -> impl FnMut(cpal::StreamError) {
            move |err| {
                // cpal reports e.g. "the device is unavailable"; mark the sink not
                // running so the UI can offer a re-select instead of lying.
                log::error!("bmp: output stream error on {name}: {err}");
                counters.set_running(false);
            }
        }
    }

    impl AudioSink for CpalSink {
        fn format(&self) -> PcmFormat {
            self.format
        }

        fn device_name(&self) -> String {
            self.info.name.clone()
        }

        fn counters(&self) -> Arc<SinkCounters> {
            self.counters.clone()
        }

        fn start(&mut self, mut stream: Box<dyn RenderStream>) -> BmpResult<()> {
            if self.stream.is_some() {
                return Err(BmpError::Protocol("sink already started"));
            }
            let cfg = self.config();
            let ch = self.format.channels as usize;
            let counters = self.counters.clone();
            let err_counters = self.counters.clone();
            let built = match self.wire {
                Wire::F32 => self.device.build_output_stream::<f32, _, _>(
                    &cfg,
                    move |data, _| deliver(stream.as_mut(), &counters, data, ch),
                    Self::on_error(err_counters.clone(), self.info.name.clone()),
                    None,
                ),
                Wire::I16 => self
                    .device
                    .build_output_stream::<i16, _, _>(
                        &cfg,
                        move |data, _| {
                            let mut tmp = vec![0.0f32; data.len()];
                            deliver(stream.as_mut(), &counters, &mut tmp, ch);
                            for (d, s) in data.iter_mut().zip(&tmp) {
                                *d = (s.clamp(-1.0, 1.0) * 32_768.0) as i16;
                            }
                        },
                        Self::on_error(err_counters, self.info.name.clone()),
                        None,
                    ),
            };
            let s = built.map_err(|err| {
                log::debug!("bmp: build_output_stream failed: {err}");
                BmpError::Unsupported("could not build output stream")
            })?;
            s.play().map_err(|_| BmpError::Unsupported("could not start output stream"))?;
            self.counters.set_running(true);
            self.stream = Some(s);
            Ok(())
        }

        fn stop(&mut self) -> BmpResult<()> {
            if let Some(s) = self.stream.take() {
                let _ = s.pause();
                drop(s);
            }
            self.counters.set_running(false);
            Ok(())
        }
    }
}

#[cfg(feature = "device")]
pub use cpal_sink::CpalSink;

/// Open the real output device selected by the user.
///
/// Fails when the crate is built without the `device` feature (headless CI) or
/// when the machine has no audio backend at all — both are expected cases, so
/// callers fall back to [`NullSink`] rather than treating it as fatal.
#[cfg(feature = "device")]
pub fn device_sink(target: Option<&DeviceInfo>, low_latency: bool) -> BmpResult<Box<dyn AudioSink>> {
    Ok(Box::new(CpalSink::open(target, low_latency)?))
}

#[cfg(not(feature = "device"))]
pub fn device_sink(_target: Option<&DeviceInfo>, _low_latency: bool) -> BmpResult<Box<dyn AudioSink>> {
    Err(BmpError::Unsupported(
        "bmp-audio-engine was built without the `device` feature",
    ))
}

/// True when a real backend can be opened at all.
pub fn has_audio_backend() -> bool {
    !crate::devices::list_devices().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{Generator, Signal};
    use bmp_common::PcmFormat;

    /// A stream that emits a constant, so sinks can be asserted on exactly.
    struct Constant {
        value: f32,
        available: usize,
        channels: usize,
    }

    impl RenderStream for Constant {
        fn fill(&mut self, out: &mut [f32]) -> usize {
            let frames = out.len() / self.channels;
            let real = frames.min(self.available);
            for (i, s) in out.iter_mut().enumerate() {
                if i / self.channels < real {
                    *s = self.value;
                }
            }
            self.available = self.available.saturating_sub(real);
            real
        }

        fn channels(&self) -> usize {
            self.channels
        }
    }

    fn fmt(rate: u32) -> PcmFormat {
        PcmFormat::new(rate, 2, bmp_common::SampleFormat::F32).unwrap()
    }

    #[test]
    fn file_sink_renders_exactly_what_the_graph_produces() {
        let mut sink = FileSink::memory(fmt(48_000));
        AudioSink::start(
            &mut sink,
            Box::new(Constant {
                value: 0.5,
                available: usize::MAX,
                channels: 2,
            }),
        )
        .unwrap();
        assert_eq!(sink.render_ms(100).unwrap(), 4_800);
        assert_eq!(sink.samples().len(), 9_600);
        assert!(sink.samples().iter().all(|&s| (s - 0.5).abs() < 1e-6));
        let stats = sink.stats();
        assert_eq!(stats.frames, 4_800);
        assert_eq!(stats.underrun_blocks, 0);
        assert_eq!(stats.sample_rate, 48_000);
    }

    #[test]
    fn file_sink_counts_underruns_and_pads_with_silence() {
        let mut sink = FileSink::memory(fmt(48_000));
        AudioSink::start(&mut sink, Box::new(Constant { value: 1.0, available: 10, channels: 2 }))
            .unwrap();
        sink.render_ms(20).unwrap();
        let stats = sink.stats();
        assert_eq!(stats.frames, 10, "only the available frames are real audio");
        assert_eq!(stats.silence_frames, 960 - 10);
        assert!(stats.underrun_blocks > 0);
        // Silence must actually be present, otherwise a dropout becomes a repeat.
        assert!(sink.samples().iter().any(|&s| s == 0.0));
    }

    #[test]
    fn file_sink_writes_a_readable_wav_on_finish() {
        let path = std::env::temp_dir().join("bmp_sink_test.wav");
        struct G(Generator);
        impl RenderStream for G {
            fn fill(&mut self, out: &mut [f32]) -> usize {
                let n = out.len() / 2;
                let v = self.0.next(n);
                out.copy_from_slice(&v);
                n
            }
        }
        let mut sink = FileSink::to_wav(&path, fmt(48_000));
        AudioSink::start(
            &mut sink,
            Box::new(G(Generator::new(
                Signal::Sine { hz: 1_000.0, amp: 0.4 },
                fmt(48_000),
            ))),
        )
        .unwrap();
        sink.render_ms(500).unwrap();
        let data = sink.finish().unwrap();
        assert_eq!(data.duration_ms(), 500);
        let read = crate::wav::read_wav(&path).unwrap();
        assert_eq!(read.frames(), 24_000);
        assert_eq!(read.samples.len(), data.samples.len());
        assert!(read
            .samples
            .iter()
            .zip(&data.samples)
            .all(|(a, b)| (a - b).abs() < 1e-6));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn render_before_start_is_an_error_not_a_panic() {
        let mut sink = FileSink::memory(fmt(48_000));
        assert!(sink.render_ms(10).is_err());
    }

    #[test]
    fn null_sink_runs_on_a_clock_and_counts_blocks() {
        let mut sink = NullSink::with_format(fmt(48_000)).with_block(480);
        AudioSink::start(
            &mut sink,
            Box::new(Constant {
                value: 0.0,
                available: usize::MAX,
                channels: 2,
            }),
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(250));
        let running = sink.stats().running;
        sink.stop().unwrap();
        let stats = sink.stats();
        assert!(running, "sink reports itself live while started");
        // 10 ms blocks over 250 ms => ~25, tolerate scheduling.
        assert!(stats.blocks >= 15, "blocks {}", stats.blocks);
        assert!(!stats.running, "stopped sinks are not running");
        assert_eq!(stats.device, "null-sink");
    }

    #[test]
    fn null_sink_double_start_is_refused() {
        let mut sink = NullSink::new();
        let s = || Box::new(Constant { value: 0.0, available: 0, channels: 2 });
        AudioSink::start(&mut sink, s()).unwrap();
        assert!(AudioSink::start(&mut sink, s()).is_err());
        sink.stop().unwrap();
        AudioSink::start(&mut sink, s()).unwrap();
        sink.stop().unwrap();
    }

    #[test]
    fn counters_are_safe_to_read_during_playback() {
        let c = SinkCounters::new();
        let cc = c.clone();
        let h = std::thread::spawn(move || {
            for _ in 0..10_000 {
                cc.note_block(10, 10);
            }
        });
        for _ in 0..1_000 {
            let _ = c.blocks();
        }
        h.join().unwrap();
        assert_eq!(c.blocks(), 10_000);
        assert_eq!(c.frames(), 100_000);
        assert_eq!(c.underruns(), 0);
    }

    #[test]
    fn underrun_percent_is_zero_before_anything_ran() {
        assert_eq!(SinkStats::default().underrun_percent(), 0.0);
        let s = SinkStats { blocks: 400, underrun_blocks: 4, ..Default::default() };
        assert!((s.underrun_percent() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn device_sink_fails_gracefully_without_a_backend() {
        // Headless container: either no `device` feature, or no default device.
        match device_sink(None, false) {
            Ok(sink) => assert!(sink.format().sample_rate > 0),
            Err(e) => assert!(!format!("{e}").is_empty()),
        }
    }
}
