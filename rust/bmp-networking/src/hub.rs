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
use crate::discovery::{announce_reply, hub_info, is_discover};
use crate::pairing::{check_confirm, hub_establish, ready_packet, reject_packet, seal_control};
use crate::transport::{PeerKey, UdpLink};
use bmp_audio_engine::{AudioEngine, SourceEndpoint};
use bmp_common::{
    decode_header, foreign_version, restamp_version, unpack_frames, BmpError, BmpResult, CodecId,
    Control, DeviceId, Header, Hello, Identity, MediaCommand, MsgKind, PeerRecord, PeerStore,
    Reader, RejectReason, Session, Stats, Writer, DEFAULT_PORT, FRAMES_PER_PACKET,
    SOURCE_STALE_MS, STANDARD_CHANNELS,
};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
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
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            bind: SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)),
            name: "BMP Hub".into(),
            max_sources: 4,
            buffer_ms: bmp_common::DEFAULT_BUFFER_MS,
            max_bitrate: 256_000,
            require_pairing: true,
            pending_ttl: Duration::from_secs(60),
            drop_after: Duration::from_millis(SOURCE_STALE_MS * 4),
            startup_grace: Duration::from_secs(20),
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
    /// Called a few times a second, for upkeep such as following the output device.
    fn maintain(&self) {}
}

/// A [`SourceSink`] backed by the real engine.
pub struct EngineSink {
    engine: Arc<Mutex<AudioEngine>>,
    reopening: Arc<AtomicBool>,
}

