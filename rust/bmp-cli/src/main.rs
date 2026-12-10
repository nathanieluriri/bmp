//! `bmp-cli` — the diagnostic and development front end for BMP.
//!
//! It exists so every layer of the product can be exercised without the Flutter
//! app and, more importantly, so a failure can be attributed: if `bmp-cli
//! selftest` passes but the app has no audio, the bug is in the bridge; if the hub
//! receives packets but the engine plays nothing, it is in the engine; if the
//! source's datagrams never arrive, it is the network or the pairing.
//!
//! ```text
//! bmp-cli devices                       what can this machine play through?
//! bmp-cli tone --hz 440 --ms 2000       Milestone 1: real output, no app
//! bmp-cli wav --file sample.wav         play a file through the BMP engine
//! bmp-cli hub --port 48090              run the receiver (the Windows side)
//! bmp-cli source --hub 192.168.1.20:48090 --wav sample.wav
//! bmp-cli selftest                      hub + source + engine over loopback
//! ```
//!
//! Exit codes: 0 success, 1 runtime error, 2 bad arguments (clap), 3 a failed
//! self-test. `selftest` is step 1 of `docs/TESTING.md`.

use bmp_audio_engine::{
    AudioEngine, DeviceInfo, EngineConfig, EngineStats, FileSink, Generator, LocalSource,
    PcmFormat, Resampler, Signal, WavData,
};
use bmp_common::{
    BmpError, BmpResult, CodecId, DeviceId, Identity, CAP_OPUS, STANDARD_CHANNELS,
    STANDARD_SAMPLE_RATE, VERSION,
};
use bmp_networking::{
    build_announce, build_goodbye, hub_info, EngineSink, Hub, HubConfig, HubStats, Sender,
    SenderConfig, SourceSink, UdpLink, CAPABILITIES, MDNS_GROUP_V4, MDNS_PORT,
};
use clap::{Parser, Subcommand};
use std::io::BufRead;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(
    name = "bmp-cli",
    version = VERSION,
    about = "BMP — Bluetooth Multipoint: Windows hub, Android source, and the tools to test both."
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
    /// Log level: error | warn | info | debug | trace.
    #[arg(long, global = true, default_value = "info")]
    log: String,
}

#[derive(Subcommand)]
enum Cmd {
    /// List output devices and what BMP would do with each.
    Devices,
    /// Play a tone through the BMP engine (the Milestone 1 prototype).
    Tone {
        /// Device name; the default endpoint if omitted.
        #[arg(long)]
        device: Option<String>,
        #[arg(long, default_value_t = 440.0)]
        hz: f32,
        /// sine | sweep | square | noise | ramp
        #[arg(long, default_value = "sine")]
        shape: String,
        #[arg(long, default_value_t = 2000)]
        ms: u64,
        #[arg(long, default_value_t = 0.3)]
        amplitude: f32,
        /// Render offline to a WAV file instead of using a device.
        #[arg(long)]
        wav: Option<PathBuf>,
    },
    /// Play a WAV file through the BMP engine, as a remote source would.
    Wav {
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        device: Option<String>,
        #[arg(long, default_value_t = 1.0)]
        gain: f32,
        /// Keep repeating until interrupted (Ctrl+C).
        #[arg(long)]
        loop_it: bool,
    },
    /// Run the receiving half: pair, decode, play through the system endpoint.
    Hub {
        #[arg(long, default_value_t = bmp_common::DEFAULT_PORT)]
        port: u16,
        #[arg(long, default_value = "BMP Hub")]
        name: String,
        /// Trust store. Devices approved here reconnect without asking again.
        #[arg(long, default_value = "bmp-peers.json")]
        store: PathBuf,
        /// Derive the key from this label instead of generating and storing a random
        /// one. Only useful for tests that need a predictable fingerprint: the label
        /// is public, so a key hashed from it is not a secret.
        #[arg(long, default_value = "")]
        identity: String,
        /// Accept every source without asking (testing only).
        #[arg(long)]
        allow_all: bool,
        /// Do not send the mDNS announcement (multi-homed machine, VPN).
        #[arg(long)]
        no_announce: bool,
        /// Stop after N seconds instead of running until Ctrl+C.
        #[arg(long)]
        seconds: Option<u64>,
        /// Diagnostic: render to a WAV instead of a device, and write it on exit.
        #[arg(long)]
        record: Option<PathBuf>,
        /// Print stats every N ms (0 to disable).
        #[arg(long, default_value_t = 1000)]
        stats_ms: u64,
    },
    /// Run the sending half: stream a WAV to a hub, as a phone would.
    Source {
        /// host or host:port
        #[arg(long)]
        hub: String,
        #[arg(long)]
        wav: Option<PathBuf>,
        /// Generate a tone instead of reading a file.
        #[arg(long, default_value_t = 440.0)]
        hz: f32,
        #[arg(long, default_value_t = 5000)]
        ms: u64,
        #[arg(long, default_value = "bmp-cli source")]
        name: String,
        /// Derive the key from this label; empty = a fresh random key per run.
        #[arg(long, default_value = "")]
        identity: String,
        /// Stay on PCM S16 rather than offering Opus.
        #[arg(long)]
        no_opus: bool,
        #[arg(long, default_value_t = 96_000)]
        bitrate: u32,
        /// Keep sending after the file ends, up to --ms.
        #[arg(long)]
        loop_it: bool,
        /// Send without pairing, to prove the hub refuses it.
        #[arg(long)]
        no_pair: bool,
    },
    /// Prove the whole receive path on this machine, with no hardware or network.
    Selftest {
        #[arg(long, default_value_t = 1500)]
        ms: u64,
        /// Write what the engine received to this file.
        #[arg(long)]
        wav: Option<PathBuf>,
        /// Also exercise the PCM S16 path (Opus is the default).
        #[arg(long, default_value_t = true)]
        pcm: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    env_logger::Builder::new()
        .filter_level(level(&cli.log))
        .format_timestamp_millis()
        .init();
    let code = match cli.command {
        Cmd::Devices => guard(devices()),
        Cmd::Tone {
            device,
            hz,
            shape,
            ms,
            amplitude,
            wav,
        } => guard(tone(device, hz, &shape, ms, amplitude, wav)),
        Cmd::Wav {
            file,
            device,
            gain,
            loop_it,
        } => guard(wav(file, device, gain, loop_it)),
        Cmd::Hub {
            port,
            name,
            store,
            identity,
            allow_all,
            no_announce,
            seconds,
            record,
            stats_ms,
        } => guard(hub(
            port,
            name,
            store,
            identity,
            allow_all,
            no_announce,
            seconds,
            record,
            stats_ms,
        )),
        Cmd::Source {
            hub,
            wav,
            hz,
            ms,
            name,
            identity,
            no_opus,
            bitrate,
            loop_it,
            no_pair,
        } => guard(source(
            hub,
            wav,
            hz,
            ms,
            name,
            identity,
            no_opus,
            bitrate,
            loop_it,
            no_pair,
        )),
        Cmd::Selftest { ms, wav, pcm } => match selftest(ms, wav, pcm) {
            Ok(true) => 0,
            Ok(false) => 3,
            Err(e) => fail(&e),
        },
    };
    std::process::exit(code);
}

fn level(s: &str) -> log::LevelFilter {
    s.parse().unwrap_or(log::LevelFilter::Info)
}

fn guard(r: BmpResult<()>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => fail(&e),
    }
}

