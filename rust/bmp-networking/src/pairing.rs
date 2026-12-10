//! The pairing handshake, expressed as messages.
//!
//! The cryptographic half lives in [`bmp_common::Handshake`] / [`bmp_common::Session`]
//! and is already tested there. This module is the *protocol* around it: what each
//! side sends, in what order, and what the failure modes look like.
//!
//! ```text
//! source                                   hub
//!   |  Hello  {identity, ephemeral, name, caps}        -->
//!   |  HelloAck {identity, ephemeral, name, caps}      <--
//!   |        (both derive the same session key + SAS)
//!   |  PairConfirm {HMAC(confirm key, transcript)}     -->
//!   |  Ready {session, stream, codec, rate, buffer}    <--
//!   |  Audio, Audio, Audio, Keepalive ...              -->
//! ```
//!
//! Both ends display the same 6 digit SAS and the user confirms on the phone. The
//! `PairConfirm` token proves the source actually derived the key (i.e. it is
//! talking to the real hub and not a middlebox that relayed the hellos).
//!
//! Once a session exists every message is sealed — including `Ready`, `Stats` and
//! `Goodbye` — because an attacker who can inject a plaintext `Ready` can move the
//! stream id, or a plaintext `Goodbye` can cut the user's audio.

use bmp_common::{
    decode_header, encode_packet_plain, seq_class_matches, BmpError, BmpResult, CodecId, DeviceId,
    Handshake, Header, Hello, Identity, MsgKind, PeerRecord, Reader, Ready, RejectReason, Session,
    Writer,
    CAP_ENCRYPTION, CAP_SEQ_NAMESPACE, HEADER_LEN, PROTOCOL_VERSION, STANDARD_CHANNELS,
    STANDARD_SAMPLE_RATE,
};
use std::time::{SystemTime, UNIX_EPOCH};

/// A `Ready` the hub can accept, plus why.
#[derive(Clone, Debug)]
pub struct Negotiated {
    pub codec: CodecId,
    pub buffer_ms: u32,
    pub max_bitrate: u32,
    pub stream_id: u32,
}

/// Everything the hub needs after processing a source's Hello.
pub struct HubEstablished {
    /// The HelloAck datagram to send back, ready for `UdpLink::send`.
    /// It carries the *same* identity that produced the session key.
    pub ack: Vec<u8>,
    pub session: Session,
    pub hello: Hello,
    /// The peer was seen before with a *different* identity key.
    pub key_changed: bool,
    /// The peer has never been paired with this hub.
    pub is_new: bool,
}

impl std::fmt::Debug for HubEstablished {
    /// `Session` holds key material, so it is reported by id only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubEstablished")
            .field("ack_len", &self.ack.len())
            .field("session_id", &self.session.session_id)
            .field("hello", &self.hello.device_name)
            .field("key_changed", &self.key_changed)
            .field("is_new", &self.is_new)
            .finish()
    }
}

/// Build the hub's side of the exchange from a received Hello.
///
/// `stored` is the peer record from the hub's trust store, if any: it is what
/// turns a key substitution into a visible `key_changed` instead of a silent
/// re-pair.
pub fn hub_establish(
    identity: &Identity,
    device_id: DeviceId,
    hub_name: &str,
    capabilities: u32,
    hello_packet: &[u8],
    stored: Option<&PeerRecord>,
    rng: &mut impl rand::RngCore,
) -> BmpResult<HubEstablished> {
    let mut hs = Handshake::start(
        bmp_common::ROLE_HUB,
        identity,
        device_id,
        hub_name,
        "windows",
        capabilities,
        rng,
    );
    // Take the datagram first: `finish` consumes the handshake.
    let ack = hs.local_packet();
    let hello = hs.peer_message(hello_packet)?.clone();
    let session = hs.finish(stored)?;
    let (is_new, key_changed) = (session.is_new_pair, session.key_changed);
    Ok(HubEstablished {
        ack,
        session,
        is_new,
        key_changed,
        hello,
    })
}

