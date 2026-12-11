//! The hub (Windows) side: accept paired sources, decrypt, decode, feed the
//! audio engine.
//!
//! One task owns everything time-critical: read a datagram, authenticate it,
//! decode one 10 ms block, push it into that source's lock-free ring. No await
//! happens while a lock is held, and nothing here touches the OS audio callback —
//! the engine's pump thread and the device consume the rings independently, which
//! is why a stalled network cannot stall Windows' own audio.
//!
//! [`Hub::handle_packet`] is public so the whole state machine can be driven (and
//! therefore tested) without any socket at all.

use crate::codec::{self, select_codec, BlockCodec};
use crate::pairing::{check_confirm, hub_establish, ready_packet, reject_packet, seal_control};
use crate::transport::{PeerKey, UdpLink};
use bmp_audio_engine::{AudioEngine, SourceEndpoint};
use bmp_common::{
    decode_header, seq_counter, BmpError, BmpResult, CodecId, DeviceId, EndReason, Health,
    HealthTracker, Header, Hello, Identity, JitterEstimator, LinkSample, MsgKind, PeerRecord,
    PeerStore, Reader, RejectReason, ReplayGuard, SendSeq, Session, Stats, Status, Writer,
    AUDIO_AGE_UNMEASURED, CAP_STATUS, DEFAULT_PORT, FRAMES_PER_PACKET, JITTER_UNMEASURED,
    SOURCE_STALE_MS, STANDARD_CHANNELS, STATUS_APPROVED, STATUS_AUDIO_RECENT, STATUS_MUTED,
    STATUS_PAUSED, STATUS_PENDING,
};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// How the hub behaves on the wire.
#[derive(Clone, Debug)]
pub struct HubConfig {
    /// Where to bind. Port 0 is fine for tests; a real hub uses
    /// [`bmp_common::DEFAULT_PORT`] so its mDNS announcement is useful.
    pub bind: SocketAddr,
    pub name: String,
    /// Concurrent sources. The MVP target is 2; more than 4 is a UI problem.
    pub max_sources: usize,
    /// Jitter buffer target handed to each source.
    pub buffer_ms: u32,
    /// Encoder ceiling advertised to the source in the `Ready`.
    pub max_bitrate: u32,
    /// Require the user to approve a first-time pairing before audio is played.
    pub require_pairing: bool,
    /// A pairing that was never approved expires after this long.
    pub pending_ttl: Duration,
    /// Silence from a source for this long ends its session and frees the slot.
    pub drop_after: Duration,
    /// Extra tolerance for a source that has been accepted but has not played a
    /// single audio block yet. Starting a capture on Android needs a consent sheet
    /// and an app picker, which easily outlasts [`Self::drop_after`]; without this
    /// grace the hub released the slot mid-consent and the phone's first audio
    /// arrived at a dead session (acceptance criterion 1/5).
    pub startup_grace: Duration,
    /// Handshakes held beside the live slots, waiting for their `PairConfirm`.
    /// A candidate owns nothing: no engine slot, no trust, no `pending` entry.
    pub max_candidates: usize,
    /// A candidate that never proves key possession is dropped after this long.
    pub candidate_ttl: Duration,
    /// `Hello` datagrams accepted from one source address inside `hello_window`.
    /// A `Hello` is unauthenticated plaintext, so this is the only thing bounding
    /// how many candidates one address can create.
    pub hello_burst: u32,
    /// The rate-limit window for `Hello`.
    pub hello_window: Duration,
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            bind: SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)),
            name: "BMP Hub".into(),
            max_sources: 4,
            buffer_ms: bmp_common::DEFAULT_BUFFER_MS,
            max_bitrate: 128_000,
            require_pairing: true,
            pending_ttl: Duration::from_secs(60),
            drop_after: Duration::from_millis(SOURCE_STALE_MS * 4),
            startup_grace: Duration::from_secs(20),
            max_candidates: 8,
            candidate_ttl: Duration::from_secs(15),
            hello_burst: 8,
            hello_window: Duration::from_secs(2),
        }
    }
}

impl HubConfig {
    /// Listen on every interface at `port`.
    pub fn on(port: u16) -> Self {
        Self {
            bind: SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, port)),
            ..Default::default()
        }
    }

    pub fn loopback(port: u16) -> Self {
        Self {
            bind: SocketAddr::from(([127, 0, 0, 1], port)),
            ..Default::default()
        }
    }
}

/// What the hub needs to know about a peer to register it with the engine.
#[derive(Clone, Debug)]
pub struct PeerInfo {
    pub device_id: [u8; 8],
    pub name: String,
    pub platform: String,
    pub fingerprint: String,
}

/// Where decoded audio goes. Implemented by [`EngineSink`] in the app; tests can
/// implement it over a channel.
pub trait SourceSink: Send + Sync {
    /// Reserve a playback slot and return its id.
    fn attach(&self, peer: &PeerInfo, buffer_ms: u32) -> BmpResult<u32>;
    /// The endpoint the receive loop feeds.
    fn endpoint(&self, id: u32) -> Option<Arc<SourceEndpoint>>;
    /// Release the slot. Windows keeps playing its own audio either way.
    fn detach(&self, id: u32);
}

/// A [`SourceSink`] backed by the real engine.
pub struct EngineSink {
    engine: Arc<Mutex<AudioEngine>>,
}

impl EngineSink {
    pub fn new(engine: Arc<Mutex<AudioEngine>>) -> Self {
        Self { engine }
    }

    pub fn engine(&self) -> &Arc<Mutex<AudioEngine>> {
        &self.engine
    }
}

impl SourceSink for EngineSink {
    fn attach(&self, peer: &PeerInfo, buffer_ms: u32) -> BmpResult<u32> {
        let mut e = lock(&self.engine)?;
        Ok(e.add_source(
            peer.name.clone(),
            peer.platform.clone(),
            bmp_common::PcmFormat::standard(),
            Some(buffer_ms),
        )?
        .handle
        .id)
    }

    fn endpoint(&self, id: u32) -> Option<Arc<SourceEndpoint>> {
        lock(&self.engine).ok().and_then(|e| e.endpoint(id))
    }

