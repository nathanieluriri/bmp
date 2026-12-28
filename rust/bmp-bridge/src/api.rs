//! The Flutter <-> Rust boundary.
//!
//! Spec section 8.3 says to keep this narrow: *commands, configuration, structured
//! status events and metering data* cross the boundary, and raw audio buffers stay
//! inside native code wherever possible. That is what this module is. PCM goes
//! through [`crate::native`] instead; the only bulk that crosses here is the
//! status the UI polls ([`hub_state`], [`source_state`]).
//!
//! Everything is plain data on purpose: no locks, no `Arc`, no lifetimes and no
//! async traits in a signature, because those are exactly the shapes a binding
//! generator cannot express. Rust owns the only copy of the state (the hub slot
//! in [`hub_slot`] and the sender slot in [`source_slot`]); Dart asks questions
//! and issues commands, and async entry points run on the runtime that
//! `flutter_rust_bridge` owns.
//!
//! Sync Rust functions become sync Dart functions and run on the calling thread,
//! which is why they must never block: status calls only read snapshots that
//! background tasks publish.

use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bmp_audio_engine::{
    has_audio_backend, AudioEngine, DeviceInfo, EngineConfig, EngineStats, FileSink, Local, Loopback,
    PcmFormat, SourceSnapshot,
};
use bmp_common::{
    Identity, MediaCommand, CAP_OPUS, DEFAULT_PORT, PROTOCOL_VERSION, STANDARD_CHANNELS, STANDARD_SAMPLE_RATE,
    VERSION,
};
use bmp_networking::{
    broadcast_browse, build_announce, build_goodbye, build_query, hubs_from_message, parse,
    uplink::UplinkConfig, DiscoveredHub, EngineSink, Hub, HubConfig, HubPeer, HubStats,
    SenderConfig, SourceSink, Uplink, UplinkState, CAPABILITIES, MDNS_GROUP_V4, MDNS_PORT,
};
use flutter_rust_bridge::frb;

use crate::native;

// ---------------------------------------------------------------- errors ---

/// Turn the crate's rich error type into the one shape the binding generator and
/// the Dart UI both understand. The UI shows `message`; `kind` lets it branch.
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// ------------------------------------------------------------------ DTOs ---

/// Configuration for the hub.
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
    /// Paused from this hub.
    pub held: bool,
    /// Nothing is playing on the device, or it was paused there.
    pub paused: bool,
    /// Buffer depth being steered for. Grows on a jittery link.
    pub target_ms: u32,
    /// Packets lost for good, and packets lost but rebuilt from redundancy.
    pub lost: u64,
    pub recovered: u64,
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
    /// Audio queued between the mixer and the device.
    pub output_ms: f64,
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
    /// Attempts by devices running an incompatible BMP version.
    pub outdated: u64,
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

/// Configuration for the sending side.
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
    /// entropy: do not use it. Empty falls back to a fixed label (re-pair every run).
    pub identity: String,
    pub prefer_opus: bool,
    pub bitrate: u32,
    /// How long a human on the hub has to press Allow.
    pub approval_timeout_ms: u64,
    /// Where known hubs are remembered, with their keys. Empty keeps nothing.
    pub store_path: String,
    /// Refuse any hub but the one with this fingerprint. Empty accepts any.
    pub expect_fingerprint: String,
    /// Capture what this computer is playing. Phones capture on their own thread
    /// and leave this off.
    pub loopback: bool,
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
            bitrate: 160_000,
            approval_timeout_ms: 120_000,
            store_path: String::new(),
            expect_fingerprint: String::new(),
            loopback: false,
        }
    }
}

/// Everything the phone screen renders, in one poll.
#[derive(Debug, Clone, Default)]
pub struct SourceStateDto {
    pub running: bool,
    /// idle | connecting | verifying | waiting for approval | live | lost | rejected
    pub state: String,
    pub hub: String,
    pub fingerprint: String,
    pub sas: String,
    pub codec: String,
    pub hub_name: String,
    pub packets: u64,
    pub bytes: u64,
    pub encode_us: u64,
    /// Milliseconds of captured PCM still waiting in the queue.
    pub queue_ms: u64,
    /// 10 ms blocks thrown away because the network could not keep up.
    pub dropped_frames: u64,
    pub error: String,
    /// Round trip to the hub. Negative until measured.
    pub rtt_ms: f64,
    pub reconnects: u32,
    /// Peak of the last captured block, for a meter.
    pub level: f64,
    /// Paused from this device.
    pub paused: bool,
    /// Nothing is playing, so nothing is being sent.
    pub idle: bool,
    /// Buffer the hub asked for.
    pub buffer_ms: u32,
    /// This computer's own output is muted while it sends.
    pub silent_here: bool,
    /// Muting it was asked for, but it would silence the other device as well.
    pub quiet_refused: bool,
}