fn fail(e: &dyn std::error::Error) -> i32 {
    eprintln!("error: {e}");
    let mut src = e.source();
    while let Some(s) = src {
        eprintln!("  caused by: {s}");
        src = s.source();
    }
    1
}

// ------------------------------------------------------------- devices ----

fn devices() -> BmpResult<()> {
    println!("BMP {VERSION}");
    println!(
        "canonical format: {STANDARD_SAMPLE_RATE} Hz, {STANDARD_CHANNELS} ch, f32, {} ms blocks",
        bmp_common::PACKET_MS
    );
    println!("codecs in this build: {}", codecs());
    let list: Vec<DeviceInfo> = bmp_audio_engine::list_devices();
    if list.is_empty() {
        println!("\nNo output devices were enumerated.");
        println!("  Either this machine has no audio backend (a container, a service) or");
        println!("  the 'device' feature is off. Everything except audible output is still");
        println!("  testable here: run `bmp-cli selftest`.");
        return Ok(());
    }
    println!("\n{} output device(s):", list.len());
    for d in list {
        let mark = if d.is_default { "*" } else { " " };
        println!("  {mark} {:<34} {} [shared]", trunc(&d.name, 34), d.summary());
    }
    println!("\n  * = the system default, which is what BMP uses unless --device is given.");
    println!("  [shared] = BMP opens every endpoint in WASAPI shared mode: it never asks for");
    println!("  exclusive access and never changes the default device, so Windows' own audio");
    println!("  keeps playing at the same time (acceptance criterion 5).");
    println!("  BMP never selects a Bluetooth device itself: the user picks the headphones");
    println!("  in Windows and the hub follows. That is acceptance criterion 1.");
    Ok(())
}

fn codecs() -> String {
    let mut v = vec!["pcm-s16".to_string(), "aes-256-gcm".to_string()];
    if CAPABILITIES & CAP_OPUS != 0 {
        v.insert(0, "opus".to_string());
    }
    v.join(", ")
}