    fn detach(&self, id: u32) {
        if let Ok(mut e) = self.engine.lock() {
            e.remove_source(id);
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> BmpResult<std::sync::MutexGuard<'_, T>> {
    m.lock().map_err(|_| BmpError::Codec("engine lock poisoned".into()))
}

/// One paired device as the UI sees it.
#[derive(Clone, Debug)]
pub struct HubPeer {
    pub device_id: [u8; 8],
    pub name: String,
    pub platform: String,
    pub fingerprint: String,
    pub addr: SocketAddr,
    pub source_id: u32,
    pub codec: CodecId,
    /// 6 digit short authentication string, identical on both ends.
    pub sas: String,
    /// The confirm token verified: the peer really holds the session key.
    pub token_ok: bool,
    /// Approved (by the user, or previously trusted) and allowed to play.
    pub accepted: bool,
    /// A trusted device reconnected, so no user action was needed.
    pub resumed: bool,
    /// No packets for longer than [`SOURCE_STALE_MS`].
    pub stale: bool,
    pub packets: u64,
    pub audio_packets: u64,
    pub bytes: u64,
    pub auth_failures: u64,
    pub frames_in: u64,
    pub last_seq: Option<u64>,
    pub since_secs: u64,
    pub last_rx_ms: u64,
    /// Source-reported health, when it sends any.
    pub source_stats: Option<Stats>,
    /// The last heartbeat this hub sealed for that peer, which is its own account of the same
    /// link: loss, depth, how stale the audio was and the grade. `None` until one has actually
    /// gone out, because "no reading" and "nothing wrong" are different things to print.
    /// Item 9's counterpart to `source_stats`.
    pub sealed_status: Option<Status>,
}

/// Aggregate hub state for the status panel.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct HubStats {
    pub peers: usize,
    pub streaming: usize,
    pub pending_pairings: usize,
    pub packets: u64,
    pub bytes: u64,
    pub auth_failures: u64,
    pub rejected: u64,
    pub port: u16,
}

/// Live session state for one device.
struct Slot {
    key: PeerKey,
    session: Session,
    source_id: u32,
    decoder: Box<dyn BlockCodec>,
    info: PeerInfo,
    identity_pub: [u8; 32],
    stream_id: u32,
    codec: CodecId,
    /// Replay guard for everything this peer seals, and the hub's own send
    /// counters. Both live exactly as long as this slot's session key.
    guard: ReplayGuard,
    send: SendSeq,
    token_ok: bool,
    accepted: bool,
    resumed: bool,
    /// This device is in the trust store and presented the identity key that was
    /// approved for it, so it must never be asked to pair again.
    trusted: bool,
    created: Instant,
    last_rx: Instant,
    packets: u64,
    audio_packets: u64,
    bytes: u64,
    auth_failures: u64,
    last_seq: Option<u64>,
    stats: Option<Stats>,
    /// What this peer advertised at `Hello`. A heartbeat is only worth sealing for a
    /// peer that can read it.
    caps: u32,
    /// Carried in each heartbeat, and moved only by a change the phone must not miss.
    rev: u32,
    /// The flags `rev` counted for, so a repeat costs nothing and news moves the number.
    flags_sent: u16,
    /// Our own graded view of this uplink, with the hysteresis the phone's screen shares.
    /// A fresh key has no history, so this starts with the slot rather than at a restart.
    health: HealthTracker,
    /// The grade `rev` last counted for, because a word a phone must not miss is news
    /// exactly as much as a flag is.
    health_sent: Health,
    /// When audio last decoded here, and the sender timestamp on that packet. The timestamp
    /// is echoed back so the sender can measure how stale our view of its audio is using
    /// its own clock, which is the only clock both sides of that number agree on.
    last_audio: Option<Instant>,
    last_audio_ts: Option<u64>,
    /// How uneven this source's arrivals have been, measured here because only this end sees
    /// them. It starts and ends with the slot: a new session's packets have no spacing relation
    /// to the old one's, and a figure carried across would be a measurement of nothing.
    jitter: JitterEstimator,
    /// When we last spoke, so the repeat interval survives a slot doing anything else.
    last_status: Option<Instant>,
    /// The last heartbeat sealed for this peer, kept so the UI can report the same figures the
    /// phone was told rather than a second measurement of its own. A slot starts with none:
    /// nothing has been promised yet.
    sealed: Option<Status>,
}

/// How often a hub re-states itself to each source.
///
/// Half a second is well inside the two seconds after which a phone is allowed to doubt
/// the link, so a healthy session can never look dead from a missing heartbeat.
const STATUS_REPEAT: Duration = Duration::from_millis(500);

/// How many of the hub's 250 ms ticks between the counters line, which is the same five seconds
/// the phone keeps. See [`Hub::on_tick`].
const COUNTER_TICKS: u32 = 20;

impl Slot {
    /// Seal the heartbeat that tells this phone what the PC actually sees.
    ///
    /// Every field is the hub's own observation rather than the phone's report, because
    /// the whole point is that the two can disagree and each screen has to show what its
    /// own side knows.
    fn heartbeat(&mut self, ep: Option<&SourceEndpoint>) -> Option<Vec<u8>> {
        let audio_age_ms = match self.last_audio {
            // One below the sentinel, for the same reason `jitter_ms` truncates: a real reading,
            // however old, must not be able to arrive as "this hub never looked".
            Some(t) => (t.elapsed().as_millis() as u64)
                .min(u64::from(AUDIO_AGE_UNMEASURED - 1)) as u32,
            None => AUDIO_AGE_UNMEASURED,
        };
        let mut flags = if self.accepted {
            STATUS_APPROVED
        } else {
            STATUS_PENDING
        };
        if let Some(ep) = ep {
            if ep.handle.muted() {
                flags |= STATUS_MUTED;
            }
            if !ep.handle.streaming() {
                flags |= STATUS_PAUSED;
            }
        }
        // "Recently" has to mean the phone can still be heard, not that its slot still
        // exists. The slot survives to `drop_after` so a dropout can be ridden out, but a
        // stream silent past the stale bar is not playing, and a phone that kept saying
        // otherwise would be describing sound nobody is hearing.
        if self
            .last_audio
            .map(|t| t.elapsed() < Duration::from_millis(SOURCE_STALE_MS))
            .unwrap_or(false)
        {
            flags |= STATUS_AUDIO_RECENT;
        }
        // Holes in the sender's own numbering: what its newest sequence number implies
        // was sent, minus what actually opened here. Measured where the loss happened,
        // not where it was hoped for. The counters are 1-based on purpose, so the newest
        // number *is* the count of packets that left the phone; adding one here would
        // report a loss on every healthy link, including a loopback.
        let expected = self.last_seq.unwrap_or(0);
        let loss_bp = if expected > 0 {
            let lost = expected.saturating_sub(self.audio_packets);
            ((lost * 10_000) / expected).min(u64::from(u16::MAX)) as u16
        } else {
            0
        };
        let health = self.health.update(&LinkSample {
            loss_bp,
            audio_age_ms,
            // A round trip is not measurable yet: the echo this hub sends back is one-way
            // age plus its own repeat interval, so claiming a bar from it would be a
            // number nobody measured. Phase D makes it real.
            rtt_ms: None,
            peer_speaking: self.last_rx.elapsed() < Duration::from_millis(SOURCE_STALE_MS),
        });
        if flags != self.flags_sent || health != self.health_sent {
            self.rev += 1;
            self.flags_sent = flags;
            self.health_sent = health;
        }
        let st = Status {
            rev: self.rev,
            flags,
            audio_age_ms,
            loss_bp,
            depth_ms: ep
                .map(|e| e.handle.depth_ms().min(u64::from(u16::MAX)) as u16)
                .unwrap_or(0),
            echo_us: self.last_audio_ts.unwrap_or(0),
            health: health.to_wire(),
            // The buffer that absorbs this is `HubConfig::buffer_ms`; what travels here is the
            // measurement of what the link did. Truncating to ms keeps the value under the
            // sentinel, so a real reading can never be mistaken for "this hub never looked".
            //
            // Deliberately outside the `rev` test above. This number moves on almost every
            // heartbeat on an ordinary link, and `rev` is reserved for what the phone must not
            // miss; making a fresh measurement news would have every heartbeat claim to be news
            // and undo the reason the revision exists.
            jitter_ms: self
                .jitter
                .us()
                .map(|us| (us / 1000).min(u64::from(JITTER_UNMEASURED - 1)) as u16)
                .unwrap_or(JITTER_UNMEASURED),
        };
        let mut w = Writer::new();
        st.write(&mut w);
        let seq = self.send.next_control();
        let packet = seal_control(
            &self.session,
            MsgKind::Status,
            self.stream_id,
            seq,
            &w.finish(),
        )
        .inspect_err(|e| log::warn!("bmp hub: cannot seal a status: {e}"))
        .ok()?;
        self.last_status = Some(Instant::now());
        // Recorded with the packet, not with the numbers above: a heartbeat that could not be
        // sealed was never sent, and a row that shows it would be a promise the phone never got.
        self.sealed = Some(st);
        Some(packet)
    }