impl EngineSink {
    pub fn new(engine: Arc<Mutex<AudioEngine>>) -> Self {
        Self {
            engine,
            reopening: Arc::default(),
        }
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

    fn maintain(&self) {
        let changed = self.engine.try_lock().is_ok_and(|e| e.output_changed());
        if !changed || self.reopening.swap(true, Ordering::AcqRel) {
            return;
        }
        // Opening a device can take a noticeable fraction of a second.
        let (engine, busy) = (self.engine.clone(), self.reopening.clone());
        std::thread::spawn(move || {
            if let Ok(mut e) = engine.lock() {
                if let Err(e) = e.reopen_output() {
                    log::warn!("bmp hub: cannot reopen the output: {e}");
                }
            }
            busy.store(false, Ordering::Release);
        });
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
    /// Connection attempts from devices running an incompatible BMP version.
    pub outdated: u64,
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
    endpoint: Option<Arc<SourceEndpoint>>,
    /// Next frame the decoder expects. Opus carries state from frame to frame, so
    /// frames go through it strictly in order.
    next_frame: Option<u64>,
    paused_until: Option<u64>,
    control_out: u64,
    control_in: u64,
    /// Newest control sequence number of any kind, to tell a fresh one from a replay.
    control_newest: u64,
    /// The Hello that opened this session and its answers, repeated verbatim when
    /// the source retries because one of them was lost.
    hello: Vec<u8>,
    ack: Vec<u8>,
    ready: Option<Vec<u8>>,
}

/// Longest gap filled by the codec's own guess. Past this it only drones.
const MAX_CONCEAL: u64 = 5;

/// Unproven reconnects held at once, and for how long.
const MAX_CANDIDATES: usize = 16;
const CANDIDATE_TTL: Duration = Duration::from_secs(10);

impl Slot {
    fn next_control(&mut self) -> u64 {
        self.control_out += 1;
        self.control_out
    }

    fn on_audio(&mut self, h: &Header, payload: &[u8]) {
        if let Some(at) = self.paused_until {
            if h.seq < at {
                return;
            }
            self.paused_until = None;
            self.next_frame = Some(at);
            if let Some(ep) = &self.endpoint {
                ep.set_paused(false);
                // Playing again on the source is a request to hear it.
                ep.handle.set_held(false);
            }
        }
        let Some(ep) = self.endpoint.clone() else { return };
        ep.handle.set_streaming(true);
        let n = FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
        let mut pcm = vec![0.0f32; n];
        if !self.decoder.redundant() {
            match self.decoder.decode(payload, &mut pcm) {
                Ok(got) => {
                    ep.feed(h.seq, h.ts_us, &pcm[..got * STANDARD_CHANNELS as usize]);
                }
                Err(e) => log::debug!("bmp hub: bad audio {}: {e}", h.seq),
            }
            return;
        }
        let Ok(frames) = unpack_frames(h.seq, payload) else {
            return;
        };
        for (seq, data) in frames {
            let next = self.next_frame.unwrap_or(seq);
            if seq < next {
                continue;
            }
            let gap = seq - next;
            if gap > 0 {
                if gap <= MAX_CONCEAL {
                    for missing in next..seq {
                        if self.decoder.conceal(&mut pcm) {
                            ep.feed(missing, 0, &pcm);
                        }
                    }
                }
                ep.handle.note_lost(gap);
            }
            self.next_frame = Some(seq + 1);
            match self.decoder.decode(data, &mut pcm) {
                Ok(got) => {
                    // Only the newest frame's timestamp says anything about the link.
                    let ts = if seq == h.seq { h.ts_us } else { 0 };
                    ep.feed(seq, ts, &pcm[..got * STANDARD_CHANNELS as usize]);
                    if seq != h.seq {
                        ep.handle.note_recovered(1);
                    }
                }
                Err(e) => log::debug!("bmp hub: bad audio {seq}: {e}"),
            }
        }
    }

    fn on_control(&mut self, h: &Header, payload: &[u8]) {
        if h.seq <= self.control_in {
            return;
        }
        self.control_in = h.seq;
        if let Ok(Control::Paused { resume_at }) = Control::read(&mut Reader::new(payload)) {
            if self.last_seq.is_some_and(|s| s >= resume_at) {
                return; // the source has already resumed
            }
            self.paused_until = Some(resume_at);
            if let Some(ep) = &self.endpoint {
                ep.set_paused(true);
            }
        }
    }
}

/// Commands from the UI thread into the receive loop.
enum Command {
    Accept([u8; 8]),
    Deny([u8; 8]),
    Disconnect([u8; 8]),
    Media([u8; 8], MediaCommand),
}

#[derive(Default)]
struct Inner {
    slots: Vec<Slot>,
    /// Reconnects of devices that already have a slot. A Hello travels in the clear
    /// and can be replayed, so it changes nothing until its PairConfirm arrives.
    candidates: Vec<Slot>,
    /// Hello processed, confirmation pending (token and/or user).
    pending: HashMap<[u8; 8], Pending>,
    packets: u64,
    bytes: u64,
    auth_failures: u64,
    rejected: u64,
    outdated: u64,
}

struct Pending {
    established_at: Instant,
    info: PeerInfo,
    sas: String,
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

    /// Pause or resume one device from here. Sound stops at once on this side; the
    /// device is also asked to pause its player, so nothing plays on unheard.
    pub fn hold(&self, device_id: [u8; 8], on: bool) {
        if let Ok(inner) = self.inner.lock() {
            let slot = inner.slots.iter().find(|s| s.info.device_id == device_id);
            if let Some(ep) = slot.and_then(|s| s.endpoint.as_ref()) {
                ep.handle.set_held(on);
            }
        }
        self.media(device_id, if on { MediaCommand::Pause } else { MediaCommand::Play });
    }

    /// Press a media key on the sending device.
    pub fn media(&self, device_id: [u8; 8], command: MediaCommand) {
        let _ = self.tx.send(Command::Media(device_id, command));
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
                frames_in: s
                    .endpoint
                    .as_ref()
                    .map(|e| e.handle.snapshot().frames_in)
                    .unwrap_or(0),
                last_seq: s.last_seq,
                since_secs: s.created.elapsed().as_secs(),
                last_rx_ms: s.last_rx.elapsed().as_millis() as u64,
                source_stats: s.stats.clone(),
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
            outdated: inner.outdated,
            port: self.port(),
        }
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
                let seq = s.next_control();
                if let Ok(p) = seal_control(&s.session, MsgKind::Goodbye, s.stream_id, seq, b"") {
                    self.send(p.clone(), s.key.addr);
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
            if let Some(version) = foreign_version(bytes) {
                if bytes[3] == MsgKind::Hello as u8 {
                    let p = reject_packet(RejectReason::VersionMismatch, 0);
                    self.send(restamp_version(p, version), from);
                    if let Ok(mut i) = self.inner.lock() {
                        i.outdated += 1;
                    }
                }
            }
            return;
        };
        if let Ok(mut i) = self.inner.lock() {
            i.packets += 1;
            i.bytes += bytes.len() as u64;
        }
        match MsgKind::from_u8(header.kind) {
            Ok(MsgKind::Hello) => {
                if !self.repeat_answer(bytes, from) {
                    self.on_hello(bytes, from, &header);
                }
            }
            Ok(MsgKind::Discover) => {
                if is_discover(bytes) {
                    let info = hub_info(
                        &self.cfg.name,
                        bmp_common::VERSION,
                        &self.fingerprint(),
                        self.port(),
                    );
                    self.send(announce_reply(&info), from);
                }
            }
            Ok(MsgKind::Announce) => {}
            Ok(kind) => self.on_sealed(kind, bytes, from),
            Err(_) => {}
        }
    }

    /// A Hello we already answered means the answer was lost: send it again rather
    /// than starting over and throwing away the session the source may be using.
    fn repeat_answer(&self, hello: &[u8], from: SocketAddr) -> bool {
        let Ok(inner) = self.inner.lock() else {
            return false;
        };
        let known = inner.slots.iter().chain(&inner.candidates).find(|s| s.hello == hello);
        let Some(slot) = known else {
            return false;
        };
        self.send(slot.ack.clone(), from);
        if let Some(r) = &slot.ready {
            self.send(r.clone(), from);
        }
        true
    }

    fn on_hello(&self, bytes: &[u8], from: SocketAddr, header: &Header) {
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

        let existing = self
            .inner
            .lock()
            .ok()
            .and_then(|i| i.slots.iter().position(|s| s.info.device_id == info.device_id));

        let (source_id, resumed) = match existing {
            Some(at) => {
                let id = self
                    .inner
                    .lock()
                    .map(|i| i.slots[at].source_id)
                    .unwrap_or(0);
                (id, true)
            }
            None => {
                let full = self
                    .inner
                    .lock()
                    .map(|i| i.slots.len() >= self.cfg.max_sources)
                    .unwrap_or(true);
                if full {
                    self.send(reject_packet(RejectReason::Busy, 0), from);
                    return;
                }
                match self.sink.attach(&info, self.cfg.buffer_ms) {
                    Ok(id) => (id, false),
                    Err(e) => {
                        log::warn!("bmp hub: cannot attach {}: {e}", info.name);
                        self.send(reject_packet(RejectReason::Busy, 0), from);
                        return;
                    }
                }
            }
        };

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

        let slot = Slot {
            key: PeerKey::new(from, info.device_id),
            session: est.session,
            source_id,
            decoder,
            info: info.clone(),
            identity_pub: hello.identity_pub,
            stream_id: rand::random::<u32>().max(1),
            codec: codec_id,
            token_ok: false,
            // Nobody is accepted on a Hello alone, not even a trusted device: on_sealed
            // does that once the PairConfirm proves it holds the session key.
            accepted: false,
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
            endpoint: self.sink.endpoint(source_id),
            next_frame: None,
            paused_until: None,
            control_out: 0,
            control_in: 0,
            control_newest: 0,
            hello: bytes.to_vec(),
            ack: est.ack.clone(),
            ready: None,
        };
        if let Ok(mut inner) = self.inner.lock() {
            if resumed {
                if inner.candidates.len() >= MAX_CANDIDATES {
                    inner.candidates.remove(0);
                }
                inner.candidates.push(slot);
            } else {
                self.install(&mut inner, slot);
            }
        }
        self.send(est.ack, from);
    }

    fn install(&self, inner: &mut Inner, slot: Slot) {
        let dev = slot.info.device_id;
        if slot.trusted {
            if let Ok(mut s) = self.store.lock() {
                s.touch(&dev);
            }
            inner.pending.remove(&dev);
        } else {
            inner.pending.insert(
                dev,
                Pending {
                    established_at: Instant::now(),
                    info: slot.info.clone(),
                    sas: slot.session.sas_display(),
                },
            );
        }
        inner.slots.retain(|s| s.info.device_id != dev);
        inner.slots.push(slot);
    }

    /// Let a reconnecting device take over its slot, now that it has proven itself.
    fn promote(&self, bytes: &[u8]) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let proven = inner.candidates.iter().position(|s| {
            s.session
                .open(bytes)
                .is_ok_and(|(_, body)| check_confirm(&s.session, &body).unwrap_or(false))
        });
        let Some(at) = proven else { return };
        let mut slot = inner.candidates.remove(at);
        let dev = slot.info.device_id;
        inner.candidates.retain(|s| s.info.device_id != dev);
        if let Some(old) = inner.slots.iter().find(|s| s.info.device_id == dev) {
            slot.source_id = old.source_id;
        } else {
            // The old session ended while this one was being set up.
            match self.sink.attach(&slot.info, self.cfg.buffer_ms) {
                Ok(id) => slot.source_id = id,
                Err(e) => return log::warn!("bmp hub: cannot attach {}: {e}", slot.info.name),
            }
        }
        slot.endpoint = self.sink.endpoint(slot.source_id);
        // A new session restarts sequence numbering, so drop the old buffer instead
        // of playing pre-reconnect audio behind the new stream (criterion 7).
        if let Some(ep) = &slot.endpoint {
            ep.reset();
            ep.set_paused(false);
            ep.handle.set_streaming(false);
        }
        slot.last_rx = Instant::now();
        self.install(&mut inner, slot);
    }