/// Start a source handshake. Returns the handshake (which must be kept until the
/// HelloAck arrives) and the datagram to send.
pub fn source_hello<'a>(
    identity: &'a Identity,
    device_id: DeviceId,
    name: &str,
    platform: &str,
    capabilities: u32,
    rng: &mut impl rand::RngCore,
) -> (Handshake<'a>, Vec<u8>) {
    let hs = Handshake::start(
        bmp_common::ROLE_SOURCE,
        identity,
        device_id,
        name,
        platform,
        capabilities,
        rng,
    );
    let packet = hs.local_packet();
    (hs, packet)
}

/// Complete a source handshake from the hub's HelloAck.
pub fn source_finish(
    hs: Handshake<'_>,
    ack: &[u8],
    stored: Option<&PeerRecord>,
) -> BmpResult<Session> {
    let mut hs = hs;
    hs.peer_message(ack)?;
    hs.finish(stored)
}

/// Parse the Hello out of a Hello/HelloAck datagram.
pub fn read_hello(packet: &[u8]) -> BmpResult<Hello> {
    let (kind, payload) = if packet.len() >= HEADER_LEN && decode_header(packet).is_ok() {
        let h = decode_header(packet)?;
        if h.kind != MsgKind::Hello as u8 && h.kind != MsgKind::HelloAck as u8 {
            return Err(BmpError::Protocol("not a hello"));
        }
        (h.kind, &packet[HEADER_LEN..HEADER_LEN + h.payload_len as usize])
    } else {
        (MsgKind::Hello as u8, packet)
    };
    let hello = Hello::read(&mut Reader::new(payload))?;
    if hello.role != kind && hello.role == bmp_common::ROLE_SOURCE && kind == MsgKind::HelloAck as u8
    {
        return Err(BmpError::Protocol("hello role does not match the message kind"));
    }
    Ok(hello)
}

/// The sealed `PairConfirm` a source sends to prove it derived the session key.
pub fn confirm_packet(session: &Session, stream_id: u32, seq: u64) -> BmpResult<Vec<u8>> {
    // A control number without the class bit would be indistinguishable from an
    // audio number, which is the nonce collision this layout exists to prevent.
    debug_assert!(seq_class_matches(seq, MsgKind::PairConfirm), "seq {seq:#018x} is not a control number");
    let mut w = Writer::new();
    PairConfirmBody(session.confirm_token()).write(&mut w);
    let mut h = Header::new(MsgKind::PairConfirm, stream_id);
    h.seq = seq;
    h.ts_us = now_us();
    session.seal(h, &w.finish())
}

/// Verify a `PairConfirm` payload. Constant-time comparison inside `Session`.
pub fn check_confirm(session: &Session, payload: &[u8]) -> BmpResult<bool> {
    let c = PairConfirmBody::read(&mut Reader::new(payload))?;
    Ok(session.verify_confirm(&c.0))
}

/// Wrap a confirm token for the wire.
struct PairConfirmBody([u8; 16]);

impl PairConfirmBody {
    fn write(&self, w: &mut Writer) {
        w.raw(&self.0);
    }
    fn read(r: &mut Reader) -> BmpResult<Self> {
        Ok(PairConfirmBody(r.array::<16>()?))
    }
}

/// The hub's `Ready`: which codec to use, which stream id, and how much buffering
/// the hub wants. Sent sealed, because stream ids are routing state.
pub fn ready_packet(
    session: &Session,
    stream_id: u32,
    codec: CodecId,
    buffer_ms: u32,
    max_bitrate: u32,
    seq: u64,
) -> BmpResult<Vec<u8>> {
    let ready = Ready {
        session_id: session.session_id,
        stream_id,
        codec: codec as u8,
        sample_rate: STANDARD_SAMPLE_RATE,
        channels: STANDARD_CHANNELS,
        max_bitrate,
        buffer_ms,
    };
    let mut w = Writer::new();
    ready.write(&mut w);
    let mut h = Header::new(MsgKind::Ready, stream_id);
    debug_assert!(seq_class_matches(seq, MsgKind::Ready), "seq {seq:#018x} is not a control number");
    h.seq = seq;
    h.ts_us = now_us();
    session.seal(h, &w.finish())
}

/// Read the hub's `Ready`.
pub fn read_ready(session: &Session, packet: &[u8]) -> BmpResult<Ready> {
    let (h, payload) = session.open(packet)?;
    if h.kind != MsgKind::Ready as u8 {
        return Err(BmpError::Protocol("expected a ready"));
    }
    Ready::read(&mut Reader::new(&payload))
}