    /// Seal the `Goodbye` that ends this session, carrying why.
    ///
    /// Every removal has to say something. A phone that only notices the slot is gone
    /// has to guess, and the only honest guess available to it is silence, which looks
    /// exactly like a Wi-Fi dropout. The body is one byte, so it costs nothing.
    fn farewell(&mut self, reason: EndReason) -> Option<Vec<u8>> {
        let seq = self.send.next_control();
        seal_control(
            &self.session,
            MsgKind::Goodbye,
            self.stream_id,
            seq,
            &[reason as u8],
        )
        .inspect_err(|e| log::warn!("bmp hub: cannot seal a goodbye: {e}"))
        .ok()
    }
}

/// Commands from the UI thread into the receive loop.
enum Command {
    Accept([u8; 8]),
    Deny([u8; 8]),
    Disconnect([u8; 8]),
}

#[derive(Default)]
struct Inner {
    slots: Vec<Slot>,
    /// Hello seen, key possession not yet proved. Bounded by
    /// [`HubConfig::max_candidates`] and [`HubConfig::candidate_ttl`].
    candidates: Vec<Candidate>,
    /// Hello processed, confirmation pending (token and/or user).
    pending: HashMap<[u8; 8], Pending>,
    packets: u64,
    bytes: u64,
    auth_failures: u64,
    rejected: u64,
    /// Per-source-address `Hello` rate limiting.
    hello: HelloLimiter,
}

struct Pending {
    established_at: Instant,
    info: PeerInfo,
    sas: String,
}

/// A handshake that has said `Hello` but has not yet proved it holds the session
/// key.
///
/// It owns nothing: no engine slot, no `pending` entry, no trust. It becomes a
/// [`Slot`] only through [`Hub::promote`], which is reached only from
/// [`Hub::on_candidate`] after `check_confirm` verifies.
struct Candidate {
    key: PeerKey,
    session: Session,
    decoder: Box<dyn BlockCodec>,
    info: PeerInfo,
    identity_pub: [u8; 32],
    stream_id: u32,
    codec: CodecId,
    /// In the trust store with the identity key that was approved for it.
    trusted: bool,
    created: Instant,
    guard: ReplayGuard,
    send: SendSeq,
    /// What the peer advertised, carried forward when it becomes a slot.
    caps: u32,
}

impl Candidate {
    /// Seal the `Goodbye` that ends a handshake nobody completed.
    ///
    /// A candidate is not something the user ever agreed to, but it does hold real
    /// keys, so this is the one thing the phone on the other end can believe. Without
    /// it, the next answer that phone draws is the hub's plaintext `Reject` for an
    /// address owning nothing, which says it was never paired. That is a refusal it
    /// never received: the PC let the handshake run out.
    fn farewell(&mut self, reason: EndReason) -> Option<Vec<u8>> {
        let seq = self.send.next_control();
        seal_control(
            &self.session,
            MsgKind::Goodbye,
            self.stream_id,
            seq,
            &[reason as u8],
        )
        .inspect_err(|e| log::warn!("bmp hub: cannot seal a candidate goodbye: {e}"))
        .ok()
    }
}

/// Per-source-address `Hello` rate limiting.
#[derive(Default)]
struct HelloLimiter {
    seen: HashMap<SocketAddr, (Instant, u32)>,
}

impl HelloLimiter {
    /// Addresses tracked at once. Beyond this the table is cleared, which costs
    /// one burst of allowed `Hello`s but cannot grow without bound.
    const MAX_TRACKED: usize = 64;

