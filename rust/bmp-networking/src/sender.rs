//! The source (Android) side: pair with a hub, then push 10 ms blocks at it.
//!
//! The sender deliberately owns no clock. Android's `AudioRecord` /
//! `AudioPlaybackCapture` callback decides when a block is ready, and each block is
//! encoded and sent immediately; pacing comes from the capture side, which is the
//! only place that knows how much audio actually exists. Recovery is by
//! reconnecting, not by queueing: a live stream that is two seconds late is worse
//! than one that is missing a chunk.
//!
//! On Android this runs behind `flutter_rust_bridge` with the same API; on the
//! desktop it is used by the test suite and by `bmp-cli source`, which stands in
//! for a phone.

use crate::codec::{self, BlockCodec};
use crate::pairing::{read_reject, seal_control, source_finish, source_hello};
use crate::transport::UdpLink;
use bmp_common::{
    decode_header, seq_counter, BmpError, BmpResult, CodecId, DeviceId, EndReason, Health,
    HealthTracker, Hello, Identity, LinkSample, MsgKind, PeerRecord, Reader, Ready, RejectReason,
    ReplayGuard, SendSeq, Session, Stats, Status, Writer, AUDIO_AGE_UNMEASURED, CAP_SEQ_NAMESPACE,
    CAP_STATUS, FRAMES_PER_PACKET, HEADER_LEN, STANDARD_CHANNELS, STANDARD_SAMPLE_RATE,
};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// How often a phone re-sends its proof of keying while the hub has not answered.
///
/// `Ready` is one UDP datagram and the LAN drops datagrams. Without a resend the
/// pairing is stranded: the hub believes it approved the phone, the phone believes
/// it is still waiting, and neither will say so again.
const CONFIRM_REPEAT: Duration = Duration::from_millis(500);

/// How often a waiting phone tells the hub it is still there, so the hub's startup
/// grace cannot free a slot that is only waiting for a human to press Allow.
const PENDING_PING: Duration = Duration::from_millis(250);

/// How long a phone goes on believing a hub that has stopped answering. Past this
/// the link is doubtful, and the UI must say so instead of claiming success.
const HUB_SILENT: Duration = Duration::from_secs(2);

/// Read slice inside a wait, so the timers above fire while datagrams are slow.
const BEAT: Duration = Duration::from_millis(100);

/// How often a phone re-grades a link from what it can see, when the peer has said nothing
/// new. Matching the hub's own repeat interval means a grade moves on the PC's news rather
/// than on however fast a UI happened to poll.
const GRADE_EVERY: Duration = Duration::from_millis(500);

/// What the phone learned from one datagram it read.
#[derive(Clone, Debug, PartialEq, Eq)]
enum HubMsg {
    /// Not from the hub, unopenable, replayed, or a kind with nothing to act on.
    Ignored,
    /// The hub granted the session. Reported rather than installed: the caller owns
    /// what a `Ready` means, so it cannot be consumed twice.
    Ready(Ready),
    /// The hub ended this session and said why.
    Ended(EndReason),
    /// The hub refused this pairing.
    Refused(RejectReason),
    /// The hub restated what it sees. Applied here and passed on as nothing, because a
    /// heartbeat is not the message anyone was waiting for.
    Status(Status),
}

impl HubMsg {
    /// Does this end the wait, as opposed to being noise to keep reading past?
    ///
    /// `Status` is deliberately not final: it arrives twice a second for the life of the
    /// session, and the answer a caller is waiting for may be the datagram behind it.
    fn is_final(&self) -> bool {
        matches!(self, HubMsg::Ready(_) | HubMsg::Ended(_) | HubMsg::Refused(_))
    }
}

/// What the phone shows the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SenderState {
    /// Nothing attempted yet.
    Idle,
    /// Hello sent, waiting for the hub's HelloAck.
    Connecting,
    /// Keys derived; this code must match the one on the PC.
    VerifyingSas { sas: String },
    /// Token accepted, waiting for a human or the hub's policy.
    AwaitingHub,
    /// Streaming.
    Live,
    /// Nothing has come from the hub for [`HUB_SILENT`]. The session may well still
    /// be there, so the phone keeps trying rather than declaring a new pairing.
    Reconnecting,
    /// The hub ended this session on purpose and said why.
    Disconnected(EndReason),
    /// The hub refused.
    Rejected(RejectReason),
    /// The link went away (Wi-Fi sleep, hub closed, wrong port).
    Lost,
}

impl Default for SenderState {
    fn default() -> Self {
        SenderState::Idle
    }
}

impl SenderState {
    pub fn as_str(&self) -> &'static str {
        match self {
            SenderState::Idle => "idle",
            SenderState::Connecting => "connecting",
            SenderState::VerifyingSas { .. } => "verifying",
            SenderState::AwaitingHub => "waiting for approval",
            SenderState::Live => "live",
            SenderState::Reconnecting => "reconnecting",
            SenderState::Disconnected(_) => "disconnected",
            SenderState::Rejected(_) => "rejected",
            SenderState::Lost => "lost",
        }
    }
}

/// Phase B item 7: the one word a phone screen prints about this session.
///
/// [`SenderState`] is what the sender is doing; this is what a person is told, and the two
/// part company exactly where the phone's own claim is not something the PC confirms. That
/// gap is the bug this exists to close: a phone showed "Streaming" while the hub had no
/// audio from it at all.
///
/// "searching" is deliberately absent. Searching is discovery asking whether a PC exists;
/// a sender already has one and has nothing to say about the rest of the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiState {
    /// Nothing attempted yet.
    Idle,
    /// Hello sent, waiting for the hub to answer at all.
    Connecting,
    /// Keys derived: the number on this screen has to match the number on the PC.
    ComparingCode,
    /// Proven, waiting on a person or the hub's policy.
    WaitingForApproval,
    /// Paired and answered, but nothing confirms this phone's audio is being played.
    ConnectedQuiet,
    /// The PC says it is hearing this phone right now.
    Streaming,
    /// The session may still exist; the PC cannot be seen.
    Reconnecting,
    /// The PC said no, and why.
    Refused(RejectReason),
    /// The PC ended a session that was running, and why.
    Ended(EndReason),
}

