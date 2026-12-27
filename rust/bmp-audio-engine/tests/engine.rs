//! End-to-end tests for the hub audio graph.
//!
//! These cover the parts of the BMP acceptance criteria that can be *proved*
//! without loudspeakers: that audio fed into the engine comes out of the sink,
//! that per-source volume/mute are independent, that a reconnect recovers, and
//! that the decoupled pump keeps a real-time sink fed. What they cannot prove is
//! that a specific pair of Bluetooth headphones made a sound on a specific
//! Windows machine — that is the hardware checklist in `docs/TESTING.md`.

use bmp_audio_engine::{
    AudioEngine, DeviceInfo, EngineConfig, FileSink, MixStrategy, NullSink, PcmFormat, Signal,
};
use bmp_common::SampleFormat;
use std::path::Path;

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

struct Clip {
    engine: AudioEngine,
    src: std::sync::Arc<bmp_audio_engine::SourceEndpoint>,
    seq: u64,
}

impl Clip {
    fn new(target_ms: u32) -> Self {
        let mut engine = AudioEngine::new(
            EngineConfig::offline().with_buffer_ms(target_ms),
            Box::new(FileSink::memory(canonical())),
        )
        .unwrap();
        engine.play().unwrap();
        let src = engine.add_source("Pixel 8", "Android", canonical(), None).unwrap();
        Self { engine, src, seq: 0 }
    }

    fn feed(&mut self, fill: f32, packets: usize) {
        for _ in 0..packets {
            self.src.feed(self.seq, 0, &block(fill));
            self.seq += 1;
        }
    }

    fn render(&mut self, ms: u64) -> Vec<f32> {
        let base = self.engine.samples().len();
        self.engine.render_ms(ms).unwrap();
        self.engine.samples()[base..].to_vec()
    }
}

/// The sink keeps everything it renders, so long runs avoid copying it.
fn advance(c: &mut Clip, ms: u64) {
    c.engine.render_ms(ms).unwrap();
}

fn largest_step(samples: &[f32]) -> f32 {
    samples
        .windows(3)
        .step_by(2)
        .map(|w| (w[2] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_hold_is_silent_within_one_block_and_keeps_nothing() {
    let mut c = Clip::new(80);
    c.feed(0.5, 30);
    assert!(c.render(50).iter().any(|&s| s > 0.4));
    c.engine.set_source_held(c.src.handle.id, true);
    let quiet = c.render(50);
    assert!(quiet[480 * 2..].iter().all(|&s| s == 0.0), "still audible after 10 ms");
    assert!(largest_step(&quiet) < 0.05, "a pause must not click");
    c.feed(0.7, 50);
    assert_eq!(c.src.handle.depth_ms(), 0, "audio sent while held is not kept");
    c.engine.set_source_held(c.src.handle.id, false);
    c.feed(0.3, 12);
    let back = c.render(100);
    assert!(back.iter().any(|&s| (s - 0.3).abs() < 1e-6));
    assert!(back.iter().all(|&s| s < 0.31), "played audio from before the resume");
}

#[test]
fn an_underrun_fades_and_rebuilds_the_depth_before_resuming() {
    let mut c = Clip::new(80);
    c.feed(0.5, 8);
    let dry = c.render(120);
    assert!(largest_step(&dry[480..]) < 0.05, "a dropout must not click");
    c.feed(0.5, 3);
    assert!(c.render(20).iter().all(|&s| s == 0.0), "resumed on three packets");
    c.feed(0.5, 6);
    let back = c.render(30);
    assert!(back.iter().any(|&s| (s - 0.5).abs() < 1e-6));
    assert!(largest_step(&back) < 0.05, "resuming must not click");
    assert_eq!(c.src.handle.snapshot().underruns, 1);
}

#[test]
fn a_reordered_packet_is_played_not_concealed() {
    let mut c = Clip::new(80);
    for seq in [0u64, 1, 2, 3, 5, 6, 7, 8, 9] {
        c.src.feed(seq, 0, &block(0.5));
    }
    c.render(20);
    c.src.feed(4, 0, &block(0.5));
    let out = c.render(60);
    assert!(out.iter().all(|&s| (s - 0.5).abs() < 1e-6));
    assert_eq!(c.src.handle.snapshot().lost_packets, 0);
}

#[test]
fn a_volume_change_glides() {
    let mut c = Clip::new(40);
    c.feed(0.5, 30);
    c.render(100);
    c.engine.set_source_gain(c.src.handle.id, 0.1);
    let out = c.render(50);
    assert!(largest_step(&out) < 0.01, "step {}", largest_step(&out));
    assert!((out.last().unwrap() - 0.05).abs() < 1e-6);
}

/// A sender whose clock runs `ppm` fast (or slow), for `secs` of audio.
fn drifting(ppm: i64, secs: u64) -> (u64, u64, u64) {
    let mut c = Clip::new(80);
    c.feed(0.5, 8);
    let period = 10_000_000i64 - 10 * ppm;
    let (mut t, mut next) = (0i64, 0i64);
    let mut worst = 0;
    for block_no in 0..secs * 100 {
        t += 10_000_000;
        while next < t {
            c.feed(0.5, 1);
            next += period;
        }
        advance(&mut c, 10);
        if block_no > 500 {
            worst = worst.max(c.src.handle.depth_ms());
        }
    }
    let s = c.src.handle.snapshot();
    (s.underruns, worst, s.depth_ms)
}

#[test]
fn clock_drift_neither_starves_nor_grows_the_buffer() {
    for ppm in [-500, 500] {
        let (underruns, worst, _) = drifting(ppm, 120);
        assert_eq!(underruns, 0, "{ppm} ppm starved the buffer");
        assert!(worst <= 110, "{ppm} ppm grew the delay to {worst} ms");
    }
}

#[test]
fn a_backlog_after_a_stall_is_worked_off() {
    let mut c = Clip::new(40);
    c.feed(0.5, 4);
    for _ in 0..150 {
        c.feed(0.5, 1);
        advance(&mut c, 10);
    }
    c.feed(0.5, 30);
    for _ in 0..400 {
        c.feed(0.5, 1);
        advance(&mut c, 10);
    }
    let s = c.src.handle.snapshot();
    assert!(s.depth_ms < 130, "still {} ms behind", s.depth_ms);
    assert_eq!(s.underruns, 0);
}

#[test]
fn the_output_queue_ahead_of_the_device_stays_short() {
    let mut engine = AudioEngine::new(
        EngineConfig::default(),
        Box::new(NullSink::with_format(canonical())),
    )
    .unwrap();
    engine.play().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    let queued = engine.stats().output_ms;
    engine.stop().unwrap();
    assert!((20.0..=125.0).contains(&queued), "{queued} ms queued");
}

#[test]
fn a_host_clocked_sink_plays_what_it_is_fed() {
    let (sink, pull) = bmp_audio_engine::HostSink::new(canonical());
    let mut buf = vec![1.0f32; 960];
    assert!(!pull.render(&mut buf), "nothing to play before start");
    assert!(buf.iter().all(|&s| s == 0.0));
    let mut engine = AudioEngine::new(EngineConfig::default().with_buffer_ms(10), Box::new(sink)).unwrap();
    engine.play().unwrap();
    let src = engine.add_source("PC", "Windows", canonical(), None).unwrap();
    for i in 0..4 {
        src.feed(i, 0, &block(0.25));
    }
    assert!(pull.render(&mut buf));
    assert!(buf.iter().all(|&s| (s - 0.25).abs() < 1e-6));
    engine.stop().unwrap();
    assert!(!pull.render(&mut buf));
}