    fn allow(&mut self, from: SocketAddr, burst: u32, window: Duration) -> bool {
        let now = Instant::now();
        if self.seen.len() >= Self::MAX_TRACKED && !self.seen.contains_key(&from) {
            self.seen.clear();
        }
        match self.seen.get_mut(&from) {
            Some((at, n)) if now.duration_since(*at) < window => {
                if *n >= burst {
                    return false;
                }
                *n += 1;
                true
            }
            _ => {
                self.seen.insert(from, (now, 1));
                true
            }
        }
    }
}

/// The hub.
pub struct Hub {
    cfg: HubConfig,
    link: UdpLink,
    identity: Identity,
    device_id: DeviceId,
    sink: Arc<dyn SourceSink>,
    store: Mutex<PeerStore>,
    inner: Mutex<Inner>,
    /// Ticks since the hub started, so the counters line can keep its own five seconds without
    /// a second timer in the `select!`.
    ticks: AtomicU32,
    tx: UnboundedSender<Command>,
    rx: Mutex<Option<UnboundedReceiver<Command>>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Hub {
    /// Bind the BMP port and open (or create) the trust store.
    pub async fn bind(
        cfg: HubConfig,
        identity: Identity,
        device_id: DeviceId,
        store_path: impl Into<std::path::PathBuf>,
        sink: Arc<dyn SourceSink>,
    ) -> BmpResult<Self> {
        let link = UdpLink::bind(cfg.bind).await?;
        Self::with_link(cfg, identity, device_id, store_path, sink, link)
    }

    /// Same, with an already bound std socket (the Flutter bridge uses this so the
    /// host owns the socket lifecycle).
    pub fn with_link(
        cfg: HubConfig,
        identity: Identity,
        device_id: DeviceId,
        store_path: impl Into<std::path::PathBuf>,
        sink: Arc<dyn SourceSink>,
        link: UdpLink,
    ) -> BmpResult<Self> {
        let store = PeerStore::open(store_path)?;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        Ok(Self {
            cfg,
            link,
            identity,
            device_id,
            sink,
            store: Mutex::new(store),
            inner: Mutex::new(Inner::default()),
            ticks: AtomicU32::new(0),
            tx,
            rx: Mutex::new(Some(rx)),
        })
    }

    pub fn addr(&self) -> BmpResult<SocketAddr> {
        self.link.local_addr()
    }

    pub fn port(&self) -> u16 {
        self.link.local_addr().map(|a| a.port()).unwrap_or(DEFAULT_PORT)
    }

    pub fn config(&self) -> &HubConfig {
        &self.cfg
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    pub fn fingerprint(&self) -> String {
        self.identity.fingerprint()
    }

    // -- UI side ------------------------------------------------------------

    /// Approve a pending pairing: trusts the device and sends the `Ready` that
    /// starts the stream.
    pub fn accept(&self, device_id: [u8; 8]) {
        let _ = self.tx.send(Command::Accept(device_id));
    }

    /// Refuse a pending pairing and drop its slot.
    pub fn deny(&self, device_id: [u8; 8]) {
        let _ = self.tx.send(Command::Deny(device_id));
    }

    /// End the session but keep the device trusted (the "disconnect" button).
    pub fn disconnect(&self, device_id: [u8; 8]) {
        let _ = self.tx.send(Command::Disconnect(device_id));
    }

    /// Remove a device from the trust store ("forget this device").
    pub fn forget(&self, device_id: [u8; 8]) -> BmpResult<bool> {
        let removed = {
            let mut s = self
                .store
                .lock()
                .map_err(|_| BmpError::Protocol("store poisoned"))?;
            s.untrust(&device_id)?
        };
        let _ = self.tx.send(Command::Disconnect(device_id));
        Ok(removed)
    }

    pub fn trusted(&self) -> Vec<PeerRecord> {
        self.store
            .lock()
            .map(|s| s.list().into_iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Snapshot for the UI. Locks are short and never held across an await.
    pub fn peers(&self) -> Vec<HubPeer> {
        let Ok(inner) = self.inner.lock() else {
            return Vec::new();
        };
        inner
            .slots
            .iter()
            .map(|s| HubPeer {
                device_id: s.info.device_id,
                name: s.info.name.clone(),
                platform: s.info.platform.clone(),
                fingerprint: s.info.fingerprint.clone(),
                addr: s.key.addr,
                source_id: s.source_id,
                codec: s.codec,
                sas: s.session.sas_display(),
                token_ok: s.token_ok,
                accepted: s.accepted,
                resumed: s.resumed,
                stale: s.last_rx.elapsed() > Duration::from_millis(SOURCE_STALE_MS),
                packets: s.packets,
                audio_packets: s.audio_packets,
                bytes: s.bytes,
                auth_failures: s.auth_failures,
                frames_in: self
                    .sink
                    .endpoint(s.source_id)
                    .map(|e| e.handle.snapshot().frames_in)
                    .unwrap_or(0),
                last_seq: s.last_seq,
                since_secs: s.created.elapsed().as_secs(),
                last_rx_ms: s.last_rx.elapsed().as_millis() as u64,
                source_stats: s.stats.clone(),
                sealed_status: s.sealed,
            })
            .collect()
    }

    pub fn peer_for(&self, device_id: [u8; 8]) -> Option<HubPeer> {
        self.peers().into_iter().find(|p| p.device_id == device_id)
    }

    /// Pairings waiting on the user, with the code to read out loud.
    pub fn pending(&self) -> Vec<(DeviceId, String, String)> {
        let Ok(inner) = self.inner.lock() else {
            return Vec::new();
        };
        inner
            .pending
            .values()
            .map(|p| {
                (
                    DeviceId(p.info.device_id),
                    p.info.name.clone(),
                    p.sas.clone(),
                )
            })
            .collect()
    }

    pub fn stats(&self) -> HubStats {
        let Ok(inner) = self.inner.lock() else {
            return HubStats::default();
        };
        HubStats {
            peers: inner.slots.len(),
            streaming: inner.slots.iter().filter(|s| s.accepted).count(),
            pending_pairings: inner.pending.len(),
            packets: inner.packets,
            bytes: inner.bytes,
            auth_failures: inner.auth_failures,
            rejected: inner.rejected,
            port: self.port(),
        }
    }

    /// Handshakes currently held as candidates: `Hello` seen, key possession not
    /// yet proved. Exposed so a UI can show "a device is trying to pair" without
    /// having to trust it.
    pub fn candidate_count(&self) -> usize {
        self.inner.lock().map(|i| i.candidates.len()).unwrap_or(0)
    }

    // -- loop ---------------------------------------------------------------

    /// Read datagrams until `stop` is set. Spawn with `tokio::spawn(hub.run(stop))`.
    pub async fn run(self: Arc<Self>, stop: Arc<AtomicBool>) {
        let Some(mut rx) = self.rx.lock().ok().and_then(|mut r| r.take()) else {
            log::error!("bmp hub: run() called twice");
            return;
        };
        let mut buf = vec![0u8; codec::MAX_DATAGRAM_BYTES + 64];
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        while !stop.load(Ordering::Relaxed) {
            tokio::select! {
                r = self.link.recv(&mut buf) => match r {
                    Ok((n, from)) => self.on_datagram(&buf[..n], from),
                    Err(e) => log::warn!("bmp hub: recv: {e}"),
                },
                c = rx.recv() => match c {
                    Some(c) => self.on_command(c),
                    None => break,
                },
                _ = tick.tick() => self.on_tick(),
            }
        }
        // Say goodbye so a phone shows "hub closed" instead of waiting to time out.
        // Everything happens inside one lock scope: `Session` is not cloneable (it
        // zeroises on drop), and `try_send` never awaits.
        if let Ok(mut inner) = self.inner.lock() {
            for s in inner.slots.iter_mut() {
                if let Some(p) = s.farewell(EndReason::HubStopping) {
                    self.send(p, s.key.addr);
                }
            }
        }
    }

    /// Open a datagram with the session currently held for `device_id`.
    ///
    /// Only useful for inspecting the wire (an MTU check, a test): the receive loop
    /// already does this itself and never exposes the session key.
    pub fn open_from(&self, device_id: [u8; 8], packet: &[u8]) -> BmpResult<(Header, Vec<u8>)> {
        let inner = self.inner.lock().map_err(|_| BmpError::Protocol("hub lock poisoned"))?;
        let slot = inner
            .slots
            .iter()
            .find(|s| s.info.device_id == device_id)
            .ok_or(BmpError::Pairing("no session for that device".into()))?;
        slot.session.open(packet)
    }

    /// Process one datagram. Public so tests (and an embedded run loop) can drive
    /// the state machine without a socket.
    pub fn handle_packet(&self, bytes: &[u8], from: SocketAddr) {
        self.on_datagram(bytes, from);
    }

    /// Drain queued UI commands. Only needed when driving [`Hub::handle_packet`]
    /// by hand instead of [`Hub::run`].
    pub fn poll(&self) {
        if let Ok(mut rx) = self.rx.try_lock() {
            if let Some(rx) = rx.as_mut() {
                while let Ok(c) = rx.try_recv() {
                    self.on_command(c);
                }
            }
        }
    }

    fn on_datagram(&self, bytes: &[u8], from: SocketAddr) {
        let Ok(header) = decode_header(bytes) else {
            return; // not BMP, or a corrupt header: the CRC already rejected it
        };
        if let Ok(mut i) = self.inner.lock() {
            i.packets += 1;
            i.bytes += bytes.len() as u64;
        }
        match MsgKind::from_u8(header.kind) {
            Ok(MsgKind::Hello) => self.on_hello(bytes, from, &header),
            Ok(kind) => self.on_sealed(kind, bytes, from),
            Err(_) => {}
        }
    }

    fn on_hello(&self, bytes: &[u8], from: SocketAddr, header: &Header) {
        // A Hello is unauthenticated plaintext, so it is rate limited before it
        // gets any work at all.
        {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            if !inner
                .hello
                .allow(from, self.cfg.hello_burst, self.cfg.hello_window)
            {
                log::debug!("bmp hub: too many hellos from {from}");
                self.send(reject_packet(RejectReason::RateLimited, 0), from);
                return;
            }
        }

        // The peer's stored identity is needed *before* the handshake is built,
        // because it is what turns a key substitution into a visible event.
        let hello = match crate::pairing::read_hello(bytes) {
            Ok(h) => h,
            Err(_) => return,
        };
        let stored = self
            .store
            .lock()
            .ok()
            .and_then(|s| s.get(&hello.device_id).cloned());

        let est = match hub_establish(
            &self.identity,
            self.device_id,
            &self.cfg.name,
            crate::CAPABILITIES,
            bytes,
            stored.as_ref(),
            &mut rand::thread_rng(),
        ) {
            Ok(e) => e,
            Err(e) => {
                log::debug!("bmp hub: refusing {from}: {e}");
                self.send(reject_packet(RejectReason::NotPaired, header.stream), from);
                if let Ok(mut i) = self.inner.lock() {
                    i.auth_failures += 1;
                }
                return;
            }
        };
        if !crate::pairing::can_encrypt(&est.hello) {
            // Encryption is not optional: a source that cannot seal anything must
            // not be able to inject audio.
            self.send(reject_packet(RejectReason::VersionMismatch, 0), from);
            return;
        }
        if !crate::pairing::can_namespace(&est.hello) {
            // A source that counts one flat sequence would reuse a nonce under this
            // session key, so it must not be allowed to seal anything here.
            self.send(reject_packet(RejectReason::UpdateRequired, 0), from);
            log::warn!(
                "bmp hub: {} does not namespace sequence numbers; refusing until it is updated",
                est.hello.device_name
            );
            return;
        }
        if est.key_changed {
            // A known device id presenting a different identity key is exactly the
            // case the SAS exists for. Never continue silently.
            self.send(reject_packet(RejectReason::KeyChanged, 0), from);
            log::warn!(
                "bmp hub: {} changed its identity key; refusing until it is re-paired",
                est.hello.device_name
            );
            if let Ok(mut i) = self.inner.lock() {
                i.rejected += 1;
            }
            return;
        }

        let hello: &Hello = &est.hello;
        let info = PeerInfo {
            device_id: hello.device_id,
            name: hello.device_name.clone(),
            platform: hello.platform.clone(),
            fingerprint: est.session.peer_fingerprint.clone(),
        };
        let trusted = stored
            .as_ref()
            .map(|p| p.identity_pub == hello.identity_pub)
            .unwrap_or(false);

        let codec_id = select_codec(hello.capabilities, cfg!(feature = "opus"));
        let decoder = match codec::build(codec_id, self.cfg.max_bitrate) {
            Ok(d) => d,
            Err(e) => {
                log::info!("bmp hub: {codec_id:?} unavailable ({e}); using PCM S16");
                match codec::build(CodecId::PcmS16, 0) {
                    Ok(d) => d,
                    Err(e) => {
                        log::error!("bmp hub: no codec at all: {e}");
                        self.send(reject_packet(RejectReason::Busy, 0), from);
                        return;
                    }
                }
            }
        };
        let codec_id = decoder.id();

        let candidate = Candidate {
            key: PeerKey::new(from, info.device_id),
            session: est.session,
            decoder,
            info: info.clone(),
            identity_pub: hello.identity_pub,
            stream_id: rand::random::<u32>().max(1),
            codec: codec_id,
            trusted,
            created: Instant::now(),
            guard: ReplayGuard::for_pc(),
            send: SendSeq::for_hub(),
            caps: hello.capabilities,
        };

        // Store the candidate *before* acking: the source derives its keys from
        // the HelloAck and may answer with a PairConfirm at once, and a candidate
        // that is not in the table yet would be treated as a stranger.
        {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            // One candidate per device id: a second Hello from the same device
            // replaces the first rather than piling up.
            inner
                .candidates
                .retain(|c| c.info.device_id != info.device_id);
            if inner.candidates.len() >= self.cfg.max_candidates {
                // Evict the oldest: the newest handshake is the one the user is
                // looking at.
                let oldest = inner
                    .candidates
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, c)| c.created)
                    .map(|(i, _)| i);
                if let Some(i) = oldest {
                    inner.candidates.swap_remove(i);
                }
            }
            inner.candidates.push(candidate);
        }

        // Order matters: the HelloAck completes the source's key derivation, so
        // the PairConfirm that follows it can be opened.
        self.send(est.ack, from);
    }

    fn on_sealed(&self, kind: MsgKind, bytes: &[u8], from: SocketAddr) {
        let session_hint = decode_header(bytes).map(|h| h.session).unwrap_or(0);

        // Which live slots, and which unproven handshakes, could own this?
        let (live, cand) = match self.inner.lock() {
            Ok(inner) => {
                let live: Vec<usize> = inner
                    .slots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.key.addr == from || s.session.session_id == session_hint)
                    .map(|(i, _)| i)
                    .collect();
                let cand: Vec<usize> = inner
                    .candidates
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.key.addr == from || c.session.session_id == session_hint)
                    .map(|(i, _)| i)
                    .collect();
                (live, cand)
            }
            Err(_) => return,
        };
        if live.is_empty() && cand.is_empty() {
            self.send(reject_packet(RejectReason::NotPaired, 0), from);
            if let Ok(mut i) = self.inner.lock() {
                i.auth_failures += 1;
            }
            return;
        }

        // A live session owns its traffic; a candidate only ever speaks before
        // promotion, and the only thing it may say is its proof of keying.
        for at in live.iter().copied() {
            let opened = match self.inner.lock() {
                Ok(inner) => inner.slots.get(at).and_then(|s| s.session.open(bytes).ok()),
                Err(_) => None,
            };
            if let Some((h, payload)) = opened {
                self.on_live(at, kind, h, payload, from);
                return;
            }
        }
        for at in cand.iter().copied() {
            let opened = match self.inner.lock() {
                Ok(inner) => inner
                    .candidates
                    .get(at)
                    .and_then(|c| c.session.open(bytes).ok()),
                Err(_) => None,
            };
            if let Some((h, payload)) = opened {
                self.on_candidate(at, kind, h, payload);
                return;
            }
        }

        if let Ok(mut inner) = self.inner.lock() {
            inner.auth_failures += 1;
            for &at in &live {
                if let Some(s) = inner.slots.get_mut(at) {
                    s.auth_failures += 1;
                }
            }
        }
    }

