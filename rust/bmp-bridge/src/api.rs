//! The Flutter <-> Rust boundary.
//!
//! Spec section 8.3 says to keep this narrow: *commands, configuration, structured
//! status events and metering data* cross the boundary, and raw audio buffers stay
//! inside native code wherever possible. That is what this module is. The two
//! things that legitimately cross as bulk data are
//!
//! * PCM captured on Android ([`push_pcm`]) — it has to reach the encoder
//!   somewhere, and the encoder lives here;
//! * status snapshots polled by the UI ([`hub_state`], [`source_state`]).
//!
//! Everything is plain data on purpose: no locks, no `Arc`, no lifetimes and no
//! async traits in a signature, because those are exactly the shapes a binding
//! generator cannot express. Rust owns the only copy of the state (the hub slot
//! in [`hub_slot`] and the sender slot in [`source_slot`]); Dart asks questions
//! and issues commands, and async entry points run on the runtime that
//! `flutter_rust_bridge` owns.
//!
//! Sync Rust functions become sync Dart functions and run on the calling thread,
//! which is why they must never block: [`push_pcm`] only appends to a bounded
//! queue, and status calls only read snapshots that background tasks publish.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bmp_audio_engine::{
    has_audio_backend, AudioEngine, DeviceInfo, EngineConfig, EngineStats, FileSink, PcmFormat,
    SourceSnapshot,
};
use bmp_common::{
    Identity, CAP_OPUS, DEFAULT_PORT, PROTOCOL_VERSION, STANDARD_CHANNELS, STANDARD_SAMPLE_RATE,
    VERSION,
};
use bmp_networking::{
    build_announce, build_goodbye, build_query, hubs_from_message, parse, CAPABILITIES,
    DiscoveredHub, EngineSink, Hub, HubConfig, HubPeer, HubStats, Sender, SenderConfig,
    SenderState, SourceSink, UdpLink, MDNS_GROUP_V4, MDNS_PORT,
};
use flutter_rust_bridge::frb;

// ---------------------------------------------------------------- errors ---

/// Turn the crate's rich error type into the one shape the binding generator and
/// the Dart UI both understand. The UI shows `message`; `kind` lets it branch.
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// ------------------------------------------------------------------ DTOs ---

/// Configuration for the desktop hub.
#[derive(Debug, Clone)]
pub struct HubStartDto {
    /// UDP port. 0 would be legal but useless: mDNS advertises a fixed port.
    pub port: u16,
    /// Instance name announced over mDNS and shown to phones.
    pub name: String,
    /// Path of the trust store (paired devices). Empty means a per-user default.
    pub store_path: String,
    /// Ask the user before playing a new device's audio.
    pub require_pairing: bool,
    /// Concurrent sources allowed.
    pub max_sources: u32,
    /// Jitter buffer target per source, in milliseconds.
    pub buffer_ms: u32,
    /// Preferred output device name; empty means the Windows default.
    pub device: String,
    /// Diagnostic mode: render nothing and capture the mix to this WAV path
    /// instead of to a device. Empty means play normally.
    pub record_path: String,
    /// Announce over mDNS so phones can find the hub without typing an address.
    pub announce: bool,
    /// Ignored unless `BMP_IDENTITY_LABEL` is set; the hub's key is random and
    /// persisted in `bmp-hub.key` next to the trust store. Present so callers can
    /// still name a hub whose fingerprint they want fixed.
    pub identity: String,
}

impl Default for HubStartDto {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            name: "BMP Hub".into(),
            store_path: String::new(),
            require_pairing: true,
            max_sources: 4,
            buffer_ms: 80,
            device: String::new(),
            record_path: String::new(),
            announce: true,
            identity: "bmp-hub".into(),
        }
    }
}

/// One discovered/connected phone, as the UI sees it.
#[derive(Debug, Clone, Default)]
pub struct PeerDto {
    /// 16 hex characters.
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub addr: String,
    /// Engine source slot this peer is feeding.
    pub source_id: u32,
    pub codec: String,
    /// Six digit short authentication string; must match the phone's copy.
    pub sas: String,
    pub token_ok: bool,
    pub accepted: bool,
    pub resumed: bool,
    pub stale: bool,
    pub streaming: bool,
    pub packets: u64,
    pub audio_packets: u64,
    pub bytes: u64,
    pub frames_in: u64,
    pub auth_failures: u64,
    pub last_rx_ms: u64,
    pub gain: f64,
    pub muted: bool,
    pub depth_ms: u64,
    pub level: f64,
    pub underruns: u64,
    pub mean_latency_ms: f64,
    pub max_latency_ms: f64,
}

/// A pairing that is waiting for the user.
#[derive(Debug, Clone, Default)]
pub struct PendingDto {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub sas: String,
}

/// An output endpoint, for the device dropdown.
#[derive(Debug, Clone, Default)]
pub struct DeviceDto {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub channels: u32,
    pub sample_rates: Vec<u32>,
    pub backend: String,
    pub summary: String,
    /// False when BMP cannot render to it (mono, or no usable rate).
    pub usable: bool,
}

/// Per-source view straight from the mixer, keyed by engine source id.
#[derive(Debug, Clone, Default)]
pub struct SourceMeterDto {
    pub id: u32,
    pub label: String,
    pub gain: f64,
    pub muted: bool,
    pub streaming: bool,
    pub depth_ms: u64,
    pub level: f64,
    pub packets_in: u64,
    pub frames_in: u64,
    pub frames_played: u64,
    pub underruns: u64,
    pub stale: bool,
}

/// Whole-engine numbers for the status panel.
#[derive(Debug, Clone, Default)]
pub struct EngineDto {
    pub running: bool,
    pub device: String,
    pub sample_rate: u32,
    pub channels: u32,
    pub resampling: bool,
    pub decoupled: bool,
    pub master_gain: f64,
    pub frames_output: u64,
    pub uptime_seconds: f64,
    pub underruns: u64,
    pub clipped_blocks: u64,
    pub starved_blocks: u64,
    pub mix_blocks: u64,
    pub silence_frames: u64,
    pub peak: f64,
    pub mean_latency_ms: f64,
    pub max_latency_ms: f64,
    pub sources: Vec<SourceMeterDto>,
}

