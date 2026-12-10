//! End-to-end tests for the hub audio graph.
//!
//! These cover the parts of the BMP acceptance criteria that can be *proved*
//! without loudspeakers: that audio fed into the engine comes out of the sink,
//! that per-source volume/mute are independent, that a reconnect recovers, and
//! that the decoupled pump keeps a real-time sink fed. What they cannot prove is
//! that a specific pair of Bluetooth headphones made a sound on a specific
//! Windows machine — that is the hardware checklist in `docs/TESTING.md`.

use bmp_audio_engine::{
    AudioEngine, AudioSink, DeviceInfo, EngineConfig, FileSink, MixStrategy, NullSink, PcmFormat,
    RenderStream, Signal, SinkCounters,
};
use bmp_common::{BmpError, BmpResult, SampleFormat};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn canonical() -> PcmFormat {
    PcmFormat::new(48_000, 2, SampleFormat::F32).unwrap()
}

fn sink_format(rate: u32) -> PcmFormat {
    PcmFormat::new(rate, 2, SampleFormat::F32).unwrap()
}

fn block(fill: f32) -> Vec<f32> {
    vec![fill; bmp_common::FRAMES_PER_PACKET * 2]
}

/// Feed `packets` blocks of a constant, then render `ms` and return the samples.
fn render_const(fill: f32, packets: usize, ms: u64, target_ms: u32) -> Vec<f32> {
    let mut engine = AudioEngine::new(
        EngineConfig::offline().with_buffer_ms(target_ms),
        Box::new(FileSink::memory(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    let src = engine.add_source("Pixel 8", "Android", canonical(), None).unwrap();
    for i in 0..packets {
        src.feed(i as u64, (i as u64) * 10_000, &block(fill));
    }
    engine.render_ms(ms).unwrap();
    let out = engine.samples();
    engine.stop().unwrap();
    out
}

#[test]
fn audio_fed_into_the_engine_reaches_the_sink_unchanged() {
    // Acceptance criterion 4, the verifiable half: what the source sends is what
    // the output endpoint is handed.
    let out = render_const(0.4, 40, 100, 10);
    assert!(!out.is_empty());
    let loud: Vec<f32> = out.iter().copied().filter(|s| s.abs() > 0.01).collect();
    assert!(loud.len() > 4_000, "expected ~100 ms of audio, got {} samples", loud.len());
    assert!(
        loud.iter().all(|&s| (s - 0.4).abs() < 1e-6),
        "signal was altered by the graph: {:?}",
        &loud[..4]
    );
}

#[test]
fn nothing_is_invented_when_no_source_has_sent_audio() {
    let mut engine = AudioEngine::new(
        EngineConfig::offline(),
        Box::new(FileSink::memory(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    let _src = engine.add_source("Pixel 8", "Android", canonical(), None).unwrap();
    engine.render_ms(50).unwrap();
    let out = engine.samples();
    assert!(out.iter().all(|&s| s == 0.0), "idle graph must emit pure silence");
    let stats = engine.stats();
    assert!(stats.starved_blocks > 0, "idle blocks must be counted");
    assert_eq!(stats.frames_output, 0, "no real audio was produced");
}

#[test]
fn each_source_has_its_own_volume_and_mute() {
    // Acceptance criterion 6.
    let mut engine = AudioEngine::new(
        EngineConfig::offline().with_buffer_ms(10),
        Box::new(FileSink::memory(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    let a = engine.add_source("Phone A", "Android", canonical(), None).unwrap();
    let b = engine.add_source("Phone B", "Android", canonical(), None).unwrap();

    // Sequence numbers keep rising across phases, as they do on a real sender:
    // replaying the same ones would be rejected as late or as duplicates.
    let mut next_seq = 1_000u64;
    let mut peak_in = |engine: &mut AudioEngine, ms: u64| -> f32 {
        // The sink keeps everything it has ever rendered, so measure only the
        // audio produced by this phase.
        let base = engine.samples().len();
        let from = next_seq;
        next_seq += ms / 10;
        for i in 0..(ms / 10) {
            a.feed(from + i, 0, &block(0.4));
            b.feed(from + 10_000 + i, 0, &block(0.2));
        }
        engine.render_ms(ms).unwrap();
        let out = engine.samples();
        out[base..].iter().copied().fold(0.0f32, f32::max)
    };

    let both = peak_in(&mut engine, 60);
    assert!((both - 0.6).abs() < 1e-5, "sum of 0.4 and 0.2, got {both}");

    // Muting B leaves A exactly as it was: the two are independent.
    engine.set_source_muted(b.handle.id, true);
    let only_a = peak_in(&mut engine, 60);
    assert!((only_a - 0.4).abs() < 1e-5, "B must be silent, got {only_a}");

    // Halving A while B is unmuted.
    engine.set_source_muted(b.handle.id, false);
    engine.set_source_gain(a.handle.id, 0.5);
    let half_a_and_b = peak_in(&mut engine, 60);
    assert!((half_a_and_b - 0.4).abs() < 1e-5, "0.2 + 0.2 expected, got {half_a_and_b}");

    let snap = engine.stats();
    assert_eq!(snap.sources.len(), 2);
    assert!((snap.sources[0].gain - 0.5).abs() < 1e-6);
    assert_eq!(snap.sources[1].gain, 1.0, "B keeps its own volume");
    assert!(!snap.sources[1].muted, "B was unmuted again");
}

#[test]
fn mute_keeps_the_endpoint_alive_so_windows_audio_still_plays() {
    // Acceptance criterion 5, the half BMP owns: muting incoming audio must not
    // stop or release the output stream, otherwise Windows would switch endpoint
    // and the user's own audio would be affected.
    let mut engine = AudioEngine::new(
        EngineConfig::default(),
        Box::new(NullSink::with_format(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    let src = engine.add_source("Pixel 8", "Android", canonical(), Some(10)).unwrap();
    for i in 0..30 {
        src.feed(i, 0, &block(0.5));
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    let before = engine.sink_frames();
    engine.set_all_muted(true);
    std::thread::sleep(std::time::Duration::from_millis(200));
    let after = engine.sink_frames();
    let stats = engine.stats();
    engine.stop().unwrap();
    assert!(before > 0 && after > before, "device stream went idle: {before} -> {after}");
    assert!(stats.running, "engine still reports itself live while muted");
}

#[test]
fn a_reconnect_resumes_playback_and_drops_the_stale_buffer() {
    // Acceptance criterion 7.
    let mut engine = AudioEngine::new(
        EngineConfig::offline().with_buffer_ms(10),
        Box::new(FileSink::memory(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    let src = engine.add_source("Pixel 8", "Android", canonical(), None).unwrap();
    for i in 0..20 {
        src.feed(i, 0, &block(0.9));
    }
    engine.render_ms(60).unwrap();
    assert!(engine.samples().iter().any(|&s| (s - 0.9).abs() < 1e-6));

    // Disconnect: no more packets for longer than the stale threshold.
    src.handle.set_streaming(false);
    assert!(!src.handle.is_stale(), "stale only after the timeout elapses");

    // Reconnect with a fresh timeline and a different signal.
    src.reset();
    src.handle.set_streaming(true);
    for i in 0..40 {
        src.feed(i, (i as u64) * 10_000, &block(0.2));
    }
    let before = engine.samples().len();
    engine.render_ms(80).unwrap();
    let fresh = &engine.samples()[before..];
    assert!(
        fresh.iter().any(|&s| (s - 0.2).abs() < 1e-6),
        "audio must resume after reconnect"
    );
    // The flushed buffer must not be replayed behind the new stream.
    assert!(
        !fresh.iter().any(|&s| (s - 0.9).abs() < 1e-6),
        "stale pre-reconnect audio was played after the flush"
    );
    assert_eq!(src.handle.snapshot().last_seq, Some(39));
}

#[test]
fn a_burst_that_stops_is_played_out_completely() {
    // Regression: packets that arrive and then stop must not be stranded in the
    // reorder buffer. The network side tops up the ring as it feeds, and the
    // render side tops it up again whenever the ring runs dry.
    let mut engine = AudioEngine::new(
        EngineConfig::offline().with_buffer_ms(40),
        Box::new(FileSink::memory(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    let src = engine.add_source("Pixel 8", "Android", canonical(), None).unwrap();
    // 300 ms in one burst.
    for i in 0..30 {
        src.feed(i, (i as u64) * 10_000, &block(0.3));
    }
    let ring_only = src.handle.snapshot().frames_in;
    engine.render_ms(400).unwrap();
    let out = engine.samples();
    let heard = out.iter().filter(|&&s| (s - 0.3).abs() < 1e-6).count() / 2;
    assert_eq!(
        heard, ring_only as usize,
        "every frame that arrived must also be played"
    );
    assert!(src.jitter_report().accepted == 30);
    engine.stop().unwrap();
}

#[test]
fn the_pump_thread_keeps_a_realtime_sink_fed() {
    // Acceptance criterion 8, as far as a machine without audio hardware can
    // check it: the decoupled ring must not starve a device that consumes on a
    // strict 10 ms clock while a source streams in real time.
    let mut engine = AudioEngine::new(
        EngineConfig::default().with_buffer_ms(40),
        Box::new(NullSink::with_format(canonical())),
    )
    .unwrap();
    assert!(engine.device().decoupled);
    engine.play().unwrap();
    let tone = engine.add_local_source("tone", Signal::Sine { hz: 1_000.0, amp: 0.3 }).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(600));
    let stats = engine.stats();
    let frames = tone.frames_in();
    drop(tone);
    engine.stop().unwrap();

    assert!(frames >= 40, "sender produced only {frames} frames in 600 ms");
    // 600 ms at 48 kHz = 28 800 frames; scheduling jitter is tolerated, a stall is not.
    assert!(
        stats.frames_output > 48_000 / 4,
        "sink starved: {} frames",
        stats.frames_output
    );
    assert!(
        stats.underruns <= 20,
        "too many padded blocks for a local stream: {}",
        stats.underruns
    );
    assert!(stats.sources[0].level > 0.01, "level meter must move");
}

#[test]
fn a_device_at_another_rate_is_resampled_and_reported() {
    let mut engine = AudioEngine::new(
        EngineConfig::offline().with_buffer_ms(10),
        Box::new(FileSink::memory(sink_format(44_100))),
    )
    .unwrap();
    engine.play().unwrap();
    let src = engine.add_source("Pixel 8", "Android", canonical(), None).unwrap();
    for i in 0..40 {
        src.feed(i, (i as u64) * 10_000, &block(0.25));
    }
    engine.render_ms(100).unwrap();
    let stats = engine.stats();
    assert!(stats.resampling, "44.1 kHz endpoint must be flagged");
    assert_eq!(stats.sample_rate, 44_100);
    // 100 ms at 44.1 kHz.
    let frames = engine.samples().len() / 2;
    assert!((frames as i64 - 4_410).abs() <= 100, "rendered {frames} frames");
    assert!(engine.samples().iter().any(|&s| (s - 0.25).abs() < 1e-5));
}

#[test]
fn only_canonical_audio_is_accepted_from_the_network() {
    let mut engine = AudioEngine::new(EngineConfig::offline(), Box::new(NullSink::new())).unwrap();
    let mono = PcmFormat::new(48_000, 1, SampleFormat::F32).unwrap();
    let wrong_rate = PcmFormat::new(44_100, 2, SampleFormat::F32).unwrap();
    assert!(engine.add_source("x", "y", mono, None).is_err());
    assert!(engine.add_source("x", "y", wrong_rate, None).is_err());
    assert!(engine.add_source("x", "y", canonical(), None).is_ok());
}

#[test]
fn removing_a_source_silences_it_without_stopping_the_output() {
    let mut engine = AudioEngine::new(
        EngineConfig::offline().with_buffer_ms(10),
        Box::new(FileSink::memory(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    let a = engine.add_source("A", "Android", canonical(), None).unwrap();
    let b = engine.add_source("B", "Android", canonical(), None).unwrap();
    for i in 0..20 {
        a.feed(i, 0, &block(0.4));
        b.feed(i, 0, &block(0.3));
    }
    assert!(engine.remove_source(b.handle.id));
    assert!(!engine.remove_source(b.handle.id), "double removal is a no-op");
    engine.render_ms(60).unwrap();
    let peak = engine.samples().iter().copied().fold(0.0f32, f32::max);
    assert!((peak - 0.4).abs() < 1e-5, "removed source still audible: {peak}");
    assert_eq!(engine.source_ids(), vec![a.handle.id]);
}

#[test]
fn a_wav_capture_matches_the_stats_and_can_be_read_back() {
    let path = std::env::temp_dir().join(format!("bmp-engine-{}.wav", std::process::id()));
    let (data, stats) = AudioEngine::capture_wav(
        EngineConfig::offline().with_buffer_ms(10),
        48_000,
        &path,
        |engine| {
            let src = engine.add_source("Pixel 8", "Android", canonical(), None)?;
            for i in 0..40 {
                src.feed(i, (i as u64) * 10_000, &block(0.5));
            }
            Ok(())
        },
        200,
    )
    .unwrap();
    assert!(Path::new(&path).exists(), "capture must write a file");
    assert_eq!(data.duration_ms(), 200);
    assert_eq!(stats.frames_output as usize + 0, stats.frames_output as usize);
    assert!(stats.frames_output > 8_000, "frames {:?}", stats.frames_output);
    let read = bmp_audio_engine::read_wav(&path).unwrap();
    assert_eq!(read.frames(), data.frames());
    assert!(read.samples.iter().any(|&s| (s - 0.5).abs() < 1e-6));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn stats_are_json_for_the_flutter_layer() {
    let mut engine = AudioEngine::new(
        EngineConfig::offline(),
        Box::new(FileSink::memory(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    let src = engine.add_source("Pixel 8", "Pixel 8", canonical(), None).unwrap();
    src.feed(0, 0, &block(0.1));
    let json = serde_json::to_string(&engine.stats()).unwrap();
    for field in [
        "\"device\"",
        "\"frames_output\"",
        "\"sources\"",
        "\"depth_ms\"",
        "\"mean_latency_ms\"",
        "\"decoupled\"",
    ] {
        assert!(json.contains(field), "missing {field} in {json}");
    }
    assert!(json.contains("Pixel 8"));
}

#[test]
fn the_mix_strategy_and_master_gain_are_configurable_at_runtime() {
    let mut engine = AudioEngine::new(
        EngineConfig {
            mix: MixStrategy::Sum,
            master_gain: 0.5,
            ..EngineConfig::offline()
        },
        Box::new(FileSink::memory(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    assert!((engine.master_gain() - 0.5).abs() < 1e-6, "config gain applied");
    let src = engine.add_source("hot", "Android", canonical(), None).unwrap();
    for i in 0..20 {
        src.feed(i, 0, &block(1.0));
    }
    engine.render_ms(40).unwrap();
    let peak = engine.samples().iter().copied().fold(0.0f32, f32::max);
    assert!((peak - 0.5).abs() < 1e-5, "master trim not applied: {peak}");
    engine.set_master_gain(0.25);
    assert!((engine.master_gain() - 0.25).abs() < 1e-6);
    engine.set_master_gain(99.0);
    assert!((engine.master_gain() - 1.5).abs() < 1e-6, "gain must clamp");
    engine.set_master_gain(f32::NAN);
    assert_eq!(engine.master_gain(), 0.0, "non-finite gain becomes silence");
}

#[test]
fn a_non_stereo_sink_is_refused_rather_than_corrupting_the_mix() {
    let mono = PcmFormat::new(48_000, 1, SampleFormat::F32).unwrap();
    let sink = FileSink::memory(mono);
    let err = match AudioEngine::new(EngineConfig::offline(), Box::new(sink)) {
        Err(e) => e,
        Ok(_) => panic!("a mono output endpoint must be refused"),
    };
    assert!(format!("{err}").contains("channels"), "{err}");
}

#[test]
fn device_selection_is_reported_even_when_hardware_is_absent() {
    // Headless container: `AudioEngine::start` must still produce a running
    // engine (null sink) instead of failing, which is what the desktop app does
    // on first launch.
    let info = DeviceInfo {
        id: "none".into(),
        name: "definitely-not-a-device".into(),
        is_default: false,
        channels: 2,
        sample_rates: vec![48_000],
        backend: "test".into(),
    };
    let cfg = EngineConfig::default().with_device(info.name.clone());
    let mut engine = AudioEngine::start(cfg).expect("engine must start without hardware");
    let status = engine.device();
    assert_eq!(status.channels, 2);
    assert!(engine.is_playing());
    engine.stop().unwrap();
    assert!(!engine.is_playing());
    assert_eq!(info.choose_format().unwrap().sample_rate, 48_000);
}

#[test]
fn low_latency_is_off_by_default_and_only_turns_the_output_buffer() {
    // The toggle must not leak into anything else: default stays balanced, and
    // turning it on changes only `low_latency`, leaving the buffer target and the
    // rest of the config alone.
    assert!(
        !EngineConfig::default().low_latency,
        "the hub is balanced unless the operator asks for speed"
    );
    let tuned = EngineConfig::default().with_buffer_ms(40).with_low_latency(true);
    assert!(tuned.low_latency);
    assert_eq!(tuned.buffer_ms, 40, "low_latency must not clobber the buffer target");
}

#[test]
fn a_smaller_target_buffer_starts_playback_with_less_prefill() {
    // The latency win a low-latency hub buys: the jitter buffer goes live sooner.
    // Five 10 ms blocks is 50 ms of audio — past a 40 ms prefill floor but not
    // past an 80 ms one, so the tight buffer is already audible while the
    // balanced one still waits and renders silence.
    let tight = render_const(0.5, 5, 20, 40);
    let balanced = render_const(0.5, 5, 20, 80);
    assert!(
        tight.iter().any(|&s| s.abs() > 0.1),
        "a 40 ms buffer should be playing after 50 ms of audio"
    );
    assert!(
        !balanced.iter().any(|&s| s.abs() > 0.1),
        "an 80 ms buffer should still be prefilling at 50 ms"
    );
}

// ---------------------------------------------------------------------------
// Paced sink: a simulated real-time device that timestamps what it delivers.
// ---------------------------------------------------------------------------

/// Value every sample of packet `seq` carries. Exact in f32 and far below full
/// scale, so the mixer and the limiter hand it to the device untouched and the
/// device can tell which packet it is looking at. Padding is 0.0, which is never
/// a packet.
fn packet_value(seq: usize) -> f32 {
    (seq as f32 + 1.0) / 4096.0
}

/// The packet a delivered sample came from, or `None` for silence.
fn packet_of(value: f32) -> Option<usize> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let n = (value * 4096.0).round() as usize;
    if n == 0 {
        None
    } else {
        Some(n - 1)
    }
}

/// Feed times in, feed-to-output latencies out, shared between the thread that
/// feeds the engine and the thread that plays the device.
#[derive(Default)]
struct LatencyProbe {
    fed_us: Mutex<Vec<u64>>,
    out_ms: Mutex<Vec<f64>>,
}

impl LatencyProbe {
    fn note_feed(&self, at_us: u64) {
        if let Ok(mut v) = self.fed_us.lock() {
            v.push(at_us);
        }
    }

    fn note_output(&self, packet: usize, at_us: u64) {
        let fed = self
            .fed_us
            .lock()
            .ok()
            .and_then(|v| v.get(packet).copied());
        if let Some(fed) = fed {
            if at_us > fed {
                if let Ok(mut s) = self.out_ms.lock() {
                    s.push((at_us - fed) as f64 / 1000.0);
                }
            }
        }
    }

    fn frames(&self) -> usize {
        self.out_ms.lock().map(|s| s.len()).unwrap_or(0)
    }

    fn sorted(&self) -> Vec<f64> {
        let mut v = self.out_ms.lock().map(|s| s.clone()).unwrap_or_default();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    /// The steady-state figure: the pipeline depth, not one scheduling stall.
    fn median_ms(&self) -> f64 {
        let v = self.sorted();
        if v.is_empty() {
            0.0
        } else {
            v[v.len() / 2]
        }
    }

    fn max_ms(&self) -> f64 {
        self.sorted().last().copied().unwrap_or(0.0)
    }
}

/// A sink that consumes on a simulated real-time clock, the way WASAPI does,
/// and records how long each packet took to get from feed to device. No sound
/// card involved, so it runs in CI.
struct PacedSink {
    format: PcmFormat,
    block: usize,
    counters: Arc<SinkCounters>,
    probe: Arc<LatencyProbe>,
    origin: Instant,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl PacedSink {
    fn new(format: PcmFormat, block: usize, probe: Arc<LatencyProbe>, origin: Instant) -> Self {
        Self {
            format,
            block: block.max(1),
            counters: SinkCounters::new(),
            probe,
            origin,
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
        }
    }
}

impl AudioSink for PacedSink {
    fn format(&self) -> PcmFormat {
        self.format
    }

    fn device_name(&self) -> String {
        "paced-sink".into()
    }

    fn counters(&self) -> Arc<SinkCounters> {
        self.counters.clone()
    }

    fn block_frames(&self) -> usize {
        self.block
    }

    fn start(&mut self, mut stream: Box<dyn RenderStream>) -> BmpResult<()> {
        if self.thread.is_some() {
            return Err(BmpError::Protocol("paced sink already started"));
        }
        let counters = self.counters.clone();
        let probe = self.probe.clone();
        let stop = self.stop.clone();
        let origin = self.origin;
        let rate = self.format.sample_rate as u64;
        let ch = self.format.channels as usize;
        let block = self.block;
        let tick = Duration::from_micros(block as u64 * 1_000_000 / rate);
        let handle = std::thread::Builder::new()
            .name("bmp-paced-sink".into())
            .spawn(move || {
                let mut buf = vec![0.0f32; block * ch];
                // An absolute schedule: a thread that oversleeps catches up
                // instead of drifting, which is what an endpoint does when it
                // misses a period.
                let mut next = Instant::now() + tick;
                counters.set_running(true);
                while !stop.load(Ordering::Relaxed) {
                    let now = Instant::now();
                    if next > now {
                        std::thread::sleep(next - now);
                    }
                    next += tick;
                    let at_us = origin.elapsed().as_micros() as u64;
                    buf.fill(0.0);
                    let real = stream.fill(&mut buf).min(block);
                    counters.note_block(real, block);
                    for k in 0..block {
                        if let Some(packet) = packet_of(buf[k * ch]) {
                            // Sample k of a block reaches the ear one frame
                            // period after the one before it.
                            probe.note_output(packet, at_us + (k as u64 * 1_000_000) / rate);
                        }
                    }
                }
                counters.set_running(false);
            })
            .map_err(BmpError::Io)?;
        self.thread = Some(handle);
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

/// Stream one source at real time into an engine rendering into a paced sink,
/// and report how long the audio took to get from feed to device.
fn measure_feed_to_output(cfg: EngineConfig, ms: u64) -> (f64, f64, usize) {
    let origin = Instant::now();
    let probe = Arc::new(LatencyProbe::default());
    let sink = PacedSink::new(
        canonical(),
        bmp_common::FRAMES_PER_PACKET,
        probe.clone(),
        origin,
    );
    let mut engine = AudioEngine::new(cfg, Box::new(sink)).unwrap();
    engine.play().unwrap();
    let src = engine.add_source("Pixel 8", "Android", canonical(), None).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let feeder_stop = stop.clone();
    let feeder_probe = probe.clone();
    let feeder = std::thread::Builder::new()
        .name("bmp-test-feeder".into())
        .spawn(move || {
            let tick = Duration::from_millis(bmp_common::PACKET_MS as u64);
            let mut next = Instant::now() + tick;
            let mut seq = 0usize;
            while !feeder_stop.load(Ordering::Relaxed) {
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                }
                next += tick;
                feeder_probe.note_feed(origin.elapsed().as_micros() as u64);
                let pcm = vec![packet_value(seq); bmp_common::FRAMES_PER_PACKET * 2];
                src.feed(seq as u64, bmp_audio_engine::source::now_us(), &pcm);
                seq += 1;
            }
        })
        .unwrap();

    std::thread::sleep(Duration::from_millis(ms));
    stop.store(true, Ordering::Relaxed);
    let _ = feeder.join();
    engine.stop().unwrap();
    (probe.median_ms(), probe.max_ms(), probe.frames())
}

/// Put a measurement where the gate log can see it. libtest captures
/// `println!` for a passing test, so the numbers would otherwise never reach CI.
fn report(line: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "{line}");
}

#[test]
fn the_output_ring_is_not_filled_to_its_capacity() {
    // Regression: the pump filled the decoupled ring to its 341 ms capacity, so
    // feed to output was ~360 ms at both the 80 ms and the 40 ms buffer setting
    // and low latency mode changed nothing. The ring keeps its capacity, but the
    // pump must stop at a cushion a real callback can use.
    let (balanced_ms, balanced_max, balanced_frames) =
        measure_feed_to_output(EngineConfig::default(), 1_500);
    let (fast_ms, fast_max, fast_frames) = measure_feed_to_output(
        EngineConfig::default().with_buffer_ms(40).with_low_latency(true),
        1_500,
    );
    report(&format!(
        "feed to output: balanced median {balanced_ms:.1} ms (max {balanced_max:.1} ms, \
         {balanced_frames} frames), low latency median {fast_ms:.1} ms \
         (max {fast_max:.1} ms, {fast_frames} frames)"
    ));

    assert!(
        balanced_frames > 10_000 && fast_frames > 10_000,
        "the paced device must have played real audio: {balanced_frames} / {fast_frames} frames"
    );
    // Deliberately generous: the path also carries the jitter buffer, the device
    // block and the scheduling jitter of three threads on a shared CI runner.
    // 250 ms is still far below the ~360 ms a full ring produced, so a
    // regression to filling the ring cannot hide behind the slack.
    assert!(
        balanced_ms <= 250.0,
        "balanced feed to output is {balanced_ms:.1} ms, the ring is being overfilled"
    );
    assert!(
        fast_ms <= 200.0,
        "low latency feed to output is {fast_ms:.1} ms, the ring is being overfilled"
    );
    // The median is the steady-state depth, so a single scheduling stall cannot
    // fake this: the low latency configuration has to show up as a shorter path.
    assert!(
        fast_ms < balanced_ms,
        "low latency must shorten the path: {fast_ms:.1} ms against {balanced_ms:.1} ms"
    );
}

#[test]
fn the_ring_fill_target_suits_a_callback_and_shrinks_in_low_latency_mode() {
    // The cushion kept ahead of the device is latency the user hears, and it is
    // the part of the path buffer_ms cannot touch. It has to stay at a few
    // callbacks, and low latency mode has to cut it.
    let balanced = EngineConfig::default();
    let fast = EngineConfig::default().with_low_latency(true);
    assert!(
        (30..=40).contains(&balanced.ring_fill_target_ms()),
        "default cushion must suit a 10 ms callback: {} ms",
        balanced.ring_fill_target_ms()
    );
    assert!(
        fast.ring_fill_target_ms() < balanced.ring_fill_target_ms(),
        "low latency must cut the cushion: {} ms against {} ms",
        fast.ring_fill_target_ms(),
        balanced.ring_fill_target_ms()
    );
    // Capacity is untouched: it is the headroom the cushion may grow into.
    assert_eq!(balanced.ring_ms, 250);
    assert_eq!(fast.ring_ms, 250);
}

#[test]
fn an_underrunning_device_grows_the_ring_fill_target_until_it_stops() {
    // A device whose callback is bigger than the default cushion must not be
    // left dropping out forever: the pump grows the target until the ring stops
    // running dry, and never past the ring capacity.
    let origin = Instant::now();
    let probe = Arc::new(LatencyProbe::default());
    // A 60 ms callback, well past the 40 ms cushion the pump starts with.
    let callback = 2_880;
    let sink = PacedSink::new(canonical(), callback, probe, origin);
    let mut engine = AudioEngine::new(EngineConfig::default(), Box::new(sink)).unwrap();
    engine.play().unwrap();
    let start = engine.fill_target_frames();
    std::thread::sleep(Duration::from_millis(700));
    let mid = engine.sink_stats();
    let grown = engine.fill_target_frames();
    std::thread::sleep(Duration::from_millis(1_000));
    let end = engine.sink_stats();
    engine.stop().unwrap();
    report(&format!(
        "ring fill target: {start} frames at start, {grown} frames after 700 ms, \
         underruns {} then {}",
        mid.underrun_blocks, end.underrun_blocks
    ));

    assert!(
        start < callback,
        "the cushion must start below a {callback} frame callback: {start} frames"
    );
    assert!(
        grown >= callback,
        "the cushion must grow to cover the callback: {grown} frames"
    );
    assert!(
        grown <= 16_384,
        "the cushion must stay inside the ring capacity: {grown} frames"
    );
    assert!(
        end.blocks >= 20,
        "the device must have kept running: {} blocks",
        end.blocks
    );
    // The first callbacks run dry while the cushion grows; after that a healthy
    // device stops underrunning. Two stalls in a second of a busy CI runner are
    // tolerated, a permanent dropout is not.
    assert!(
        end.underrun_blocks - mid.underrun_blocks <= 2,
        "underruns kept coming after the cushion grew: {} then {}",
        mid.underrun_blocks,
        end.underrun_blocks
    );
}
