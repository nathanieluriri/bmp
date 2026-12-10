//! The graph: sources -> gain -> mixer -> limiter -> resampler -> sink.
//!
//! [`AudioEngine`] is the single object the UI layer and the networking layer
//! talk to. It owns the output sink, the set of remote sources, and the thread
//! that keeps the device fed.
//!
//! There are two render paths, chosen by the sink:
//!
//! * **Decoupled** (real devices, [`crate::sink::NullSink`]): a pump thread mixes
//!   on a timer into a lock-free ring, and the OS callback only pops from that
//!   ring. The callback never takes a lock, never allocates and never touches a
//!   source's mutex — which is what stops a hiccup on the network thread from
//!   becoming a dropout in the headphones.
//! * **Inline** (on-demand sinks, or `spawn_pump = false`): the mix runs inside
//!   whatever calls [`AudioSink::render_frames`]. Deterministic and clock-free,
//!   this is the path the tests and `bmp wav` use to inspect exact bytes.

use crate::devices::DeviceInfo;
use crate::generator::{Generator, Signal};
use crate::mixer::{MixStrategy, Mixer};
use crate::resample::Resampler;
use crate::sink::{AudioSink, FileSink, RenderStream};
use crate::source::{now_us, Player, SourceEndpoint, SourceHandle};
use crate::stats::{EngineStats, SourceSnapshot};
use bmp_common::{
    BmpError, BmpResult, PcmFormat, SampleFormat, DEFAULT_BUFFER_MS, FRAMES_PER_PACKET,
    STANDARD_CHANNELS,
};
use ringbuf::traits::{Consumer as _, Observer as _, Producer as _, Split as _};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// How full the pump may make the decoupled output ring, in milliseconds of
/// device audio. A WASAPI callback asks for 10 ms or less, so every frame kept
/// beyond a few callbacks is latency the user hears, not cushion.
pub const RING_FILL_TARGET_MS: u32 = 40;

/// The same cushion in low latency mode.
pub const RING_FILL_TARGET_LOW_LATENCY_MS: u32 = 20;

/// Extra cushion the pump adds each time the device reports a new underrun,
/// until the ring stops running dry or the ring capacity is reached.
pub const RING_FILL_STEP_MS: u32 = 10;

/// Everything the engine needs to run.
#[derive(Clone, Debug)]
pub struct EngineConfig {
    /// Output endpoint name. `None` = the Windows default device, which is the
    /// normal case: the user picks the headphones in the OS, BMP follows.
    pub device: Option<String>,
    /// Playout buffer target per source, also the reorder prefill depth.
    pub buffer_ms: u32,
    /// Post-mix trim, independent of per-source volume.
    pub master_gain: f32,
    pub mix: MixStrategy,
    /// Capacity of the decoupled output ring, in milliseconds of device audio.
    /// The pump only fills it to [`EngineConfig::ring_fill_target_ms`], so this
    /// is the headroom an underrunning device can grow into, not the depth the
    /// device normally plays behind.
    pub ring_ms: u32,
    /// Pump thread period.
    pub tick_ms: u64,
    /// Run the pump thread. `false` mixes inline instead.
    pub spawn_pump: bool,
    /// Trade slack for speed: shrink the output callback buffer alongside the
    /// jitter target. `false` keeps the OS default period (max robustness).
    pub low_latency: bool,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            device: None,
            buffer_ms: DEFAULT_BUFFER_MS,
            master_gain: 1.0,
            mix: MixStrategy::SoftClip,
            ring_ms: 250,
            tick_ms: 5,
            spawn_pump: true,
            low_latency: false,
        }
    }
}

impl EngineConfig {
    pub fn with_device(mut self, name: impl Into<String>) -> Self {
        self.device = Some(name.into());
        self
    }

    pub fn with_buffer_ms(mut self, ms: u32) -> Self {
        self.buffer_ms = ms;
        self
    }

    pub fn with_low_latency(mut self, on: bool) -> Self {
        self.low_latency = on;
        self
    }

