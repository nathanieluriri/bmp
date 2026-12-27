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

use crate::constants::{MAGIC, PROTOCOL_VERSION};
use crate::error::{BmpError, BmpResult};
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
    Control = 10,
    /// Broadcast "is there a hub here?", unsealed.
    Discover = 11,
    /// A hub's unsealed answer to `Discover`.
    Announce = 12,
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
            10 => MsgKind::Control,
            11 => MsgKind::Discover,
            12 => MsgKind::Announce,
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

/// Transport commands carried by a sealed `Control`.
///
/// Each is sent several times under one sequence number, so a receiver applies
/// it once and a lost datagram costs nothing.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// Source to hub: drop what is queued. Audio numbered `resume_at` or later
    /// ends the pause, so no separate resume message can go missing.
    Paused { resume_at: u64 },
    /// Hub to source: press a media key on the sending device.
    Media(MediaCommand),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MediaCommand {
    Pause = 1,
    Play = 2,
    Next = 3,
    Previous = 4,
}

impl MediaCommand {
    pub fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            1 => MediaCommand::Pause,
            2 => MediaCommand::Play,
            3 => MediaCommand::Next,
            4 => MediaCommand::Previous,
            _ => return None,
        })
    }
}

impl Control {
    pub fn write(&self, w: &mut Writer) {
        match *self {
            Control::Paused { resume_at } => w.u8(1).u64(resume_at),
            Control::Media(c) => w.u8(2).u64(c as u64),
        };
    }

    pub fn read(r: &mut Reader) -> BmpResult<Self> {
        let (kind, arg) = (r.u8()?, r.u64()?);
        match kind {
            1 => Ok(Control::Paused { resume_at: arg }),
            2 => MediaCommand::from_u8(arg as u8)
                .map(Control::Media)
                .ok_or(BmpError::Protocol("unknown media command")),
            _ => Err(BmpError::Protocol("unknown control")),
        }
    }
}

/// Pack encoded frames, oldest first, into one audio payload.
///
/// The last frame is the one the datagram is numbered for; the ones before it
/// repeat audio already sent, so losing a datagram loses nothing as long as one
/// of the next ones arrives.
pub fn pack_frames<'a>(frames: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(0);
    let mut n = 0u8;
    for f in frames {
        w.bytes(f);
        n += 1;
    }
    w.0[0] = n;
    w.finish()
}

/// Frames of a [`pack_frames`] payload with their sequence numbers, oldest first.
pub fn unpack_frames(seq: u64, payload: &[u8]) -> BmpResult<Vec<(u64, &[u8])>> {
    let mut r = Reader::new(payload);
    let n = r.u8()? as u64;
    if n == 0 || n > seq + 1 {
        return Err(BmpError::Protocol("bad frame count"));
    }
    let mut out = Vec::with_capacity(n as usize);
    for i in 0..n {
        let len = r.u16()? as usize;
        out.push((seq + 1 + i - n, r.take(len)?));
    }
    Ok(out)
}

/// The same datagram stamped with another protocol version, for telling an older
/// peer why it is being refused in a format it can still read.
pub fn restamp_version(mut packet: Vec<u8>, version: u8) -> Vec<u8> {
    if packet.len() >= HEADER_LEN {
        packet[2] = version;
        let c = crc16(&packet[0..32]);
        packet[32..34].copy_from_slice(&c.to_be_bytes());
    }
    packet
}

/// Protocol version of a BMP datagram this build cannot otherwise read.
pub fn foreign_version(b: &[u8]) -> Option<u8> {
    let ours = b.len() >= HEADER_LEN
        && u16::from_be_bytes([b[0], b[1]]) == MAGIC
        && crc16(&b[0..32]) == u16::from_be_bytes([b[32], b[33]]);
    (ours && b[2] != PROTOCOL_VERSION).then_some(b[2])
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
}

impl RejectReason {
    pub fn as_str(self) -> &'static str {
        match self {
            RejectReason::NotPaired => "device is not paired with this hub",
            RejectReason::KeyChanged => "the stored identity key for this device changed",
            RejectReason::Busy => "hub has no free source slot",
            RejectReason::VersionMismatch => "incompatible protocol version",
            RejectReason::RateLimited => "too many connection attempts",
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
    fn text_rejects_invalid_utf8() {
        let mut w = Writer::new();
        w.bytes(&[0xFF, 0xFE]);
        assert!(Reader::new(&w.finish()).text().is_err());
    }
}