/// Everything the hub screen renders, in one poll.
#[derive(Debug, Clone, Default)]
pub struct HubStateDto {
    pub running: bool,
    pub name: String,
    pub port: u32,
    pub addr: String,
    pub fingerprint: String,
    pub require_pairing: bool,
    pub announced: bool,
    pub peers: Vec<PeerDto>,
    pub pending: Vec<PendingDto>,
    pub trusted: Vec<String>,
    pub packets: u64,
    pub bytes: u64,
    pub auth_failures: u64,
    pub rejected: u64,
    pub streaming: u32,
    pub engine: EngineDto,
    pub devices: Vec<DeviceDto>,
    pub has_backend: bool,
    /// Diagnostic recording progress.
    pub recording: bool,
    pub record_path: String,
    pub recorded_ms: u64,
    /// Set when `device` names an endpoint that no longer exists.
    pub notice: String,
}

/// Configuration for the Android sender.
#[derive(Debug, Clone)]
pub struct SourceStartDto {
    /// Host name or address of the hub, from NsdManager or typed by the user.
    pub hub: String,
    /// 0 means the default port.
    pub port: u32,
    /// Device display name shown on the hub.
    pub name: String,
    pub platform: String,
    /// A per-install secret the app generated itself and keeps in private storage;
    /// hashed into this phone's key pair, so it must be unguessable and it must
    /// survive restarts. `Settings.Secure.ANDROID_ID` is neither private nor high
    /// entropy — do not use it. Empty falls back to a fixed label (re-pair every run).
    pub identity: String,
    pub prefer_opus: bool,
    pub bitrate: u32,
    /// Approval can take a while (a human presses a button). This is how long
    /// [`start_source`] waits before returning `awaitingHub`.
    pub approval_timeout_ms: u64,
}

impl Default for SourceStartDto {
    fn default() -> Self {
        Self {
            hub: String::new(),
            port: 0,
            name: "Phone".into(),
            platform: "android".into(),
            identity: "bmp-phone".into(),
            prefer_opus: true,
            bitrate: 96_000,
            approval_timeout_ms: 1_000,
        }
    }
}

/// Everything the phone screen renders, in one poll.
#[derive(Debug, Clone, Default)]
pub struct SourceStateDto {
    pub running: bool,
    /// idle | connecting | verifyingSas | awaitingHub | live | lost | rejected:*
    pub state: String,
    pub hub: String,
    pub fingerprint: String,
    pub sas: String,
    pub codec: String,
    pub stream_id: u32,
    pub datagram_bytes: u32,
    pub packets: u64,
    pub bytes: u64,
    pub encode_us: u64,
    pub last_seq: u64,
    /// Milliseconds of captured PCM still waiting in the queue.
    pub queue_ms: u64,
    /// Samples thrown away because the queue was full — the stutter counter.
    pub dropped_frames: u64,
    pub error: String,
}

/// A hub found by mDNS browsing.
#[derive(Debug, Clone, Default)]
pub struct FoundHubDto {
    pub name: String,
    pub host: String,
    pub port: u32,
    pub fingerprint: String,
    pub version: String,
}

// ------------------------------------------------------------ hub state ---

struct HubRuntime {
    hub: Arc<Hub>,
    engine: Arc<Mutex<AudioEngine>>,
    stop: Arc<AtomicBool>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    record: Option<PathBuf>,
    recording: bool,
    announced: bool,
    recorded_ms: Arc<AtomicU64>,
}

fn hub_slot() -> &'static Mutex<Option<HubRuntime>> {
    static HUB: OnceLock<Mutex<Option<HubRuntime>>> = OnceLock::new();
    HUB.get_or_init(|| Mutex::new(None))
}

fn store_path(given: &str) -> PathBuf {
    if !given.is_empty() {
        return PathBuf::from(given);
    }
    let mut p = std::env::temp_dir();
    p.push("bmp-peers.json");
    p
}

/// The long-term identity of this process.
///
/// `cfg.identity` used to be hashed straight into a key pair
/// (`Identity::from_label`). That is a trap: `bmp-hub` is a well-known string and
/// `ANDROID_ID` is a public, low-entropy, stable identifier, so anyone who learns
/// them can rebuild the private key and impersonate the peer or strip the pairing.
///
/// Two honest options remain, and they differ by side:
///
///  * **hub** (`key_path = Some(..)`) — 32 random bytes generated on first run and
///    kept in that file. Restarting keeps the fingerprint, so paired phones do not
///    have to re-pair; deleting the file does force re-pairing, which is the point.
///    If the file cannot be written (read-only media), the hub runs with an
///    in-memory key and says so in the log — pairing then works once.
///  * **source** (`key_path = None`) — the label *is* the secret. Android's Kotlin
///    layer stores a random hex value in its private preferences and hands that here,
///    so hashing it is a normal KDF over 128+ bits of entropy, and the hub's trust
///    record stays valid across restarts.
///
/// `BMP_IDENTITY_LABEL=<label>` overrides both with the old deterministic behaviour.
/// That is for tests and demos that need a predictable fingerprint, never for users.
fn identity_for(label: &str, key_path: Option<&Path>) -> Identity {
    if let Ok(l) = std::env::var("BMP_IDENTITY_LABEL") {
        if !l.is_empty() {
            log::warn!("bmp: BMP_IDENTITY_LABEL is set — using a derived key, do not ship this");
            return Identity::from_label(&l);
        }
    }
    let Some(key) = key_path else {
        return Identity::from_label(if label.is_empty() { "bmp-phone" } else { label });
    };
    match Identity::load_or_create(key) {
        Ok(id) => id,
        Err(e) => {
            log::warn!("bmp: cannot keep an identity at {} ({e}); this hub's fingerprint changes on every run", key.display());
            Identity::generate()
        }
    }
}