/// A hub found by mDNS browsing.
#[derive(Debug, Clone, Default)]
pub struct FoundHubDto {
    pub name: String,
    pub host: String,
    pub port: u32,
    pub fingerprint: String,
    pub version: String,
    /// False when it runs a BMP version this one cannot talk to.
    pub compatible: bool,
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
    runtime: tokio::runtime::Handle,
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
    let Some(key) = key_path.filter(|_| label.is_empty() || label == "bmp-hub") else {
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
        output_ms: s.output_ms as f64,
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
        held: snap.map(|s| s.held).unwrap_or(false),
        paused: snap.map(|s| s.paused).unwrap_or(false),
        target_ms: snap.map(|s| s.target_ms).unwrap_or(0),
        lost: snap.map(|s| s.lost_packets).unwrap_or(0),
        recovered: snap.map(|s| s.recovered_packets).unwrap_or(0),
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
    if HOST_OUTPUT {
        return true;
    }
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
        outdated: stats.outdated,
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
        outdated: 0,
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

/// On a phone the platform plays the audio and pulls each block from
/// [`native::render`]; everywhere else the engine opens the output itself.
const HOST_OUTPUT: bool = cfg!(target_os = "android");

fn open_engine(cfg: EngineConfig) -> Result<AudioEngine, String> {
    if !HOST_OUTPUT {
        return AudioEngine::start(cfg).map_err(err);
    }
    let (sink, pull) = bmp_audio_engine::HostSink::new(PcmFormat::standard());
    let mut e = AudioEngine::new(cfg, Box::new(sink)).map_err(err)?;
    e.play().map_err(err)?;
    native::set_pull(Some(pull));
    Ok(e)
}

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
            return Err("the hub is already running, stop it first".into());
        }
    }
    if native::uplink().is_some_and(|u| !u.stopped()) {
        // Playing and capturing the same speakers would feed the sound back.
        return Err("this device is sending audio, stop that first".into());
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
        open_engine(ec)?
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
        runtime: tokio::runtime::Handle::current(),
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
    native::set_pull(None);
    for t in hr.tasks.drain(..) {
        // The hub task says goodbye to its peers on the way out.
        let abort = t.abort_handle();
        if tokio::time::timeout(Duration::from_millis(400), t).await.is_err() {
            abort.abort();
        }
    }
    if let Ok(mut e) = hr.engine.lock() {
        let _ = e.stop();
    }
    let mut out = final_state;
    out.running = false;
    Ok(out)
}

/// Stop the hub from outside Dart (the notification's Stop button).
#[frb(ignore)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn end_hub() {
    let rt = hub_slot()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|hr| hr.runtime.clone()));
    if let Some(rt) = rt {
        rt.spawn(async {
            let _ = stop_hub().await;
        });
    }
}

/// Poll the hub screen. Never blocks, never fails.
#[frb(sync)]
pub fn hub_state() -> HubStateDto {
    // The first thing the app asks for, so a mute left by a crash ends here.
    static LAUNCH: std::sync::Once = std::sync::Once::new();
    LAUNCH.call_once(bmp_audio_engine::quiet::give_back);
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

/// Pause or resume one device from here. Silent at once on this side, and the
/// device is asked to pause its player too.
#[frb(sync)]
pub fn hold_peer(device_id: String, on: bool) -> Result<bool, String> {
    let id = parse_device(&device_id)?;
    with_hub(|hub| {
        hub.hold(id, on);
        Ok(true)
    })
}

/// Pause or resume every device.
#[frb(sync)]
pub fn hold_all(on: bool) -> Result<bool, String> {
    with_hub(|hub| {
        for p in hub.peers() {
            hub.hold(p.device_id, on);
        }
        Ok(true)
    })
}

/// Skip on the sending device: true for the next track, false for the previous.
#[frb(sync)]
pub fn skip_track(device_id: String, forward: bool) -> Result<bool, String> {
    let id = parse_device(&device_id)?;
    with_hub(|hub| {
        hub.media(
            id,
            if forward {
                MediaCommand::Next
            } else {
                MediaCommand::Previous
            },
        );
        Ok(true)
    })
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

/// Find hubs by mDNS and by broadcast at once. Either one alone misses networks
/// the other gets through.
pub async fn scan_hubs(timeout_ms: u64) -> Result<Vec<FoundHubDto>, String> {
    let window = Duration::from_millis(timeout_ms.max(200));
    let mut targets = vec![SocketAddr::from(([255, 255, 255, 255], DEFAULT_PORT))];
    if let Some(ip) = local_ip() {
        let [a, b, c, _] = ip.octets();
        targets.push(SocketAddr::from(([a, b, c, 255], DEFAULT_PORT)));
        // A phone acting as the hotspot is the gateway.
        targets.push(SocketAddr::from(([a, b, c, 1], DEFAULT_PORT)));
    }
    let (mdns, broadcast) = tokio::join!(mdns_browse(window), broadcast_browse(&targets, window));
    if let (Err(e), Err(_)) = (&mdns, &broadcast) {
        return Err(e.clone());
    }
    let own = hub_slot()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|hr| hr.hub.fingerprint()));
    let mut found: Vec<FoundHubDto> = Vec::new();
    // Broadcast answers come from the hub's own address, so they win.
    for h in broadcast.unwrap_or_default().iter().chain(&mdns.unwrap_or_default()) {
        let known = found.iter().any(|f| f.fingerprint == h.fingerprint);
        if !known && own.as_deref() != Some(h.fingerprint.as_str()) {
            found.push(found_dto(h));
        }
    }
    Ok(found)
}

