//! BMP datagram framing.
//!
//! Every datagram is one header plus an optional payload:
//!
//! ```text
//! 0   2       3       4       6        10       14        22        30      32  34
//! +---+-------+-------+-------+--------+--------+---------+---------+-------+---+--+
//! |magic|ver|kind|flags|session|stream |  seq  | ts_us   |pay_len |crc  |payload|
//! +---+-------+-------+-------+--------+--------+---------+-------+---+--+--------+
//! ```
//!
//! Integers are big-endian (network order). `crc` covers the first 32 header
//! bytes so a corrupted sequence number is detected *before* an expensive AEAD
//! attempt, and so late/duplicate detection stays trustworthy.

use crate::constants::{MAGIC, PROTOCOL_VERSION, SOURCE_STALE_MS};
use crate::error::{BmpError, BmpResult};
use crate::health::Health;
use serde::{Deserialize, Serialize};

pub const HEADER_LEN: usize = 34;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum MsgKind {
    Hello = 1,
    HelloAck = 2,
    PairConfirm = 3,
    Ready = 4,
    Audio = 5,
    Stats = 6,
    Keepalive = 7,
    Goodbye = 8,
    Reject = 9,
    Status = 10,
}

impl MsgKind {
    pub fn from_u8(v: u8) -> BmpResult<Self> {
        Ok(match v {
            1 => MsgKind::Hello,
            2 => MsgKind::HelloAck,
            3 => MsgKind::PairConfirm,
            4 => MsgKind::Ready,
            5 => MsgKind::Audio,
            6 => MsgKind::Stats,
            7 => MsgKind::Keepalive,
            8 => MsgKind::Goodbye,
            9 => MsgKind::Reject,
            10 => MsgKind::Status,
            _ => return Err(BmpError::Protocol("unknown message kind")),
        })
    }

    /// Control messages are reliably delivered session state; `Audio` is the
    /// real-time payload that may be dropped under congestion.
    pub fn is_control(self) -> bool {
        !matches!(self, MsgKind::Audio)
    }
}

/// Codec carried in the payload. `None` means the payload is raw canonical PCM.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum CodecId {
    PcmF32 = 0,
    PcmS16 = 1,
    Opus = 2,
}

impl CodecId {
    pub fn from_u8(v: u8) -> BmpResult<Self> {
        Ok(match v {
            0 => CodecId::PcmF32,
            1 => CodecId::PcmS16,
            2 => CodecId::Opus,
            _ => return Err(BmpError::Protocol("unknown codec id")),
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CodecId::PcmF32 => "pcm-f32",
            CodecId::PcmS16 => "pcm-s16",
            CodecId::Opus => "opus",
        }
    }
}

pub const FLAG_ENCRYPTED: u16 = 1 << 4;
pub const FLAG_MARKER: u16 = 1 << 5;
pub const FLAG_STREAM_END: u16 = 1 << 6;
pub const FLAG_CODEC_MASK: u16 = 0x0F;

/// Bit 63 of the header sequence number. Set means the datagram travelled from
/// the PC (hub) to the phone (source); clear means phone to PC.
///
/// The sequence number is the AES-GCM nonce, so a session must never seal two
/// different plaintexts under one value. Namespacing the counter is what makes
/// that impossible by construction instead of by discipline: the phone's audio
/// counter, the phone's control counter, the hub's audio counter and the hub's
/// control counter are four independent numbers and can never collide.
pub const SEQ_DIR_BIT: u64 = 1 << 63;

/// Bit 62 of the header sequence number. Set means the datagram is a control
/// message, i.e. anything that is not [`MsgKind::Audio`].
pub const SEQ_CLASS_BIT: u64 = 1 << 62;

/// The counter proper: the low 62 bits of the sequence number.
pub const SEQ_COUNTER_MASK: u64 = (1u64 << 62) - 1;

/// `{phone,pc} x {audio,control}`.
pub const SEQ_NAMESPACES: usize = 4;

/// Which of the four namespaces a sequence number belongs to.
///
/// `0` phone to PC audio, `1` phone to PC control, `2` PC to phone audio,
/// `3` PC to phone control.
pub fn seq_namespace(seq: u64) -> usize {
    ((((seq & SEQ_DIR_BIT) != 0) as usize) << 1) | (((seq & SEQ_CLASS_BIT) != 0) as usize)
}

/// The per-namespace counter inside a sequence number, with both namespace bits
/// stripped. This is what a reorder buffer must order on.
pub fn seq_counter(seq: u64) -> u64 {
    seq & SEQ_COUNTER_MASK
}

/// Does the control bit agree with the message kind? A header whose class bit
/// lies about its own kind is a bug or a forgery.
pub fn seq_class_matches(seq: u64, kind: MsgKind) -> bool {
    ((seq & SEQ_CLASS_BIT) != 0) == kind.is_control()
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub kind: u8,
    pub flags: u16,
    pub session: u32,
    pub stream: u32,
    pub seq: u64,
    pub ts_us: u64,
    pub payload_len: u16,
}

impl Header {
    pub fn new(kind: MsgKind, stream: u32) -> Self {
        Self {
            kind: kind as u8,
            flags: 0,
            session: 0,
            stream,
            seq: 0,
            ts_us: 0,
            payload_len: 0,
        }
    }