fn trunc(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

// ---------------------------------------------------------------- tone ----

fn tone(
    device: Option<String>,
    hz: f32,
    shape: &str,
    ms: u64,
    amplitude: f32,
    wav: Option<PathBuf>,
) -> BmpResult<()> {
    let signal = match shape {
        "sine" => Signal::Sine { hz, amp: amplitude },
        "square" => Signal::Square { hz, amp: amplitude },
        "noise" => Signal::Noise { amp: amplitude },
        "ramp" => Signal::Ramp { amp: amplitude },
        "sweep" => Signal::Sweep {
            from_hz: hz.max(20.0),
            to_hz: 8_000.0,
            seconds: (ms.max(1000)) as f32 / 1000.0,
            amp: amplitude,
        },
        other => {
            eprintln!("--shape {other}: expected sine|sweep|square|noise|ramp");
            return Err(BmpError::Unsupported(
                "unknown --shape: sine|sweep|square|noise|ramp",
            ));
        }
    };

    if let Some(w) = &wav {
        // Offline: deterministic, no device needed, and the file itself is the proof.
        let (data, stats) = render_offline(signal, ms, w)?;
        println!("wrote {} ({} ms)", w.display(), data.duration_ms());
        print_stats(None, &stats);
        return Ok(());
    }

    let cfg = match &device {
        Some(d) => EngineConfig::default().with_device(d.clone()),
        None => EngineConfig::default(),
    };
    let mut engine = AudioEngine::start(cfg)?;
    let dev = engine.device();
    if dev.name == "null" {
        println!(
            "warning: no output device, so nothing is audible. The engine still ran;\n\
             use --wav out.wav to render, or run this on a machine with audio."
        );
    }
    println!(
        "playing {} through '{}' ({} Hz, {} ch{}) for {} ms — press Ctrl+C to stop early",
        signal.description(),
        dev.name,
        dev.sample_rate,
        dev.channels,
        if dev.resampling {
            format!(", resampled from {STANDARD_SAMPLE_RATE} Hz")
        } else {
            String::new()
        },
        ms
    );
    let mut local: LocalSource = engine.add_local_source("tone", signal)?;
    std::thread::sleep(Duration::from_millis(ms));
    let stats = engine.stats();
    local.stop();
    engine.stop()?;
    print_stats(Some(&dev.name), &stats);
    Ok(())
}

fn print_stats(device: Option<&str>, s: &EngineStats) {
    let rate = s.sample_rate.max(1) as f64;
    if let Some(d) = device {
        println!("  device         : {d}");
    }
    println!(
        "  rendered       : {} frames ({:.0} ms)",
        s.frames_output,
        s.frames_output as f64 * 1000.0 / rate
    );
    println!("  peak           : {:.3}", s.peak);
    println!(
        "  underruns      : {} ({:.0} ms of padding)",
        s.underruns,
        s.silence_frames as f64 * 1000.0 / rate
    );
    println!(
        "  clipped blocks : {}   idle blocks: {}",
        s.clipped_blocks, s.starved_blocks
    );
    println!(
        "  pump           : {}",
        if s.decoupled {
            "separate thread (real-time)"
        } else {
            "inline (offline render)"
        }
    );
    for src in &s.sources {
        println!(
            "  source {:<12} : {}  {}",
            src.id,
            src.label,
            if src.streaming { "streaming" } else { "idle" }
        );
    }
}

// ------------------------------------------------------------------ wav ----

fn wav(path: PathBuf, device: Option<String>, gain: f32, loop_it: bool) -> BmpResult<()> {
    let data = bmp_audio_engine::read_wav(&path)?;
    println!(
        "{}: {} Hz, {} ch, {} ms",
        path.display(),
        data.format.sample_rate,
        data.format.channels,
        data.duration_ms()
    );
    let pcm = to_canonical(&data)?;
    let cfg = match &device {
        Some(d) => EngineConfig::default().with_device(d.clone()),
        None => EngineConfig::default(),
    };
    let mut engine = AudioEngine::start(cfg)?;
    let dev = engine.device();
    println!(
        "through '{}' as one BMP source at gain {gain:.2}{}",
        dev.name,
        if loop_it {
            " (looping until Ctrl+C)"
        } else {
            ""
        }
    );
    let handle = play_blocks(&mut engine, "wav-file", pcm, gain, loop_it)?;
    if loop_it {
        // Ctrl+C is the only way out, which is what a loop is for.
        std::thread::sleep(Duration::MAX);
    } else {
        let _ = handle.join();
        // Let the playout buffer empty before reading the stats.
        std::thread::sleep(Duration::from_millis(
            u64::from(engine.config().buffer_ms) + 100,
        ));
    }
    let stats = engine.stats();
    engine.stop()?;
    print_stats(Some(&dev.name), &stats);
    Ok(())
}

/// Convert any WAV to canonical 48 kHz stereo interleaved f32.
///
/// The engine refuses non-canonical sources on purpose: converting once at the
/// edge keeps the mixer, the jitter buffer and the limiter working on exactly one
/// format, which is what makes the Windows and Android paths identical.
fn to_canonical(data: &WavData) -> BmpResult<Vec<f32>> {
    let ch = data.format.channels.max(1) as usize;
    let mut samples = data.samples.clone();
    if ch == 1 {
        samples = bmp_common::mono_to_stereo(&samples);
    } else if ch > 2 {
        // Take the first two channels. Anything cleverer belongs in a player, not
        // in a diagnostic tool.
        let mut s = Vec::with_capacity(samples.len() / ch * 2);
        for f in samples.chunks(ch) {
            s.push(f[0]);
            s.push(f[1]);
        }
        samples = s;
    }
    if data.format.sample_rate != STANDARD_SAMPLE_RATE {
        let mut r = Resampler::new(data.format.sample_rate, STANDARD_SAMPLE_RATE);
        samples = r.process(&samples, 2);
    }
    Ok(samples)
}

/// Feed `pcm` into a new engine source at real time, from a helper thread.
///
/// This is the desktop stand-in for what the Android capture callback does: produce
/// a block, timestamp it, hand it over. The hub's receive path does the same thing
/// with network data instead of a microphone.
fn play_blocks(
    engine: &mut AudioEngine,
    label: &str,
    pcm: Vec<f32>,
    gain: f32,
    repeat: bool,
) -> BmpResult<std::thread::JoinHandle<()>> {
    let endpoint = engine.add_source(label, "local", PcmFormat::standard(), None)?;
    endpoint.handle.set_gain(gain);
    let n = bmp_common::FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
    Ok(std::thread::spawn(move || {
        let mut seq = 0u64;
        loop {
            for block in pcm.chunks(n) {
                let mut b = block.to_vec();
                // Pad rather than drop the tail: removing samples changes the pitch.
                b.resize(n, 0.0);
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_micros() as u64)
                    .unwrap_or(0);
                endpoint.feed(seq, ts, &b);
                seq += 1;
                std::thread::sleep(Duration::from_millis(bmp_common::PACKET_MS as u64));
            }
            if !repeat {
                return;
            }
        }
    }))
}