async fn mdns_browse(window: Duration) -> Result<Vec<DiscoveredHub>, String> {
    // Browse from an ephemeral port, not 5353: on Android the system mdnsd owns
    // 5353 and can swallow the hub's unicast reply before this socket sees it.
    let sock = bmp_networking::discovery::bind_browse_socket().map_err(err)?;
    let dest = SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT));
    let mut again = tokio::time::interval(Duration::from_millis(700));
    let deadline = tokio::time::Instant::now() + window;
    let mut found = Vec::new();
    let mut buf = vec![0u8; 2048];
    let mut sent = false;
    loop {
        let (n, from) = tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return Ok(found),
            _ = again.tick() => {
                match sock.send_to(&build_query(), dest).await {
                    Ok(_) => sent = true,
                    Err(e) if !sent => return Err(err(e)),
                    Err(_) => {}
                }
                continue;
            }
            r = sock.recv_from(&mut buf) => match r {
                Ok(x) => x,
                Err(_) => continue,
            },
        };
        if n <= 12 {
            continue;
        }
        let Ok(msg) = parse(&buf[..n]) else { continue };
        let ip = match from.ip() {
            IpAddr::V4(v4) => Some(v4),
            _ => None,
        };
        found.extend(hubs_from_message(&msg, ip));
    }
}

fn found_dto(h: &DiscoveredHub) -> FoundHubDto {
    FoundHubDto {
        name: h.instance.clone(),
        host: h.addr.ip().to_string(),
        port: h.addr.port() as u32,
        fingerprint: h.fingerprint.clone(),
        version: h.version.clone(),
        compatible: h.protocol_version == PROTOCOL_VERSION,
    }
}

// ------------------------------------------------------------ source side ---

struct SourceRuntime {
    uplink: Uplink,
    hub: String,
    loopback: Option<Loopback>,
}

fn source_slot() -> &'static Mutex<Option<SourceRuntime>> {
    static SRC: OnceLock<Mutex<Option<SourceRuntime>>> = OnceLock::new();
    SRC.get_or_init(|| Mutex::new(None))
}

