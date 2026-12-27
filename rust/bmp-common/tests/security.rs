//! Integration tests for the pairing handshake and session crypto.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use bmp_common::protocol::{
    CAP_ENCRYPTION, CAP_OPUS, CodecId, Header, MsgKind, Reader, Ready, Writer, FLAG_ENCRYPTED,
    HEADER_LEN,
};
use bmp_common::security::*;
use rand::{rngs::StdRng, SeedableRng};
use std::path::PathBuf;

fn rng(seed: u64) -> StdRng {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&seed.to_le_bytes());
    b[8] = 0xA7;
    StdRng::from_seed(b)
}

fn identity(label: u8) -> Identity {
    Identity::from_label(&format!("bmp-test-identity-{label}"))
}

fn did(n: u8) -> DeviceId {
    DeviceId([n; 8])
}

/// Run a full handshake and return (source session, hub session).
fn pair(src: &Identity, hub: &Identity) -> (Session, Session) {
    let mut hs = Handshake::start(
        ROLE_SOURCE,
        src,
        did(1),
        "Pixel 8",
        "android",
        CAP_OPUS | CAP_ENCRYPTION,
        &mut rng(1),
    );
    let mut hh = Handshake::start(
        ROLE_HUB,
        hub,
        did(2),
        "DESKTOP-HUB",
        "windows",
        CAP_OPUS | CAP_ENCRYPTION,
        &mut rng(2),
    );

    let s_packet = hs.local_packet();
    let h_packet = hh.local_packet();

    // Both sides accept either a bare hello or a framed datagram.
    hs.peer_message(&h_packet).unwrap();
    hh.peer_message(&s_packet).unwrap();

    (hs.finish(None).unwrap(), hh.finish(None).unwrap())
}

#[test]
fn both_peers_derive_the_same_session() {
    let (s, h) = pair(&identity(3), &identity(4));
    assert_eq!(s.session_id, h.session_id);
    assert_eq!(s.sas_code, h.sas_code);
    assert_eq!(s.confirm_token(), h.confirm_token());
    assert!(s.verify_confirm(&h.confirm_token()));
    assert!(h.verify_confirm(&s.confirm_token()));
}

#[test]
fn sas_is_six_digits_and_peers_show_the_same_number() {
    let (s, h) = pair(&identity(5), &identity(6));
    assert_eq!(s.sas_display().len(), 6);
    assert_eq!(s.sas_display(), h.sas_display());
    assert!(s.sas_display().chars().all(|c| c.is_ascii_digit()));
}

#[test]
fn different_identity_pairs_produce_different_keys() {
    let (a, _) = pair(&identity(7), &identity(8));
    let (b, _) = pair(&identity(7), &identity(9));
    assert_ne!(a.session_id, b.session_id);
    assert_ne!(a.sas_code, b.sas_code);
}

#[test]
fn session_id_is_unique_per_connection_even_with_the_same_identities() {
    // Ephemeral keys differ per run, which is what stops a recorded handshake
    // being replayed to re-establish an old session.
    let src = identity(10);
    let hub = identity(11);
    let (s1, _) = pair(&src, &hub);
    let mut hs = Handshake::start(ROLE_SOURCE, &src, did(1), "a", "android", 0, &mut rng(99));
    let mut hh = Handshake::start(ROLE_HUB, &hub, did(2), "b", "windows", 0, &mut rng(88));
    let p1 = hs.local_packet();
    let p2 = hh.local_packet();
    hs.peer_message(&p2).unwrap();
    hh.peer_message(&p1).unwrap();
    let s2 = hs.finish(None).unwrap();
    assert_ne!(s1.session_id, s2.session_id);
}

#[test]
fn handshake_refuses_a_peer_claiming_our_role() {
    let a_id = identity(12);
    let b_id = identity(13);
    let mut a = Handshake::start(
        ROLE_SOURCE,
        &a_id,
        did(3),
        "a",
        "android",
        0,
        &mut rng(4),
    );
    let b = Handshake::start(
        ROLE_SOURCE,
        &b_id,
        did(4),
        "b",
        "android",
        0,
        &mut rng(4),
    );
    let err = a.peer_message(&b.local_packet()).unwrap_err();
    assert!(err.to_string().contains("role"), "got {err}");
}

#[test]
fn handshake_refuses_its_own_hello_on_loopback() {
    let src = identity(14);
    let mut a = Handshake::start(
        ROLE_SOURCE,
        &src,
        did(5),
        "a",
        "android",
        0,
        &mut rng(5),
    );
    let pkt = a.local_packet();
    assert!(a.peer_message(&pkt).is_err(), "self-hello must be rejected");
}