    fn on_sealed(&self, kind: MsgKind, bytes: &[u8], from: SocketAddr) {
        if kind == MsgKind::PairConfirm {
            self.promote(bytes);
        }
        // Which slots could possibly own this? Address first, then session id.
        let candidates: Vec<usize> = match self.inner.lock() {
            Ok(inner) => {
                let session_hint = decode_header(bytes).map(|h| h.session).unwrap_or(0);
                inner
                    .slots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.key.addr == from || s.session.session_id == session_hint)
                    .map(|(i, _)| i)
                    .collect()
            }
            Err(_) => return,
        };
        if candidates.is_empty() {
            self.send(reject_packet(RejectReason::NotPaired, 0), from);
            if let Ok(mut i) = self.inner.lock() {
                i.auth_failures += 1;
            }
            return;
        }
        let mut opened = None;
        for at in candidates.iter().copied() {
            if let Ok(inner) = self.inner.lock() {
                if let Ok(ok) = inner.slots[at].session.open(bytes) {
                    opened = Some((at, ok));
                    break;
                }
            }
        }
        let Some((at, (h, payload))) = opened else {
            if let Ok(mut inner) = self.inner.lock() {
                inner.auth_failures += 1;
                for &at in &candidates {
                    if let Some(s) = inner.slots.get_mut(at) {
                        s.auth_failures += 1;
                    }
                }
            }
            return;
        };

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
                slot.info.device_id
            };
            let Some(slot) = inner.slots.get_mut(at) else {
                return;
            };
            // The peer may have moved (roaming, DHCP renewal): follow it.
            // Only a packet newer than any before proves that, not a replayed one.
            let fresh = if kind == MsgKind::Audio {
                slot.last_seq.is_none_or(|p| h.seq > p)
            } else {
                let newer = h.seq > slot.control_newest;
                slot.control_newest = slot.control_newest.max(h.seq);
                newer
            };
            if fresh || !slot.token_ok {
                slot.key = PeerKey::new(from, dev);
                slot.last_rx = Instant::now();
            }
            slot.packets += 1;
            match kind {
                MsgKind::PairConfirm if slot.token_ok => {
                    // The source is still waiting: its Ready was lost, or nobody has
                    // pressed Allow yet.
                    if let Some(r) = &slot.ready {
                        self.send(r.clone(), from);
                    } else if slot.accepted {
                        ready_now = true;
                    } else if let Some(p) = inner.pending.get_mut(&dev) {
                        p.established_at = Instant::now();
                    }
                }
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
                        }
                    } else {
                        slot.auth_failures += 1;
                        inner.auth_failures += 1;
                    }
                }
                MsgKind::Audio => {
                    slot.audio_packets += 1;
                    slot.bytes += payload.len() as u64;
                    if slot.last_seq.map(|p| h.seq > p).unwrap_or(true) {
                        slot.last_seq = Some(h.seq);
                    }
                    if h.stream != slot.stream_id || !slot.accepted {
                        // Unapproved or mis-routed: no audio reaches the speakers.
                        return;
                    }
                    slot.on_audio(&h, &payload);
                }
                MsgKind::Control => slot.on_control(&h, &payload),
                MsgKind::Stats => {
                    slot.stats = Stats::read(&mut Reader::new(&payload)).ok();
                }
                MsgKind::Keepalive if !fresh => {}
                MsgKind::Keepalive => {
                    if let Some(ep) = &slot.endpoint {
                        ep.handle.note_alive();
                    }
                    let seq = slot.next_control();
                    let pong =
                        seal_control(&slot.session, MsgKind::Keepalive, slot.stream_id, seq, &payload);
                    self.send(pong.unwrap_or_default(), from);
                }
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
            self.send_ready_to(&{
                let Ok(inner) = self.inner.lock() else {
                    return;
                };
                inner.slots[at].info.device_id
            });
        }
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
                        let addr = inner.slots[at].key.addr;
                        drop(inner);
                        self.send(reject_packet(RejectReason::NotPaired, 0), addr);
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
                if let Some(slot) = slot {
                    let mut slot = slot;
                    let seq = slot.next_control();
                    let p = seal_control(&slot.session, MsgKind::Goodbye, slot.stream_id, seq, crate::sender::KICKED)
                        .unwrap_or_default();
                    self.link.send_repeated(p, slot.key.addr);
                    self.sink.detach(slot.source_id);
                }
            }
            Command::Media(dev, command) => {
                let Ok(mut inner) = self.inner.lock() else {
                    return;
                };
                let Some(slot) = inner.slots.iter_mut().find(|s| s.info.device_id == dev) else {
                    return;
                };
                let mut w = Writer::new();
                Control::Media(command).write(&mut w);
                let seq = slot.next_control();
                if let Ok(p) = seal_control(
                    &slot.session,
                    MsgKind::Control,
                    slot.stream_id,
                    seq,
                    &w.finish(),
                ) {
                    self.link.send_repeated(p, slot.key.addr);
                }
            }
        }
    }

    fn on_tick(&self) {
        self.sink.maintain();
        let expired: Vec<(u32, [u8; 8])> = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let out: Vec<(u32, [u8; 8])> = inner
                .slots
                .iter()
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
                .map(|s| (s.source_id, s.info.device_id))
                .collect();
            inner.candidates.retain(|s| s.created.elapsed() < CANDIDATE_TTL);
            inner
                .pending
                .retain(|_, p| p.established_at.elapsed() < self.cfg.pending_ttl);
            out
        };
        for (id, dev) in expired {
            log::info!("bmp hub: a source timed out; releasing its slot");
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
    }

    fn send_ready_to(&self, dev: &[u8; 8]) {
        let (packet, addr) = {
            let Ok(mut inner) = self.inner.lock() else {
                return;
            };
            let Some(slot) = inner.slots.iter_mut().find(|s| &s.info.device_id == dev) else {
                return;
            };
            let seq = slot.next_control();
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
            slot.ready = Some(p.clone());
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