    /// How full the pump is allowed to make the output ring before an underrun
    /// forces it to grow. This is the part of the path that `buffer_ms` cannot
    /// shrink, so low latency mode has to cut it too.
    pub fn ring_fill_target_ms(&self) -> u32 {
        if self.low_latency {
            RING_FILL_TARGET_LOW_LATENCY_MS
        } else {
            RING_FILL_TARGET_MS
        }
    }

    /// Inline configuration for offline rendering.
    pub fn offline() -> Self {
        Self {
            spawn_pump: false,
            ..Default::default()
        }
    }
}

/// One source's read side plus its reusable scratch buffer.
struct Entry {
    player: Player,
    /// Write side, so the render thread can top up the ring when it runs dry.
    endpoint: Arc<SourceEndpoint>,
    buf: Vec<f32>,
    /// Per-channel frames of real audio in `buf` for the last block.
    real: usize,
}

/// Shared with the pump thread; mutated only by `add`/`remove`, never by the OS
/// callback.
struct Graph {
    entries: Vec<Entry>,
}

/// Engine-wide counters written by the mix path.
#[derive(Debug, Default)]
struct MixCounters {
    peak: AtomicU32,
    clipped_blocks: AtomicU64,
    /// Blocks produced with no audio from any source.
    starved_blocks: AtomicU64,
    blocks: AtomicU64,
}

/// Turns the graph into a stream of device-rate samples.
struct Chain {
    graph: Arc<Mutex<Graph>>,
    channels: usize,
    block: usize,
    resampler: Resampler,
    mixer: Mixer,
    master: Arc<AtomicU32>,
    mix_buf: Vec<f32>,
    pending: Vec<f32>,
    cursor: usize,
    /// Device frames at the head of `pending` that carry audio.
    pending_real: usize,
    counters: Arc<MixCounters>,
    tick_ms: Arc<AtomicU64>,
}

impl Chain {
    fn new(
        graph: Arc<Mutex<Graph>>,
        canonical: PcmFormat,
        device_rate: u32,
        mix: MixStrategy,
        master: Arc<AtomicU32>,
        counters: Arc<MixCounters>,
        tick_ms: Arc<AtomicU64>,
    ) -> Self {
        let channels = canonical.channels as usize;
        let block = FRAMES_PER_PACKET;
        Self {
            graph,
            channels,
            block,
            resampler: Resampler::new(canonical.sample_rate, device_rate),
            mixer: Mixer::new(mix),
            master,
            mix_buf: vec![0.0; block * channels],
            pending: Vec::with_capacity(block * channels * 4),
            cursor: 0,
            pending_real: 0,
            counters,
            tick_ms,
        }
    }

    /// How long the pump thread should sleep between blocks. Read every cycle so
    /// `AudioEngine::set_tick_ms` takes effect without restarting the stream.
    fn tick_ms(&self) -> u64 {
        self.tick_ms.load(Ordering::Relaxed).max(1)
    }

    /// Mix one canonical block and resample it into `pending`.
    fn produce(&mut self) {
        self.pending.clear();
        self.cursor = 0;
        self.pending_real = 0;
        let ch = self.channels;
        let total = self.block * ch;
        let mut any = false;

        if let Ok(mut g) = self.graph.lock() {
            for e in g.entries.iter_mut() {
                e.buf.resize(total, 0.0);
                // Own the Arc so the handle stays readable while the player is
                // mutably borrowed for draining.
                let h = e.player.handle().clone();
                if !h.streaming() {
                    // Paused: consume but do not play, so resuming does not fire
                    // back a burst of audio recorded while the user was paused.
                    e.player.drain_into(&mut e.buf[..total], 0.0, true);
                    e.real = 0;
                    continue;
                }
                // The network side tops up the ring as it feeds; if the ring is
                // still short, pull the reorder buffer here so a burst of packets
                // that arrived and stopped is played out rather than stranded.
                if e.player.buffered_frames() < self.block {
                    e.endpoint.pump();
                }
                let got = e.player.drain_into(&mut e.buf[..total], h.gain(), h.muted());
                if got < total {
                    e.buf[got..total].fill(0.0);
                }
                e.real = got / ch;
                if got == 0 {
                    h.record_underrun();
                }
                // A muted stream still consumes its ring, but it must not count as
                // audio: otherwise the dropout meter and the "is anything playing"
                // flag both lie when the user mutes every source.
                if e.real > 0 && !h.muted() {
                    any = true;
                }
            }

            self.mixer.master_gain = f32::from_bits(self.master.load(Ordering::Relaxed));
            self.mix_buf[..total].fill(0.0);
            if any {
                let refs: Vec<&[f32]> = g
                    .entries
                    .iter()
                    .filter(|e| e.real > 0)
                    .map(|e| &e.buf[..e.real * ch])
                    .collect();
                self.mixer.render(&mut self.mix_buf[..total], &refs);
            }
            self.counters
                .peak
                .store(self.mixer.peak().to_bits(), Ordering::Relaxed);
            self.counters
                .clipped_blocks
                .store(self.mixer.clipped_blocks(), Ordering::Relaxed);
            self.counters.blocks.fetch_add(1, Ordering::Relaxed);
            if !any {
                self.counters.starved_blocks.fetch_add(1, Ordering::Relaxed);
            }
        }

        if self.resampler.is_identity() {
            self.pending.extend_from_slice(&self.mix_buf[..total]);
        } else {
            let v = self.resampler.process(&self.mix_buf[..total], ch);
            self.pending.extend_from_slice(&v);
        }
        let produced = self.pending.len() / ch;
        self.pending_real = if any { produced } else { 0 };
    }