fn device_hex(b: &[u8; 8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Accepts `a1b2c3d4e5f60708`, `A1B2-C3D4-...` or the 19 character fingerprint.
fn parse_device(s: &str) -> Result<[u8; 8], String> {
    let hex: String = s
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if hex.len() != 16 {
        return Err(format!("expected an 8 byte device id, got {} hex digits", hex.len()));
    }
    let bytes = hex.as_bytes();
    let mut out = [0u8; 8];
    for i in 0..8 {
        out[i] = (digit(bytes[i * 2]) << 4) | digit(bytes[i * 2 + 1]);
    }
    Ok(out)
}

fn digit(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => 0,
    }
}

// ------------------------------------------------------------- snapshots ---

fn device_dto(d: &DeviceInfo) -> DeviceDto {
    DeviceDto {
        id: d.id.clone(),
        name: d.name.clone(),
        is_default: d.is_default,
        channels: d.channels as u32,
        sample_rates: d.sample_rates.clone(),
        backend: d.backend.clone(),
        summary: d.summary(),
        usable: d.choose_format().is_some(),
    }
}

fn engine_dto(s: &EngineStats) -> EngineDto {
    EngineDto {
        running: s.running,
        device: s.device.clone(),
        sample_rate: s.sample_rate,
        channels: s.channels as u32,
        resampling: s.resampling,
        decoupled: s.decoupled,
        master_gain: s.master_gain as f64,
        frames_output: s.frames_output,
        uptime_seconds: s.uptime_seconds(),
        underruns: s.underruns,
        clipped_blocks: s.clipped_blocks,
        starved_blocks: s.starved_blocks,
        mix_blocks: s.mix_blocks,
        silence_frames: s.silence_frames,
        peak: s.peak as f64,
        mean_latency_ms: s.mean_latency_ms as f64,
        max_latency_ms: s.max_latency_ms as f64,
        sources: s
            .sources
            .iter()
            .map(|x: &SourceSnapshot| SourceMeterDto {
                id: x.id,
                label: x.label.clone(),
                gain: x.gain as f64,
                muted: x.muted,
                streaming: x.streaming,
                depth_ms: x.depth_ms,
                level: x.level as f64,
                packets_in: x.packets_in,
                frames_in: x.frames_in,
                frames_played: x.frames_played,
                underruns: x.underruns,
                stale: x.stale,
            })
            .collect(),
    }
}

/// Merge hub peer info with the engine's own view of the same stream.
///
/// The two sides key on different ids (`device_id` vs engine `source_id`), and a
/// peer that has been approved but has not sent audio yet exists only on one of
/// them — hence the join rather than trusting either list alone.
fn peer_dto(p: &HubPeer, snap: Option<&SourceSnapshot>) -> PeerDto {
    PeerDto {
        device_id: device_hex(&p.device_id),
        name: p.name.clone(),
        platform: p.platform.clone(),
        addr: p.addr.to_string(),
        source_id: p.source_id,
        codec: p.codec.as_str().to_string(),
        sas: p.sas.clone(),
        token_ok: p.token_ok,
        accepted: p.accepted,
        resumed: p.resumed,
        stale: p.stale,
        streaming: snap.map(|s| s.streaming).unwrap_or(false),
        packets: p.packets,
        audio_packets: p.audio_packets,
        bytes: p.bytes,
        frames_in: p.frames_in,
        auth_failures: p.auth_failures,
        last_rx_ms: p.last_rx_ms,
        gain: snap.map(|s| s.gain as f64).unwrap_or(1.0),
        muted: snap.map(|s| s.muted).unwrap_or(false),
        depth_ms: snap.map(|s| s.depth_ms).unwrap_or(0),
        level: snap.map(|s| s.level as f64).unwrap_or(0.0),
        underruns: snap.map(|s| s.underruns).unwrap_or(0),
        mean_latency_ms: snap
            .map(|s| s.latency.mean_ms as f64)
            .unwrap_or(0.0),
        max_latency_ms: snap.map(|s| s.latency.max_ms as f64).unwrap_or(0.0),
    }
}

/// Whether a usable output endpoint exists, cached.
///
/// `bmp_audio_engine::has_audio_backend()` enumerates every WASAPI endpoint and its
/// supported configs — a slow COM round-trip. The synchronous `hub_state` poll runs on
/// the Flutter UI thread every few hundred milliseconds, so calling it there stalled the
/// window: general lag, and (because the UI thread could not process the activation
/// message) the app being unrecoverable after it lost focus. The value only changes when
/// hardware is plugged in or out, which the UI signals with an explicit re-scan
/// ([`list_devices`]), so it is computed once and refreshed there instead.
static HAS_BACKEND: OnceLock<AtomicBool> = OnceLock::new();

fn has_backend_cached() -> bool {
    HAS_BACKEND
        .get_or_init(|| AtomicBool::new(has_audio_backend()))
        .load(Ordering::Relaxed)
}

fn refresh_has_backend(present: bool) {
    HAS_BACKEND
        .get_or_init(|| AtomicBool::new(present))
        .store(present, Ordering::Relaxed);
}

fn snapshot(hr: &HubRuntime) -> HubStateDto {
    let hub = &hr.hub;
    let stats: HubStats = hub.stats();
    let engine_stats = hr
        .engine
        .lock()
        .map(|e| e.stats())
        .unwrap_or_default();
    let by_id: std::collections::HashMap<u32, &SourceSnapshot> = engine_stats
        .sources
        .iter()
        .map(|s| (s.id, s))
        .collect();
    let peers = hub
        .peers()
        .iter()
        .map(|p| peer_dto(p, by_id.get(&p.source_id).copied()))
        .collect();
    // `pending()` yields (device, name, sas). The platform is not part of that
    // tuple but a pending peer already appears in `peers()`, so the row can be
    // completed from there.
    let pending = hub
        .pending()
        .iter()
        .map(|(id, name, sas)| PendingDto {
            device_id: device_hex(&id.0),
            name: name.clone(),
            platform: hub
                .peer_for(id.0)
                .map(|p| p.platform)
                .unwrap_or_default(),
            sas: sas.clone(),
        })
        .collect();
    HubStateDto {
        running: true,
        name: hub.config().name.clone(),
        port: hub.port() as u32,
        addr: hub
            .addr()
            .map(|a| a.to_string())
            .unwrap_or_else(|_| "unbound".into()),
        fingerprint: hub.fingerprint(),
        require_pairing: hub.config().require_pairing,
        announced: hr.announced,
        peers,
        pending,
        trusted: hub
            .trusted()
            .iter()
            .map(|r| format!("{} ({})", r.name, device_hex(&r.device_id)))
            .collect(),
        packets: stats.packets,
        bytes: stats.bytes,
        auth_failures: stats.auth_failures,
        rejected: stats.rejected,
        streaming: stats.streaming as u32,
        engine: engine_dto(&engine_stats),
        // Not enumerated on the poll hot path — that blocked the UI thread. The dropdown
        // is fed by the explicit `list_devices` re-scan, so this field is unused here.
        devices: Vec::new(),
        has_backend: has_backend_cached(),
        recording: hr.recording,
        record_path: hr
            .record
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        recorded_ms: hr.recorded_ms.load(Ordering::Relaxed),
        notice: String::new(),
    }
}

fn idle_hub_state() -> HubStateDto {
    HubStateDto {
        running: false,
        name: String::new(),
        port: DEFAULT_PORT as u32,
        addr: String::new(),
        fingerprint: String::new(),
        require_pairing: true,
        announced: false,
        peers: Vec::new(),
        pending: Vec::new(),
        trusted: Vec::new(),
        packets: 0,
        bytes: 0,
        auth_failures: 0,
        rejected: 0,
        streaming: 0,
        engine: EngineDto {
            running: false,
            ..Default::default()
        },
        // See the note in `snapshot`: never enumerate devices from a synchronous poll.
        devices: Vec::new(),
        has_backend: has_backend_cached(),
        recording: false,
        record_path: String::new(),
        recorded_ms: 0,
        notice: String::new(),
    }
}

// -------------------------------------------------------------- commands ---

/// Start the hub: open the endpoint, bind the UDP socket, begin accepting peers.
///
/// `record_path` selects the diagnostic path (offline engine, nothing audible,
/// the mix written out as WAV) which is how the pipeline is tested on a machine
/// with no sound hardware.
pub async fn start_hub(cfg: HubStartDto) -> Result<HubStateDto, String> {
    let slot = hub_slot();
    {
        let guard = slot.lock().map_err(|_| "hub state poisoned".to_string())?;
        if guard.is_some() {
            return Err("the hub is already running — stop it first".into());
        }
    }

    let recording = !cfg.record_path.is_empty();
    let engine = if recording {
        let mut e = AudioEngine::new(
            EngineConfig {
                spawn_pump: false,
                ..EngineConfig::offline()
            },
            Box::new(FileSink::memory(PcmFormat::standard())),
        )
        .map_err(err)?;
        e.play().map_err(err)?;
        e
    } else {
        let mut ec = EngineConfig::default();
        if !cfg.device.is_empty() {
            ec = ec.with_device(cfg.device.clone());
        }
        // One lever, two effects: a buffer below the default target means the
        // operator pulled for latency, so shrink the output callback period on top
        // of the (already smaller) jitter prefill. `buffer_ms` reaches the jitter
        // buffer through `HubConfig`; this covers the sink's own share.
        let low_latency = cfg.buffer_ms.clamp(10, 500) < bmp_common::DEFAULT_BUFFER_MS;
        ec = ec.with_low_latency(low_latency);
        AudioEngine::start(ec).map_err(err)?
    };
    let engine = Arc::new(Mutex::new(engine));

    let hub_cfg = HubConfig {
        name: cfg.name.clone(),
        require_pairing: cfg.require_pairing,
        max_sources: cfg.max_sources.clamp(1, 16) as usize,
        buffer_ms: cfg.buffer_ms.clamp(10, 500),
        ..HubConfig::on(if cfg.port == 0 { DEFAULT_PORT } else { cfg.port })
    };
    let peers = store_path(&cfg.store_path);
    // The private key lives beside the trust store: both are "this hub's memory", and
    // a user who wants to start over deletes the same directory. The file name is
    // fixed rather than built from `cfg.identity` — that string may come from a text
    // field, and a path separator in it must not be able to walk out of this folder.
    let mut key = peers
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    key.push("bmp-hub.key");
    let id = identity_for(&cfg.identity, Some(&key));
    let device = id.device_id();
    let sink: Arc<dyn SourceSink> = Arc::new(EngineSink::new(engine.clone()));
    let hub = Arc::new(
        Hub::bind(hub_cfg, id, device, peers, sink)
            .await
            .map_err(err)?,
    );

    let stop = Arc::new(AtomicBool::new(false));
    let mut tasks = Vec::new();
    tasks.push(tokio::spawn(Arc::clone(&hub).run(stop.clone())));
    let recorded_ms = Arc::new(AtomicU64::new(0));
    if recording {
        tasks.push(tokio::spawn(record_pump(
            engine.clone(),
            stop.clone(),
            recorded_ms.clone(),
        )));
    }
    let announced = if cfg.announce {
        // A phone browsing after startup needs a live responder, not the one-shot
        // announce: it sends a query and waits, and nothing would answer. Bind 5353
        // on the LAN adapter and reply; fall back to the one-shot announce if the
        // port can't be taken (Bonjour holds it, or no permission).
        let name = hub.config().name.clone();
        let info = bmp_networking::hub_info(&name, VERSION, &hub.fingerprint(), hub.port());
        match bmp_networking::discovery::bind_mdns_socket_on(local_ip()) {
            Ok(sock) => {
                tasks.push(tokio::spawn(bmp_networking::discovery::run_responder(
                    Arc::new(sock),
                    name,
                    info,
                    local_ip().unwrap_or(std::net::Ipv4Addr::LOCALHOST),
                    stop.clone(),
                )));
                true
            }
            Err(_) => announce(&name, hub.port(), &hub.fingerprint()),
        }
    } else {
        false
    };

    let hr = HubRuntime {
        hub,
        engine,
        stop,
        tasks,
        record: if recording {
            Some(PathBuf::from(&cfg.record_path))
        } else {
            None
        },
        recording,
        announced,
        recorded_ms,
    };
    let out = snapshot(&hr);
    *slot.lock().map_err(|_| "hub state poisoned".to_string())? = Some(hr);
    Ok(out)
}

/// Pull the offline mix forward, mirroring `bmp-cli hub --record`.
async fn record_pump(engine: Arc<Mutex<AudioEngine>>, stop: Arc<AtomicBool>, done: Arc<AtomicU64>) {
    while !stop.load(Ordering::Relaxed) {
        let frames = {
            match engine.lock() {
                Ok(mut e) => e.render_ms(10).unwrap_or(0) as u64,
                Err(_) => break,
            }
        };
        done.fetch_add(frames, Ordering::Relaxed);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Stop the hub. In diagnostic mode the recording is written out first.
pub async fn stop_hub() -> Result<HubStateDto, String> {
    let taken = hub_slot()
        .lock()
        .map_err(|_| "hub state poisoned".to_string())?
        .take();
    let Some(mut hr) = taken else {
        return Err("the hub is not running".into());
    };
    hr.stop.store(true, Ordering::Relaxed);
    let final_state = snapshot(&hr);

    // Goodbye so phones drop the row immediately rather than after a timeout.
    if hr.announced {
        goodbye(&hr.hub.config().name);
    }
    if hr.recording {
        let frames = {
            match hr.engine.lock() {
                Ok(mut e) => {
                    let before = e.samples().len() as u64;
                    let _ = e.stop();
                    before
                }
                Err(_) => 0,
            }
        };
        hr.recorded_ms.store(
            frames / STANDARD_CHANNELS as u64 * 1000 / STANDARD_SAMPLE_RATE as u64,
            Ordering::Relaxed,
        );
        if let Some(path) = hr.record.clone() {
            if let Ok(mut e) = hr.engine.lock() {
                if let Ok(data) = e.finish_file() {
                    let _ = bmp_audio_engine::write_wav(&path, data.format, &data.samples);
                }
            }
        }
    }
    for t in hr.tasks.drain(..) {
        t.abort();
    }
    let mut out = final_state;
    out.running = false;
    Ok(out)
}

/// Poll the hub screen. Never blocks, never fails.
#[frb(sync)]
pub fn hub_state() -> HubStateDto {
    match hub_slot().lock() {
        Ok(g) => match g.as_ref() {
            Some(hr) => snapshot(hr),
            None => idle_hub_state(),
        },
        Err(_) => idle_hub_state(),
    }
}

/// Output endpoints, for the device dropdown. Selecting one restarts the hub.
#[frb(sync)]
pub fn list_devices() -> Vec<DeviceDto> {
    let devs = bmp_audio_engine::list_devices();
    // This is the explicit re-scan (app startup and the "re-scan" button), so it is the
    // correct place to refresh the cached endpoint flag that the hot-path poll reads.
    refresh_has_backend(!devs.is_empty());
    devs.iter().map(device_dto).collect()
}

/// The name the engine is actually rendering to.
#[frb(sync)]
pub fn current_device() -> String {
    hub_slot()
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref()
                .and_then(|hr| hr.engine.lock().ok().map(|e| e.device().name))
        })
        .unwrap_or_default()
}

/// Allow a pending pairing. Returns false if the device id is unknown.
#[frb(sync)]
pub fn approve(device_id: String) -> Result<bool, String> {
    let id = parse_device(&device_id)?;
    with_hub(|hub| {
        hub.accept(id);
        Ok(true)
    })
}

#[frb(sync)]
pub fn deny(device_id: String) -> Result<bool, String> {
    let id = parse_device(&device_id)?;
    with_hub(|hub| {
        hub.deny(id);
        Ok(true)
    })
}

/// Drop a live session without forgetting the pairing (AC 7's "disconnect").
#[frb(sync)]
pub fn kick(device_id: String) -> Result<bool, String> {
    let id = parse_device(&device_id)?;
    with_hub(|hub| {
        hub.disconnect(id);
        Ok(true)
    })
}

/// Remove a device from the trust store, so it must pair again.
#[frb(sync)]
pub fn forget(device_id: String) -> Result<bool, String> {
    let id = parse_device(&device_id)?;
    with_hub(|hub| hub.forget(id).map_err(err))
}

/// Per-source gain (AC 6). `source_id` comes from [`hub_state`]'s peers.
#[frb(sync)]
pub fn set_peer_gain(device_id: String, gain: f64) -> Result<bool, String> {
    set_source_control(device_id, gain, None)
}

#[frb(sync)]
pub fn set_peer_muted(device_id: String, muted: bool) -> Result<bool, String> {
    set_source_control(device_id, -1.0, Some(muted))
}

fn set_source_control(device_id: String, gain: f64, muted: Option<bool>) -> Result<bool, String> {
    let id = parse_device(&device_id)?;
    let guard = hub_slot().lock().map_err(|_| "hub state poisoned".to_string())?;
    let hr = guard.as_ref().ok_or("the hub is not running")?;
    let source_id = hr
        .hub
        .peer_for(id)
        .map(|p| p.source_id)
        .ok_or("that device has no live session — it must stream before it can be mixed")?;
    let e = hr.engine.lock().map_err(|_| "engine poisoned".to_string())?;
    Ok(match (gain, muted) {
        (_, Some(m)) => e.set_source_muted(source_id, m),
        (g, None) => e.set_source_gain(source_id, g.clamp(0.0, 2.0) as f32),
    })
}

/// Master gain for BMP audio only. Windows' own volume stays under Windows' control.
#[frb(sync)]
pub fn set_master_gain(gain: f64) -> Result<(), String> {
    let guard = hub_slot().lock().map_err(|_| "hub state poisoned".to_string())?;
    let hr = guard.as_ref().ok_or("the hub is not running")?;
    hr.engine
        .lock()
        .map_err(|_| "engine poisoned".to_string())?
        .set_master_gain(gain.clamp(0.0, 2.0) as f32);
    Ok(())
}

/// Mute or unmute every incoming stream at once, leaving Windows audio alone.
#[frb(sync)]
pub fn set_all_muted(muted: bool) -> Result<(), String> {
    let guard = hub_slot().lock().map_err(|_| "hub state poisoned".to_string())?;
    let hr = guard.as_ref().ok_or("the hub is not running")?;
    hr.engine
        .lock()
        .map_err(|_| "engine poisoned".to_string())?
        .set_all_muted(muted);
    Ok(())
}

fn with_hub<T>(f: impl FnOnce(&Hub) -> Result<T, String>) -> Result<T, String> {
    let guard = hub_slot().lock().map_err(|_| "hub state poisoned".to_string())?;
    let hr = guard.as_ref().ok_or("the hub is not running")?;
    f(&hr.hub)
}

/// The build/protocol version the UI can show in an about box.
#[frb(sync)]
pub fn version() -> String {
    format!("bmp {VERSION} (protocol v{PROTOCOL_VERSION})")
}

/// Codecs compiled into *this* build, for the diagnostics screen. A build without
/// the Opus C library says so instead of pretending.
#[frb(sync)]
pub fn codecs() -> String {
    let mut v = vec!["pcm-s16".to_string(), "aes-256-gcm".to_string()];
    if CAPABILITIES & CAP_OPUS != 0 {
        v.insert(0, "opus".to_string());
    }
    v.join(", ")
}

/// True when an audio backend exists at all. False in CI containers, where the
/// hub can still be exercised in diagnostic (record) mode.
#[frb(sync)]
pub fn backend_available() -> bool {
    has_audio_backend()
}

// ---------------------------------------------------------- mdns helpers ---

/// Announce the hub so phones see it without an address being typed. Failure is
/// not fatal (a firewall may block multicast) — the caller falls back to manual
/// entry, which is why this reports a bool instead of an error.
fn announce(name: &str, port: u16, fingerprint: &str) -> bool {
    let Ok(sock) = std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0)) else {
        return false;
    };
    let info = bmp_networking::hub_info(name, VERSION, fingerprint, port);
    let bytes = build_announce(name, &info, local_ip().unwrap_or(std::net::Ipv4Addr::LOCALHOST));
    sock.send_to(&bytes, SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT)))
        .is_ok()
}