// ------------------------------------------------------------------ hub ----

#[allow(clippy::too_many_arguments)]
fn hub(
    port: u16,
    name: String,
    store: PathBuf,
    identity: String,
    allow_all: bool,
    no_announce: bool,
    seconds: Option<u64>,
    record: Option<PathBuf>,
    stats_ms: u64,
) -> BmpResult<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(BmpError::Io)?;
    rt.block_on(hub_async(
        port,
        name,
        store,
        identity,
        allow_all,
        no_announce,
        seconds,
        record,
        stats_ms,
    ))
}

#[allow(clippy::too_many_arguments)]
async fn hub_async(
    port: u16,
    name: String,
    store: PathBuf,
    identity: String,
    allow_all: bool,
    no_announce: bool,
    seconds: Option<u64>,
    record: Option<PathBuf>,
    stats_ms: u64,
) -> BmpResult<()> {
    let identity = hub_identity(&identity, &store)?;
    let device_id = identity.device_id();
    let cfg = HubConfig {
        require_pairing: !allow_all,
        name: name.clone(),
        ..HubConfig::on(port)
    };

    // --record makes the hub a pure diagnostic: no device, an in-memory sink, and
    // the received mix written out at the end. Nothing is played, which is the
    // point when the question is "did the audio arrive intact".
    let recording = record.is_some();
    let engine = if recording {
        let mut e = AudioEngine::new(
            EngineConfig {
                spawn_pump: false,
                ..EngineConfig::offline()
            },
            Box::new(FileSink::memory(PcmFormat::standard())),
        )?;
        e.play()?;
        Arc::new(Mutex::new(e))
    } else {
        Arc::new(Mutex::new(AudioEngine::start(EngineConfig::default())?))
    };
    let sink: Arc<dyn SourceSink> = Arc::new(EngineSink::new(engine.clone()));
    let hub = Arc::new(Hub::bind(cfg, identity, device_id, &store, sink).await?);
    let stop = Arc::new(AtomicBool::new(false));
    tokio::spawn(Arc::clone(&hub).run(stop.clone()));

    println!("BMP {VERSION} hub \"{}\"", hub.config().name);
    println!("  listening    : {}", hub.addr()?);
    println!("  fingerprint  : {}", hub.fingerprint());
    println!(
        "  pairing      : {}",
        if allow_all {
            "auto-accept (testing only)"
        } else {
            "confirm on the PC"
        }
    );
    println!("  trust store  : {}", store.display());
    println!("  codecs       : {}", codecs());
    if recording {
        println!("  recording    : {} (nothing is played)", path_text(&record));
    }
    let announced = if no_announce {
        println!("  mDNS         : skipped (--no-announce)");
        false
    } else {
        // Live responder so a phone browsing after startup still finds the hub;
        // the one-shot announce only reaches a browser that is already listening.
        let name = hub.config().name.clone();
        let info = hub_info(&name, VERSION, &hub.fingerprint(), hub.port());
        match bmp_networking::discovery::bind_mdns_socket_on(local_ip()) {
            Ok(sock) => {
                println!(
                    "  mDNS         : announcing \"{name}\" on {} (answers browse queries)",
                    bmp_common::MDNS_SERVICE_TYPE
                );
                tokio::spawn(bmp_networking::discovery::run_responder(
                    Arc::new(sock),
                    name,
                    info,
                    local_ip().unwrap_or(Ipv4Addr::LOCALHOST),
                    stop.clone(),
                ));
                true
            }
            Err(_) => announce(&name, hub.port(), &hub.fingerprint()),
        }
    };
    println!("  Ctrl+C stops it");

    // The interactive half: a phone shows up, the operator types `a 1`.
    //
    // A detached thread, deliberately *not* `tokio::task::spawn_blocking`:
    // `control_loop` parks in `stdin.lines()` until it sees EOF, and the runtime waits
    // for blocking tasks when it is dropped, so `hub --seconds N` printed its summary
    // and then never exited when it had been started in a console window nobody had
    // typed into. Measured side by side with `--seconds 3`: stdin held open, still
    // running 9 s later; stdin at EOF, gone in 3 s. A `--seconds 4` hub from an earlier
    // window was still holding its UDP port seven minutes later, which made every
    // following hub fail with `os error 10048` and close its window. As a plain
    // thread, main returning ends the process with the reader still parked.
    //
    // tests/hub_stops.rs covers it: redirecting stdin from a file gives immediate EOF,
    // so the old code passed every scripted run and only the human case hung.
    if !allow_all {
        let h = hub.clone();
        std::thread::spawn(move || control_loop(&h));
    }

    let started = Instant::now();
    let period = Duration::from_millis(stats_ms.max(100));
    // Diagnostic recording pulls the mix in 10 ms steps. A coarse pull (one whole
    // stats period at a time) drains the jitter buffer and then overruns it, so the
    // recording would show gaps that the live stream does not have.
    let step = if recording {
        Duration::from_millis(10)
    } else {
        period
    };
    let mut tick = tokio::time::interval(step);
    let mut last_report = Instant::now();
    loop {
        tick.tick().await;
        if let Some(s) = seconds {
            if started.elapsed() >= Duration::from_secs(s) {
                break;
            }
        }
        if recording {
            // No pump thread in diagnostic mode: pull the mix forward here.
            if let Ok(mut e) = engine.lock() {
                let _ = e.render_ms(step.as_millis() as u64);
            }
        }
        if stats_ms > 0 && last_report.elapsed() >= period {
            last_report = Instant::now();
            report(&hub);
        }
    }

    stop.store(true, Ordering::Relaxed);
    if announced {
        send_goodbye(&hub.config().name);
    }
    let s = hub.stats();
    println!("\n--- hub stopped ---");
    println!(
        "  peers {}  packets {}  bytes {} KB  auth failures {}  rejected {}",
        s.peers,
        s.packets,
        s.bytes / 1024,
        s.auth_failures,
        s.rejected
    );
    for p in hub.peers() {
        println!(
            "  {} {} {:?} {} audio packets, {} frames into the engine",
            hex8(&p.device_id),
            p.name,
            p.codec,
            p.audio_packets,
            p.frames_in
        );
    }
    if let Some(path) = record {
        let mut e = engine.lock().map_err(|_| BmpError::Protocol("engine lock"))?;
        let data = e.finish_file()?;
        bmp_audio_engine::write_wav(&path, data.format, &data.samples)?;
        let peak = bmp_common::peak(&data.samples);
        println!(
            "  recorded {} ms to {} (peak {peak:.3})",
            data.duration_ms(),
            path.display()
        );
        if peak < 0.001 {
            println!("  FAIL: the recording is silent — no audio reached the engine.");
            return Err(BmpError::Protocol("recorded silence"));
        }
    }
    Ok(())
}