/// An unauthenticated refusal: there is no session yet to seal it with.
pub fn reject_packet(reason: RejectReason, stream: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(reason as u8).u8(PROTOCOL_VERSION);
    let mut h = Header::new(MsgKind::Reject, stream);
    h.ts_us = now_us();
    encode_packet_plain(&h, &w.finish())
}

/// Read a refusal. Unknown reason codes are reported as `NotPaired`, which is the
/// closest useful thing to tell the user.
pub fn read_reject(packet: &[u8]) -> BmpResult<RejectReason> {
    let h = decode_header(packet)?;
    if h.kind != MsgKind::Reject as u8 {
        return Err(BmpError::Protocol("expected a reject"));
    }
    let mut r = Reader::new(&packet[HEADER_LEN..HEADER_LEN + h.payload_len as usize]);
    let code = r.u8()?;
    Ok(match code {
        1 => RejectReason::NotPaired,
        2 => RejectReason::KeyChanged,
        3 => RejectReason::Busy,
        4 => RejectReason::VersionMismatch,
        5 => RejectReason::RateLimited,
        6 => RejectReason::UpdateRequired,
        _ => RejectReason::NotPaired,
    })
}

/// A sealed control message with an opaque payload.
pub fn seal_control(
    session: &Session,
    kind: MsgKind,
    stream: u32,
    seq: u64,
    payload: &[u8],
) -> BmpResult<Vec<u8>> {
    debug_assert!(seq_class_matches(seq, kind), "seq {seq:#018x} is not a {kind:?} number");
    let mut h = Header::new(kind, stream);
    h.seq = seq;
    h.ts_us = now_us();
    session.seal(h, payload)
}

/// Does this peer namespace its sequence numbers the way this build does?
///
/// Not optional either: a peer that counts one flat sequence across every
/// direction and class would seal two different datagrams under one nonce.
pub fn can_namespace(hello: &Hello) -> bool {
    hello.capabilities & CAP_SEQ_NAMESPACE != 0
}

/// Does this peer support the one thing we cannot do without?
pub fn can_encrypt(hello: &Hello) -> bool {
    hello.capabilities & CAP_ENCRYPTION != 0
}

fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