#[test]
fn finish_without_peer_hello_is_an_error_not_a_panic() {
    let src = identity(15);
    let a = Handshake::start(
        ROLE_SOURCE,
        &src,
        did(6),
        "a",
        "android",
        0,
        &mut rng(6),
    );
    assert!(a.finish(None).is_err());
}

#[test]
fn seal_open_roundtrip() {
    let (s, h) = pair(&identity(16), &identity(17));
    let payload = vec![1u8, 2, 3, 4, 5, 255];
    let mut hdr = Header::new(MsgKind::Audio, s.stream_id);
    hdr.seq = 42;
    hdr.ts_us = 1234;
    hdr.set_codec(CodecId::Opus);

    let wire = s.seal(hdr, &payload).unwrap();
    assert!(wire.len() > HEADER_LEN + payload.len(), "GCM tag expected");
    let (rh, pt) = h.open(&wire).unwrap();
    assert_eq!(pt, payload);
    assert_eq!(rh.seq, 42);
    assert_eq!(rh.ts_us, 1234);
    assert_eq!(rh.codec().unwrap(), CodecId::Opus);
    assert!(rh.encrypted());
    assert_eq!(rh.session, s.session_id);
}

#[test]
fn empty_payload_is_still_authenticated() {
    let (s, h) = pair(&identity(17), &identity(18));
    let hdr = Header::new(MsgKind::Keepalive, 1);
    let wire = s.seal(hdr, b"").unwrap();
    let (rh, pt) = h.open(&wire).unwrap();
    assert!(pt.is_empty());
    assert_eq!(rh.kind, MsgKind::Keepalive as u8);
}

#[test]
fn tampered_ciphertext_fails_authentication() {
    let (s, h) = pair(&identity(18), &identity(19));
    let mut hdr = Header::new(MsgKind::Audio, 1);
    hdr.seq = 7;
    let mut wire = s.seal(hdr, b"audio data").unwrap();
    let last = wire.len() - 1;
    wire[last] ^= 0x01;
    let err = h.open(&wire).unwrap_err();
    assert!(
        matches!(err, bmp_common::BmpError::AuthFailed { seq: Some(7) }),
        "expected AuthFailed, got {err:?}"
    );
}

#[test]
fn sequence_number_tampering_is_detected() {
    let (s, h) = pair(&identity(20), &identity(21));
    let mut hdr = Header::new(MsgKind::Audio, 1);
    hdr.seq = 100;
    let wire = s.seal(hdr, b"payload").unwrap();

    // seq occupies bytes 14..22, inside the AAD.
    let mut bad = wire.clone();
    bad[18] ^= 0x80;
    assert!(h.open(&bad).is_err(), "seq tamper must not verify");
}

#[test]
fn replay_of_an_old_packet_still_decrypts_but_seq_exposes_it() {
    // GCM alone cannot tell a replay from a live packet; the jitter buffer uses
    // the authenticated seq. This test pins that contract.
    let (s, h) = pair(&identity(22), &identity(23));
    let mut hdr = Header::new(MsgKind::Audio, 1);
    hdr.seq = 5;
    let wire = s.seal(hdr, b"x").unwrap();
    let (rh, _) = h.open(&wire).unwrap();
    assert!(Session::is_fresh_seq(None, rh.seq));
    assert!(Session::is_fresh_seq(Some(5), 6));
    assert!(!Session::is_fresh_seq(Some(5), 5), "duplicate");
    assert!(!Session::is_fresh_seq(Some(5), 4), "late");
}

#[test]
fn a_third_party_key_cannot_open_the_stream() {
    let src = identity(24);
    let (s, _h) = pair(&src, &identity(25));
    let (_s2, eve_session) = pair(&src, &identity(26));
    let mut hdr = Header::new(MsgKind::Audio, 1);
    hdr.seq = 1;
    let wire = s.seal(hdr, b"secret audio").unwrap();
    assert!(eve_session.open(&wire).is_err());
}

#[test]
fn wrong_session_id_is_rejected_before_decryption() {
    let (s, h) = pair(&identity(27), &identity(28));
    let mut hdr = Header::new(MsgKind::Audio, 1);
    hdr.seq = 1;
    let mut wire = s.seal(hdr, b"data").unwrap();
    wire[6] ^= 0xFF; // session id field
    let crc = crc16_over(&wire[0..32]);
    wire[32..34].copy_from_slice(&crc.to_be_bytes());
    let err = h.open(&wire).unwrap_err();
    assert!(matches!(err, bmp_common::BmpError::UnknownKeyId(_)), "got {err:?}");
}