fn path_text(p: &Option<PathBuf>) -> String {
    p.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
}

/// The hub's long-term identity, following the same rule as the desktop app: no
/// label means "make 32 random bytes and keep them next to the trust store".
///
/// Deriving the key from the label itself (`Identity::from_label`) is only ever
/// correct for a test that needs a predictable fingerprint, because the label is
/// not secret — `bmp-hub` is the documented default, so a key hashed from it is
/// known to anyone who has read the help text.
fn hub_identity(label: &str, store: &Path) -> BmpResult<Identity> {
    if !label.is_empty() {
        println!("  identity: derived from the label \"{label}\" — deterministic, and guessable by anyone who knows the label. Fine for testing, not for a real hub.");
        return Ok(Identity::from_label(label));
    }
    let mut key = store
        .parent()
        .map(|p| PathBuf::from(p))
        .unwrap_or_else(|| PathBuf::from("."));
    key.push("bmp-hub.key");
    let existed = key.exists();
    let id = Identity::load_or_create(&key)?;
    println!(
        "  identity: {} at {}",
        if existed { "loaded" } else { "created" },
        key.display()
    );
    Ok(id)
}

/// A phone does not need to remember anything across runs in this tool, so an
/// absent label is simply a fresh random key: every run pairs as a new device.
fn source_identity(label: &str) -> Identity {
    if label.is_empty() {
        Identity::generate()
    } else {
        Identity::from_label(label)
    }
}

fn report(hub: &Hub) {
    let s: HubStats = hub.stats();
    let peers = hub.peers();
    let pending = hub.pending();
    println!(
        "  peers {} ({} streaming)  awaiting approval {}  rx {} pkts / {} KB  auth-fail {}",
        s.peers,
        s.streaming,
        pending.len(),
        s.packets,
        s.bytes / 1024,
        s.auth_failures
    );
    for (i, p) in pending.iter().enumerate() {
        println!(
            "    [{}] {} ({}) sas {} — type: a {}",
            i + 1,
            p.1,
            hex8(&p.0 .0),
            p.2,
            i + 1
        );
    }
    for p in peers {
        println!(
            "    {:<18} {:<16} {:<7} {:>5} pk {:>7} B  {:>5} frames in  last rx {} ms",
            trunc(&p.name, 18),
            hex8(&p.device_id),
            p.codec.as_str(),
            p.audio_packets,
            p.bytes,
            p.frames_in,
            p.last_rx_ms
        );
    }
}