    pub fn codec(&self) -> BmpResult<CodecId> {
        CodecId::from_u8((self.flags & FLAG_CODEC_MASK) as u8)
    }

    pub fn set_codec(&mut self, codec: CodecId) {
        self.flags = (self.flags & !FLAG_CODEC_MASK) | (codec as u16 & FLAG_CODEC_MASK);
    }

    pub fn encrypted(&self) -> bool {
        self.flags & FLAG_ENCRYPTED != 0
    }
}

fn crc16(data: &[u8]) -> u16 {
    // CRC-16/CCITT-FALSE. Cheap, and enough to reject a corrupted header.
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

pub fn encode_header(h: &Header, out: &mut Vec<u8>) {
    let base = out.len();
    out.resize(base + HEADER_LEN, 0);
    let b = &mut out[base..];
    b[0..2].copy_from_slice(&MAGIC.to_be_bytes());
    b[2] = PROTOCOL_VERSION;
    b[3] = h.kind;
    b[4..6].copy_from_slice(&h.flags.to_be_bytes());
    b[6..10].copy_from_slice(&h.session.to_be_bytes());
    b[10..14].copy_from_slice(&h.stream.to_be_bytes());
    b[14..22].copy_from_slice(&h.seq.to_be_bytes());
    b[22..30].copy_from_slice(&h.ts_us.to_be_bytes());
    b[30..32].copy_from_slice(&h.payload_len.to_be_bytes());
    let c = crc16(&b[0..32]);
    b[32..34].copy_from_slice(&c.to_be_bytes());
}

pub fn decode_header(b: &[u8]) -> BmpResult<Header> {
    if b.len() < HEADER_LEN {
        return Err(BmpError::BufferTooSmall {
            needed: HEADER_LEN,
            have: b.len(),
        });
    }
    if u16::from_be_bytes([b[0], b[1]]) != MAGIC {
        return Err(BmpError::Protocol("bad magic"));
    }
    if b[2] != PROTOCOL_VERSION {
        return Err(BmpError::Protocol("unsupported protocol version"));
    }
    if crc16(&b[0..32]) != u16::from_be_bytes([b[32], b[33]]) {
        return Err(BmpError::Protocol("header crc mismatch"));
    }
    // Validate kind eagerly so callers never see a header they cannot route.
    let _ = MsgKind::from_u8(b[3])?;
    let payload_len = u16::from_be_bytes([b[30], b[31]]) as usize;
    if payload_len + HEADER_LEN > b.len() {
        return Err(BmpError::Protocol("payload_len exceeds datagram"));
    }
    Ok(Header {
        kind: b[3],
        flags: u16::from_be_bytes([b[4], b[5]]),
        session: u32::from_be_bytes([b[6], b[7], b[8], b[9]]),
        stream: u32::from_be_bytes([b[10], b[11], b[12], b[13]]),
        seq: u64::from_be_bytes([
            b[14], b[15], b[16], b[17], b[18], b[19], b[20], b[21],
        ]),
        ts_us: u64::from_be_bytes([
            b[22], b[23], b[24], b[25], b[26], b[27], b[28], b[29],
        ]),
        payload_len: payload_len as u16,
    })
}

/// Build a complete datagram from a header and payload.
pub fn encode_packet(h: &Header, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    let mut hh = *h;
    hh.payload_len = payload.len() as u16;
    encode_header(&hh, &mut out);
    out.extend_from_slice(payload);
    out
}

// ---------------------------------------------------------------------------
// Control payloads
// ---------------------------------------------------------------------------

/// Little binary helpers avoid pulling a serialisation framework onto the
/// network path while keeping the wire format explicit and extensible.
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn new() -> Self {
        Writer(Vec::new())
    }
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    /// Append raw bytes with no length prefix, for fixed-width key material.
    pub fn raw(&mut self, v: &[u8]) -> &mut Self {
        self.0.extend_from_slice(v);
        self
    }
    pub fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.u16(v.len() as u16);
        self.0.extend_from_slice(v);
        self
    }
    pub fn text(&mut self, v: &str) -> &mut Self {
        self.bytes(v.as_bytes())
    }
    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}