impl UiState {
    pub fn as_str(&self) -> &'static str {
        match self {
            UiState::Idle => "idle",
            UiState::Connecting => "connecting",
            UiState::ComparingCode => "comparing code",
            UiState::WaitingForApproval => "waiting for approval",
            UiState::ConnectedQuiet => "connected",
            UiState::Streaming => "streaming",
            UiState::Reconnecting => "reconnecting",
            UiState::Refused(_) => "refused",
            UiState::Ended(_) => "ended",
        }
    }

    /// Item 7: the pairing code is on screen only while it is the thing a person has to act
    /// on. Once the answer is in, a code still printed is a lie about what is happening.
    pub fn shows_pairing_code(&self) -> bool {
        matches!(self, UiState::ComparingCode | UiState::WaitingForApproval)
    }

    /// Whether this word still claims a session, which is the same question as whether anything
    /// about a link may be printed beside it.
    ///
    /// Item 9's rule, written once. A grade is a reading of a link and the PC's figures are
    /// readings of this phone's audio, so the three words that say there is no session cannot
    /// carry either: `Connecting`, `ComparingCode`, `WaitingForApproval` and the quiet
    /// `ConnectedQuiet` all describe a live session that can be poor, while `Idle`, `Refused` and
    /// `Ended` only remember one. The published grade (`source.rs::graded`), a dead owner's row
    /// (`SourceView::owner_gone`) and the figures on the row (`SourceView::hub_heartbeat`) all
    /// ask this instead of each keeping its own list, which is how two fields on one row used to
    /// disagree about whether a link existed.
    pub fn has_session(&self) -> bool {
        !matches!(self, UiState::Idle | UiState::Refused(_) | UiState::Ended(_))
    }
}

#[derive(Clone, Debug)]
pub struct SenderConfig {
    pub hub: SocketAddr,
    /// Shown in the hub's device list.
    pub name: String,
    /// "android" today; explicit because the hub's UI text depends on it.
    pub platform: String,
    pub bitrate: u32,
    /// Refuse to stream to a hub we cannot authenticate.
    pub require_encryption: bool,
    /// Prefer Opus when the hub supports it (one MTU per packet).
    pub prefer_opus: bool,
    /// How long to wait for the HelloAck.
    pub handshake_timeout: Duration,
    /// How long to wait for `Ready` after the confirm token is sent. A human has
    /// to read the code and press a button, so this is generous.
    pub approval_timeout: Duration,
}

impl SenderConfig {
    pub fn new(hub: SocketAddr, name: impl Into<String>) -> Self {
        Self {
            hub,
            name: name.into(),
            platform: "android".into(),
            bitrate: 96_000,
            require_encryption: true,
            prefer_opus: true,
            handshake_timeout: Duration::from_secs(4),
            approval_timeout: Duration::from_secs(120),
        }
    }
}

/// Everything the phone UI displays about the uplink.
#[derive(Clone, Debug, Default)]
pub struct SenderStats {
    pub state: SenderState,
    pub packets: u64,
    pub bytes: u64,
    pub encode_us: u64,
    pub last_seq: u64,
    pub stream_id: u32,
    pub codec: Option<CodecId>,
    pub hub_fingerprint: String,
    pub since_secs: u64,
    /// Why the session ended, when the hub told us. `Unknown` while it is running.
    pub end_reason: EndReason,
    /// How stale the newest audio the hub answered with was, measured on this phone's own
    /// clock. `0` until a heartbeat echoes one back. It includes the hub's repeat interval,
    /// so it is an upper bound on the trip, not a round trip time.
    pub echo_age_us: u64,
    /// Loss the hub counted on this uplink, in basis points, from its own last heartbeat.
    pub loss_bp: u16,
    /// How much audio the hub is holding for playout, in ms.
    pub depth_ms: u16,
    /// ms since the hub last decoded our audio, as the hub measured it.
    pub audio_age_ms: u32,
    /// How uneven our arrivals looked at the hub, in ms, from its last heartbeat. `None` means
    /// the PC has not measured or is a build that predates the figure, which a screen has to be
    /// able to say, because a zero here is a claim that the link is even.
    pub hub_jitter_ms: Option<u16>,
    /// The heartbeat's revision, so a caller can tell a new statement from a repeat.
    pub hub_rev: u32,
}

impl SenderStats {
    /// Clear the numbers that a running session is what explains. `Sender::forget` calls this when
    /// it drops a session, and the source handle calls it when it finds its task gone, so the two
    /// cannot drift apart: a source nobody is running has to report the same nothing as a source
    /// that stopped, or every reader has to learn the difference for itself.
    pub(crate) fn end_session(&mut self) {
        self.end_reason = EndReason::Unknown;
        self.echo_age_us = 0;
        self.loss_bp = 0;
        self.depth_ms = 0;
        self.audio_age_ms = 0;
        self.hub_jitter_ms = None;
        self.hub_rev = 0;
        self.state = SenderState::Idle;
    }
}

/// A connected (or connecting) source.
pub struct Sender {
    link: UdpLink,
    cfg: SenderConfig,
    session: Option<Session>,
    stream_id: u32,
    encoder: Option<Box<dyn BlockCodec>>,
    /// Per-namespace send counters and the replay guard for what the hub sends.
    /// Both live exactly as long as the session key: a counter that resets under a
    /// live key is a reused nonce.
    send: SendSeq,
    guard: ReplayGuard,
    stats: SenderStats,
    since: Instant,
    /// The playout buffer the hub asked for, carried in `Ready`. `0` until the
    /// handshake lands. The send-ahead in `drive()` and the encoder's FEC both
    /// follow it, so one hub-side switch retunes the whole uplink.
    negotiated_buffer_ms: u32,
    /// When we last proved key possession, for the resend loop.
    last_confirm: Option<Instant>,
    /// When we last sent a liveness ping.
    last_ping: Instant,
    /// Something unauthenticated says this session is doubted, so the next beat may not wait
    /// for the interval. One flag rather than one ping per packet: a hub that has forgotten us
    /// rejects every audio packet, and answering each of those with a ping of our own would
    /// turn its own silence into a flood.
    probe_due: bool,
    /// When the hub last said something only the hub could say. Not the last datagram from its
    /// address: a stranger can send those, and one of them can say "no". Nor the last one it
    /// said twice, because a heartbeat is easy to copy and a copy is not news.
    last_auth: Option<Instant>,
    /// The hub's latest heartbeat, for the screens to show what the PC sees.
    status: Option<Status>,
    /// Our own graded view of this link. The word a screen prints, capped by what the PC
    /// reports about the same stream.
    health: HealthTracker,
    /// When the grade last moved, so polling faster than the peer speaks cannot make the word
    /// flicker.
    last_grade: Option<Instant>,
}