fn hex8(b: &[u8; 8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Allow / deny / list on stdin. Deliberately dumb: the real UI is the app.
fn control_loop(hub: &Hub) {
    println!("  commands: l = list, a <n> = allow, d <n> = deny, q = quit");
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let mut it = line.trim().split_whitespace();
        let Some(verb) = it.next() else { continue };
        match verb {
            "q" | "quit" => break,
            "l" | "list" => report(hub),
            v @ ("a" | "d") => {
                let n: usize = match it.next().and_then(|s| s.parse().ok()) {
                    Some(n) => n,
                    None => {
                        println!("    usage: {} <number>", if v == "a" { "allow" } else { "deny" });
                        continue;
                    }
                };
                let pend = hub.pending();
                if n < 1 || n > pend.len() {
                    println!("    no pending device #{n} ({} waiting)", pend.len());
                    continue;
                }
                let (dev, name, _) = &pend[n - 1];
                if v == "a" {
                    hub.accept(dev.0);
                    println!("    allowed {name}");
                } else {
                    hub.deny(dev.0);
                    println!("    denied {name}");
                }
            }
            other => println!("    unknown command {other}"),
        }
    }
}

/// Best-effort mDNS announce. Failing to reach the multicast group is normal in a
/// container or on a VPN; a phone can still connect by address.
fn announce(name: &str, port: u16, fingerprint: &str) -> bool {
    let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        println!("  mDNS         : no UDP socket");
        return false;
    };
    let info = hub_info(name, VERSION, fingerprint, port);
    let bytes = build_announce(name, &info, local_ip().unwrap_or(Ipv4Addr::LOCALHOST));
    let dest = SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT));
    match sock.send_to(&bytes, dest) {
        Ok(_) => {
            println!("  mDNS         : announced \"{name}\" on {}", bmp_common::MDNS_SERVICE_TYPE);
            true
        }
        Err(e) => {
            println!("  mDNS         : {e} (connect by address instead)");
            false
        }
    }
}

fn send_goodbye(name: &str) {
    if let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
        let bytes = build_goodbye(name);
        let _ = sock.send_to(&bytes, SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT)));
    }
}

/// The address a phone would reach us on: ask the OS which route it would take to
/// the internet rather than trusting whichever interface comes first.
fn local_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    // UDP connect() sends nothing; it only selects the route.
    s.connect(("8.8.8.8", 53)).ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(v4) => Some(v4),
        _ => None,
    }
}

// -------------------------------------------------------------- source ----

#[allow(clippy::too_many_arguments)]
fn source(
    hub: String,
    file: Option<PathBuf>,
    hz: f32,
    ms: u64,
    name: String,
    identity: String,
    no_opus: bool,
    bitrate: u32,
    loop_it: bool,
    no_pair: bool,
) -> BmpResult<()> {
    let addr: SocketAddr = hub
        .parse()
        .or_else(|_| format!("{hub}:{}", bmp_common::DEFAULT_PORT).parse())
        .map_err(|_| BmpError::Protocol("bad --hub address, expected host or host:port"))?;

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(BmpError::Io)?;

    let pcm = match &file {
        Some(p) => {
            let data = bmp_audio_engine::read_wav(p)?;
            println!(
                "input {}: {} Hz {} ch {} ms -> canonical {STANDARD_SAMPLE_RATE} Hz stereo",
                p.display(),
                data.format.sample_rate,
                data.format.channels,
                data.duration_ms()
            );
            to_canonical(&data)?
        }
        None => {
            let n = (STANDARD_SAMPLE_RATE as usize / 1_000) * ms as usize;
            (0..n * 2)
                .map(|i| {
                    let t = (i / 2) as f32 / STANDARD_SAMPLE_RATE as f32;
                    0.4 * (2.0 * std::f32::consts::PI * hz * t).sin()
                })
                .collect()
        }
    };

    rt.block_on(async move {
        let link = UdpLink::bind_any(0).await?;
        let mut cfg = SenderConfig::new(addr, name);
        cfg.prefer_opus = !no_opus;
        cfg.bitrate = bitrate;
        cfg.approval_timeout = Duration::from_secs(60);
        let mut s = Sender::new(link, cfg);

        if no_pair {
            // The point of this mode is that it must fail.
            println!("--no-pair: sending unauthenticated audio to {addr}");
            match s.send_pcm(&vec![0.1f32; 960]).await {
                Ok(n) => {
                    println!("  FAIL: the hub accepted {} unauthenticated bytes", n);
                    return Err(BmpError::Protocol("unpaired audio was accepted"));
                }
                Err(e) => {
                    println!("  OK: refused before pairing ({e})");
                    return Ok(());
                }
            }
        }

        println!("pairing with {addr} ...");
        let id = source_identity(&identity);
        let state = s.connect(&id, id.device_id(), None).await?;
        println!("  state: {}", state.as_str());
        if !s.is_live() {
            println!("  not approved yet. Compare this code with the PC: {}", s.sas());
            if !s.wait_for_ready().await? {
                println!("  still waiting after the timeout — nothing sent.");
                return Err(BmpError::Timeout);
            }
        }
        println!(
            "  live: {} codec, {} byte datagrams, stream {}",
            s.stats().codec.map(|c| c.as_str()).unwrap_or("none"),
            s.datagram_bytes(),
            s.stream_id()
        );

        let blocks = bmp_networking::into_blocks(pcm);
        let started = Instant::now();
        let mut sent = 0usize;
        let mut next = Instant::now();
        loop {
            for b in &blocks {
                s.send_pcm(b).await?;
                sent += 1;
                next += Duration::from_millis(bmp_common::PACKET_MS as u64);
                let now = Instant::now();
                if now < next {
                    tokio::time::sleep(next - now).await;
                } else if now.duration_since(next) > Duration::from_millis(200) {
                    // Late: re-anchor instead of firing a burst, which would only
                    // add latency at the hub.
                    log::warn!(
                        "sender is {} ms behind, re-anchoring",
                        now.duration_since(next).as_millis()
                    );
                    next = now;
                }
            }
            if !(loop_it && started.elapsed() < Duration::from_millis(ms)) {
                break;
            }
        }
        let secs = started.elapsed().as_secs_f64().max(0.001);
        let st = s.stats();
        println!(
            "  sent {} blocks in {secs:.2} s  ({} KB, {:.0} kbit/s, {:.1} us per block encode)",
            sent,
            st.bytes / 1024,
            st.bytes as f64 * 8.0 / secs / 1000.0,
            st.encode_us as f64 / sent.max(1) as f64
        );
        s.send_stats(sent as u64, 0, 8_500).await.ok();
        s.disconnect().await.ok();
        println!("  said goodbye");
        Ok(())
    })
}