pub struct Reader<'a>(pub &'a [u8], pub usize);

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Reader(b, 0)
    }
    fn take(&mut self, n: usize) -> BmpResult<&'a [u8]> {
        if self.1 + n > self.0.len() {
            return Err(BmpError::BufferTooSmall {
                needed: self.1 + n,
                have: self.0.len(),
            });
        }
        let s = &self.0[self.1..self.1 + n];
        self.1 += n;
        Ok(s)
    }
    pub fn u8(&mut self) -> BmpResult<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> BmpResult<u16> {
        let s = self.take(2)?;
        Ok(u16::from_be_bytes([s[0], s[1]]))
    }
    pub fn u32(&mut self) -> BmpResult<u32> {
        let s = self.take(4)?;
        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub fn u64(&mut self) -> BmpResult<u64> {
        let mut a = [0u8; 8];
        a.copy_from_slice(self.take(8)?);
        Ok(u64::from_be_bytes(a))
    }
    pub fn array<const N: usize>(&mut self) -> BmpResult<[u8; N]> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }
    pub fn bytes(&mut self) -> BmpResult<Vec<u8>> {
        let n = self.u16()? as usize;
        Ok(self.take(n)?.to_vec())
    }
    pub fn text(&mut self) -> BmpResult<String> {
        let b = self.bytes()?;
        String::from_utf8(b).map_err(|_| BmpError::Protocol("non-utf8 text field"))
    }
    pub fn remaining(&self) -> usize {
        self.0.len() - self.1
    }
}

/// Sent by both peers to start a session; carries the identity and ephemeral
/// X25519 public keys needed for the handshake in `crate::security`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub role: u8,
    pub identity_pub: [u8; 32],
    pub ephemeral_pub: [u8; 32],
    pub device_name: String,
    pub platform: String,
    /// Stable per-install id, *independent* of the identity key. A peer can
    /// therefore be recognised ("this is the phone") even when its identity key
    /// has been replaced, which is what makes a key-change detectable.
    pub device_id: [u8; 8],
    pub capabilities: u32,
}

/// Capability bits advertised during the handshake.
pub const CAP_OPUS: u32 = 1 << 0;
pub const CAP_PCM_S16: u32 = 1 << 1;
pub const CAP_ENCRYPTION: u32 = 1 << 2;

/// This build namespaces its sequence numbers (see [`SEQ_DIR_BIT`]). Both ends
/// must advertise it: a peer that does not would reuse one GCM nonce across both
/// directions and both message classes, so the session is refused rather than
/// downgraded.
pub const CAP_SEQ_NAMESPACE: u32 = 1 << 3;

/// This peer reads [`Status`] heartbeats, so the hub's view of the session (approved,
/// muted, how fresh the audio is) can reach its screen. Advertised rather than assumed:
/// a peer that cannot read them gets no new traffic at all.
pub const CAP_STATUS: u32 = 1 << 4;

impl Hello {
    pub fn write(&self, w: &mut Writer) {
        w.u8(PROTOCOL_VERSION)
            .u8(self.role)
            .u32(self.capabilities)
            .raw(&self.device_id)
            .raw(&self.identity_pub)
            .raw(&self.ephemeral_pub)
            .text(&self.device_name)
            .text(&self.platform);
    }

    pub fn read(r: &mut Reader) -> BmpResult<Self> {
        let ver = r.u8()?;
        if ver != PROTOCOL_VERSION {
            return Err(BmpError::Protocol("hello protocol version mismatch"));
        }
        Ok(Hello {
            role: r.u8()?,
            capabilities: r.u32()?,
            device_id: r.array::<8>()?,
            identity_pub: r.array::<32>()?,
            ephemeral_pub: r.array::<32>()?,
            device_name: r.text()?,
            platform: r.text()?,
        })
    }
}

/// Hub -> source reply granting (or narrowing) the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub session_id: u32,
    pub stream_id: u32,
    pub codec: u8,
    pub sample_rate: u32,
    pub channels: u16,
    pub max_bitrate: u32,
    pub buffer_ms: u32,
}

impl Ready {
    pub fn write(&self, w: &mut Writer) {
        w.u32(self.session_id)
            .u32(self.stream_id)
            .u8(self.codec)
            .u32(self.sample_rate)
            .u16(self.channels)
            .u32(self.max_bitrate)
            .u32(self.buffer_ms);
    }

    pub fn read(r: &mut Reader) -> BmpResult<Self> {
        Ok(Ready {
            session_id: r.u32()?,
            stream_id: r.u32()?,
            codec: r.u8()?,
            sample_rate: r.u32()?,
            channels: r.u16()?,
            max_bitrate: r.u32()?,
            buffer_ms: r.u32()?,
        })
    }
}