impl Sender {
    pub fn new(link: UdpLink, cfg: SenderConfig) -> Self {
        Self {
            link,
            cfg,
            session: None,
            stream_id: 0,
            encoder: None,
            send: SendSeq::for_source(),
            guard: ReplayGuard::for_phone(),
            stats: SenderStats::default(),
            since: Instant::now(),
            negotiated_buffer_ms: 0,
            last_confirm: None,
            last_ping: Instant::now(),
            probe_due: false,
            last_auth: None,
            status: None,
            health: HealthTracker::default(),
            last_grade: None,
        }
    }

    pub fn config(&self) -> &SenderConfig {
        &self.cfg
    }

    pub fn state(&self) -> SenderState {
        self.stats.state.clone()
    }

    pub fn stats(&self) -> &SenderStats {
        &self.stats
    }

    /// The hub's newest sealed heartbeat, if one has arrived under this session key.
    ///
    /// `SenderStats` keeps copies of the figures inside it for a caller that wants one number, and
    /// this is the same statement whole. What a screen has to be able to ask is whether the PC has
    /// said anything about this stream at all, which four separate zeroes cannot answer: a hub that
    /// has counted no loss and a hub that has never looked both arrive as `0`. Item 9.
    pub fn hub_status(&self) -> Option<Status> {
        self.status
    }

    pub fn hub(&self) -> SocketAddr {
        self.cfg.hub
    }

    pub fn is_live(&self) -> bool {
        matches!(self.stats.state, SenderState::Live)
    }

    /// The hub's requested playout buffer (ms), or the default before the
    /// handshake resolves it. `drive()` sizes its send-ahead from this.
    pub fn buffer_ms(&self) -> u32 {
        if self.negotiated_buffer_ms == 0 {
            bmp_common::DEFAULT_BUFFER_MS
        } else {
            self.negotiated_buffer_ms
        }
    }

    /// The 6 digit code, once keys are derived. Empty before that.
    pub fn sas(&self) -> String {
        self.session
            .as_ref()
            .map(|s| s.sas_display())
            .unwrap_or_default()
    }

    pub fn stream_id(&self) -> u32 {
        self.stream_id
    }

    /// How long it is since anything authentic arrived from the hub, once we have
    /// heard from it at all. A phone that believes it is live but has heard nothing
    /// is the case the UI must not report as success.
    pub fn hub_age(&self) -> Option<Duration> {
        self.last_auth.map(|t| t.elapsed())
    }

    /// The hub's latest heartbeat, once one has arrived. `None` means the PC has said
    /// nothing about this session since the handshake, which is itself the answer.
    pub fn hub_status(&self) -> Option<Status> {
        self.status
    }

    /// The one word this screen may print about the link.
    ///
    /// It is our own grade capped by the PC's grade for the same stream, because the PC is
    /// the end holding the audio: a phone cannot out-claim it. Two different failures can
    /// both land on `Offline` (I cannot see the PC, or the PC cannot hear me), and
    /// [`Sender::ui_state`] is what tells them apart.
    pub fn health(&self) -> Health {
        match self.status.and_then(|s| s.grade()) {
            Some(theirs) => self.health.value().min(theirs),
            None => self.health.value(),
        }
    }

    /// What the phone's UI shows. See [`UiState`] for why this is not [`SenderState`].
    pub fn ui_state(&self) -> UiState {
        match &self.stats.state {
            SenderState::Idle => UiState::Idle,
            SenderState::Connecting => UiState::Connecting,
            SenderState::VerifyingSas { .. } => UiState::ComparingCode,
            SenderState::AwaitingHub => UiState::WaitingForApproval,
            // Streaming is a claim about sound, so it needs the PC's confirmation rather
            // than a `Ready` that only promised a slot. A hub that never promised
            // heartbeats has said nothing about playing us, and "connected" is the honest
            // under-claim.
            SenderState::Live => match &self.status {
                Some(st) if st.approved() && st.audio_recent() => UiState::Streaming,
                _ => UiState::ConnectedQuiet,
            },
            SenderState::Reconnecting | SenderState::Lost => UiState::Reconnecting,
            SenderState::Disconnected(r) => UiState::Ended(*r),
            SenderState::Rejected(r) => UiState::Refused(*r),
        }
    }

    /// Move the link grade one reading on.
    ///
    /// A heartbeat is always worth reading, since it is the peer's own statement and its
    /// repeat interval already paces these samples. A reading taken from silence waits for
    /// [`GRADE_EVERY`], because time passing is not new information about the link.
    fn grade_link(&mut self, from_peer: bool) {
        if !from_peer && self.last_grade.map(|t| t.elapsed() < GRADE_EVERY).unwrap_or(false) {
            return;
        }
        self.last_grade = Some(Instant::now());
        // Numbers the PC reported, or the absence of them. Guessing a fresh stream before
        // the first heartbeat is what put "great" on a link nobody had measured.
        let seen = self.status;
        let sample = LinkSample {
            loss_bp: seen.map(|s| s.loss_bp).unwrap_or(u16::MAX),
            audio_age_ms: seen
                .map(|s| s.audio_age_ms)
                .unwrap_or(AUDIO_AGE_UNMEASURED),
            rtt_ms: None,
            peer_speaking: self
                .last_auth
                .map(|t| t.elapsed() < HUB_SILENT)
                .unwrap_or(false),
        };
        self.health.update(&sample);
    }