    fn on_live(&self, at: usize, kind: MsgKind, h: Header, payload: Vec<u8>, from: SocketAddr) {
        let mut ready_now = false;
        let mut goodbye = None;
        {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let dev = {
                let Some(slot) = inner.slots.get_mut(at) else {
                    return;
                };
                // The packet opened, so it is authentic; only now is it worth
                // asking whether it is new.
                let verdict = slot.guard.check(h.seq, kind);
                if !verdict.is_accept() {
                    log::debug!(
                        "bmp hub: dropping a {verdict:?} packet (kind {kind:?}, seq {:#018x})",
                        h.seq
                    );
                    return;
                }
                if verdict.is_newest() {
                    // The peer may have moved (roaming, DHCP renewal): follow it,
                    // but only on the newest packet in its namespace, so a replayed
                    // packet cannot redirect a live stream.
                    slot.key = PeerKey::new(from, slot.info.device_id);
                }
                slot.last_rx = Instant::now();
                slot.packets += 1;
                slot.info.device_id
            };
            let Some(slot) = inner.slots.get_mut(at) else {
                return;
            };
            match kind {
                MsgKind::PairConfirm => {
                    if check_confirm(&slot.session, &payload).unwrap_or(false) {
                        slot.token_ok = true;
                        if !self.cfg.require_pairing {
                            slot.accepted = true;
                            ready_now = true;
                            // Auto-accepted: it is no longer something to click on.
                            // When pairing is required the entry *stays* in the list,
                            // because the key proof is exactly what makes it safe to
                            // show the user as "ready to allow".
                            inner.pending.remove(&dev);
                        } else if slot.trusted && !slot.accepted {
                            // Already approved in an earlier run: the trust store is
                            // the user's decision, so there is nothing left to click.
                            // The confirm token is still required, so a device that
                            // cannot derive this session's key never gets to play.
                            slot.accepted = true;
                            ready_now = true;
                            inner.pending.remove(&dev);
                        } else if slot.accepted {
                            // A repeat confirm from a phone we already approved means
                            // one thing: our `Ready` went missing. Answer it again,
                            // otherwise the pairing is stranded on both sides.
                            log::debug!("bmp hub: {dev:?} asked again; resending ready");
                            ready_now = true;
                        }
                    } else {
                        slot.auth_failures += 1;
                        inner.auth_failures += 1;
                    }
                }
                MsgKind::Audio => {
                    slot.audio_packets += 1;
                    slot.bytes += payload.len() as u64;
                    let counter = seq_counter(h.seq);
                    let newest = slot.last_seq.map(|p| counter > p).unwrap_or(true);
                    if newest {
                        slot.last_seq = Some(counter);
                    }
                    if h.stream != slot.stream_id || !slot.accepted {
                        // Unapproved or mis-routed: no audio reaches the speakers.
                        return;
                    }
                    // Freshness and the echoed timestamp come off the newest packet that
                    // reached the playout path, so a heartbeat cannot report a stream this
                    // hub is throwing away.
                    slot.last_audio = Some(Instant::now());
                    slot.last_audio_ts = Some(h.ts_us);
                    if newest {
                        // Counted on this machine's monotonic clock rather than on any wall time,
                        // so a clock step on either end cannot enter the figure, and only the
                        // newest packet counts: a resend carries an older stamp beside a later
                        // arrival, and feeding that would report the resend as a rough link.
                        let arrived = slot.created.elapsed().as_micros() as u64;
                        slot.jitter.observe(h.ts_us, arrived);
                    }
                    let n = FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
                    let mut pcm = vec![0.0f32; n];
                    match slot.decoder.decode(&payload, &mut pcm) {
                        Ok(got) => {
                            pcm.truncate(got * STANDARD_CHANNELS as usize);
                            if let Some(ep) = self.sink.endpoint(slot.source_id) {
                                ep.handle.set_streaming(true);
                                ep.feed(counter, h.ts_us, &pcm);
                            }
                        }
                        Err(e) => {
                            log::debug!("bmp hub: decode failed for seq {counter}: {e}");
                            slot.auth_failures += 1;
                        }
                    }
                }
                MsgKind::Stats => {
                    slot.stats = Stats::read(&mut Reader::new(&payload)).ok();
                }
                MsgKind::Keepalive => {}
                MsgKind::Goodbye => {
                    goodbye = Some((slot.source_id, slot.info.device_id));
                }
                _ => {}
            }
        }
        if let Some((id, dev)) = goodbye {
            if let Ok(mut inner) = self.inner.lock() {
                inner.slots.retain(|s| s.info.device_id != dev);
                inner.pending.remove(&dev);
            }
            self.sink.detach(id);
            log::info!("bmp hub: source said goodbye");
            return;
        }
        if ready_now {
            let dev = {
                let Ok(inner) = self.inner.lock() else {
                    return;
                };
                match inner.slots.get(at) {
                    Some(s) => s.info.device_id,
                    None => return,
                }
            };
            self.send_ready_to(&dev);
        }
    }