/// Render a signal through the whole graph into a WAV file, synchronously.
///
/// Deliberately *not* [`AudioEngine::capture_wav`] with a local source: the offline
/// render runs faster than real time, so a feeder thread could never keep up.
/// Feeding block by block is exactly what the network path does, which is what
/// makes this a fair test of the mixer.
fn render_offline(signal: Signal, ms: u64, path: &PathBuf) -> BmpResult<(WavData, EngineStats)> {
    let fmt = PcmFormat::standard();
    let mut engine = AudioEngine::new(
        EngineConfig::offline(),
        Box::new(FileSink::to_wav(path, fmt)),
    )?;
    engine.play()?;
    let src = engine.add_source("offline", "cli", fmt, None)?;
    let mut gen = Generator::new(signal, fmt);
    let total = (STANDARD_SAMPLE_RATE as usize * ms as usize / 1000).max(1);
    let block = bmp_common::FRAMES_PER_PACKET;
    let mut seq = 0u64;
    let mut done = 0usize;
    while done < total {
        let want = block.min(total - done);
        let pcm = gen.next(want);
        // Timestamps 10 ms apart, like a capture callback.
        src.feed(seq, seq * 10_000, &pcm);
        seq += 1;
        done += want;
        engine.render_ms(want as u64 * 1000 / STANDARD_SAMPLE_RATE as u64)?;
    }
    let data = engine.finish_file()?;
    let stats = engine.stats();
    engine.stop()?;
    Ok((data, stats))
}

// ------------------------------------------------------------ selftest ----

/// Pair a hub and a sender against each other in one process over loopback, and
/// check that audio actually reaches the engine's output.
///
/// Run this first on any new machine: it needs no Bluetooth, no second device and
/// no microphone, and it fails loudly if any layer is broken.
fn selftest(ms: u64, out: Option<PathBuf>, with_pcm: bool) -> BmpResult<bool> {
    println!("BMP {VERSION} self-test, {ms} ms of audio per path");
    println!("  codecs: {}", codecs());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(BmpError::Io)?;
    let mut ok = true;
    let mut recorded: Option<Vec<f32>> = None;

    for codec in [CodecId::Opus, CodecId::PcmS16] {
        if codec == CodecId::PcmS16 && !with_pcm {
            continue;
        }
        if codec == CodecId::Opus && CAPABILITIES & CAP_OPUS == 0 {
            println!("  SKIP opus: this build has no libopus");
            continue;
        }
        match rt.block_on(loopback_run(ms, codec)) {
            Ok(run) => {
                let pass = run.sent > 0 && run.frames > 0 && run.peak > 0.05 && run.lost == 0;
                ok &= pass;
                println!(
                    "  {} {codec:?}: {} datagrams, {} received, {} output frames, peak {:.3}, {:.1} ms latency",
                    if pass { "PASS" } else { "FAIL" },
                    run.sent,
                    run.received,
                    run.frames,
                    run.peak,
                    run.latency_ms
                );
                if codec == CodecId::Opus {
                    recorded = Some(run.samples);
                }
            }
            Err(e) => {
                ok = false;
                println!("  FAIL {codec:?}: {e}");
            }
        }
    }

    // The offline render path: what `--record` uses, and the only proof that needs
    // no socket at all.
    let tone_ms = ms.min(1000);
    let target = out
        .clone()
        .unwrap_or_else(|| PathBuf::from("bmp-selftest-tone.wav"));
    let (data, stats) = render_offline(
        Signal::Sine { hz: 440.0, amp: 0.5 },
        tone_ms,
        &target,
    )?;
    let pass = data.duration_ms() + 5 >= tone_ms && stats.frames_output > 0 && stats.peak > 0.2;
    ok &= pass;
    println!(
        "  {} offline render: {} ms of WAV to {}, {} frames, peak {:.3}",
        if pass { "PASS" } else { "FAIL" },
        data.duration_ms(),
        target.display(),
        stats.frames_output,
        stats.peak
    );

    if let (Some(path), Some(samples)) = (out, recorded) {
        bmp_audio_engine::write_wav(&path, PcmFormat::standard(), &samples)?;
        println!("  wrote the received stream to {}", path.display());
    }

    println!(
        "\n{} — {}.",
        if ok { "ALL CHECKS PASSED" } else { "SOME CHECKS FAILED" },
        if bmp_audio_engine::has_audio_backend() {
            "an output device is present, so `bmp-cli tone` should be audible"
        } else {
            "this machine has no output device, so audibility still needs the Windows checklist in docs/TESTING.md"
        }
    );
    Ok(ok)
}