/// Proof-of-keying exchange that completes pairing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairConfirm {
    pub sas_response: [u8; 16],
}

impl PairConfirm {
    pub fn write(&self, w: &mut Writer) {
        w.bytes(&self.sas_response);
    }
    pub fn read(r: &mut Reader) -> BmpResult<Self> {
        let b = r.bytes()?;
        if b.len() != 16 {
            return Err(BmpError::Protocol("bad confirm length"));
        }
        let mut a = [0u8; 16];
        a.copy_from_slice(&b);
        Ok(PairConfirm { sas_response: a })
    }
}

/// Periodic source health report, consumed by the hub UI.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub sent: u64,
    pub encode_us: u64,
    pub capture_drops: u64,
    pub battery_bp: u16,
}

impl Stats {
    pub fn write(&self, w: &mut Writer) {
        w.u64(self.sent).u64(self.encode_us).u64(self.capture_drops).u16(self.battery_bp);
    }
    pub fn read(r: &mut Reader) -> BmpResult<Self> {
        Ok(Stats {
            sent: r.u64()?,
            encode_us: r.u64()?,
            capture_drops: r.u64()?,
            battery_bp: r.u16()?,
        })
    }
}

/// How uneven a peer's arrivals looked, in the RFC 3550 sense: the wander in the spacing
/// between packets, not how long the trip took.
///
/// Only the end that is hearing a stream can measure this, and only about that stream. The
/// sender knows when it spoke and nothing about how its datagrams landed, which is why the
/// figure travels in a [`Status`] rather than being guessed at the far end.
///
/// The estimate compares *spacing against spacing* instead of comparing either clock with the
/// other. That is the whole reason a link with a constant half-second trip, or a peer whose wall
/// clock is a day off, reports zero here: neither the sender's time base nor the receiver's is
/// trusted, only the change in the gap between two consecutive arrivals.
///
/// A name worth separating: `bmp-audio-engine`'s `jitter` module is the playout buffer that
/// absorbs this effect. This is the measurement, not the cure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JitterEstimator {
    last_spoken: Option<u64>,
    last_arrived: Option<u64>,
    /// Microseconds, smoothed over about sixteen arrivals.
    us: u64,
    /// Whether at least one pair has been compared. One arrival has no spacing to measure, and
    /// reporting zero for it would claim an even link on the strength of nothing at all.
    compared: bool,
}

/// The estimator's time constant: each arrival pulls the figure one sixteenth of the way toward
/// itself, so one late packet moves it visibly and a return to rhythm settles it again.
const JITTER_SMOOTH: i64 = 16;

/// A spacing comparison further apart than this, in microseconds, is not arrival wander. The bar
/// is the hub's own staleness bar: past it the stream has already stopped being live, and no
/// network turns a ten millisecond cadence into seconds of wander while it is running.
const JITTER_SAMPLE_MAX: i64 = (SOURCE_STALE_MS * 1_000) as i64;

impl JitterEstimator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one arrival: `spoken_us` is the sender's own stamp on the packet, `arrived_us`
    /// this host's monotonic clock at the moment it opened. The two are never compared with each
    /// other, so they need no shared epoch and no agreement about the time of day.
    ///
    /// The sender's stamp is its wall clock, so a step on that phone spoils one spacing rather
    /// than the whole figure, and a sample beyond [`SOURCE_STALE_MS`] is dropped as the clock
    /// event it is instead of being averaged in.
    pub fn observe(&mut self, spoken_us: u64, arrived_us: u64) {
        if let (Some(spoken), Some(arrived)) = (self.last_spoken, self.last_arrived) {
            // Both spacings saturate rather than wrap. A retransmit or a reordered packet can
            // arrive beside a stamp that has moved the other way, and a wrapped difference is a
            // nonsense sample of a size that would take seconds of good traffic to smooth out.
            let d_spoken = spoken_us.saturating_sub(spoken) as i64;
            let d_arrived = arrived_us.saturating_sub(arrived) as i64;
            let delta = (d_arrived - d_spoken).abs();
            if delta <= JITTER_SAMPLE_MAX {
                let j = self.us as i64;
                self.us = (j + (delta - j) / JITTER_SMOOTH).max(0) as u64;
                self.compared = true;
            }
        }
        self.last_spoken = Some(spoken_us);
        self.last_arrived = Some(arrived_us);
    }

    /// Microseconds, once two arrivals have been compared. `None` means nobody has measured,
    /// which a screen has to be able to tell apart from a flat link.
    pub fn us(&self) -> Option<u64> {
        if self.compared {
            Some(self.us)
        } else {
            None
        }
    }
}