    /// Fill `out` and return how many of those frames carried audio.
    ///
    /// Silence is written (a sink must always receive a full block) but it is not
    /// counted: that is what lets the stats tell "an idle stream" apart from "the
    /// user's audio is playing".
    fn fill(&mut self, out: &mut [f32]) -> usize {
        let ch = self.channels;
        let need = out.len() / ch;
        let mut done = 0usize;
        let mut real = 0usize;
        while done < need {
            if self.cursor >= self.pending.len() {
                self.produce();
            }
            let avail = self.pending.len().saturating_sub(self.cursor) / ch;
            if avail == 0 {
                break;
            }
            let take = (need - done).min(avail);
            let cur = self.cursor;
            out[done * ch..(done + take) * ch]
                .copy_from_slice(&self.pending[cur..cur + take * ch]);
            real += take.min(self.pending_real.saturating_sub(cur / ch));
            self.cursor += take * ch;
            done += take;
        }
        real.min(need)
    }
}

/// Inline path: the caller drives the mix directly.
struct InlineStream {
    chain: Chain,
}

impl RenderStream for InlineStream {
    fn fill(&mut self, out: &mut [f32]) -> usize {
        self.chain.fill(out)
    }

    fn channels(&self) -> usize {
        self.chain.channels
    }
}

/// Decoupled path: the callback only pops the ring the pump thread fills.
///
/// The pump writes silence for blocks with no audio, so this stream reports every
/// frame it hands over as delivered — which is the truth from the device's point
/// of view (it is being fed, Windows keeps the endpoint active) even though the
/// mix counters know the blocks were empty.
struct RingStream {
    cons: HeapCons<f32>,
    channels: usize,
}

impl RenderStream for RingStream {
    fn fill(&mut self, out: &mut [f32]) -> usize {
        self.cons.pop_slice(out) / self.channels
    }

    fn channels(&self) -> usize {
        self.channels
    }
}

/// Handle for a locally generated stream: exercises the whole graph without a
/// network, which is exactly what Milestone 1 needs.
pub struct LocalSource {
    pub id: u32,
    pub handle: Arc<SourceHandle>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LocalSource {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.handle.set_streaming(false);
    }

    pub fn frames_in(&self) -> u64 {
        self.handle.snapshot().frames_in
    }
}