    /// A candidate may only send the sealed proof that it derived the session
    /// key. Anything else is a bug or an attack, and it never becomes a slot.
    fn on_candidate(&self, at: usize, kind: MsgKind, h: Header, payload: Vec<u8>) {
        if kind != MsgKind::PairConfirm {
            log::debug!("bmp hub: a candidate sent {kind:?} before proving key possession");
            if let Ok(mut inner) = self.inner.lock() {
                inner.auth_failures += 1;
            }
            return;
        }
        let verified = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let Some(c) = inner.candidates.get_mut(at) else {
                return;
            };
            // The candidate's own window: a replayed confirm must not promote.
            if !c.guard.check(h.seq, kind).is_accept() {
                return;
            }
            check_confirm(&c.session, &payload).unwrap_or(false)
        };
        if !verified {
            log::warn!("bmp hub: a candidate's confirm token did not verify");
            if let Ok(mut inner) = self.inner.lock() {
                inner.auth_failures += 1;
                if let Some(c) = inner.candidates.get_mut(at) {
                    c.guard.reset();
                }
            }
            return;
        }
        self.promote(at);
    }

    /// Promote a verified candidate into a live slot. Returns `false` when the
    /// candidate has gone (TTL) or the hub has no room for it.
    fn promote(&self, at: usize) -> bool {
        let mut inner = match self.inner.lock() {
            Ok(i) => i,
            Err(_) => return false,
        };
        if at >= inner.candidates.len() {
            return false;
        }
        // Destructure up front: a partial move out of the candidate later would be
        // easy to get wrong.
        let Candidate {
            key,
            session,
            decoder,
            info,
            identity_pub,
            stream_id,
            codec,
            trusted,
            created: _,
            guard,
            send,
            caps,
        } = inner.candidates.remove(at);
        let dev = info.device_id;
        let name = info.name.clone();

        let existing = inner.slots.iter().position(|s| s.info.device_id == dev);
        // The session in that slot is about to be dropped without ever being heard from
        // again, so it has to be told before it is gone. Nothing else it could receive is
        // believable: the hub's only other answer to traffic from an unowned address is a
        // plaintext `Reject`, which a live phone must ignore, so a replaced phone that is
        // not spoken to keeps streaming into a session nobody holds.
        let replaced = existing.map(|i| {
            let addr = inner.slots[i].key.addr;
            (addr, inner.slots[i].farewell(EndReason::Replaced))
        });
        let (source_id, resumed) = match existing {
            Some(i) => {
                let id = inner.slots[i].source_id;
                // A new session restarts sequence numbering, so drop the old
                // buffer instead of playing pre-reconnect audio behind the new
                // stream (acceptance criterion 7).
                if let Some(ep) = self.sink.endpoint(id) {
                    ep.reset();
                    ep.handle.set_streaming(false);
                }
                (id, true)
            }
            None => {
                if inner.slots.len() >= self.cfg.max_sources {
                    log::info!("bmp hub: no free source slot for {name}");
                    self.send(reject_packet(RejectReason::Busy, 0), key.addr);
                    inner.rejected += 1;
                    return false;
                }
                match self.sink.attach(&info, self.cfg.buffer_ms) {
                    Ok(id) => (id, false),
                    Err(e) => {
                        log::warn!("bmp hub: cannot attach {name}: {e}");
                        self.send(reject_packet(RejectReason::Busy, 0), key.addr);
                        inner.rejected += 1;
                        return false;
                    }
                }
            }
        };

        // The confirm token has just verified, so `token_ok` is true by
        // construction and `accepted` may finally be set.
        let accepted = !self.cfg.require_pairing || trusted;
        let sas = session.sas_display();
        let send_now = accepted;

        let slot = Slot {
            key,
            session,
            source_id,
            decoder,
            info: info.clone(),
            identity_pub,
            stream_id,
            codec,
            token_ok: true,
            accepted,
            resumed,
            trusted,
            created: Instant::now(),
            last_rx: Instant::now(),
            packets: 0,
            audio_packets: 0,
            bytes: 0,
            auth_failures: 0,
            last_seq: None,
            stats: None,
            guard,
            send,
            caps,
            rev: 0,
            flags_sent: 0,
            health: HealthTracker::default(),
            health_sent: Health::Weak,
            last_audio: None,
            last_audio_ts: None,
            jitter: JitterEstimator::new(),
            last_status: None,
            sealed: None,
        };

        inner.slots.retain(|s| s.info.device_id != dev);
        inner.slots.push(slot);
        if trusted {
            if let Ok(mut s) = self.store.lock() {
                s.touch(&dev);
            }
            inner.pending.remove(&dev);
        } else if self.cfg.require_pairing {
            inner.pending.insert(
                dev,
                Pending {
                    established_at: Instant::now(),
                    info,
                    sas,
                },
            );
        }
        // `send_ready_to` locks `self.inner` again, and a std Mutex is not
        // reentrant: the guard must be gone first.
        drop(inner);

        // The winner is already heard from; the loser has to be told by hand, and first,
        // because it is the one still convinced it is streaming.
        if let Some((addr, Some(packet))) = replaced {
            self.send(packet, addr);
        }

        log::info!(
            "bmp hub: {name} proved key possession (resumed {resumed}, accepted {accepted})"
        );
        if send_now {
            self.send_ready_to(&dev);
        }
        true
    }