/// Start sending to a hub. Returns at once: pairing, approval and reconnecting go
/// on in the background and [`source_state`] reports them.
pub async fn start_source(cfg: SourceStartDto) -> Result<SourceStateDto, String> {
    if native::uplink().is_some_and(|u| !u.stopped()) {
        return Err("already sending, stop first".into());
    }
    if hub_slot().lock().is_ok_and(|g| g.is_some()) {
        return Err("this device is receiving audio, stop the hub first".into());
    }
    let hub = cfg.hub.trim();
    if hub.is_empty() {
        return Err("no hub address".into());
    }
    let port = if cfg.port == 0 { DEFAULT_PORT } else { cfg.port as u16 };
    let addr: SocketAddr = match hub.parse() {
        Ok(a) => a,
        Err(_) => tokio::net::lookup_host((hub, port))
            .await
            .ok()
            .and_then(|mut found| found.find(|a| a.is_ipv4()))
            .ok_or("that is not an address BMP can reach")?,
    };

    let mut sender = SenderConfig::new(addr, cfg.name.clone());
    sender.platform = cfg.platform.clone();
    sender.prefer_opus = cfg.prefer_opus;
    sender.bitrate = cfg.bitrate.max(6_000);
    sender.approval_timeout = Duration::from_millis(cfg.approval_timeout_ms.max(1_000));
    sender.expect_fingerprint = cfg.expect_fingerprint.clone();

    let pins = (!cfg.store_path.is_empty()).then(|| PathBuf::from(&cfg.store_path));
    let key = pins.as_ref().map(|p| p.with_file_name("bmp-source.key"));
    let identity = identity_for(&cfg.identity, key.as_deref());
    let device_id = identity.device_id();
    let uplink = Uplink::spawn(UplinkConfig {
        sender,
        identity,
        device_id,
        pins,
    });

    let loopback = if cfg.loopback {
        let (feed, keys) = (uplink.clone(), uplink.clone());
        let started = Loopback::start(Box::new(move |pcm| feed.push(pcm)), move || {
            if let Some(c) = keys.take_media() {
                native::press_media_key(c, !keys.state().idle);
            }
            if keys.stopped() {
                bmp_audio_engine::Link::Ended
            } else if keys.state().state == bmp_networking::SenderState::Live {
                bmp_audio_engine::Link::Live
            } else {
                bmp_audio_engine::Link::Away
            }
        });
        match started {
            Ok(l) => Some(l),
            Err(e) => {
                uplink.stop();
                return Err(err(e));
            }
        }
    } else {
        None
    };
    native::set_uplink(Some(uplink.clone()));
    let runtime = SourceRuntime {
        uplink,
        hub: addr.to_string(),
        loopback,
    };
    let dto = source_dto(&runtime);
    *source_slot()
        .lock()
        .map_err(|_| "source state poisoned".to_string())? = Some(runtime);
    Ok(dto)
}

fn source_dto(src: &SourceRuntime) -> SourceStateDto {
    let s: UplinkState = src.uplink.state();
    let capture = src.loopback.as_ref().and_then(|l| l.error());
    let local = src.loopback.as_ref().map(|l| l.local());
    SourceStateDto {
        running: !src.uplink.stopped(),
        state: s.state.as_str().to_string(),
        hub: src.hub.clone(),
        fingerprint: s.hub_fingerprint,
        sas: s.sas,
        codec: s.codec.map(|c| c.as_str().to_string()).unwrap_or_default(),
        hub_name: s.hub_name,
        packets: s.packets,
        bytes: s.bytes,
        encode_us: s.encode_us,
        queue_ms: s.queued as u64 * bmp_common::PACKET_MS as u64,
        dropped_frames: s.dropped,
        error: s.error.or(capture).unwrap_or_default(),
        rtt_ms: s.rtt_ms.map_or(-1.0, |r| r as f64),
        reconnects: s.reconnects,
        level: s.level as f64,
        paused: s.paused,
        idle: s.idle,
        buffer_ms: s.buffer_ms,
        silent_here: local == Some(Local::Silent),
        quiet_refused: local == Some(Local::Refused),
    }
}

#[frb(sync)]
pub fn source_state() -> SourceStateDto {
    match source_slot().lock() {
        Ok(g) => g.as_ref().map(source_dto).unwrap_or_else(idle_source),
        Err(_) => idle_source(),
    }
}

fn idle_source() -> SourceStateDto {
    SourceStateDto {
        state: "idle".into(),
        rtt_ms: -1.0,
        ..Default::default()
    }
}

/// Pause or resume sending. The capture keeps running, so resuming is instant and
/// Android does not ask for consent again.
#[frb(sync)]
pub fn pause_source(on: bool) {
    if let Some(u) = native::uplink() {
        u.set_paused(on);
    }
}

/// Silence this computer's own output while it sends. Its sound comes back when the
/// sending stops. Phones do this themselves.
#[frb(sync)]
pub fn quiet_source(on: bool) {
    if let Ok(g) = source_slot().lock() {
        if let Some(l) = g.as_ref().and_then(|s| s.loopback.as_ref()) {
            l.set_quiet(on);
        }
    }
}

/// Stop sending and say goodbye so the hub's row clears at once.
pub async fn stop_source() -> Result<SourceStateDto, String> {
    let taken = source_slot()
        .lock()
        .map_err(|_| "source state poisoned".to_string())?
        .take();
    let Some(mut src) = taken else {
        return Err("not streaming".into());
    };
    native::set_uplink(None);
    src.uplink.stop();
    src.loopback = None;
    let last = source_dto(&src);
    Ok(SourceStateDto {
        packets: last.packets,
        bytes: last.bytes,
        dropped_frames: last.dropped_frames,
        hub: last.hub,
        ..idle_source()
    })
}