impl Drop for LocalSource {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What endpoint the engine is actually writing to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceStatus {
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub resampling: bool,
    pub decoupled: bool,
}

/// The hub's audio engine.
pub struct AudioEngine {
    cfg: EngineConfig,
    sink: Box<dyn AudioSink>,
    graph: Arc<Mutex<Graph>>,
    endpoints: Mutex<HashMap<u32, Arc<SourceEndpoint>>>,
    handles: Mutex<Vec<Arc<SourceHandle>>>,
    next_id: AtomicU32,
    master: Arc<AtomicU32>,
    counters: Arc<MixCounters>,
    tick: Arc<AtomicU64>,
    /// How much audio the pump keeps queued ahead of the device, in frames.
    fill_target: Arc<AtomicU64>,
    pump: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    playing: AtomicBool,
    canonical: PcmFormat,
}

impl AudioEngine {
    /// Build an engine around a sink, without starting playback.
    pub fn new(cfg: EngineConfig, sink: Box<dyn AudioSink>) -> BmpResult<Self> {
        let fmt = sink.format();
        if fmt.channels != STANDARD_CHANNELS {
            return Err(BmpError::FormatMismatch {
                expected: format!("{STANDARD_CHANNELS} channels"),
                got: format!("{} channels", fmt.channels),
            });
        }
        if fmt.sample_rate == 0 {
            return Err(BmpError::InvalidSampleRate(fmt.sample_rate));
        }
        let master = Arc::new(AtomicU32::new(cfg.master_gain.to_bits()));
        let tick = Arc::new(AtomicU64::new(cfg.tick_ms.max(1)));
        Ok(Self {
            cfg,
            sink,
            graph: Arc::new(Mutex::new(Graph {
                entries: Vec::new(),
            })),
            endpoints: Mutex::new(HashMap::new()),
            handles: Mutex::new(Vec::new()),
            next_id: AtomicU32::new(1),
            master,
            counters: Arc::new(MixCounters::default()),
            tick,
            fill_target: Arc::new(AtomicU64::new(0)),
            pump: None,
            stop: Arc::new(AtomicBool::new(false)),
            playing: AtomicBool::new(false),
            canonical: PcmFormat::standard(),
        })
    }

    /// Open the requested output device, falling back to a
    /// [`crate::sink::NullSink`] when the machine has no audio backend at all
    /// (CI, containers, a PC with no sound card).
    pub fn start(cfg: EngineConfig) -> BmpResult<Self> {
        let target: Option<DeviceInfo> = cfg
            .device
            .as_deref()
            .and_then(|n| crate::devices::select_device(Some(n)));
        let sink = crate::sink::device_sink(target.as_ref(), cfg.low_latency).map_err(|e| {
            log::info!("bmp: no output device ({e}); rendering to a null sink");
            e
        });
        let engine = match sink {
            Ok(s) => Self::new(cfg, s),
            Err(_) => Self::new(cfg, Box::new(crate::sink::NullSink::new())),
        }?;
        let mut engine = engine;
        engine.play()?;
        Ok(engine)
    }

    /// Convenience: `engine -> WAV file`, deterministic, no threads.
    ///
    /// `setup` returns whatever it created (a source handle, nothing, ...) and that
    /// value is held until rendering is done: a [`LocalSource`] stops its feeder
    /// thread when dropped, so returning it from the closure is the only way to
    /// keep a generated signal alive across the render.
    pub fn capture_wav<T>(
        cfg: EngineConfig,
        device_rate: u32,
        path: &std::path::Path,
        setup: impl FnOnce(&mut AudioEngine) -> BmpResult<T>,
        ms: u64,
    ) -> BmpResult<(crate::wav::WavData, EngineStats)> {
        let fmt = PcmFormat::new(device_rate, STANDARD_CHANNELS, SampleFormat::F32)?;
        let sink = FileSink::to_wav(path, fmt);
        let mut engine = Self::new(cfg, Box::new(sink))?;
        engine.play()?;
        let _keep = setup(&mut engine)?;
        engine.render_ms(ms)?;
        drop(_keep);
        let data = engine.finish_file()?;
        Ok((data, engine.stats()))
    }