fn goodbye(name: &str) {
    if let Ok(sock) = std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0)) {
        let _ = sock.send_to(
            &build_goodbye(name),
            SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT)),
        );
    }
}

fn local_ip() -> Option<std::net::Ipv4Addr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    // UDP connect() sends nothing; it only asks the kernel to pick a route.
    s.connect(("8.8.8.8", 53)).ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(v4) => Some(v4),
        _ => None,
    }
}

/// Browse for hubs. Android has `NsdManager`, which is what the mobile app uses;
/// this exists so the desktop app (and tests) can find a hub on another machine
/// without anyone typing an address.
pub async fn scan_hubs(timeout_ms: u64) -> Result<Vec<FoundHubDto>, String> {
    // Browse from an ephemeral port, not 5353: on Android the system mdnsd owns
    // 5353 and can swallow the hub's unicast reply before this socket sees it.
    let sock = bmp_networking::discovery::bind_browse_socket().map_err(err)?;
    let dest = SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT));
    sock.send_to(&build_query(), dest).await.map_err(err)?;

    let mut found: Vec<FoundHubDto> = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms.max(200));
    let mut buf = vec![0u8; 2048];
    loop {
        let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remain.is_zero() {
            break;
        }
        let (n, from) = match tokio::time::timeout(remain, sock.recv_from(&mut buf)).await {
            Ok(Ok(pair)) => pair,
            Ok(Err(e)) => return Err(err(e)),
            Err(_) => break,
        };
        if n <= 12 {
            continue;
        }
        let Ok(msg) = parse(&buf[..n]) else { continue };
        let ip = match from.ip() {
            IpAddr::V4(v4) => Some(v4),
            _ => None,
        };
        for h in hubs_from_message(&msg, ip) {
            let dto = found_dto(&h);
            if !found.iter().any(|f| f.fingerprint == dto.fingerprint) {
                found.push(dto);
            }
        }
    }
    Ok(found)
}