    /// Pair, prove key possession, and wait for the hub's `Ready`.
    ///
    /// `stored` is this hub's record in the phone's own trust store: it is what
    /// lets a reconnect skip the SAS prompt, and what makes a hub whose key changed
    /// a visible event rather than a silent re-pair.
    ///
    /// Approval is asynchronous: a hub that requires a button press will not answer
    /// inside `approval_timeout`, and that is reported as `AwaitingHub` rather than
    /// an error; call [`Sender::wait_for_ready`] later.
    pub async fn connect(
        &mut self,
        identity: &Identity,
        device_id: DeviceId,
        stored: Option<&PeerRecord>,
    ) -> BmpResult<SenderState> {
        // A phone on a congested network can be told to stay on PCM (no decoder
        // work at all, larger packets); by default we offer Opus.
        let caps = if self.cfg.prefer_opus {
            crate::CAPABILITIES
        } else {
            crate::CAPABILITIES & !bmp_common::CAP_OPUS
        };
        let (hs, hello) = source_hello(
            identity,
            device_id,
            &self.cfg.name,
            &self.cfg.platform,
            caps,
            &mut rand::thread_rng(),
        );
        self.stats.state = SenderState::Connecting;
        self.link.send(&hello, self.cfg.hub).await?;

        let ack = self
            .await_packet(|h| h.kind == MsgKind::HelloAck as u8, self.cfg.handshake_timeout)
            .await;
        let ack = match ack {
            Ok(p) => p,
            Err(e) => {
                self.stats.state = SenderState::Lost;
                return Err(e);
            }
        };

        let session = match source_finish(hs, &ack, stored) {
            Ok(s) => s,
            Err(e) => {
                self.stats.state = SenderState::Lost;
                return Err(e);
            }
        };
        if self.cfg.require_encryption && !session.supports(bmp_common::CAP_ENCRYPTION) {
            self.stats.state = SenderState::Rejected(RejectReason::VersionMismatch);
            return Err(BmpError::Pairing("hub does not support encryption".into()));
        }
        if !session.supports(CAP_SEQ_NAMESPACE) {
            self.stats.state = SenderState::Rejected(RejectReason::UpdateRequired);
            return Err(BmpError::Pairing(
                "hub does not namespace sequence numbers: update both apps".into(),
            ));
        }
        self.stats.hub_fingerprint = session.fingerprint().to_string();
        let sas = session.sas_display();
        self.stats.state = SenderState::VerifyingSas { sas };
        self.session = Some(session);
        // A new key, so both the counters and the guard start again. So does the link word:
        // the next session's numbers have no relation to the ones that produced this.
        self.send = SendSeq::for_source();
        self.guard = ReplayGuard::for_phone();
        self.health.reset();
        self.last_grade = None;

        // Prove key possession before the hub will accept any audio.
        let token = self.sealed(MsgKind::PairConfirm, self.confirm_body())?;
        let _ = self.link.send(&token, self.cfg.hub).await?;
        self.stats.state = SenderState::AwaitingHub;
        self.last_confirm = Some(Instant::now());
        self.last_ping = Instant::now();

        match self.await_ready(self.cfg.approval_timeout).await {
            Ok(ready) => self.apply_ready(ready),
            Err(BmpError::Timeout) => Ok(self.stats.state.clone()),
            Err(e) => Err(e),
        }
    }

    /// Wait, without re-handshaking, for a `Ready` the hub may send later (the user
    /// finally pressed "allow"). Returns `false` if it is still pending.
    ///
    /// This is also the call that keeps a phone honest about a session it already
    /// has. It reads the socket while waiting and while live, so a kick, a refusal or
    /// a goodbye arrives instead of the phone going on streaming into a slot that
    /// nobody owns any more.
    pub async fn wait_for_ready(&mut self) -> BmpResult<bool> {
        if matches!(self.stats.state, SenderState::Idle) {
            return Ok(false);
        }
        if matches!(self.stats.state, SenderState::AwaitingHub) {
            return match self.await_ready(self.cfg.approval_timeout).await {
                Ok(ready) => {
                    self.apply_ready(ready)?;
                    Ok(true)
                }
                Err(BmpError::Timeout) => Ok(false),
                Err(e) => Err(e),
            };
        }
        // Live, or doubtful: read what the hub has said since we last looked, then
        // answer from the state instead of from a promise nobody kept. A state that
        // has already been refused or ended has nothing left to wait for.
        if matches!(self.stats.state, SenderState::Live | SenderState::Reconnecting) {
            self.pump(self.cfg.approval_timeout.min(HUB_SILENT)).await;
        }
        Ok(self.is_live())
    }