/// A bare Hello datagram, for role checks and tests.
#[cfg(test)]
fn hello_packet_raw(role: u8, identity: &Identity, device_id: DeviceId, name: &str) -> Vec<u8> {
    let hello = Hello {
        role,
        identity_pub: identity.public_bytes(),
        ephemeral_pub: {
            let mut e = [0u8; 32];
            e[0] = role;
            e[31] = device_id.0[0];
            e
        },
        device_name: name.to_string(),
        platform: if role == bmp_common::ROLE_HUB { "windows" } else { "android" }.to_string(),
        device_id: device_id.0,
        capabilities: CAP_ENCRYPTION,
    };
    let kind = if role == bmp_common::ROLE_SOURCE { MsgKind::Hello } else { MsgKind::HelloAck };
    let mut w = Writer::new();
    hello.write(&mut w);
    let mut h = Header::new(kind, 0);
    h.ts_us = now_us();
    encode_packet_plain(&h, &w.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmp_common::{Identity, PeerStore, ROLE_HUB, ROLE_SOURCE, SEQ_CLASS_BIT, SEQ_DIR_BIT};

    struct Fix {
        hub: Identity,
        phone: Identity,
        peers: std::path::PathBuf,
    }

    fn fix(tag: &str) -> Fix {
        let peers = std::env::temp_dir().join(format!("bmp-pair-{tag}"));
        let _ = std::fs::remove_dir_all(&peers);
        std::fs::create_dir_all(&peers).unwrap();
        Fix {
            hub: Identity::from_label(&format!("hub-{tag}")),
            phone: Identity::from_label(&format!("phone-{tag}")),
            peers,
        }
    }

    fn store(f: &Fix) -> PeerStore {
        PeerStore::open(f.peers.join("peers.json")).unwrap()
    }

    /// Drive a full handshake with no sockets: that is what makes the state machine
    /// testable in a container with no network at all.
    fn paired(f: &Fix) -> (Session, Session) {
        let mut rng = rand::thread_rng();
        let (hs, hello) = source_hello(
            &f.phone,
            DeviceId([1, 2, 3, 4, 5, 6, 7, 8]),
            "Pixel 8",
            "android",
            CAP_ENCRYPTION,
            &mut rng,
        );
        let est = hub_establish(
            &f.hub,
            DeviceId([9; 8]),
            "Desk PC",
            CAP_ENCRYPTION,
            &hello,
            None,
            &mut rng,
        )
        .unwrap();
        assert_eq!(est.hello.role, ROLE_SOURCE);
        assert!(est.is_new, "first contact must look like a new pair");
        assert!(!est.key_changed);
        let hub_session = est.session;
        let phone_session = source_finish(hs, &est.ack, None).unwrap();
        assert_eq!(
            hub_session.session_id, phone_session.session_id,
            "both ends must agree on the session id"
        );
        assert_eq!(
            hub_session.sas_code, phone_session.sas_code,
            "the SAS must match or the user cannot verify anything"
        );
        (hub_session, phone_session)
    }

    #[test]
    fn both_ends_derive_the_same_session() {
        let f = fix("derive");
        let (hub, phone) = paired(&f);
        assert_eq!(hub.peer_name, "Pixel 8");
        assert_eq!(phone.peer_name, "Desk PC");
        // Each end stores the *other* end's key fingerprint: the phone must see the
        // hub's fingerprint and vice versa, otherwise the user cannot match the two
        // screens against the printed device names.
        assert_eq!(hub.fingerprint(), f.phone.fingerprint());
        assert_eq!(phone.fingerprint(), f.hub.fingerprint());
        assert_eq!(hub.sas_display().chars().filter(|c| c.is_ascii_digit()).count(), 6);
    }

    #[test]
    fn confirm_proves_key_possession_and_is_checked() {
        let f = fix("confirm");
        let (hub, phone) = paired(&f);
        let p = confirm_packet(&phone, 7, SEQ_CLASS_BIT | 1).unwrap();
        let (h, body) = hub.open(&p).unwrap();
        assert_eq!(h.kind, MsgKind::PairConfirm as u8);
        assert_eq!(h.stream, 7);
        assert!(check_confirm(&hub, &body).unwrap());
        // A forged token must not pass.
        assert!(!check_confirm(&hub, &[0u8; 16]).unwrap());
    }

    #[test]
    fn ready_negotiates_codec_and_buffer() {
        let f = fix("ready");
        let (hub, phone) = paired(&f);
        let p = ready_packet(&hub, 11, CodecId::Opus, 80, 96_000, SEQ_DIR_BIT | SEQ_CLASS_BIT | 1)
            .unwrap();
        let r = read_ready(&phone, &p).unwrap();
        assert_eq!(r.codec, CodecId::Opus as u8);
        assert_eq!(r.stream_id, 11);
        assert_eq!(r.buffer_ms, 80);
        assert_eq!(r.sample_rate, STANDARD_SAMPLE_RATE);
        assert_eq!(r.max_bitrate, 96_000);
    }

    #[test]
    fn a_different_session_cannot_read_a_sealed_ready() {
        let f = fix("wrongkey");
        let (hub, phone) = paired(&f);
        let mut rng = rand::thread_rng();
        // A second, unrelated source pairs with the same hub.
        let other = Identity::from_label("attacker");
        let (hs2, hello2) = source_hello(
            &other,
            DeviceId([2; 8]),
            "Evil",
            "android",
            CAP_ENCRYPTION,
            &mut rng,
        );
        let est = hub_establish(
            &f.hub,
            DeviceId([9; 8]),
            "Desk PC",
            CAP_ENCRYPTION,
            &hello2,
            None,
            &mut rng,
        )
        .unwrap();
        let other_session = source_finish(hs2, &est.ack, None).unwrap();
        let p = ready_packet(&hub, 1, CodecId::PcmS16, 80, 0, SEQ_DIR_BIT | SEQ_CLASS_BIT | 1)
            .unwrap();
        assert!(read_ready(&other_session, &p).is_err());
        // ... and the real peer can.
        assert!(read_ready(&phone, &p).is_ok());
    }

    #[test]
    fn a_source_hello_to_a_source_is_refused() {
        let f = fix("role-source");
        let mut rng = rand::thread_rng();
        let (hs, _) = source_hello(
            &f.phone,
            DeviceId([1; 8]),
            "A",
            "android",
            CAP_ENCRYPTION,
            &mut rng,
        );
        // Another phone's hello, not a hub's HelloAck.
        let peer_hello =
            hello_packet_raw(ROLE_SOURCE, &f.hub, DeviceId([2; 8]), "Other phone");
        let err = match source_finish(hs, &peer_hello, None) {
            Err(e) => e,
            Ok(_) => panic!("a hello from another source must be refused"),
        };
        assert!(format!("{err}").contains("role"), "{err}");
    }

    #[test]
    fn a_hub_reading_another_hub_as_peer_is_refused() {
        let f = fix("role-hub");
        let mut rng = rand::thread_rng();
        let hub_hello = hello_packet_raw(ROLE_HUB, &f.phone, DeviceId([3; 8]), "Other hub");
        let err = hub_establish(
            &f.hub,
            DeviceId([9; 8]),
            "Desk PC",
            CAP_ENCRYPTION,
            &hub_hello,
            None,
            &mut rng,
        )
        .unwrap_err();
        assert!(format!("{err}").contains("role"), "{err}");
    }

    #[test]
    fn a_stored_peer_with_a_new_key_is_flagged() {
        let f = fix("keychange");
        let (hub_session, _) = paired(&f);
        let rec = PeerRecord {
            device_id: hub_session.device_id,
            identity_pub: f.phone.public_bytes(),
            name: "Pixel 8".into(),
            platform: "android".into(),
            added_unix_ms: 0,
            last_seen_unix_ms: 0,
        };
        let mut disk = store(&f);
        disk.trust(rec.clone()).unwrap();
        drop(disk);

        // Same device id, different identity key.
        let impostor = Identity::from_label("new-phone");
        let mut rng = rand::thread_rng();
        let (_, hello) = source_hello(
            &impostor,
            DeviceId(rec.device_id),
            "Pixel 8",
            "android",
            CAP_ENCRYPTION,
            &mut rng,
        );
        let est = hub_establish(
            &f.hub,
            DeviceId([9; 8]),
            "Desk PC",
            CAP_ENCRYPTION,
            &hello,
            store(&f).get(&rec.device_id),
            &mut rng,
        )
        .unwrap();
        assert!(est.key_changed, "a swapped key must be visible to the hub");
        assert!(!est.is_new, "the device was seen before");
    }

    #[test]
    fn rejects_round_trip() {
        for r in [
            RejectReason::NotPaired,
            RejectReason::KeyChanged,
            RejectReason::Busy,
            RejectReason::VersionMismatch,
            RejectReason::RateLimited,
            RejectReason::UpdateRequired,
        ] {
            let p = reject_packet(r, 3);
            assert_eq!(read_reject(&p).unwrap(), r);
        }
    }

    #[test]
    fn sealed_control_messages_survive_the_round_trip() {
        let f = fix("control");
        let (hub, phone) = paired(&f);
        let p = seal_control(&phone, MsgKind::Stats, 5, SEQ_CLASS_BIT | 1, b"hello").unwrap();
        let (h, body) = hub.open(&p).unwrap();
        assert_eq!(h.kind, MsgKind::Stats as u8);
        assert_eq!(body, b"hello");
        assert!(h.encrypted());
    }

    #[test]
    fn hello_can_be_read_from_a_packet_or_raw_payload() {
        let f = fix("parse");
        let mut rng = rand::thread_rng();
        let (_, packet) = source_hello(
            &f.phone,
            DeviceId([4; 8]),
            "Pixel 8",
            "android",
            CAP_ENCRYPTION,
            &mut rng,
        );
        let h = read_hello(&packet).unwrap();
        assert_eq!(h.device_name, "Pixel 8");
        let raw = &packet[HEADER_LEN..];
        let h2 = Hello::read(&mut Reader::new(raw)).unwrap();
        assert_eq!(h.identity_pub, h2.identity_pub);
        assert!(can_encrypt(&h));
    }

    #[test]
    fn a_garbage_packet_is_not_mistaken_for_a_hello() {
        assert!(read_hello(&[7u8; 3]).is_err());
        assert!(read_reject(&[0u8; 40]).is_err());
    }
}