struct LoopbackRun {
    sent: usize,
    received: u64,
    frames: usize,
    peak: f32,
    lost: u64,
    latency_ms: f32,
    samples: Vec<f32>,
}

async fn loopback_run(ms: u64, codec: CodecId) -> BmpResult<LoopbackRun> {
    let mut e = AudioEngine::new(
        EngineConfig {
            spawn_pump: false,
            ..EngineConfig::offline()
        },
        Box::new(FileSink::memory(PcmFormat::standard())),
    )?;
    e.play()?;
    let engine = Arc::new(Mutex::new(e));
    let sink: Arc<dyn SourceSink> = Arc::new(EngineSink::new(engine.clone()));
    let store = std::env::temp_dir().join(format!("bmp-selftest-{}.json", codec.as_str()));
    let _ = std::fs::remove_file(&store);
    let hub = Arc::new(
        Hub::bind(
            HubConfig {
                require_pairing: false,
                ..HubConfig::loopback(0)
            },
            Identity::from_label("selftest-hub"),
            DeviceId([0xfe; 8]),
            &store,
            sink,
        )
        .await?,
    );
    let stop = Arc::new(AtomicBool::new(false));
    tokio::spawn(Arc::clone(&hub).run(stop.clone()));
    let addr = hub.addr()?;

    let link = UdpLink::bind_any(0).await?;
    let mut cfg = SenderConfig::new(addr, "selftest-phone");
    cfg.prefer_opus = codec == CodecId::Opus;
    let mut s = Sender::new(link, cfg);
    s.connect(&Identity::from_label("selftest-phone"), DeviceId([0xfd; 8]), None)
        .await?;
    if s.stats().codec != Some(codec) {
        stop.store(true, Ordering::Relaxed);
        return Err(BmpError::Protocol("negotiated the wrong codec"));
    }

    let n = bmp_common::FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
    let blocks = bmp_networking::into_blocks(vec![0.5f32; n * 10]);
    let started = Instant::now();
    let mut sent = 0usize;
    let mut first_audio = None;
    while started.elapsed() < Duration::from_millis(ms) {
        for b in &blocks {
            let at = started.elapsed();
            s.send_pcm(b).await?;
            sent += 1;
            if first_audio.is_none() {
                first_audio = Some(at);
            }
        }
        // Drive the inline render path exactly like the pump thread would.
        if let Ok(mut e) = engine.lock() {
            let _ = e.render_ms(u64::from(bmp_common::PACKET_MS) * blocks.len() as u64);
        }
        tokio::time::sleep(Duration::from_millis(bmp_common::PACKET_MS as u64)).await;
    }
    // Let the jitter buffer drain, then measure.
    if let Ok(mut e) = engine.lock() {
        let _ = e.render_ms(120);
    }
    let samples = engine.lock().map_err(|_| BmpError::Protocol("engine lock"))?.samples();
    let frames = samples.len() / STANDARD_CHANNELS as usize;
    let peak = samples.iter().fold(0.0f32, |a, b| a.max(b.abs()));
    // The engine measures how far behind the sender's timestamps the playout ran,
    // which is the number the user would call "delay".
    let latency_ms = engine
        .lock()
        .map_err(|_| BmpError::Protocol("engine lock"))?
        .stats()
        .mean_latency_ms;
    let peer = hub
        .peer_for([0xfd; 8])
        .ok_or_else(|| BmpError::Pairing("peer vanished".into()))?;
    let lost = sent as u64 - peer.audio_packets;
    s.disconnect().await?;
    stop.store(true, Ordering::Relaxed);
    let _ = first_audio;
    Ok(LoopbackRun {
        sent,
        received: peer.audio_packets,
        frames,
        peak,
        lost,
        latency_ms,
        samples,
    })
}