/// Hub -> source heartbeat: what the PC can actually see, sealed under the session key.
///
/// A `Ready` is a promise about the instant it was sent. Everything after it is invisible
/// to the phone unless the hub says so: that a human pressed Allow, that the user muted
/// this source, that audio stopped arriving. Without it the phone can only report the age
/// of the last datagram it happened to receive, which is how a stream the PC stopped
/// playing comes to show as connected on the phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// Moves only when a fact the phone must not miss moved, so a heartbeat can be told
    /// apart from news.
    pub rev: u32,
    /// `STATUS_*` bits.
    pub flags: u16,
    /// ms since this source's audio last decoded at the hub, or [`AUDIO_AGE_UNMEASURED`] when
    /// none ever has. Zero audio and ancient audio are different facts, and a screen has to be
    /// able to tell them apart.
    pub audio_age_ms: u32,
    /// Holes the hub counted in this source's sequence numbers, in basis points.
    pub loss_bp: u16,
    /// How much audio the hub is holding for playout, in ms.
    pub depth_ms: u16,
    /// `ts_us` of the newest audio packet this status answers, copied straight back. Only
    /// the sender can read anything out of it, because only it owns both clocks: the gap
    /// to its own clock says how stale the hub's newest piece of our audio was when it
    /// spoke. That is one-way age plus however long the hub sat before repeating itself,
    /// so it bounds a round trip rather than being one: a true round trip needs an echo
    /// sent on arrival instead of on a timer.
    pub echo_us: u64,
    /// The hub's grade for this stream, as a [`Health`] wire byte. Both ends share the one
    /// enum, so a phone never has to invent a second vocabulary for what the PC reported.
    pub health: u8,
    /// How uneven this source's arrivals looked at the hub, in ms, or [`JITTER_UNMEASURED`].
    ///
    /// Last field on purpose. A heartbeat from a build that predates it simply stops two bytes
    /// short, and [`Status::read`] takes that as no figure rather than as an error, so a new
    /// phone still believes an old PC about everything the old PC knows.
    pub jitter_ms: u16,
}

impl Default for Status {
    /// A status nobody filled in claims nothing, and that includes a link with no jitter.
    /// Deriving this would put a zero in the one field where zero is an answer.
    fn default() -> Self {
        Status {
            rev: 0,
            flags: 0,
            audio_age_ms: 0,
            loss_bp: 0,
            depth_ms: 0,
            echo_us: 0,
            health: Health::Offline.to_wire(),
            jitter_ms: JITTER_UNMEASURED,
        }
    }
}

/// Bits in [`Status::flags`].
pub const STATUS_PENDING: u16 = 1 << 0;
pub const STATUS_APPROVED: u16 = 1 << 1;
pub const STATUS_MUTED: u16 = 1 << 2;
pub const STATUS_PAUSED: u16 = 1 << 3;
pub const STATUS_AUDIO_RECENT: u16 = 1 << 4;

/// The value of [`Status::audio_age_ms`] when the hub has never decoded audio from this source.
/// It is the largest age the field can hold rather than zero, because zero is an answer: a phone
/// whose audio is playing right now and a phone the PC has never heard must not look the same on
/// a screen. Paired with [`JITTER_UNMEASURED`], which is the same trick in a smaller field.
pub const AUDIO_AGE_UNMEASURED: u32 = u32::MAX;

/// The value of [`Status::jitter_ms`] when the hub has not measured this stream's arrivals.
/// Zero is a measurement that came out even, and a phone that cannot tell the two apart
/// reports a perfect link on the strength of nobody having looked.
pub const JITTER_UNMEASURED: u16 = u16::MAX;

impl Status {
    pub fn write(&self, w: &mut Writer) {
        w.u32(self.rev)
            .u16(self.flags)
            .u32(self.audio_age_ms)
            .u16(self.loss_bp)
            .u16(self.depth_ms)
            .u64(self.echo_us)
            .u8(self.health)
            .u16(self.jitter_ms);
    }

    pub fn read(r: &mut Reader) -> BmpResult<Self> {
        Ok(Status {
            rev: r.u32()?,
            flags: r.u16()?,
            audio_age_ms: r.u32()?,
            loss_bp: r.u16()?,
            depth_ms: r.u16()?,
            echo_us: r.u64()?,
            health: r.u8()?,
            // Tolerant, and only this last field is. Everything above has already been read
            // successfully, so the one way this can be missing is a heartbeat from a hub that
            // predates the measurement. Turning that into an error would discard the whole
            // status with it: the flags, the revision, and the heartbeat the phone's silence
            // ladder counts, all because the PC was honest about not having measured.
            jitter_ms: r.u16().unwrap_or(JITTER_UNMEASURED),
        })
    }