fn found_dto(h: &DiscoveredHub) -> FoundHubDto {
    FoundHubDto {
        name: h.instance.clone(),
        host: h.addr.ip().to_string(),
        port: h.addr.port() as u32,
        fingerprint: h.fingerprint.clone(),
        version: h.version.clone(),
    }
}

// ------------------------------------------------------------ source side ---

/// The Android half: capture arrives as PCM, this encodes and sends it.
struct SourceRuntime {
    sender: Arc<tokio::sync::Mutex<Sender>>,
    queue: Arc<Mutex<VecDeque<f32>>>,
    stop: Arc<AtomicBool>,
    dropped_frames: Arc<AtomicU64>,
    task: Option<tokio::task::JoinHandle<()>>,
    hub: String,
    error: String,
    /// Last snapshot that was read while the sender lock was free. `source_state`
    /// serves this when a poll races `drive` holding the lock, so the SAS code and
    /// state never blank out mid-handshake.
    snap: Arc<Mutex<Option<SourceStateDto>>>,
}

fn source_slot() -> &'static Mutex<Option<SourceRuntime>> {
    static SRC: OnceLock<Mutex<Option<SourceRuntime>>> = OnceLock::new();
    SRC.get_or_init(|| Mutex::new(None))
}

/// Queue ceiling. At 48 kHz stereo, 200 ms costs 19 200 floats; anything past
/// ~4 s is a stalled network and the oldest audio is the wrong thing to keep.
const QUEUE_SAMPLES: usize = STANDARD_SAMPLE_RATE as usize * 4 * STANDARD_CHANNELS as usize;
const BLOCK_FRAMES: usize = bmp_common::FRAMES_PER_PACKET as usize;