    /// Read and act on everything the hub has sent, waiting up to `budget` for the
    /// last datagram, and return the state the phone is now in.
    ///
    /// Cheap when nothing arrived: whatever is already in the socket buffer is read
    /// without waiting, because a kick has been waiting for us rather than the other
    /// way round. `budget` zero means exactly that.
    pub async fn pump(&mut self, budget: Duration) -> SenderState {
        let mut buf = vec![0u8; codec::MAX_DATAGRAM_BYTES + 64];
        let mut out = HubMsg::Ignored;
        loop {
            // Own statement, so no borrow of the link is held while the state moves.
            let got = self.link.socket().try_recv_from(&mut buf);
            match got {
                Ok((n, from)) => {
                    let hit = self.apply_datagram(&buf[..n], from);
                    out = self.settle(out, hit);
                }
                // WouldBlock: the buffer is empty. A real error is no better, since
                // there is nothing to read and the next beat reports the state.
                Err(_) => break,
            }
        }
        let until = Instant::now() + budget;
        loop {
            if out.is_final() {
                break;
            }
            // The beat runs before the deadline check, so a zero budget still sends
            // whatever is due: draining and being seen alive are one tick's work.
            if self.beat().await.is_err() {
                break;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let got = self
                .link
                .recv_timeout(&mut buf, left.min(BEAT))
                .await
                .unwrap_or(None);
            if let Some((n, from)) = got {
                let hit = self.apply_datagram(&buf[..n], from);
                out = self.settle(out, hit);
            }
        }
        self.note_silence();
        self.grade_link(false);
        self.stats.state.clone()
    }

    /// Fold one inbound result into what `pump` already reported, installing a
    /// `Ready` because `pump` has no caller waiting for it.
    fn settle(&mut self, seen: HubMsg, hit: HubMsg) -> HubMsg {
        if seen.is_final() {
            return seen;
        }
        match hit {
            HubMsg::Ready(ready) => match self.apply_ready(ready.clone()) {
                Ok(_) => HubMsg::Ready(ready),
                Err(e) => {
                    log::warn!("bmp source: a ready that cannot be used: {e}");
                    HubMsg::Ignored
                }
            },
            HubMsg::Status(st) => {
                self.apply_status(st);
                seen
            }
            other => other,
        }
    }

    /// Believe the hub about our own session.
    ///
    /// A heartbeat is sealed under the session key, so unlike a plaintext `Reject` it is a
    /// verdict rather than a rumour. What the PC says about whether it is playing us is the
    /// only thing this screen is allowed to report as streaming.
    fn apply_status(&mut self, st: Status) {
        self.status = Some(st);
        self.stats.hub_rev = st.rev;
        self.stats.loss_bp = st.loss_bp;
        self.stats.depth_ms = st.depth_ms;
        self.stats.audio_age_ms = st.audio_age_ms;
        self.stats.hub_jitter_ms = st.jitter();
        if st.echo_us > 0 {
            // Both stamps come from this one clock, so the difference needs no trust in the
            // hub's time. A wall-clock step can only make it nonsense in one direction, so
            // the ceiling keeps a bad sample off the screen rather than hiding one.
            self.stats.echo_age_us = now_us().saturating_sub(st.echo_us).min(60_000_000);
        }
        let state = self.stats.state.clone();
        match (state, st.approved()) {
            // The hub is answering, so whatever we inferred from the silence was wrong.
            (SenderState::Reconnecting | SenderState::Lost, true) => {
                log::info!("bmp source: the hub is answering again");
                self.stats.state = SenderState::Live;
            }
            // The same correction for a pairing that was only waiting when the link dropped.
            // Without this arm the silence ladder would be a trap: the phone demotes itself
            // at 2 s and the one route back out demands approval, so a PC that comes back has
            // to be paired a second time for a dropout nobody caused.
            (SenderState::Reconnecting | SenderState::Lost, false) => {
                log::info!("bmp source: the hub is answering again, still waiting on a person");
                self.stats.state = SenderState::AwaitingHub;
            }
            // It says it is not playing us, so we may not keep claiming that it is. Not
            // `Live` from a heartbeat either: only a `Ready` carries the stream id and the
            // codec the encoder needs, and the repeat confirm brings that back.
            (SenderState::Live, false) => {
                log::warn!("bmp source: the hub says it is not playing us");
                self.stats.state = SenderState::AwaitingHub;
            }
            _ => {}
        }
        self.grade_link(true);
    }

    /// Stop claiming a stream the hub has stopped confirming, and stop claiming a wait
    /// for a hub that is not there to approve anything.
    ///
    /// Only a hub that *promised* heartbeats can be missed when it goes quiet. A PC that
    /// never promised any says nothing at all while a session runs, and calling that a
    /// dropout would make this phone wrong about the one thing it claims to measure.
    /// Recovery is the caller's move, because re-handshaking needs the identity, which a
    /// [`Sender`] deliberately does not own.
    fn note_silence(&mut self) {
        let promises_status = self
            .session
            .as_ref()
            .map(|s| s.supports(CAP_STATUS))
            .unwrap_or(false);
        if !promises_status {
            return;
        }
        let age = match self.last_auth {
            Some(t) => t.elapsed(),
            None => return,
        };
        if age < HUB_SILENT {
            return;
        }
        // A waiting phone needs the ladder just as much as a live one, and has no other way
        // out of it: nothing else ends a wait. `connect` hands back the state it timed out
        // on and `wait_for_ready` reports `false`, so a PC that was closed or rebooted while
        // a person was deciding used to leave this phone printing "waiting for approval"
        // with a pairing code for a machine that no longer exists. The promise check above
        // is what makes the silence evidence rather than an absence of news.
        let claim = match self.stats.state {
            SenderState::Live => "a stream",
            SenderState::AwaitingHub => "a wait someone is about to answer",
            _ => return,
        };
        log::info!("bmp source: nothing from the hub for {age:?}; not claiming {claim}");
        self.stats.state = SenderState::Reconnecting;
    }

    /// Send whatever is due: the repeat pairing proof that recovers a lost `Ready`,
    /// and the ping that keeps a waiting slot from being timed out.
    ///
    /// Awaiting an answer is precisely when a lost control datagram matters, so
    /// neither is allowed to fail quietly.
    async fn beat(&mut self) -> BmpResult<()> {
        // Nothing to say once the hub has refused us or released us: only a link that
        // is live, doubtful, or waiting on a human is worth reminding.
        if !matches!(
            self.stats.state,
            SenderState::AwaitingHub | SenderState::Live | SenderState::Reconnecting
        ) {
            return Ok(());
        }
        let awaiting = matches!(self.stats.state, SenderState::AwaitingHub);
        if awaiting
            && self
                .last_confirm
                .map(|t| t.elapsed() >= CONFIRM_REPEAT)
                .unwrap_or(true)
        {
            let token = self.sealed(MsgKind::PairConfirm, self.confirm_body())?;
            let _ = self.link.send(&token, self.cfg.hub).await;
            self.last_confirm = Some(Instant::now());
        }
        let due = if awaiting { PENDING_PING } else { Duration::from_secs(1) };
        if self.probe_due || self.last_ping.elapsed() >= due {
            let ping = self.sealed(MsgKind::Keepalive, Vec::new())?;
            let _ = self.link.send(&ping, self.cfg.hub).await;
            self.last_ping = Instant::now();
            self.probe_due = false;
        }
        Ok(())
    }

    /// Act on one inbound datagram. Only the configured hub's address is believed,
    /// and only a datagram that opens under the session key is trusted.
    fn apply_datagram(&mut self, bytes: &[u8], from: SocketAddr) -> HubMsg {
        if from != self.cfg.hub {
            return HubMsg::Ignored; // someone else's traffic, or a spoofed source address
        }
        let Ok(h) = decode_header(bytes) else {
            return HubMsg::Ignored;
        };
        let Ok(kind) = MsgKind::from_u8(h.kind) else {
            return HubMsg::Ignored;
        };
        if kind == MsgKind::Reject {
            // Plaintext: anyone on the LAN can send this, so it is evidence and not a verdict once
            // a session exists. A phone still waiting for a person has nothing better to act on, so
            // it ends the wait; a phone that still holds the session key asks the hub what it means
            // and keeps its claim, because the hub it is really talking to would seal a `Goodbye`.
            let reason = read_reject(bytes).unwrap_or(RejectReason::NotPaired);
            // And a phone that already holds the hub's sealed answer cannot have it argued
            // with. The farewell it was given outranks a byte anyone on the network could
            // send, which is the same rule the `Goodbye` branch applies to a refusal that
            // arrives after it. Only a new handshake may change the screen from here, and
            // that begins by moving the state out of `Disconnected`.
            if matches!(
                self.stats.state,
                SenderState::Disconnected(_) | SenderState::Rejected(_)
            ) {
                log::warn!(
                    "bmp source: an unauthenticated reject arrived while {}",
                    self.stats.state.as_str()
                );
                return HubMsg::Ignored;
            }
            if matches!(
                self.stats.state,
                SenderState::Live | SenderState::Reconnecting
            ) {
                // Doubt is not a thing to do nothing about. Ask the hub now rather than at the
                // next scheduled ping, because the honest reading of this byte is that the hub
                // no longer knows this slot: if that is true, the reply is more rejects and no
                // sealed news, and asking early is how the phone finds out sooner. Asking is all
                // it is. The claim does not move, since a hub that means this seals a `Goodbye`.
                // `Reconnecting` belongs here with `Live` rather than with the states that end as
                // refused: this phone got there by doubting its own link, it still holds the key,
                // and one sealed heartbeat is enough to put the claim back. A rumour must not be
                // allowed to convert a dropout into a pairing refusal nobody attempted.
                log::warn!(
                    "bmp source: an unauthenticated reject arrived while {}, asking the hub",
                    self.stats.state.as_str()
                );
                self.probe_due = true;
                return HubMsg::Ignored;
            }
            self.stats.state = SenderState::Rejected(reason);
            return HubMsg::Refused(reason);
        }
        // The receive is its own statement so that no borrow of `self` is live while
        // the replay guard below is consulted.
        let opened = match self.session.as_ref() {
            Some(s) => s.open(bytes),
            None => return HubMsg::Ignored,
        };
        let Ok((hdr, payload)) = opened else {
            return HubMsg::Ignored;
        };
        // And the kind inside is the real one, because the seal covers the header.
        let Ok(inner) = MsgKind::from_u8(hdr.kind) else {
            return HubMsg::Ignored;
        };
        // Only now that it opened is it worth asking whether it is new.
        if !self.guard.check(hdr.seq, inner).is_accept() {
            log::debug!("bmp source: dropping a stale sealed {inner:?}");
            return HubMsg::Ignored;
        }
        // Sealed *and* new. That is the only proof this end has that the PC is still the PC, and
        // so the only thing the silence ladder may measure. A plaintext `Reject` from the same
        // address proves nothing of the kind, and a hub which has forgotten this slot does not go
        // quiet, it refuses every audio packet: counting those as news let a phone claim a stream
        // forever while being turned away on every send. Being new is the other half of the same
        // sentence, since the hub seals a heartbeat every 500 ms for the life of a session, so
        // anyone watching the wire holds genuine sealed traffic and needs no key to hand one back.
        // 1de325d is what counting an echo twice does, and the answer is the symptom this field
        // exists to catch. A sealed kind this build cannot name no longer counts either, which
        // costs nothing: a hub that is alive seals a `Status` twice a second whatever else it says.
        self.last_auth = Some(Instant::now());
        match inner {
            MsgKind::Ready => match Ready::read(&mut Reader::new(&payload)) {
                Ok(r) => HubMsg::Ready(r),
                Err(e) => {
                    log::debug!("bmp source: unusable ready: {e}");
                    HubMsg::Ignored
                }
            },
            MsgKind::Goodbye => {
                let reason = payload
                    .first()
                    .copied()
                    .map(EndReason::from_u8)
                    .unwrap_or_default();
                // A refusal we already acted on is not reinterpreted by the goodbye
                // that follows it: the first answer is the one the user sees.
                if !matches!(self.stats.state, SenderState::Rejected(_)) {
                    self.stats.end_reason = reason;
                    self.stats.state = SenderState::Disconnected(reason);
                }
                log::info!(
                    "bmp source: the hub ended this session ({})",
                    reason.as_str()
                );
                HubMsg::Ended(reason)
            }
            // What the PC sees, sealed. The only thing that can correct this phone's idea
            // of its own session, so it is applied here rather than reported upward.
            MsgKind::Status => match Status::read(&mut Reader::new(&payload)) {
                Ok(st) => HubMsg::Status(st),
                Err(e) => {
                    log::warn!("bmp source: unusable status: {e}");
                    HubMsg::Ignored
                }
            },
            // Proof that the hub is there and still knows us: the timestamp above is
            // the whole response.
            MsgKind::Keepalive | MsgKind::Stats | MsgKind::HelloAck => HubMsg::Ignored,
            other => {
                log::debug!("bmp source: unexpected sealed {other:?}");
                HubMsg::Ignored
            }
        }
    }

    fn confirm_body(&self) -> Vec<u8> {
        let token = self
            .session
            .as_ref()
            .map(|s| s.confirm_token())
            .unwrap_or([0u8; 16]);
        let mut w = Writer::new();
        w.raw(&token);
        w.finish()
    }

    fn apply_ready(&mut self, ready: Ready) -> BmpResult<SenderState> {
        // A hub that asks for a format we cannot produce is a configuration bug, not
        // something to silently resample around on the phone.
        if ready.sample_rate != STANDARD_SAMPLE_RATE || ready.channels != STANDARD_CHANNELS {
            return Err(BmpError::FormatMismatch {
                expected: format!("{STANDARD_SAMPLE_RATE} Hz / {STANDARD_CHANNELS} ch"),
                got: format!("{} Hz / {} ch", ready.sample_rate, ready.channels),
            });
        }
        let codec = CodecId::from_u8(ready.codec)?;
        let mut encoder = codec::build(codec, ready.max_bitrate.min(self.cfg.bitrate))?;
        self.negotiated_buffer_ms = ready.buffer_ms;
        // A hub that asked for a sub-default buffer is chasing latency: drop the
        // encoder's in-band FEC so a loss is concealed now, not recovered a packet
        // later.
        encoder.set_low_latency(ready.buffer_ms < bmp_common::DEFAULT_BUFFER_MS);
        self.encoder = Some(encoder);
        self.stream_id = ready.stream_id;
        self.stats.stream_id = ready.stream_id;
        self.stats.codec = Some(codec);
        self.stats.state = SenderState::Live;
        self.since = Instant::now();
        log::info!(
            "bmp source: live to {} ({codec:?}, stream {})",
            self.cfg.hub,
            ready.stream_id
        );
        Ok(self.stats.state.clone())
    }

    /// Encode and send one canonical block. Returns the datagram size.
    pub async fn send_pcm(&mut self, pcm: &[f32]) -> BmpResult<usize> {
        if !self.is_live() {
            return Err(BmpError::Protocol("not streaming"));
        }
        let (seq, packet) = self.build_audio_datagram(pcm)?;
        let n = self.link.send(&packet, self.cfg.hub).await?;
        self.stats.packets += 1;
        self.stats.bytes += n as u64;
        self.stats.last_seq = seq_counter(seq);
        Ok(n)
    }

    /// Encode and seal one audio datagram, taking one number from the audio
    /// namespace. Every seal consumes a number: a number reused under the same
    /// key is a reused GCM nonce.
    fn build_audio_datagram(&mut self, pcm: &[f32]) -> BmpResult<(u64, Vec<u8>)> {
        let started = Instant::now();
        let encoder = self
            .encoder
            .as_mut()
            .ok_or(BmpError::Protocol("no encoder"))?;
        let payload = encoder.encode(pcm)?;
        let encode_us = started.elapsed().as_micros() as u64;
        self.stats.encode_us += encode_us;
        let seq = self.send.next_audio();

        let session = self
            .session
            .as_ref()
            .ok_or(BmpError::Protocol("no session"))?;
        let mut header = bmp_common::Header::new(MsgKind::Audio, self.stream_id);
        header.seq = seq;
        header.ts_us = now_us();
        header.set_codec(encoder.id());
        let packet = session.seal(header, &payload)?;
        if packet.len() > codec::MAX_DATAGRAM_BYTES {
            return Err(BmpError::Codec(format!(
                "{} byte datagram exceeds the {} byte ceiling",
                packet.len(),
                codec::MAX_DATAGRAM_BYTES
            )));
        }
        Ok((seq, packet))
    }

    /// Build one sealed audio datagram without sending it.
    ///
    /// This is what the wire-format tests inspect. It consumes a number from the
    /// audio namespace exactly like `send_pcm`, so never call it on a live stream.
    /// `pub` only because the integration tests are a separate crate.
    #[doc(hidden)]
    pub fn audio_datagram(&mut self, pcm: &[f32]) -> BmpResult<Vec<u8>> {
        Ok(self.build_audio_datagram(pcm)?.1)
    }

    /// Send several blocks, as produced by one capture callback.
    pub async fn send_all(&mut self, blocks: &[Vec<f32>]) -> BmpResult<usize> {
        let mut total = 0;
        for b in blocks {
            total += self.send_pcm(b).await?;
        }
        Ok(total)
    }

    /// Report capture health to the hub (battery, drops, encode time).
    pub async fn send_stats(&mut self, sent: u64, capture_drops: u64, battery_bp: u16) -> BmpResult<()> {
        let s = Stats {
            sent,
            encode_us: self.stats.encode_us,
            capture_drops,
            battery_bp,
        };
        let mut w = Writer::new();
        s.write(&mut w);
        let body = w.finish();
        let p = self.sealed(MsgKind::Stats, body)?;
        let _ = self.link.send(&p, self.cfg.hub).await?;
        Ok(())
    }

    /// Liveness ping. If the hub has forgotten us it answers with `Reject`, which is
    /// exactly what the reconnect logic needs to know.
    pub async fn keepalive(&mut self) -> BmpResult<()> {
        let p = self.sealed(MsgKind::Keepalive, Vec::new())?;
        let _ = self.link.send(&p, self.cfg.hub).await?;
        Ok(())
    }

    /// Tell the hub to release our slot, then forget the session.
    pub async fn disconnect(&mut self) -> BmpResult<()> {
        if self.session.is_some() {
            if let Ok(p) = self.sealed(MsgKind::Goodbye, Vec::new()) {
                let _ = self.link.send(&p, self.cfg.hub).await;
            }
        }
        self.forget();
        Ok(())
    }

    /// Drop local session state without touching the network (the hub timed us out,
    /// or the user switched hubs).
    pub fn forget(&mut self) {
        self.session = None;
        self.encoder = None;
        self.stream_id = 0;
        self.send = SendSeq::for_source();
        self.guard = ReplayGuard::for_phone();
        self.last_confirm = None;
        self.last_auth = None;
        self.probe_due = false;
        self.status = None;
        self.health.reset();
        self.last_grade = None;
        self.stats.end_session();
    }

    /// Bytes one datagram will carry for the negotiated codec, for the bandwidth
    /// readout and to check the MTU assumption on a new network.
    pub fn datagram_bytes(&self) -> usize {
        match self.encoder.as_ref().map(|e| e.packet_bytes()) {
            Some(n) => HEADER_LEN + n,
            None => 0,
        }
    }

    fn sealed(&mut self, kind: MsgKind, body: Vec<u8>) -> BmpResult<Vec<u8>> {
        let seq = self.send.next_control();
        let session = self
            .session
            .as_ref()
            .ok_or(BmpError::Protocol("no session"))?;
        seal_control(session, kind, self.stream_id, seq, &body)
    }

    /// Wait for one datagram from the hub whose header passes `want`.
    ///
    /// A `Reject` is turned into an error here rather than returned as a packet:
    /// there is no session to authenticate it with, but every call site treats it
    /// as terminal, and ignoring it would hang the UI.
    // `&mut self`, not `&self`: the future this returns is `Send` only if the
    // captured sender is, and `Sender` owns a `Box<dyn BlockCodec>` which makes it
    // `Send` but not `Sync`. Taking `&mut` keeps `Sender::connect` spawnable from
    // the Flutter bridge.
    async fn await_packet(
        &mut self,
        want: impl Fn(&bmp_common::Header) -> bool,
        timeout: Duration,
    ) -> BmpResult<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        let mut buf = vec![0u8; codec::MAX_DATAGRAM_BYTES + 64];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(BmpError::Timeout);
            }
            match self.link.recv_timeout(&mut buf, left).await? {
                Some((n, from)) => {
                    if from != self.cfg.hub {
                        continue; // someone else's traffic, or a spoofed source address
                    }
                    let bytes = buf[..n].to_vec();
                    let Ok(h) = decode_header(&bytes) else {
                        continue;
                    };
                    if h.kind == MsgKind::Reject as u8 {
                        return Err(rejected(&bytes));
                    }
                    if want(&h) {
                        return Ok(bytes);
                    }
                }
                None => return Err(BmpError::Timeout),
            }
        }
    }

    /// Wait for the sealed `Ready`, repeating the confirm and pinging while we wait.
    ///
    /// Both ends have to cope with a lost control datagram. The phone cannot know
    /// whether the hub is showing its code, waiting for a button, or never heard the
    /// confirm at all, so it keeps asking; the hub answers a repeat confirm with a
    /// fresh `Ready`. A `Ready` we cannot open is not ours, so it is ignored rather
    /// than treated as a failure.
    async fn await_ready(&mut self, timeout: Duration) -> BmpResult<Ready> {
        if self.session.is_none() {
            return Err(BmpError::Protocol("no session"));
        }
        let deadline = Instant::now() + timeout;
        let mut buf = vec![0u8; codec::MAX_DATAGRAM_BYTES + 64];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(BmpError::Timeout);
            }
            // Read in short slices: one long receive would sit in the kernel until the
            // deadline and neither timer below would ever fire.
            self.beat().await?;
            let got = self.link.recv_timeout(&mut buf, left.min(BEAT)).await?;
            let Some((n, from)) = got else {
                continue;
            };
            match self.apply_datagram(&buf[..n], from) {
                HubMsg::Ready(ready) => return Ok(ready),
                HubMsg::Refused(reason) => {
                    return Err(BmpError::Pairing(format!("hub refused: {}", reason.as_str())))
                }
                HubMsg::Ended(reason) => {
                    return Err(BmpError::Pairing(format!(
                        "hub ended the pairing: {}",
                        reason.as_str()
                    )))
                }
                HubMsg::Status(st) => {
                    // Believed, and still not the answer this wait is for: a heartbeat
                    // cannot start a stream, only a `Ready` can, so the read continues.
                    self.apply_status(st);
                    continue;
                }
                HubMsg::Ignored => continue,
            }
        }
    }
}