    pub fn pending(&self) -> bool {
        self.flags & STATUS_PENDING != 0
    }
    pub fn approved(&self) -> bool {
        self.flags & STATUS_APPROVED != 0
    }
    pub fn muted(&self) -> bool {
        self.flags & STATUS_MUTED != 0
    }
    pub fn paused(&self) -> bool {
        self.flags & STATUS_PAUSED != 0
    }
    pub fn audio_recent(&self) -> bool {
        self.flags & STATUS_AUDIO_RECENT != 0
    }

    /// The reported grade, if the byte means one. A byte from a build that meant something
    /// else is not a grade, and guessing would put a word on a screen that nobody measured.
    pub fn grade(&self) -> Option<Health> {
        Health::from_wire(self.health)
    }

    /// The reported arrival unevenness in ms, if this heartbeat carried one.
    pub fn jitter(&self) -> Option<u16> {
        if self.jitter_ms == JITTER_UNMEASURED {
            None
        } else {
            Some(self.jitter_ms)
        }
    }

    /// How stale this source's newest audio was when the hub spoke, or nothing if the hub had
    /// never decoded any. Read through this rather than off the field: `u32::MAX` is the wire's
    /// way of saying "no reading", and a screen that prints it shows 4294967295 ms.
    pub fn audio_age(&self) -> Option<u32> {
        if self.audio_age_ms == AUDIO_AGE_UNMEASURED {
            None
        } else {
            Some(self.audio_age_ms)
        }
    }
}

/// Reason codes carried by `Reject`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RejectReason {
    NotPaired = 1,
    KeyChanged = 2,
    Busy = 3,
    VersionMismatch = 4,
    RateLimited = 5,
    /// The peer does not advertise [`CAP_SEQ_NAMESPACE`]. Not a wire-format
    /// change: this is a new value in the existing one-byte reason field.
    UpdateRequired = 6,
}

impl RejectReason {
    /// The variant's own name in lower camel case, which is how the phone's `BmpRefusal` spells
    /// it. `as_str` below is a sentence for a log; a screen needs the code so it can choose its
    /// own wording without reading English.
    pub fn code(self) -> &'static str {
        match self {
            RejectReason::NotPaired => "notPaired",
            RejectReason::KeyChanged => "keyChanged",
            RejectReason::Busy => "busy",
            RejectReason::VersionMismatch => "versionMismatch",
            RejectReason::RateLimited => "rateLimited",
            RejectReason::UpdateRequired => "updateRequired",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            RejectReason::NotPaired => "device is not paired with this hub",
            RejectReason::KeyChanged => "the stored identity key for this device changed",
            RejectReason::Busy => "hub has no free source slot",
            RejectReason::VersionMismatch => "incompatible protocol version",
            RejectReason::RateLimited => "too many connection attempts",
            RejectReason::UpdateRequired => {
                "update both apps: this build namespaces sequence numbers and the peer does not"
            }
        }
    }
}

/// Why a session ended, carried as the one-byte body of a sealed `Goodbye`.
///
/// `Reject` is plaintext, so a phone cannot tell a real refusal from anything else
/// on the LAN shouting at it. A `Goodbye` sealed under the session key can carry the
/// reason honestly, which is what lets the sender show "the PC disconnected this
/// device" instead of guessing from silence.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum EndReason {
    /// No reason byte: an older peer, or a goodbye that predates this field.
    #[default]
    Unknown = 0,
    /// The user pressed Deny.
    Denied = 1,
    /// The user disconnected or forgot this device.
    Kicked = 2,
    /// The source went quiet for longer than the hub's drop timer.
    Timeout = 3,
    /// A pairing nobody approved outlived the hub's pending lifetime.
    Expired = 4,
    /// The hub closed.
    HubStopping = 5,
    /// The same device reconnected and took its slot again.
    Replaced = 6,
}

