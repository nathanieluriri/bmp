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
    decode_header, seq_counter, BmpError, BmpResult, CodecId, DeviceId, Hello, Identity, MsgKind,
    PeerRecord, Reader, Ready, RejectReason, ReplayGuard, SendSeq, Session, Stats, Writer,
    CAP_SEQ_NAMESPACE, FRAMES_PER_PACKET, HEADER_LEN, STANDARD_CHANNELS, STANDARD_SAMPLE_RATE,
};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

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
            SenderState::Rejected(_) => "rejected",
            SenderState::Lost => "lost",
        }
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

    /// Pair, prove key possession, and wait for the hub's `Ready`.
    ///
    /// `stored` is this hub's record in the phone's own trust store: it is what
    /// lets a reconnect skip the SAS prompt, and what makes a hub whose key changed
    /// a visible event rather than a silent re-pair.
    ///
    /// Approval is asynchronous: a hub that requires a button press will not answer
    /// inside `approval_timeout`, and that is reported as `AwaitingHub` rather than
    /// an error — call [`Sender::wait_for_ready`] later.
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
        // A new key, so both the counters and the guard start again.
        self.send = SendSeq::for_source();
        self.guard = ReplayGuard::for_phone();

        // Prove key possession before the hub will accept any audio.
        let token = self.sealed(MsgKind::PairConfirm, self.confirm_body())?;
        let _ = self.link.send(&token, self.cfg.hub).await?;
        self.stats.state = SenderState::AwaitingHub;

        match self.await_ready(self.cfg.approval_timeout).await {
            Ok(ready) => self.apply_ready(ready),
            Err(BmpError::Timeout) => Ok(self.stats.state.clone()),
            Err(e) => Err(e),
        }
    }

    /// Wait, without re-handshaking, for a `Ready` the hub may send later (the user
    /// finally pressed "allow"). Returns `false` if it is still pending.
    pub async fn wait_for_ready(&mut self) -> BmpResult<bool> {
        if !matches!(self.stats.state, SenderState::AwaitingHub) {
            return Ok(self.is_live());
        }
        match self.await_ready(self.cfg.approval_timeout).await {
            Ok(r) => {
                self.apply_ready(r)?;
                Ok(true)
            }
            Err(BmpError::Timeout) => Ok(false),
            Err(e) => Err(e),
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
        self.stats.state = SenderState::Idle;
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

    /// Wait for the sealed `Ready`. A `Ready` we cannot open is not ours: ignore it
    /// rather than treating a stranger's session as a failure.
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
            // The receive is its own statement so that no borrow of `self` is live
            // while the replay guard below is consulted.
            let got = self.link.recv_timeout(&mut buf, left).await?;
            let Some((n, from)) = got else {
                return Err(BmpError::Timeout);
            };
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
            if h.kind != MsgKind::Ready as u8 {
                continue;
            }
            let opened = match self.session.as_ref() {
                Some(s) => s.open(&bytes),
                None => return Err(BmpError::Protocol("no session")),
            };
            let Ok((hdr, payload)) = opened else {
                log::debug!("bmp source: unusable ready");
                continue;
            };
            if hdr.kind != MsgKind::Ready as u8 {
                continue;
            }
            // Only now that it opened is it worth asking whether it is new.
            let verdict = self.guard.check(hdr.seq, MsgKind::Ready);
            if !verdict.is_accept() {
                log::debug!(
                    "bmp source: dropping a {verdict:?} ready (seq {:#018x})",
                    hdr.seq
                );
                continue;
            }
            match Ready::read(&mut Reader::new(&payload)) {
                Ok(r) => return Ok(r),
                Err(e) => {
                    log::debug!("bmp source: unusable ready: {e}");
                    continue;
                }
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
    }
}