    fn on_command(&self, cmd: Command) {
        match cmd {
            Command::Accept(dev) => {
                let rec = {
                    let Ok(mut inner) = self.inner.lock() else {
                        return;
                    };
                    let Some(slot) = inner.slots.iter_mut().find(|s| s.info.device_id == dev)
                    else {
                        if let Some(p) = inner.pending.remove(&dev) {
                            log::info!("bmp hub: approval for {} arrived too late", p.info.name);
                        }
                        return;
                    };
                    if !slot.token_ok {
                        // `accepted` must never be set for a peer that has not
                        // proved it holds this session's key: the confirm token
                        // *is* that proof, and a click is not a substitute.
                        log::warn!(
                            "bmp hub: refusing to approve {}: its confirm token never verified",
                            slot.info.name
                        );
                        return;
                    }
                    let rec = PeerRecord {
                        device_id: slot.info.device_id,
                        identity_pub: slot.identity_pub,
                        name: slot.info.name.clone(),
                        platform: slot.info.platform.clone(),
                        added_unix_ms: now_ms(),
                        last_seen_unix_ms: now_ms(),
                    };
                    slot.accepted = true;
                    inner.pending.remove(&dev);
                    rec
                };
                if let Ok(mut s) = self.store.lock() {
                    let _ = s.trust(rec);
                }
                self.send_ready_to(&dev);
            }
            Command::Deny(dev) => {
                let at = {
                    let Ok(mut inner) = self.inner.lock() else {
                        return;
                    };
                    inner.pending.remove(&dev);
                    let at = inner.slots.iter().position(|s| s.info.device_id == dev);
                    // A denial is a refused pairing: the UI count must include it.
                    inner.rejected += 1;
                    if let Some(at) = at {
                        // Both are sent, and for different reasons. The plaintext
                        // `Reject` is what a phone with no session can read; the
                        // sealed `Goodbye` is the version a live phone can trust,
                        // because anyone on the LAN can shout a `Reject`.
                        let goodbye = inner.slots[at].farewell(EndReason::Denied);
                        let addr = inner.slots[at].key.addr;
                        drop(inner);
                        self.send(reject_packet(RejectReason::NotPaired, 0), addr);
                        if let Some(p) = goodbye {
                            self.send(p, addr);
                        }
                    }
                    at
                };
                if let Some(at) = at {
                    let id = {
                        let Ok(mut inner) = self.inner.lock() else {
                            return;
                        };
                        let id = inner.slots.remove(at).source_id;
                        id
                    };
                    self.sink.detach(id);
                }
            }
            Command::Disconnect(dev) => {
                let slot = {
                    let Ok(mut inner) = self.inner.lock() else {
                        return;
                    };
                    inner.pending.remove(&dev);
                    inner.slots.iter().position(|s| s.info.device_id == dev).map(|at| {
                        let s = inner.slots.remove(at);
                        s
                    })
                };
                if let Some(mut slot) = slot {
                    // Sealed, so the phone can tell a real kick from a stranger on the
                    // LAN, and can say what happened instead of guessing from silence.
                    let p = slot.farewell(EndReason::Kicked).unwrap_or_default();
                    self.send(p, slot.key.addr);
                    self.sink.detach(slot.source_id);
                }
            }
        }
    }