/// Turn a `Reject` payload into the error the UI shows.
fn rejected(packet: &[u8]) -> BmpError {
    let r = read_reject(packet).unwrap_or(RejectReason::NotPaired);
    BmpError::Pairing(format!("hub refused: {}", r.as_str()))
}

fn now_us() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

/// The samples one capture callback delivers, cut into canonical blocks.
pub fn into_blocks(mut pcm: Vec<f32>) -> Vec<Vec<f32>> {
    let n = FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
    let mut out = Vec::with_capacity(pcm.len() / n + 1);
    while pcm.len() >= n {
        out.push(pcm.drain(..n).collect());
    }
    if !pcm.is_empty() {
        // A ragged tail is padded rather than dropped: dropping it would change the
        // pitch of whatever is playing by removing samples.
        let mut last = pcm;
        last.resize(n, 0.0);
        out.push(last);
    }
    out
}

/// Read the Hello out of a hub's HelloAck, for callers that want the name and
/// fingerprint before the keys are derived.
pub fn peer_hello(packet: &[u8]) -> BmpResult<Hello> {
    crate::pairing::read_hello(packet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_cut_at_480_frames_and_padded_not_dropped() {
        let n = FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
        let blocks = into_blocks(vec![0.25f32; n * 2 + 40]);
        assert_eq!(blocks.len(), 3);
        assert!(blocks.iter().all(|b| b.len() == n));
        // nothing lost: the tail survives as padded samples
        assert_eq!(blocks[2][..40], vec![0.25f32; 40][..]);
        assert_eq!(blocks[2][40..], vec![0.0f32; n - 40][..]);
    }

    #[test]
    fn exact_multiple_produces_no_padding_block() {
        let n = FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
        assert_eq!(into_blocks(vec![0.0f32; n * 3]).len(), 3);
        assert_eq!(into_blocks(vec![0.0f32; n - 1]).len(), 1);
        assert_eq!(into_blocks(Vec::new()).len(), 0);
    }

    #[test]
    fn state_names_are_ui_ready() {
        assert_eq!(SenderState::Idle.as_str(), "idle");
        assert_eq!(
            SenderState::VerifyingSas { sas: "123456".into() }.as_str(),
            "verifying"
        );
        assert_eq!(SenderState::Rejected(RejectReason::Busy).as_str(), "rejected");
        // The two states that replaced "it still says live" both have to be sayable.
        assert_eq!(SenderState::Reconnecting.as_str(), "reconnecting");
        assert_eq!(
            SenderState::Disconnected(EndReason::Kicked).as_str(),
            "disconnected"
        );
        assert_eq!(EndReason::Kicked.as_str(), "the PC disconnected this device");
        // Every state must have a distinct name, or the UI cannot tell them apart.
        let names: Vec<&str> = [
            SenderState::Idle,
            SenderState::Connecting,
            SenderState::VerifyingSas { sas: String::new() },
            SenderState::AwaitingHub,
            SenderState::Live,
            SenderState::Reconnecting,
            SenderState::Disconnected(EndReason::Unknown),
            SenderState::Rejected(RejectReason::Busy),
            SenderState::Lost,
        ]
        .iter()
        .map(|s| s.as_str())
        .collect();
        let unique: std::collections::HashSet<&str> = names.iter().copied().collect();
        assert_eq!(unique.len(), names.len(), "state names collide: {names:?}");
    }

    #[test]
    fn ui_words_are_distinct_and_the_code_only_shows_while_it_must_be_checked() {
        // Screens print these verbatim, so two cases sharing a word would collapse the
        // distinction the enum exists to make.
        let all = [
            UiState::Idle,
            UiState::Connecting,
            UiState::ComparingCode,
            UiState::WaitingForApproval,
            UiState::ConnectedQuiet,
            UiState::Streaming,
            UiState::Reconnecting,
            UiState::Refused(RejectReason::Busy),
            UiState::Ended(EndReason::Kicked),
        ];
        let words: Vec<&str> = all.iter().map(|s| s.as_str()).collect();
        let unique: std::collections::HashSet<&str> = words.iter().copied().collect();
        assert_eq!(unique.len(), all.len(), "ui words collide: {words:?}");

        assert!(UiState::ComparingCode.shows_pairing_code());
        assert!(UiState::WaitingForApproval.shows_pairing_code());
        assert!(!UiState::Streaming.shows_pairing_code());
        assert!(!UiState::ConnectedQuiet.shows_pairing_code());
        assert!(!UiState::Reconnecting.shows_pairing_code());
        // A refusal is an answer: the code is no longer the thing to act on.
        assert!(!UiState::Refused(RejectReason::Busy).shows_pairing_code());
        assert!(!UiState::Ended(EndReason::Kicked).shows_pairing_code());
    }
}