/// How long to keep a session the hub has stopped speaking about before pairing again.
///
/// The sender can only stop *claiming* a stream: two seconds of silence turns `Live` into
/// `Reconnecting`, which is honest but not a repair. Repairing needs the identity, which a
/// [`Sender`] deliberately does not own, so the task that made the first handshake makes
/// the next one.
const REPAIR_AFTER: Duration = Duration::from_secs(6);

/// First gap between repair handshakes, and the ceiling that gap doubles towards.
///
/// A hub that is switched off for the night must not be polled every second by every phone
/// that used to stream to it, but a phone that walks back into range should be useful soon.
const REPAIR_GAP_FIRST: Duration = Duration::from_secs(1);
const REPAIR_GAP_MAX: Duration = Duration::from_secs(20);

/// Pair with a hub and start the sender task.
///
/// Pairing is deliberately *not* awaited to completion here beyond
/// `approval_timeout_ms`: a hub with pairing on waits for a human. The state
/// string tells the UI whether to show the SAS code and wait.
pub async fn start_source(cfg: SourceStartDto) -> Result<SourceStateDto, String> {
    if source_slot()
        .lock()
        .map_err(|_| "source state poisoned".to_string())?
        .is_some()
    {
        return Err("already streaming — stop first".into());
    }
    let port = if cfg.port == 0 { DEFAULT_PORT } else { cfg.port as u16 };
    let addr: SocketAddr = match cfg.hub.parse() {
        Ok(a) => a,
        Err(_) => format!("{}:{port}", cfg.hub)
            .parse()
            .map_err(|_| "hub address is not a host or host:port".to_string())?,
    };
    if cfg.hub.is_empty() {
        return Err("no hub address".into());
    }

    let link = UdpLink::bind_any(0).await.map_err(err)?;
    let mut sc = SenderConfig::new(addr, cfg.name.clone());
    sc.platform = cfg.platform.clone();
    sc.prefer_opus = cfg.prefer_opus;
    sc.bitrate = cfg.bitrate.max(6_000);
    sc.approval_timeout = Duration::from_millis(cfg.approval_timeout_ms.max(200));
    let mut sender = Sender::new(link, sc);

    // No key file on this side: the label is expected to be the phone's own stored
    // random secret (see `identity_for`), which the hub memorises as its device key.
    // Shared with `drive`, because only the task that can re-handshake may hold it.
    let id = Arc::new(identity_for(&cfg.identity, None));
    let state = sender
        .connect(&id, id.device_id(), None)
        .await
        .map_err(err)?;
    let hub_label = format!("{}:{}", cfg.hub, port);
    let sender = Arc::new(tokio::sync::Mutex::new(sender));
    let snap: Arc<Mutex<Option<SourceStateDto>>> = Arc::new(Mutex::new(None));

    // Publish the numbers pairing produced before the send task starts, so the
    // first UI poll already shows the SAS code the user has to compare.
    let mut dto = {
        let s = sender.lock().await;
        state_dto(&s, &SourceRuntime {
            sender: Arc::clone(&sender),
            queue: Arc::new(Mutex::new(VecDeque::new())),
            stop: Arc::new(AtomicBool::new(false)),
            dropped_frames: Arc::new(AtomicU64::new(0)),
            task: None,
            hub: hub_label.clone(),
            error: String::new(),
            snap: Arc::clone(&snap),
        })
    };
    dto.running = true;
    dto.state = state.as_str().to_string();
    dto.queue_ms = 0;

    let queue: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicU64::new(0));
    let task = tokio::spawn(drive(
        Arc::clone(&sender),
        Arc::clone(&id),
        Arc::clone(&queue),
        Arc::clone(&stop),
        Arc::clone(&dropped),
    ));
    dto.hub = hub_label.clone();
    // Seed the cache so the very first poll after connect() already shows the code,
    // even if it happens to race drive() holding the sender lock.
    if let Ok(mut c) = snap.lock() {
        *c = Some(dto.clone());
    }
    *source_slot().lock().map_err(|_| "source state poisoned".to_string())? = Some(SourceRuntime {
        sender,
        queue,
        stop,
        dropped_frames: dropped,
        task: Some(task),
        hub: hub_label,
        error: String::new(),
        snap,
    });
    Ok(dto)
}