impl EndReason {
    /// Never fails: an unrecognised byte is `Unknown`, because a reason the peer
    /// invented must not be read as a reason this build understands.
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => EndReason::Denied,
            2 => EndReason::Kicked,
            3 => EndReason::Timeout,
            4 => EndReason::Expired,
            5 => EndReason::HubStopping,
            6 => EndReason::Replaced,
            _ => EndReason::Unknown,
        }
    }

    /// The variant's own name in lower camel case, matching the phone's `BmpEnded`. See
    /// [`RejectReason::code`] for why a screen wants a code rather than the sentence.
    pub fn code(self) -> &'static str {
        match self {
            EndReason::Unknown => "unknown",
            EndReason::Denied => "denied",
            EndReason::Kicked => "kicked",
            EndReason::Timeout => "timeout",
            EndReason::Expired => "expired",
            EndReason::HubStopping => "hubStopping",
            EndReason::Replaced => "replaced",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            EndReason::Unknown => "the PC ended this session",
            EndReason::Denied => "the PC refused this pairing",
            EndReason::Kicked => "the PC disconnected this device",
            EndReason::Timeout => "the PC stopped hearing this phone",
            EndReason::Expired => "nobody pressed Allow, so the pairing expired",
            EndReason::HubStopping => "the PC closed BMP",
            EndReason::Replaced => "this device reconnected from somewhere else",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Header {
        Header {
            kind: MsgKind::Audio as u8,
            flags: FLAG_ENCRYPTED | CodecId::Opus as u16,
            session: 0xDEAD_BEEF,
            stream: 7,
            seq: 0x0102_0304_0506_0708,
            ts_us: 123_456_789,
            payload_len: 0,
        }
    }

    #[test]
    fn header_roundtrips() {
        let h = sample();
        let mut buf = Vec::new();
        encode_header(&h, &mut buf);
        assert_eq!(buf.len(), HEADER_LEN);
        let d = decode_header(&buf).unwrap();
        assert_eq!(d.kind, h.kind);
        assert_eq!(d.flags, h.flags);
        assert_eq!(d.session, h.session);
        assert_eq!(d.stream, h.stream);
        assert_eq!(d.seq, h.seq);
        assert_eq!(d.ts_us, h.ts_us);
    }

    #[test]
    fn codec_and_flags_survive() {
        let mut h = sample();
        h.set_codec(CodecId::PcmS16);
        assert_eq!(h.codec().unwrap(), CodecId::PcmS16);
        assert!(h.encrypted());
        let d = decode_header(&encode_header_bytes(&h)).unwrap();
        assert_eq!(d.codec().unwrap(), CodecId::PcmS16);
        assert_eq!(d.seq, h.seq);
    }

    fn encode_header_bytes(h: &Header) -> Vec<u8> {
        let mut v = Vec::new();
        encode_header(h, &mut v);
        v
    }

    #[test]
    fn packet_carries_payload_after_header() {
        let payload = b"hello bmp";
        let pkt = encode_packet(&sample(), payload);
        let h = decode_header(&pkt).unwrap();
        assert_eq!(h.payload_len as usize, payload.len());
        assert_eq!(&pkt[HEADER_LEN..], payload);
    }

    #[test]
    fn rejects_bad_magic() {
        let mut b = encode_header_bytes(&sample());
        b[0] ^= 0xFF;
        assert!(matches!(
            decode_header(&b),
            Err(BmpError::Protocol("bad magic"))
        ));
    }

    #[test]
    fn rejects_short_buffer_with_sizes() {
        let err = decode_header(&[1, 2, 3]).unwrap_err();
        assert!(matches!(
            err,
            BmpError::BufferTooSmall {
                needed: HEADER_LEN,
                have: 3
            }
        ));
    }

    #[test]
    fn detects_single_bit_header_corruption() {
        let mut b = encode_header_bytes(&sample());
        let bit = 11 * 8 + 3; // inside the stream id
        b[bit / 8] ^= 1 << (bit % 8);
        assert!(decode_header(&b).is_err(), "crc must catch header flips");
    }

    #[test]
    fn rejects_truncated_payload_claim() {
        let mut h = sample();
        h.payload_len = 500;
        let mut b = encode_header_bytes(&h);
        b.extend_from_slice(b"short");
        assert!(decode_header(&b).is_err());
    }

    #[test]
    fn rejects_unknown_kind_and_version() {
        let mut b = encode_header_bytes(&sample());
        b[3] = 200;
        // fix crc so we test the kind check, not the crc
        let c = crc16_fixup(&mut b);
        b[32..34].copy_from_slice(&c.to_be_bytes());
        assert!(decode_header(&b).is_err());

        let mut b = encode_header_bytes(&sample());
        b[2] = 9;
        let c = crc16_fixup(&mut b);
        b[32..34].copy_from_slice(&c.to_be_bytes());
        assert!(matches!(
            decode_header(&b),
            Err(BmpError::Protocol("unsupported protocol version"))
        ));
    }

    fn crc16_fixup(b: &mut [u8]) -> u16 {
        b[32] = 0;
        b[33] = 0;
        crc16(&b[0..32])
    }

    #[test]
    fn hello_roundtrips() {
        let h = Hello {
            role: 1,
            identity_pub: [7u8; 32],
            ephemeral_pub: [9u8; 32],
            device_name: "Pixel 8".into(),
            platform: "android".into(),
            device_id: [1, 2, 3, 4, 5, 6, 7, 8],
            capabilities: CAP_OPUS | CAP_ENCRYPTION,
        };
        let mut w = Writer::new();
        h.write(&mut w);
        let got = Hello::read(&mut Reader::new(&w.finish())).unwrap();
        assert_eq!(got, h);
    }

    #[test]
    fn ready_roundtrips() {
        let r = Ready {
            session_id: 5,
            stream_id: 6,
            codec: CodecId::Opus as u8,
            sample_rate: 48_000,
            channels: 2,
            max_bitrate: 96_000,
            buffer_ms: 80,
        };
        let mut w = Writer::new();
        r.write(&mut w);
        assert_eq!(Ready::read(&mut Reader::new(&w.finish())).unwrap(), r);
    }

    #[test]
    fn pair_confirm_roundtrips() {
        let p = PairConfirm {
            sas_response: [3u8; 16],
        };
        let mut w = Writer::new();
        p.write(&mut w);
        assert_eq!(PairConfirm::read(&mut Reader::new(&w.finish())).unwrap(), p);
    }

    #[test]
    fn stats_roundtrip() {
        let s = Stats {
            sent: 12_345,
            encode_us: 998,
            capture_drops: 2,
            battery_bp: 8_750,
        };
        let mut w = Writer::new();
        s.write(&mut w);
        assert_eq!(Stats::read(&mut Reader::new(&w.finish())).unwrap(), s);
    }

    #[test]
    fn reader_reports_truncation_not_panic() {
        let mut w = Writer::new();
        w.u8(1).u16(2);
        let bytes = w.finish();
        let mut r = Reader::new(&bytes);
        assert_eq!(r.u8().unwrap(), 1);
        assert_eq!(r.u16().unwrap(), 2);
        assert_eq!(r.remaining(), 0);
        assert!(r.u32().is_err());
    }

    #[test]
    fn end_reason_bytes_are_the_wire_contract() {
        // The byte is the whole body of a sealed Goodbye, so these values are the
        // protocol. Changing one silently relabels what an older phone reports.
        assert_eq!(EndReason::Unknown as u8, 0);
        assert_eq!(EndReason::Denied as u8, 1);
        assert_eq!(EndReason::Kicked as u8, 2);
        assert_eq!(EndReason::Timeout as u8, 3);
        assert_eq!(EndReason::Expired as u8, 4);
        assert_eq!(EndReason::HubStopping as u8, 5);
        assert_eq!(EndReason::Replaced as u8, 6);
        for reason in [
            EndReason::Denied,
            EndReason::Kicked,
            EndReason::Timeout,
            EndReason::Expired,
            EndReason::HubStopping,
            EndReason::Replaced,
        ] {
            assert_eq!(EndReason::from_u8(reason as u8), reason);
        }
        // A reason a future build invented must not be read as one we understand.
        assert_eq!(EndReason::from_u8(7), EndReason::Unknown);
        assert_eq!(EndReason::from_u8(255), EndReason::Unknown);
        assert_eq!(EndReason::default(), EndReason::Unknown);
        assert!(!EndReason::Kicked.as_str().is_empty());
    }

    #[test]
    fn status_is_a_fixed_size_round_trip() {
        // Field order and total size are the wire contract: a hub and a phone built
        // from different commits read each other's heartbeats or they do not, and that
        // has to be decided here rather than on a stage.
        let s = Status {
            rev: 7,
            flags: STATUS_APPROVED | STATUS_MUTED,
            audio_age_ms: 250,
            loss_bp: 120,
            depth_ms: 40,
            echo_us: 4_000_000,
            health: Health::Good.to_wire(),
            jitter_ms: 12,
        };
        let mut w = Writer::new();
        s.write(&mut w);
        let body = w.finish();
        assert_eq!(body.len(), 4 + 2 + 4 + 2 + 2 + 8 + 1 + 2);
        assert_eq!(Status::read(&mut Reader::new(&body)).unwrap(), s);

        assert_eq!(MsgKind::Status as u8, 10);
        assert_eq!(MsgKind::from_u8(10).unwrap(), MsgKind::Status);
        assert!(
            MsgKind::Status.is_control(),
            "a status is state, so it takes numbers from the control namespace"
        );
        assert!(s.approved() && s.muted() && !s.paused() && !s.pending());

        // Nothing read is a claim of health: a heartbeat that says no flags must not be
        // able to leave a phone reporting a stream the hub is not playing.
        let none = Status::default();
        assert!(!none.approved() && !none.audio_recent());
        assert_eq!(none.grade(), Some(Health::Offline));
    }

    #[test]
    fn text_rejects_invalid_utf8() {
        let mut w = Writer::new();
        w.bytes(&[0xFF, 0xFE]);
        assert!(Reader::new(&w.finish()).text().is_err());
    }
}