fn crc16_over(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

#[test]
fn man_in_the_middle_changes_the_sas() {
    let honest_src = identity(30);
    let honest_hub = identity(31);
    let eve = identity(32);
    let mut r = rng(7);

    // Eve terminates both handshakes: she poses as a hub to the source and as a
    // source to the hub.
    let mut src_hs =
        Handshake::start(ROLE_SOURCE, &honest_src, did(10), "phone", "android", 0, &mut r);
    let mut eve_as_hub =
        Handshake::start(ROLE_HUB, &eve, did(11), "evil", "windows", 0, &mut r);
    let mut eve_as_src =
        Handshake::start(ROLE_SOURCE, &eve, did(12), "evil", "android", 0, &mut r);
    let mut hub_hs =
        Handshake::start(ROLE_HUB, &honest_hub, did(13), "hub", "windows", 0, &mut r);

    let a = src_hs.local_packet();
    let b = eve_as_hub.local_packet();
    let c = eve_as_src.local_packet();
    let d = hub_hs.local_packet();
    src_hs.peer_message(&b).unwrap();
    eve_as_hub.peer_message(&a).unwrap();
    eve_as_src.peer_message(&d).unwrap();
    hub_hs.peer_message(&c).unwrap();

    let src_sas = src_hs.finish(None).unwrap().sas_display();
    let hub_sas = hub_hs.finish(None).unwrap().sas_display();
    assert_ne!(
        src_sas, hub_sas,
        "SAS comparison is what makes a relay attack visible to the user"
    );
}

#[test]
fn identity_fingerprint_is_stable_and_distinct() {
    let a = identity(40);
    let b = identity(41);
    assert_eq!(a.fingerprint(), a.fingerprint());
    assert_ne!(a.fingerprint(), b.fingerprint());
    assert_eq!(a.fingerprint().len(), 19);
    assert_eq!(a.key_id(), a.key_id());
    assert_ne!(a.key_id(), b.key_id());
}

#[test]
fn identity_persists_and_reloads_with_the_same_public_key() {
    let dir = std::env::temp_dir().join(format!("bmp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hub.bmpkey");
    let _ = std::fs::remove_file(&path);

    let a = identity(42);
    a.save(&path).unwrap();
    let b = Identity::load(&path).unwrap();
    assert_eq!(a.public_bytes(), b.public_bytes());
    assert_eq!(a.fingerprint(), b.fingerprint());

    // Refusing to overwrite is deliberate: silent key loss breaks every peer.
    assert!(a.save(&path).is_err());

    std::fs::write(&path, "not-hex-at-all").unwrap();
    assert!(Identity::load(&path).is_err());
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn device_id_is_stable_across_restart_and_independent_of_the_key() {
    let dir = std::env::temp_dir().join(format!("bmp-test-did-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("device.id");

    let first = DeviceId::load_or_create(&path).unwrap();
    let second = DeviceId::load_or_create(&path).unwrap();
    assert_eq!(first, second, "device id must survive restarts");
    assert_eq!(first.hex().len(), 16);

    // A rotated identity key must not change the device id, so the hub still
    // recognises the device and can report the key change.
    let hub = identity(43);
    let phone = identity(44);
    let mut r = rng(21);
    let mut hs = Handshake::start(ROLE_SOURCE, &phone, first, "phone", "android", 0, &mut r);
    let hh = Handshake::start(ROLE_HUB, &hub, did(99), "hub", "windows", 0, &mut r);
    hs.peer_message(&hh.local_packet()).unwrap();
    let s = hs.finish(None).unwrap();
    // Session.device_id always names the *peer*, here the hub.
    assert_eq!(s.device_id, did(99).0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn load_or_create_identity_is_idempotent() {
    let dir = std::env::temp_dir().join(format!("bmp-test-oc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = dir.join("sub/id.bmpkey");
    let first = Identity::load_or_create(&p).unwrap();
    let second = Identity::load_or_create(&p).unwrap();
    assert_eq!(first.public_bytes(), second.public_bytes());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn peer_store_roundtrips_to_disk() {
    let dir = std::env::temp_dir().join(format!("bmp-test-peers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join("peers.json");

    let phone = identity(50);
    let rec = PeerRecord {
        device_id: did(64).0,
        identity_pub: phone.public_bytes(),
        name: "Pixel".into(),
        platform: "android".into(),
        added_unix_ms: 1,
        last_seen_unix_ms: 1,
    };

    let mut store = PeerStore::open(&path).unwrap();
    assert!(store.is_empty());
    store.trust(rec.clone()).unwrap();
    assert_eq!(store.len(), 1);
    assert_eq!(store.get(&rec.device_id).unwrap().name, "Pixel");
    assert!(!rec.fingerprint().is_empty());

    let reloaded = PeerStore::open(&path).unwrap();
    assert_eq!(reloaded.get(&rec.device_id).unwrap(), &rec);

    store.touch(&rec.device_id);
    assert!(store.get(&rec.device_id).unwrap().last_seen_unix_ms >= 1);

    assert!(store.untrust(&rec.device_id).unwrap());
    assert!(!store.untrust(&rec.device_id).unwrap(), "second removal is a no-op");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn known_peer_with_a_replaced_key_is_flagged() {
    let hub = identity(60);
    let rotated_hub = identity(61);
    let phone = identity(62);
    let device = did(77);

    // Record from the original pairing.
    let rec = PeerRecord {
        device_id: device.0,
        identity_pub: hub.public_bytes(),
        name: "DESKTOP-HUB".into(),
        platform: "windows".into(),
        added_unix_ms: 0,
        last_seen_unix_ms: 0,
    };

    let mut r = rng(9);
    let mut hs = Handshake::start(ROLE_SOURCE, &phone, did(78), "Pixel", "android", 0, &mut r);
    let hh = Handshake::start(ROLE_HUB, &rotated_hub, device, "DESKTOP-HUB", "windows", 0, &mut r);
    hs.peer_message(&hh.local_packet()).unwrap();
    let s = hs.finish(Some(&rec)).unwrap();
    assert!(s.key_changed, "same device, new identity key must be surfaced");
    assert!(!s.is_new_pair);
}

#[test]
fn known_peer_with_the_same_key_is_not_flagged() {
    let hub = identity(63);
    let phone = identity(64);
    let device = did(79);
    let rec = PeerRecord {
        device_id: device.0,
        identity_pub: hub.public_bytes(),
        name: "hub".into(),
        platform: "windows".into(),
        added_unix_ms: 0,
        last_seen_unix_ms: 0,
    };
    let mut r = rng(10);
    let mut hs = Handshake::start(ROLE_SOURCE, &phone, did(80), "Pixel", "android", 0, &mut r);
    let hh = Handshake::start(ROLE_HUB, &hub, device, "hub", "windows", 0, &mut r);
    hs.peer_message(&hh.local_packet()).unwrap();
    let s = hs.finish(Some(&rec)).unwrap();
    assert!(!s.key_changed);
    assert!(!s.is_new_pair, "a stored device is not a new pair");
    assert_eq!(s.device_id, device.0);
    assert_eq!(s.peer_name, "hub");
    assert_eq!(s.fingerprint(), rec.fingerprint());
}

#[test]
fn first_contact_is_marked_as_a_new_pair() {
    let (s, _h) = pair(&identity(65), &identity(66));
    assert!(s.is_new_pair);
    assert!(!s.key_changed);
}

#[test]
fn capabilities_are_negotiated_from_the_peer_hello() {
    let src = identity(70);
    let hub = identity(71);
    let mut r = rng(11);
    let mut hs = Handshake::start(
        ROLE_SOURCE,
        &src,
        did(81),
        "phone",
        "android",
        CAP_OPUS | CAP_ENCRYPTION,
        &mut r,
    );
    let hh = Handshake::start(ROLE_HUB, &hub, did(82), "hub", "windows", CAP_OPUS, &mut r);
    hs.peer_message(&hh.local_packet()).unwrap();
    let s = hs.finish(None).unwrap();
    assert!(s.supports(CAP_OPUS));
    assert!(!s.supports(CAP_ENCRYPTION), "hub did not advertise it");
    assert_eq!(s.peer_platform, "windows");
}

#[test]
fn ready_control_message_survives_the_wire() {
    let r = Ready {
        session_id: 1,
        stream_id: 2,
        codec: CodecId::Opus as u8,
        sample_rate: 48_000,
        channels: 2,
        max_bitrate: 128_000,
        buffer_ms: 80,
    };
    let mut w = Writer::new();
    r.write(&mut w);
    let back = Ready::read(&mut Reader::new(&w.finish())).unwrap();
    assert_eq!(back, r);
}

#[test]
fn nonce_is_unique_per_sequence_under_the_same_key() {
    // Same seq + same plaintext => same datagram. That is only safe because a
    // stream never reuses a seq, which the sender enforces and the receiver
    // checks. This test documents that dependency.
    let (s, _h) = pair(&identity(72), &identity(73));
    let mut hdr = Header::new(MsgKind::Audio, 1);
    hdr.seq = 9;
    let a = s.seal(hdr, b"same").unwrap();
    let b = s.seal(hdr, b"same").unwrap();
    assert_eq!(a, b);
    hdr.seq = 10;
    assert_ne!(a, s.seal(hdr, b"same").unwrap());
}

#[test]
fn foreign_key_cannot_decrypt_even_with_the_right_layout() {
    let (s, h) = pair(&identity(74), &identity(75));
    let mut hdr = Header::new(MsgKind::Audio, 1);
    hdr.seq = 1;
    hdr.set_codec(CodecId::PcmS16);
    let wire = s.seal(hdr, b"abc").unwrap();
    let (rh, _) = h.open(&wire).unwrap();
    assert!(rh.flags & FLAG_ENCRYPTED != 0);
    assert_eq!(rh.codec().unwrap(), CodecId::PcmS16);

    let cipher = Aes256Gcm::new_from_slice(&[0u8; 32]).unwrap();
    let nonce = aes_gcm::aead::generic_array::GenericArray::from_slice(&[0u8; 12]);
    assert!(cipher
        .decrypt(
            nonce,
            Payload {
                msg: &wire[HEADER_LEN..],
                aad: &wire[0..AAD_LEN]
            }
        )
        .is_err());
}

#[test]
fn control_packets_are_routed_by_kind() {
    assert!(MsgKind::Hello.is_control());
    assert!(MsgKind::PairConfirm.is_control());
    assert!(!MsgKind::Audio.is_control());
}

#[test]
fn directions_and_kinds_never_share_a_nonce() {
    // Same key, same sequence number, same plaintext: only the direction or the
    // kind differs. Equal ciphertext would mean the nonce was reused.
    let (s, h) = pair(&identity(90), &identity(91));
    let body = |w: Vec<u8>| w[HEADER_LEN..].to_vec();
    let mut audio = Header::new(MsgKind::Audio, 1);
    audio.seq = 1;
    let mut control = Header::new(MsgKind::Control, 1);
    control.seq = 1;
    let a = body(s.seal(audio, b"same plaintext").unwrap());
    let b = body(h.seal(audio, b"same plaintext").unwrap());
    let c = body(s.seal(control, b"same plaintext").unwrap());
    assert_ne!(a[..14], b[..14]);
    assert_ne!(a[..14], c[..14]);
}

#[test]
fn a_packet_reflected_to_its_sender_is_refused() {
    let (s, h) = pair(&identity(92), &identity(93));
    let mut hdr = Header::new(MsgKind::Goodbye, 1);
    hdr.seq = 4;
    let wire = s.seal(hdr, b"").unwrap();
    assert!(s.open(&wire).is_err());
    assert!(h.open(&wire).is_ok());
}

#[test]
fn redundant_frames_carry_their_own_sequence_numbers() {
    let p = bmp_common::pack_frames([&b"aa"[..], b"b", b"cccc"]);
    let got = bmp_common::unpack_frames(9, &p).unwrap();
    assert_eq!(got, vec![(7, &b"aa"[..]), (8, b"b"), (9, b"cccc")]);
    assert!(bmp_common::unpack_frames(1, &p).is_err(), "frame before the first");
    assert!(bmp_common::unpack_frames(9, &p[..5]).is_err(), "truncated");
    assert!(bmp_common::unpack_frames(9, &[]).is_err());
}

#[test]
fn controls_survive_the_wire_and_unknown_ones_are_refused() {
    use bmp_common::{Control, MediaCommand};
    for c in [
        Control::Paused { resume_at: 77 },
        Control::Media(MediaCommand::Next),
    ] {
        let mut w = Writer::new();
        c.write(&mut w);
        assert_eq!(Control::read(&mut Reader::new(&w.finish())).unwrap(), c);
    }
    assert!(Control::read(&mut Reader::new(&[9; 9])).is_err());
}

#[test]
fn an_older_peer_is_recognised_and_can_be_answered() {
    let ours = bmp_common::encode_packet_plain(&Header::new(MsgKind::Reject, 0), &[4, 2]);
    assert_eq!(bmp_common::foreign_version(&ours), None);
    let old = bmp_common::restamp_version(ours, 1);
    assert_eq!(bmp_common::foreign_version(&old), Some(1));
    assert!(bmp_common::decode_header(&old).is_err());
}