/// Pull from the capture queue at the sender's own pace.
///
/// Pacing is anchored to the wall clock, not to a fixed sleep: every tick we hand
/// the sender *all* the blocks the clock says are already due. Sending one block
/// per `sleep(tick)` instead makes the cost of each send (encode + seal + UDP +
/// lock) eat into the next block's budget, so on a phone the loop drifts behind
/// the capture rate, the queue creeps to its ceiling, and the user hears seconds
/// of echo plus drop-crackle (acceptance criteria 1/4/5).
async fn drive(
    sender: Arc<tokio::sync::Mutex<Sender>>,
    id: Arc<Identity>,
    queue: Arc<Mutex<VecDeque<f32>>>,
    stop: Arc<AtomicBool>,
    dropped: Arc<AtomicU64>,
) {
    let need = BLOCK_FRAMES * STANDARD_CHANNELS as usize;
    let block_ms = bmp_common::PACKET_MS as u64;
    let tick = Duration::from_millis(block_ms);
    // A live passthrough must favour *now* over *complete*: once we are live, never
    // hand the network more than a bounded amount of buffered audio, so a stall
    // cannot leave seconds of stale sound queued behind the fresh stuff. The exact
    // ceiling follows the hub's own playout target (see the loop), tightened when
    // the hub pulled for low latency.
    let clock = tokio::time::Instant::now();
    let mut sent_blocks: u64 = 0;
    // The repair ladder's own clock: when the sender stopped believing the stream, when we
    // last tried to do something about it, and how long to leave between tries. All three
    // only matter while the doubt is continuous, so a link that recovers clears them.
    let mut doubt: Option<tokio::time::Instant> = None;
    let mut last_try: Option<tokio::time::Instant> = None;
    let mut gap = REPAIR_GAP_FIRST;
    while !stop.load(Ordering::Relaxed) {
        // How many blocks should already be on the wire if we were keeping pace.
        let due = clock.elapsed().as_millis() as u64 / block_ms;
        while sent_blocks < due && !stop.load(Ordering::Relaxed) {
            let mut s = sender.lock().await;
            if !s.is_live() {
                // connect() may have stopped waiting before a human pressed Allow.
                // Keep reading so a late `Ready` still puts us live instead of leaving
                // the phone stuck on "waiting for approval" with nothing ever sent. A
                // refusal lands in the sender's state, which is what the UI reads, so
                // the error itself is only worth a line in the log.
                if let Err(e) = s.wait_for_ready().await {
                    log::info!("bmp source: the hub will not stream to us: {e}");
                }
                break;
            }
            let block = {
                let Ok(mut q) = queue.lock() else { break };
                // Send-ahead follows the hub's playout buffer: ~3x it, floored at
                // 120 ms so a jittery link still has slack and capped at 250 ms
                // (the old fixed budget) so a default hub is unchanged. A
                // low-latency hub (buffer 40 ms) trims stale audio after a stall
                // roughly twice as fast, pulling the tail-in latency down.
                let lead_ms = (s.buffer_ms() as u64 * 3).clamp(120, 250);
                let max_lead_blocks = (lead_ms / block_ms).max(1) as usize;
                // Shed the stale head so latency stays bounded after a stall.
                while q.len() / need > max_lead_blocks {
                    for _ in 0..need {
                        if q.pop_front().is_some() {
                            dropped.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                if q.len() >= need {
                    (0..need).map(|_| q.pop_front().unwrap_or(0.0)).collect::<Vec<_>>()
                } else {
                    Vec::new()
                }
            };
            if block.is_empty() {
                break;
            }
            let _ = s.send_pcm(&block).await;
            sent_blocks += 1;
        }
        // Read the socket on every tick, live or not. A phone that only listens while
        // it is waiting never notices the hub kicking it, refusing it or closing, and
        // goes on believing it is streaming into a slot nobody owns. `pump` also owns
        // the liveness ping, so a hub waiting for a human is kept warm too.
        {
            let mut s = sender.lock().await;
            s.pump(Duration::ZERO).await;
            let state = s.state();
            // The last rung. Past `REPAIR_AFTER` with no answer there is nothing left to
            // wait for: the session key, the stream id and the negotiated codec all died
            // with the silence, so the only way back is a handshake and the hub decides
            // afterwards whether that needs another press of Allow.
            if matches!(state, SenderState::Reconnecting | SenderState::Lost) {
                let since = doubt.unwrap_or_else(tokio::time::Instant::now);
                doubt = Some(since);
                let retry_now = last_try.map(|t| t.elapsed() >= gap).unwrap_or(true);
                if since.elapsed() >= REPAIR_AFTER && retry_now {
                    last_try = Some(tokio::time::Instant::now());
                    s.forget();
                    match s.connect(&id, id.device_id(), None).await {
                        Ok(_) => {
                            let waited = since.elapsed().as_secs();
                            log::info!("bmp source: paired again after {waited} s of silence");
                            doubt = None;
                            gap = REPAIR_GAP_FIRST;
                            // Anything captured during the outage is late by exactly the
                            // length of the outage, so it is thrown away rather than played,
                            // and the pace anchor restarts from now instead of catching up.
                            if let Ok(mut q) = queue.lock() {
                                dropped.fetch_add(q.len() as u64, Ordering::Relaxed);
                                q.clear();
                            }
                            sent_blocks = clock.elapsed().as_millis() as u64 / block_ms;
                        }
                        Err(e) => {
                            log::warn!("bmp source: the repair handshake failed: {e}");
                            gap = (gap * 2).min(REPAIR_GAP_MAX);
                        }
                    }
                }
            } else {
                doubt = None;
                gap = REPAIR_GAP_FIRST;
            }
        }
        tokio::time::sleep(tick).await;
    }
    let mut s = sender.lock().await;
    let _ = s.disconnect().await;
}

/// Hand captured PCM to the encoder. Called from the Kotlin capture callback, so
/// it must not block: it appends and, if the queue is full, drops the *oldest*
/// audio and counts it (that counter is the UI's stutter warning).
#[frb(sync)]
pub fn push_pcm(samples: Vec<f32>) -> Result<u32, String> {
    let guard = source_slot().lock().map_err(|_| "source state poisoned".to_string())?;
    let src = guard.as_ref().ok_or("not streaming")?;
    let mut q = src.queue.lock().map_err(|_| "queue poisoned".to_string())?;
    for s in samples {
        if q.len() >= QUEUE_SAMPLES {
            q.pop_front();
            src.dropped_frames.fetch_add(1, Ordering::Relaxed);
        }
        q.push_back(s);
    }
    Ok((q.len() as u64 * 1000
        / STANDARD_CHANNELS as u64
        / STANDARD_SAMPLE_RATE as u64) as u32)
}

#[frb(sync)]
pub fn source_state() -> SourceStateDto {
    let Ok(guard) = source_slot().lock() else {
        return SourceStateDto::default();
    };
    let Some(src) = guard.as_ref() else {
        return SourceStateDto::default();
    };
    let queue_ms = src
        .queue
        .lock()
        .map(|q| {
            q.len() as u64 * 1000 / STANDARD_CHANNELS as u64 / STANDARD_SAMPLE_RATE as u64
        })
        .unwrap_or(0);
    // The sender is behind an async lock; peeking it from a sync call would block,
    // so a poll that wins the lock refreshes the published snapshot and a poll that
    // loses it serves the last good one (never a blank row that hides the code).
    let snap = match src.sender.clone().try_lock() {
        Ok(s) => {
            let mut dto = state_dto(&s, src);
            dto.queue_ms = queue_ms;
            if let Ok(mut c) = src.snap.lock() {
                *c = Some(dto.clone());
            }
            dto
        }
        Err(_) => src
            .snap
            .lock()
            .ok()
            .and_then(|c| (*c).clone())
            .map(|mut d| {
                d.queue_ms = queue_ms;
                d
            })
            .unwrap_or_else(|| SourceStateDto {
                running: true,
                hub: src.hub.clone(),
                queue_ms,
                dropped_frames: src.dropped_frames.load(Ordering::Relaxed),
                error: src.error.clone(),
                ..Default::default()
            }),
    };
    drop(guard);
    snap
}

fn state_dto(s: &Sender, src: &SourceRuntime) -> SourceStateDto {
    let st = s.stats();
    SourceStateDto {
        running: !matches!(s.state(), SenderState::Idle),
        state: s.state().as_str().to_string(),
        hub: src.hub.clone(),
        fingerprint: st.hub_fingerprint.clone(),
        sas: s.sas(),
        codec: st.codec.map(|c| c.as_str().to_string()).unwrap_or_default(),
        stream_id: s.stream_id(),
        datagram_bytes: s.datagram_bytes() as u32,
        packets: st.packets,
        bytes: st.bytes,
        encode_us: st.encode_us,
        last_seq: st.last_seq,
        queue_ms: 0,
        dropped_frames: src.dropped_frames.load(Ordering::Relaxed),
        error: src.error.clone(),
    }
}

/// Stop streaming and say goodbye so the hub's row clears at once.
pub async fn stop_source() -> Result<SourceStateDto, String> {
    let taken = source_slot()
        .lock()
        .map_err(|_| "source state poisoned".to_string())?
        .take();
    let Some(mut src) = taken else {
        return Err("not streaming".into());
    };
    src.stop.store(true, Ordering::Relaxed);
    if let Some(t) = src.task.take() {
        let _ = tokio::time::timeout(Duration::from_millis(500), t).await;
    }
    let mut out = SourceStateDto {
        running: false,
        state: "idle".into(),
        hub: src.hub.clone(),
        dropped_frames: src.dropped_frames.load(Ordering::Relaxed),
        error: src.error.clone(),
        ..Default::default()
    };
    if let Ok(s) = src.sender.try_lock() {
        out.packets = s.stats().packets;
        out.bytes = s.stats().bytes;
    }
    Ok(out)
}

