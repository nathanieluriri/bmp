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
    build_announce, build_goodbye, build_query, hubs_from_message, parse, spawn_source,
    CAPABILITIES, DiscoveredHub, EngineSink, Hub, HubConfig, HubPeer, HubStats, SenderConfig,
    SenderState, SourceHandle, SourceSink, SourceView, UiState, UdpLink, MDNS_GROUP_V4, MDNS_PORT,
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
    /// Item 9's grade word for this uplink, spelled as `Health::as_str` spells it: offline | weak
    /// | good | great. It is this hub's own reading of the stream it is receiving, which is the
    /// same number it seals into the heartbeat the phone shows, so the two screens grade one link
    /// and can disagree loudly rather than quietly.
    ///
    /// Empty until a heartbeat has actually been sealed for this peer. A tracker that has never
    /// been read starts at "weak", and printing that would be a measurement nobody took.
    pub health: String,
    /// Holes this hub counted in this peer's sequence numbers, in basis points (100 bp = 1%), from
    /// that same heartbeat. `None` means no heartbeat yet, not a clean link.
    pub loss_bp: Option<u32>,
    /// ms since this peer's audio last decoded here, as this hub measured it. `None` covers both
    /// "no heartbeat yet" and "this hub has never decoded anything from this phone", which a screen
    /// shows the same way: nothing to report.
    pub audio_age_ms: Option<u32>,
    /// How uneven this peer's arrivals have been here, in ms. `None` means not measured, which is
    /// a different sentence from 0 ms.
    pub jitter_ms: Option<u32>,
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
    /// One of item 7's screen words: idle | connecting | comparing code | waiting for approval |
    /// connected | streaming | reconnecting | refused | ended. It is the owner task's `UiState`,
    /// not the sender's state, so a screen cannot print a claim the PC has not confirmed.
    /// `searching` is not here: that is discovery, and this row already has a hub.
    pub state: String,
    pub hub: String,
    pub fingerprint: String,
    /// The 6 digit code, present only while there is something to compare it against.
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
    /// Which refusal or ending `state` is reporting, as the variant's own name: `notPaired`,
    /// `keyChanged`, `busy`, `versionMismatch`, `rateLimited`, `updateRequired`, `denied`,
    /// `kicked`, `timeout`, `expired`, `hubStopping`, `replaced`, `unknown`. `None` for every
    /// other state. `error` keeps the sentence for a log, and a screen picks its text from this
    /// code instead of reading English (docs/INTEGRATION.md ask 2).
    pub reason: Option<String>,
    /// Item 9's grade word: offline | weak | good | great, spelled as `Health::as_str` spells it.
    /// This phone's own reading, capped by whatever the PC sealed about the same stream, and
    /// `offline` exactly when `state` says there is no session to grade. The two fields are
    /// derived from one another on the Rust side, so a screen cannot print "ended" beside "great".
    pub health: String,
    /// The PC's four figures, from its newest sealed heartbeat, or none of them.
    ///
    /// They are nullable because absence is a fact a screen has to say: `loss_bp: Some(0)` is a hub
    /// that counted nothing missing, and `None` is a hub that has not looked or a session that is
    /// over. Printing "0% lost" for the second one is how a dead link gets reported as a good one.
    /// Loss is in basis points (100 bp = 1%).
    pub loss_bp: Option<u32>,
    /// ms of this phone's audio the PC is holding for playout.
    pub depth_ms: Option<u32>,
    /// ms since the PC last decoded this phone's audio, measured by the PC.
    pub audio_age_ms: Option<u32>,
    /// How uneven this phone's arrivals looked at the PC, in ms.
    pub hub_jitter_ms: Option<u32>,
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
    // Item 10: a code that reaches a screen is a code a log line could repeat, so the writer
    // is told about it here rather than in the thread that might print it.
    if !p.sas.is_empty() {
        crate::logfile::register_secret(&p.sas);
    }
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
        // Item 9: this hub's own account of the uplink, read out of the heartbeat it sealed for
        // this peer rather than measured a second time, so the two screens are two views of one
        // measurement and can disagree loudly instead of quietly. Empty and `None` mean nothing
        // has been sealed yet, which is a different sentence from a clean link.
        health: p
            .sealed_status
            .and_then(|s| s.grade())
            .map(|h| h.as_str().to_string())
            .unwrap_or_default(),
        loss_bp: p.sealed_status.map(|s| s.loss_bp as u32),
        audio_age_ms: p.sealed_status.and_then(|s| s.audio_age()),
        jitter_ms: p.sealed_status.and_then(|s| s.jitter()).map(u32::from),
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
        .map(|(id, name, sas)| {
            crate::logfile::register_secret(sas);
            PendingDto {
                device_id: device_hex(&id.0),
                name: name.clone(),
                platform: hub.peer_for(id.0).map(|p| p.platform).unwrap_or_default(),
                sas: sas.clone(),
            }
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

/// The Android half: capture arrives as PCM, and one task owns everything it becomes.
///
/// This slot holds no `Sender`. Every function below is called either from a Dart poll or from
/// an OS capture callback, and neither is allowed to end up waiting on a session that a human
/// is holding open while they read a 6 digit code off another screen (Phase B item 1). The
/// handle publishes what its task last saw; a copy of that is all this file ever reads, which
/// is also why there is no cached snapshot here any more: the task publishes on its own tick,
/// so a poll can report the age of what it shows instead of guessing.
struct SourceRuntime {
    handle: SourceHandle,
    hub: String,
}

fn source_slot() -> &'static Mutex<Option<SourceRuntime>> {
    static SRC: OnceLock<Mutex<Option<SourceRuntime>>> = OnceLock::new();
    SRC.get_or_init(|| Mutex::new(None))
}

/// How long `start_source` stays in order to hand back something a screen can show.
///
/// Pairing is not awaited to completion: a hub with pairing on waits for a person, and the
/// caller wants the code, not the verdict. The owner task publishes as soon as the handshake
/// derives keys, so this bound only has to cover a round trip to a hub that is there.
const HANDSHAKE_WAIT: Duration = Duration::from_millis(900);

/// Pair with a hub and start the task that owns the session.
pub async fn start_source(cfg: SourceStartDto) -> Result<SourceStateDto, String> {
    {
        let mut slot = source_slot().lock().map_err(|_| "source state poisoned".to_string())?;
        if let Some(rt) = slot.as_ref() {
            if rt.handle.alive() {
                return Err("already streaming — stop first".into());
            }
            // A task that has ended owns nothing: no socket, no answer, no way to
            // be stopped again. Holding its slot shut would keep this phone from
            // pairing with anything until the app restarts.
            let dead = rt.hub.clone();
            *slot = None;
            log::warn!("bmp: the source for {} had already ended, freeing its slot", dead);
        }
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
    // No key file on this side: the label is expected to be the phone's own stored random
    // secret (see `identity_for`), which the hub memorises as its device key. The identity goes
    // to the task and nowhere else, because only the task that made the first handshake is
    // allowed to make the next one.
    let id = Arc::new(identity_for(&cfg.identity, None));
    let device_id = id.device_id();
    let hub_label = format!("{}:{}", cfg.hub, port);
    let handle = spawn_source(link, sc, id, device_id, None);

    // Register before waiting, so the row exists the moment the user tapped Pair and a stop
    // during the handshake has something to stop. The slot is re-checked with the lock held:
    // two starts that both passed the check above must not leave one session with no owner, and
    // the loser stops the source it just made rather than overwriting the winner.
    {
        let mut slot = source_slot().lock().map_err(|_| "source state poisoned".to_string())?;
        if slot.is_some() {
            handle.stop();
            return Err("already streaming — stop first".into());
        }
        *slot = Some(SourceRuntime {
            handle,
            hub: hub_label.clone(),
        });
    }

    // Wait only for keys, so the first answer back carries the code the person has to compare.
    let until = tokio::time::Instant::now() + HANDSHAKE_WAIT;
    loop {
        let shown = snapshot_dto().map(|d| !d.sas.is_empty() || !d.error.is_empty());
        if shown.unwrap_or(true) || tokio::time::Instant::now() >= until {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(snapshot_dto().unwrap_or_default())
}

/// Read what the task published, or `None` if this source is gone (stopped by another thread).
///
/// The slot lock is held for a copy only, never across an await, because a Dart poll takes it
/// too and a held lock is exactly the thing this item is about.
fn snapshot_dto() -> Option<SourceStateDto> {
    let guard = source_slot().lock().ok()?;
    let rt = guard.as_ref()?;
    Some(state_dto(&rt.handle.snapshot(), &rt.hub))
}

/// Hand captured PCM to the encoder. Called from the Kotlin capture callback, so it must not
/// block: the task's queue appends and, once it is full, drops the *oldest* audio and counts it
/// (that counter is the UI's stutter warning).
#[frb(sync)]
pub fn push_pcm(samples: Vec<f32>) -> Result<u32, String> {
    let guard = source_slot().lock().map_err(|_| "source state poisoned".to_string())?;
    let rt = guard.as_ref().ok_or("not streaming")?;
    Ok(rt.handle.push_pcm(&samples))
}

#[frb(sync)]
pub fn source_state() -> SourceStateDto {
    snapshot_dto().unwrap_or_default()
}

/// Flatten what the owner task published into the one row Dart reads.
fn state_dto(view: &SourceView, hub: &str) -> SourceStateDto {
    let st = &view.stats;
    // Item 7: two fields here are about what a person may conclude rather than what the
    // transport is doing, so both come off `ui` and not off the sender. The word is the UI's
    // own, and the pairing code travels with it: `UiState::shows_pairing_code` already decided
    // when a code is worth comparing, and deciding it again here is how the two get out of
    // step. The view itself keeps carrying the code, because a code is a fact about the session
    // rather than a claim about it, and `Sender::sas` is what the CLI prints mid-handshake.
    let code = if view.ui.shows_pairing_code() {
        view.sas.clone()
    } else {
        String::new()
    };
    // Item 9's figures come out of one sealed message rather than four counters, and
    // `hub_heartbeat` is the only way to read it: it already hands back nothing for a row that no
    // longer claims a session, so the grade and the four numbers cannot disagree with the state
    // word beside them.
    let report = view.hub_heartbeat();
    if !view.sas.is_empty() {
        crate::logfile::register_secret(&view.sas);
    }
    // Ask 2: the reason is part of the state word's own enum, so it is read from the same place
    // `state` is. Nothing else can put a refusal code beside "streaming".
    let reason = match &view.ui {
        UiState::Refused(r) => Some(r.code().to_string()),
        UiState::Ended(e) => Some(e.code().to_string()),
        _ => None,
    };
    SourceStateDto {
        running: !matches!(st.state, SenderState::Idle),
        state: view.ui.as_str().to_string(),
        hub: hub.to_string(),
        fingerprint: st.hub_fingerprint.clone(),
        sas: code,
        codec: st.codec.map(|c| c.as_str().to_string()).unwrap_or_default(),
        stream_id: st.stream_id,
        datagram_bytes: view.datagram_bytes,
        packets: st.packets,
        bytes: st.bytes,
        encode_us: st.encode_us,
        last_seq: st.last_seq,
        queue_ms: view.queue_ms as u64,
        dropped_frames: view.dropped_frames,
        error: view.error.clone(),
        reason,
        health: view.health.as_str().to_string(),
        loss_bp: report.map(|s| s.loss_bp as u32),
        depth_ms: report.map(|s| s.depth_ms as u32),
        audio_age_ms: report.and_then(|s| s.audio_age()),
        hub_jitter_ms: report.and_then(|s| s.jitter()).map(u32::from),
    }
}

/// Stop streaming and let the task say goodbye, so the hub's row clears on its own.
///
/// This does not wait for the task to finish. Its socket reads are all bounded, so the goodbye
/// is a tick away, and a person who has already been told "stopped" must not have their screen
/// held up by a network. Dropping the handle is the backstop: it asks for the same stop.
pub async fn stop_source() -> Result<SourceStateDto, String> {
    let taken = source_slot()
        .lock()
        .map_err(|_| "source state poisoned".to_string())?
        .take();
    let Some(rt) = taken else {
        return Err("not streaming".into());
    };
    let mut out = state_dto(&rt.handle.snapshot(), &rt.hub);
    out.running = false;
    out.state = "idle".into();
    // Nothing is waiting on this code any more, and a row that says "idle" while carrying a
    // pairing code promises a wait that is not happening.
    out.sas.clear();
    // The same rule for the health column: a stopped phone remembers a session, it does not
    // describe a live one, and "great" beside four figures from a dead link is item 9's
    // two-vocabulary bug with numbers instead of words.
    out.health = "offline".into();
    out.loss_bp = None;
    out.depth_ms = None;
    out.audio_age_ms = None;
    out.hub_jitter_ms = None;
    drop(rt);
    Ok(out)
}

// ------------------------------------------------------------- log file ---

/// Starts this process's log file and returns where it is, or the empty string when it
/// could not be started. An empty `dir` picks the first folder this process may write
/// in, which is a different folder on a phone than on a PC. Safe to call on every
/// launch: the second call changes nothing.
///
/// The writer is a background thread behind a bounded queue, so no call in this crate
/// waits for a disk. When the queue is full a line is dropped and counted, never delayed.
#[frb(sync)]
pub fn init_logging(dir: String) -> String {
    crate::logfile::init(&dir)
}

/// Where the log file is now, or the empty string when there is none.
#[frb(sync)]
pub fn log_path() -> String {
    crate::logfile::path()
}

/// Copies the log and its rotations into `dest_dir` and returns the copy of the live file.
/// An empty `dest_dir` means the folder the log already lives in. Nothing is removed, so an
/// export cannot take a person's diagnosis away with it.
#[frb(sync)]
pub fn export_log(dest_dir: String) -> Result<String, String> {
    crate::logfile::export(&dest_dir)
}

/// Moves the file between recording the pairing chatter and not. Returns false when there
/// is no log to write to, so a screen can stop offering a switch that does nothing.
#[frb(sync)]
pub fn set_debug_log(on: bool) -> bool {
    crate::logfile::set_verbose(on)
}