    /// Start feeding the sink.
    pub fn play(&mut self) -> BmpResult<()> {
        if self.playing.load(Ordering::Relaxed) {
            return Ok(());
        }
        let device_rate = self.sink.format().sample_rate;
        let ch = self.canonical.channels as usize;
        let decoupled = self.sink.paces_realtime() && self.cfg.spawn_pump;
        let mut chain = Chain::new(
            self.graph.clone(),
            self.canonical,
            device_rate,
            self.cfg.mix,
            self.master.clone(),
            self.counters.clone(),
            self.tick.clone(),
        );
        // The ring carries device-rate audio: at least 4 blocks, normally ring_ms.
        let ring_frames = ((device_rate as u64 * self.cfg.ring_ms as u64 / 1000) as usize)
            .max(chain.block * 4)
            .next_power_of_two();
        // Capacity is only the ceiling. Filling it to the brim queued 341 ms of
        // audio ahead of the device at 48 kHz, which is latency nothing in the
        // config could shrink, so the pump stops at a target instead.
        let target_frames = ((device_rate as u64 * self.cfg.ring_fill_target_ms() as u64) / 1000)
            as usize;
        let target_frames = target_frames.max(chain.block).min(ring_frames);
        self.fill_target
            .store(target_frames as u64, Ordering::Relaxed);

        let stream: Box<dyn RenderStream> = if decoupled {
            let (mut prod, cons): (HeapProd<f32>, HeapCons<f32>) =
                HeapRb::<f32>::new(ring_frames * ch).split();
            let stop = self.stop.clone();
            let counters = self.sink.counters();
            let target = self.fill_target.clone();
            let step_frames =
                ((device_rate as u64 * RING_FILL_STEP_MS as u64) / 1000) as usize;
            let chunk = chain.block * ch;
            let handle = std::thread::Builder::new()
                .name("bmp-pump".into())
                .spawn(move || {
                    // Two blocks per tick so a late wake-up cannot starve the ring.
                    let mut buf = vec![0.0f32; chunk * 2];
                    let mut seen_underruns = counters.underruns();
                    while !stop.load(Ordering::Relaxed) {
                        let underruns = counters.underruns();
                        if underruns > seen_underruns {
                            // The device wants more cushion than the target
                            // gives it: grow the target (never past the ring
                            // capacity) until the ring stops running dry.
                            seen_underruns = underruns;
                            let grown = (target.load(Ordering::Relaxed) as usize)
                                .saturating_add(step_frames)
                                .min(ring_frames);
                            target.store(grown as u64, Ordering::Relaxed);
                        }
                        let room = (target
                            .load(Ordering::Relaxed)
                            .saturating_sub((prod.occupied_len() / ch) as u64)
                            as usize)
                            * ch;
                        // Whole frames only: `Chain::fill` leaves the tail of a
                        // partial frame untouched, and stale samples must never
                        // reach the device.
                        let want = (buf.len().min(room).min(prod.vacant_len()) / ch) * ch;
                        if want == 0 {
                            // Either the ring is already at its target, or the
                            // device is consuming slower than we produce: wait
                            // rather than push audio ahead of the timeline.
                            std::thread::sleep(std::time::Duration::from_millis(1));
                            continue;
                        }
                        chain.fill(&mut buf[..want]);
                        prod.push_slice(&buf[..want]);
                        std::thread::sleep(std::time::Duration::from_millis(chain.tick_ms()));
                    }
                })
                .map_err(BmpError::Io)?;
            self.pump = Some(handle);
            Box::new(RingStream {
                cons,
                channels: ch,
            })
        } else {
            Box::new(InlineStream { chain })
        };

        self.sink.start(stream)?;
        self.playing.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Stop the sink and the pump thread. Sources stay registered.
    pub fn stop(&mut self) -> BmpResult<()> {
        self.playing.store(false, Ordering::Relaxed);
        self.stop.store(true, Ordering::Relaxed);
        let r = self.sink.stop();
        if let Some(t) = self.pump.take() {
            let _ = t.join();
        }
        self.stop.store(false, Ordering::Relaxed);
        r
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    pub fn config(&self) -> &EngineConfig {
        &self.cfg
    }

    pub fn tick_ms(&self) -> u64 {
        self.tick.load(Ordering::Relaxed)
    }

    pub fn set_tick_ms(&mut self, ms: u64) {
        self.cfg.tick_ms = ms.max(1);
        self.tick.store(self.cfg.tick_ms, Ordering::Relaxed);
    }

    /// The endpoint the engine renders into.
    pub fn device(&self) -> DeviceStatus {
        let fmt = self.sink.format();
        DeviceStatus {
            name: self.sink.device_name(),
            sample_rate: fmt.sample_rate,
            channels: fmt.channels,
            resampling: fmt.sample_rate != self.canonical.sample_rate,
            decoupled: self.sink.paces_realtime() && self.cfg.spawn_pump,
        }
    }

    pub fn set_device_selection(&mut self, name: Option<String>) {
        self.cfg.device = name;
    }

    // -- sources -----------------------------------------------------------

    /// Register a remote stream. The returned endpoint is what the network layer
    /// feeds decoded PCM into; its `handle` is what the UI controls.
    pub fn add_source(
        &mut self,
        label: impl Into<String>,
        device_name: impl Into<String>,
        format: PcmFormat,
        target_ms: Option<u32>,
    ) -> BmpResult<Arc<SourceEndpoint>> {
        if !format.is_standard() {
            // Canonicalisation (rate, channels, width) is the codec layer's job.
            return Err(BmpError::FormatMismatch {
                expected: "48000 Hz stereo f32".into(),
                got: format!(
                    "{} Hz, {} ch, {:?}",
                    format.sample_rate, format.channels, format.format
                ),
            });
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (endpoint, player) = SourceEndpoint::new(
            id,
            label,
            device_name,
            format,
            target_ms.unwrap_or(self.cfg.buffer_ms),
        )?;
        let endpoint = Arc::new(endpoint);
        if let Ok(mut g) = self.graph.lock() {
            g.entries.push(Entry {
                player,
                endpoint: endpoint.clone(),
                buf: Vec::new(),
                real: 0,
            });
        }
        if let Ok(mut h) = self.handles.lock() {
            h.push(endpoint.handle.clone());
        }
        if let Ok(mut m) = self.endpoints.lock() {
            m.insert(id, endpoint.clone());
        }
        Ok(endpoint)
    }

    /// Detach a source and stop it contributing to the mix.
    pub fn remove_source(&mut self, id: u32) -> bool {
        let endpoint = self
            .endpoints
            .lock()
            .ok()
            .and_then(|mut m| m.remove(&id));
        match endpoint {
            None => false,
            Some(e) => {
                e.handle.set_streaming(false);
                e.handle.request_flush();
                if let Ok(mut g) = self.graph.lock() {
                    g.entries.retain(|ent| ent.player.handle.id != id);
                }
                if let Ok(mut h) = self.handles.lock() {
                    h.retain(|x| x.id != id);
                }
                true
            }
        }
    }

    pub fn source_ids(&self) -> Vec<u32> {
        self.endpoints
            .lock()
            .map(|m| {
                let mut v: Vec<u32> = m.keys().copied().collect();
                v.sort_unstable();
                v
            })
            .unwrap_or_default()
    }

    /// Look up an endpoint for the networking layer to feed.
    pub fn endpoint(&self, id: u32) -> Option<Arc<SourceEndpoint>> {
        self.endpoints.lock().ok().and_then(|m| m.get(&id).cloned())
    }

    pub fn handles(&self) -> Vec<Arc<SourceHandle>> {
        self.handles
            .lock()
            .map(|h| h.clone())
            .unwrap_or_default()
    }

    pub fn handle(&self, id: u32) -> Option<Arc<SourceHandle>> {
        self.handles
            .lock()
            .ok()
            .and_then(|h| h.iter().find(|x| x.id == id).cloned())
    }

    /// Set the volume of one incoming stream (acceptance criterion 6).
    pub fn set_source_gain(&self, id: u32, gain: f32) -> bool {
        match self.handle(id) {
            Some(h) => {
                h.set_gain(gain);
                true
            }
            None => false,
        }
    }

    pub fn set_source_muted(&self, id: u32, muted: bool) -> bool {
        match self.handle(id) {
            Some(h) => {
                h.set_muted(muted);
                true
            }
            None => false,
        }
    }

    /// Mute every incoming stream, without touching Windows' own audio.
    pub fn set_all_muted(&self, muted: bool) {
        for h in self.handles() {
            h.set_muted(muted);
        }
    }

    pub fn set_master_gain(&self, gain: f32) {
        let g = if gain.is_finite() {
            gain.clamp(0.0, 1.5)
        } else {
            0.0
        };
        self.master.store(g.to_bits(), Ordering::Relaxed);
    }

    pub fn master_gain(&self) -> f32 {
        f32::from_bits(self.master.load(Ordering::Relaxed))
    }

    /// Push a locally generated signal through the graph, bypassing the network.
    pub fn add_local_source(&mut self, label: &str, signal: Signal) -> BmpResult<LocalSource> {
        let endpoint = self.add_source(label, "local", self.canonical, Some(self.cfg.buffer_ms))?;
        let id = endpoint.handle.id;
        let handle = endpoint.handle.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let mut gen = Generator::new(signal, self.canonical);
        let tick = std::time::Duration::from_millis(bmp_common::PACKET_MS as u64);
        let thread = std::thread::Builder::new()
            .name("bmp-local-src".into())
            .spawn(move || {
                let mut seq = 0u64;
                while !thread_stop.load(Ordering::Relaxed) {
                    let pcm = gen.next(FRAMES_PER_PACKET);
                    endpoint.feed(seq, now_us(), &pcm);
                    seq += 1;
                    std::thread::sleep(tick);
                }
            })
            .map_err(BmpError::Io)?;
        Ok(LocalSource {
            id,
            handle,
            stop,
            thread: Some(thread),
        })
    }

    // -- on-demand rendering ----------------------------------------------

    /// Ask an on-demand sink for `frames` of audio. Device sinks refuse.
    pub fn render_frames(&mut self, frames: usize) -> BmpResult<usize> {
        self.sink.render_frames(frames)
    }

    pub fn render_ms(&mut self, ms: u64) -> BmpResult<usize> {
        let frames = (self.sink.format().sample_rate as u64 * ms / 1000) as usize;
        self.render_frames(frames)
    }

    /// Samples captured by an on-demand sink so far.
    pub fn samples(&self) -> Vec<f32> {
        self.sink.samples()
    }

    pub fn sink_stats(&self) -> crate::sink::SinkStats {
        self.sink.stats()
    }

    pub fn sink_frames(&self) -> u64 {
        self.sink.counters().frames()
    }

    /// How much audio the pump currently keeps queued ahead of the device, in
    /// frames. Starts at the configured cushion and grows when the device
    /// underruns, never past the ring capacity. Zero until [`AudioEngine::play`]
    /// has run.
    pub fn fill_target_frames(&self) -> usize {
        self.fill_target.load(Ordering::Relaxed) as usize
    }

    /// Stop an on-demand sink and take its WAV. Empty for device sinks.
    pub fn finish_file(&mut self) -> BmpResult<crate::wav::WavData> {
        match self.sink.as_mut().finish_file() {
            Some(r) => r,
            None => Ok(crate::wav::WavData {
                format: self.sink.format(),
                samples: Vec::new(),
            }),
        }
    }

    // -- status ------------------------------------------------------------

    pub fn source_snapshots(&self) -> Vec<SourceSnapshot> {
        self.handles().iter().map(|h| h.snapshot()).collect()
    }

    pub fn stats(&self) -> EngineStats {
        let sink = self.sink.stats();
        let sources = self.source_snapshots();
        let mean = if sources.is_empty() {
            0.0
        } else {
            sources.iter().map(|s| s.latency.mean_ms as f64).sum::<f64>() / sources.len() as f64
        };
        let max = sources
            .iter()
            .map(|s| s.latency.max_ms)
            .fold(0.0f32, f32::max);
        EngineStats {
            running: self.playing.load(Ordering::Relaxed) && sink.running,
            device: sink.device,
            sample_rate: sink.sample_rate,
            channels: sink.channels,
            resampling: sink.sample_rate != self.canonical.sample_rate,
            master_gain: self.master_gain(),
            frames_output: sink.frames,
            underruns: sink.underrun_blocks,
            peak: f32::from_bits(self.counters.peak.load(Ordering::Relaxed)),
            clipped_blocks: self.counters.clipped_blocks.load(Ordering::Relaxed),
            starved_blocks: self.counters.starved_blocks.load(Ordering::Relaxed),
            mix_blocks: self.counters.blocks.load(Ordering::Relaxed),
            silence_frames: sink.silence_frames,
            mean_latency_ms: mean as f32,
            max_latency_ms: max,
            decoupled: self.sink.paces_realtime() && self.cfg.spawn_pump,
            sources,
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