    fn on_tick(&self) {
        let (expired, beats, aged_out) = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            // Speak before judging anyone dead. The phone is entitled to hear that the hub
            // still plays it before it starts doubting its own link, and a slot about to
            // be timed out says so with a goodbye underneath the same key.
            let beats: Vec<(SocketAddr, Vec<u8>)> = inner
                .slots
                .iter_mut()
                .filter(|s| s.caps & CAP_STATUS != 0)
                .filter(|s| {
                    s.last_status
                        .map(|t| t.elapsed() >= STATUS_REPEAT)
                        .unwrap_or(true)
                })
                .filter_map(|s| {
                    let ep = self.sink.endpoint(s.source_id);
                    let addr = s.key.addr;
                    s.heartbeat(ep.as_deref()).map(|p| (addr, p))
                })
                .collect();
            let mut out: Vec<(u32, [u8; 8], EndReason, Option<Vec<u8>>, PeerKey)> = inner
                .slots
                .iter_mut()
                .filter(|s| {
                    // A source that has never streamed gets the longer startup
                    // grace: it is waiting for a human to finish the capture-consent
                    // flow, not dead. Once audio has flowed, the tight drop_after
                    // applies so a genuinely lost Wi-Fi still frees the slot.
                    let limit = if s.audio_packets == 0 {
                        self.cfg.startup_grace
                    } else {
                        self.cfg.drop_after
                    };
                    s.last_rx.elapsed() > limit
                })
                .map(|s| {
                    // A slot nobody approved ran out the pending clock; one that was
                    // streaming went quiet. The phone gets to know which.
                    let reason = if s.accepted {
                        EndReason::Timeout
                    } else {
                        EndReason::Expired
                    };
                    (
                        s.source_id,
                        s.info.device_id,
                        reason,
                        s.farewell(reason),
                        s.key,
                    )
                })
                .collect();
            // The approval row and the session behind it are one pairing, so they have
            // to end together. A phone waiting for Allow pings every 250 ms, which keeps
            // `last_rx` fresh, so the silence ladder above is never going to fire here:
            // the pending clock is the only thing that can end this pairing, and until now
            // it only threw the row away. That left the phone reporting a pairing the PC
            // had already forgotten, holding an engine slot nobody would ever approve.
            let unanswered: Vec<[u8; 8]> = inner
                .pending
                .iter()
                .filter(|(_, p)| p.established_at.elapsed() >= self.cfg.pending_ttl)
                .map(|(d, _)| *d)
                .collect();
            for dev in unanswered {
                // Already sealed by the ladder above; don't say it twice.
                if out.iter().any(|(_, seen, ..)| *seen == dev) {
                    continue;
                }
                let Some(s) = inner.slots.iter_mut().find(|s| s.info.device_id == dev) else {
                    continue;
                };
                // Accepting removes the pending row, so an accepted slot here means some
                // future path forgot to. Expiring a live session on a row-staleness bug
                // would be worse than the silence being fixed here.
                if s.accepted {
                    continue;
                }
                out.push((
                    s.source_id,
                    dev,
                    EndReason::Expired,
                    s.farewell(EndReason::Expired),
                    s.key,
                ));
            }
            inner
                .pending
                .retain(|_, p| p.established_at.elapsed() < self.cfg.pending_ttl);
            // An aged-out handshake has to say so itself, before it is gone. Once the
            // candidate is dropped, the only thing the phone can draw from the PC is a
            // plaintext `Reject` saying it was never paired, and an awaiting phone has
            // no grounds to doubt that, so it ends as refused rather than expired. The
            // sealed farewell goes out first so it cannot lose the race to that reject.
            let aged: Vec<(SocketAddr, Vec<u8>)> = inner
                .candidates
                .iter_mut()
                .filter(|c| c.created.elapsed() >= self.cfg.candidate_ttl)
                .filter_map(|c| {
                    let addr = c.key.addr;
                    c.farewell(EndReason::Expired).map(|p| (addr, p))
                })
                .collect();
            // A candidate that never proves key possession is dropped, and its
            // `Session` zeroises with it.
            inner
                .candidates
                .retain(|c| c.created.elapsed() < self.cfg.candidate_ttl);
            (out, beats, aged)
        };
        for (addr, packet) in beats {
            self.send(packet, addr);
        }
        for (addr, packet) in aged_out {
            self.send(packet, addr);
        }
        for (id, dev, reason, goodbye, key) in expired {
            log::info!("bmp hub: {}; releasing its slot", reason.as_str());
            if let Some(p) = goodbye {
                self.send(p, key.addr);
            }
            if let Ok(mut inner) = self.inner.lock() {
                inner.slots.retain(|s| s.info.device_id != dev);
                inner.pending.remove(&dev);
            }
            // Stop feeding that source but leave the engine alone: Windows audio
            // must be unaffected (acceptance criterion 5).
            if let Some(ep) = self.sink.endpoint(id) {
                ep.handle.set_streaming(false);
            }
            self.sink.detach(id);
        }
        // Item 10: the hub's own account of the link, once every twenty ticks. The state changes
        // above are sentences; this is the row a reader compares them against, and it is what
        // makes "the phone says it sent, the PC says it heard" answerable after the fact.
        if self.ticks.fetch_add(1, Ordering::Relaxed) % COUNTER_TICKS == COUNTER_TICKS - 1 {
            let st = self.stats();
            log::info!(
                "bmp hub: {} peers, {} streaming, {} pending, {} packets, \
                 {} bytes, {} refusals, {} rejects",
                st.peers,
                st.streaming,
                st.pending_pairings,
                st.packets,
                st.bytes,
                st.auth_failures,
                st.rejected,
            );
        }
    }

    fn send_ready_to(&self, dev: &[u8; 8]) {
        let (packet, addr) = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let Some(slot) = inner.slots.iter_mut().find(|s| &s.info.device_id == dev) else {
                return;
            };
            let seq = slot.send.next_control();
            let p = match ready_packet(
                &slot.session,
                slot.stream_id,
                slot.codec,
                self.cfg.buffer_ms,
                self.cfg.max_bitrate,
                seq,
            ) {
                Ok(p) => p,
                Err(e) => {
                    log::warn!("bmp hub: cannot build ready: {e}");
                    return;
                }
            };
            (p, slot.key.addr)
        };
        self.send(packet, addr);
    }

    fn send(&self, packet: Vec<u8>, to: SocketAddr) {
        if packet.is_empty() {
            return;
        }
        // UDP: try_send does not block, and a full socket buffer means the link is
        // already congested enough that this packet is not worth keeping.
        let _ = self
            .link
            .socket()
            .try_send_to(&packet, to)
            .inspect_err(|e| log::debug!("bmp hub: send to {to}: {e}"));
    }
}
