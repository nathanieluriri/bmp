//! End-to-end tests for the Wi-Fi half of BMP: a source pairs with a hub over a
//! real UDP socket, audio crosses the wire, and the hub hands PCM to the audio
//! engine.
//!
//! These are the parts of the acceptance criteria that can be proved in a
//! container with no Bluetooth and no sound card:
//!
//! * AC 2 — discovery/pairing/approval, including the SAS the user reads on both
//!   screens.
//! * AC 3 / AC 4 — a block the source encodes is a block the engine is fed.
//! * AC 7 — goodbye, silence, reconnect and re-pair after a key change.
//! * AC 2 security — every audio datagram on the wire is authenticated, and
//!   anything unauthenticated never reaches the speakers.
//!
//! What they cannot prove is audible: see `docs/TESTING.md`.

use bmp_audio_engine::{AudioEngine, EngineConfig, FileSink};
use bmp_common::{
    decode_header, encode_packet_plain, DeviceId, Header, Identity,
    MsgKind, PcmFormat, RejectReason,
};
use bmp_networking::{
    select_codec, EngineSink, Hub, HubConfig, Sender, SenderConfig, SenderState, UdpLink,
};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PHONE: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
const OTHER: [u8; 8] = [9, 9, 9, 9, 9, 9, 9, 9];

fn store_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("bmp-stream-{tag}.json"))
}

/// A path with any previous run's store deleted, so counts start at zero.
fn fresh_path(tag: &str) -> PathBuf {
    let p = store_path(tag);
    let _ = std::fs::remove_file(&p);
    let _ = std::fs::remove_file(p.with_extension("tmp"));
    p
}

/// An engine that records what it would have played, so a test can look at it.
fn engine() -> Arc<Mutex<AudioEngine>> {
    let mut e = AudioEngine::new(
        EngineConfig::offline(),
        Box::new(FileSink::memory(PcmFormat::standard())),
    )
    .expect("engine");
    e.play().expect("play");
    Arc::new(Mutex::new(e))
}

fn render(eng: &Arc<Mutex<AudioEngine>>, ms: u64) -> Vec<f32> {
    let mut e = eng.lock().unwrap();
    e.render_ms(ms).expect("render");
    e.samples()
}

/// Start a hub on an ephemeral loopback port with its receive task running.
async fn spawn(tag: &str, cfg: HubConfig) -> (Arc<Hub>, Arc<Mutex<AudioEngine>>) {
    let eng = engine();
    let sink = Arc::new(EngineSink::new(eng.clone()));
    let hub = Arc::new(
        Hub::bind(
            cfg,
            Identity::from_label(&format!("hub-{tag}")),
            DeviceId(OTHER),
            fresh_path(tag),
            sink,
        )
        .await
        .expect("bind hub"),
    );
    let stop = Arc::new(AtomicBool::new(false));
    tokio::spawn(Arc::clone(&hub).run(stop));
    // Let the receive loop park on recv() before anything is sent to it.
    tokio::time::sleep(Duration::from_millis(20)).await;
    (hub, eng)
}

fn auto(port: u16) -> HubConfig {
    HubConfig {
        require_pairing: false,
        ..HubConfig::loopback(port)
    }
}

async fn sender(hub_addr: SocketAddr, tag: &str, approval: Duration) -> Sender {
    let link = UdpLink::bind_any(0).await.expect("bind sender");
    let mut cfg = SenderConfig::new(hub_addr, "Pixel 8");
    cfg.approval_timeout = approval;
    cfg.handshake_timeout = Duration::from_secs(3);
    let _ = tag;
    Sender::new(link, cfg)
}

/// A stereo tone, as one capture callback would hand to the sender.
fn tone(ms: usize, freq: f32) -> Vec<f32> {
    let n = 48 * ms;
    (0..n * 2)
        .map(|i| {
            let t = (i / 2) as f32 / 48_000.0;
            0.5 * (2.0 * std::f32::consts::PI * freq * t).sin()
        })
        .collect()
}

fn blocks(pcm: &[f32]) -> Vec<Vec<f32>> {
    bmp_networking::into_blocks(pcm.to_vec())
}

/// Number of playback slots the engine currently holds.
fn slots(eng: &Arc<Mutex<AudioEngine>>) -> usize {
    eng.lock().unwrap().source_ids().len()
}

// ---------------------------------------------------------------- pairing ----

#[tokio::test]
async fn a_phone_pairs_and_goes_live_without_any_ui_input() {
    let (hub, eng) = spawn("auto", auto(0)).await;
    let mut s = sender(hub.addr().unwrap(), "auto", Duration::from_secs(5)).await;

    let state = s
        .connect(&Identity::from_label("phone-auto"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    assert_eq!(state, SenderState::Live, "auto-accept must not wait for a click");
    assert_eq!(s.state(), SenderState::Live);
    assert_eq!(s.sas().len(), 6, "the SAS is always 6 digits");

    let peers = hub.peers();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].device_id, PHONE);
    assert_eq!(peers[0].platform, "android");
    assert_eq!(peers[0].name, "Pixel 8");
    assert!(peers[0].accepted);
    assert!(!peers[0].resumed, "first connection is not a resume");
    // Both screens show the same code, which is what the user compares.
    assert_eq!(peers[0].sas, s.sas());
    assert_eq!(hub.stats().streaming, 1);
    assert_eq!(slots(&eng), 1);
}

#[tokio::test]
async fn a_required_approval_blocks_the_stream_until_somebody_presses_allow() {
    // AC 2, the interactive half: nothing plays until the hub says so.
    let (hub, eng) = spawn("pair", HubConfig::loopback(0)).await;
    let mut s = sender(hub.addr().unwrap(), "pair", Duration::from_millis(400)).await;

    let state = s
        .connect(&Identity::from_label("phone-pair"), DeviceId(PHONE), None)
        .await
        .expect("handshake");
    assert_eq!(state, SenderState::AwaitingHub);
    assert!(!s.is_live());
    assert_eq!(hub.pending().len(), 1, "the hub must queue the pairing");
    assert!(hub.stats().streaming == 0);
    // A phone that has not been approved cannot stream at all.
    assert!(s.send_pcm(&tone(10, 440.0)).await.is_err());

    let dev = hub.pending()[0].0;
    // The code the hub shows is the code the phone shows.
    assert_eq!(hub.peer_for(dev.0).expect("pending peer").sas, s.sas());
    hub.accept(dev.0);

    assert!(
        s.wait_for_ready().await.expect("ready"),
        "the ready must arrive after the click"
    );
    assert!(s.is_live());
    assert_eq!(hub.stats().streaming, 1);
    assert!(hub.peer_for(dev.0).unwrap().accepted);

    // and audio actually flows once allowed
    for b in &blocks(&tone(200, 1_000.0)) {
        s.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(hub.peer_for(dev.0).unwrap().audio_packets >= 20);
    assert!(loud(&render(&eng, 120)), "audio must reach the sink");
}

#[tokio::test]
async fn denying_a_pairing_ends_it_and_leaves_the_hub_clean() {
    let (hub, _eng) = spawn("deny", HubConfig::loopback(0)).await;
    let mut s = sender(hub.addr().unwrap(), "deny", Duration::from_millis(300)).await;
    s.connect(&Identity::from_label("phone-deny"), DeviceId(PHONE), None)
        .await
        .expect("handshake");
    let dev = hub.pending()[0].0;
    hub.deny(dev.0);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(hub.peers().is_empty());
    assert!(hub.pending().is_empty());
    assert_eq!(hub.stats().rejected, 1);
}

#[tokio::test]
async fn a_second_source_is_refused_when_the_hub_is_full() {
    let cfg = HubConfig {
        max_sources: 1,
        ..auto(0)
    };
    let (hub, _eng) = spawn("busy", cfg).await;
    let mut a = sender(hub.addr().unwrap(), "busy", Duration::from_secs(4)).await;
    a.connect(&Identity::from_label("phone-1"), DeviceId(PHONE), None)
        .await
        .expect("first pairs");

    let mut b = sender(hub.addr().unwrap(), "busy", Duration::from_secs(4)).await;
    let err = b
        .connect(&Identity::from_label("phone-2"), DeviceId(OTHER), None)
        .await
        .expect_err("the hub is full");
    assert!(format!("{err}").contains("no free source slot"), "{err}");
    assert_eq!(hub.peers().len(), 1, "the refusal must not take a slot");
}

#[tokio::test]
async fn a_known_device_with_a_new_identity_key_is_refused() {
    // AC 7's security half: a re-pair is not silently accepted.
    let (hub, _eng) = spawn("keychange", HubConfig::loopback(0)).await;
    let mut s = sender(hub.addr().unwrap(), "keychange", Duration::from_millis(300)).await;
    let id = Identity::from_label("phone-real");
    s.connect(&id, DeviceId(PHONE), None).await.expect("handshake");
    let dev = hub.pending()[0].0;
    hub.accept(dev.0);
    assert!(s.wait_for_ready().await.unwrap());
    assert_eq!(hub.trusted().len(), 1, "approval writes the trust store");

    // Same device id, different long-term key: a stolen pairing must not work.
    let mut fake = sender(hub.addr().unwrap(), "keychange", Duration::from_secs(2)).await;
    let err = fake
        .connect(
            &Identity::from_label("phone-cloned"),
            DeviceId(PHONE),
            None,
        )
        .await
        .expect_err("a changed key must be refused");
    assert!(
        format!("{err}").contains("identity key"),
        "the user must be told why: {err}"
    );
    assert_eq!(hub.peers().len(), 1, "the impostor takes no slot");
    assert_eq!(hub.stats().rejected, 1);
}

// ------------------------------------------------------------------- audio ----

#[tokio::test]
async fn encoded_audio_crosses_the_wire_and_reaches_the_engine() {
    // AC 3 + AC 4, the machine-verifiable half of each.
    let (hub, eng) = spawn("audio", auto(0)).await;
    let mut s = sender(hub.addr().unwrap(), "audio", Duration::from_secs(5)).await;
    s.connect(&Identity::from_label("phone-audio"), DeviceId(PHONE), None)
        .await
        .expect("pair");

    let codec = s.stats().codec.expect("negotiated codec");
    assert_eq!(codec, select_codec(bmp_networking::CAPABILITIES, true));
    if cfg!(feature = "opus") {
        assert_eq!(codec, bmp_common::CodecId::Opus, "opus is the default");
        // One MTU is the reason: 34 byte header + ~120 byte payload << 1400.
        assert!(
            s.datagram_bytes() < bmp_common::MAX_PACKET_BYTES,
            "{codec:?} datagram is {} bytes",
            s.datagram_bytes()
        );
    }

    let sent = blocks(&tone(300, 1_000.0));
    let mut bytes = 0;
    for b in &sent {
        bytes += s.send_pcm(b).await.expect("send");
    }
    assert_eq!(bytes as u64, s.stats().bytes);
    assert_eq!(s.stats().packets as usize, sent.len());

    tokio::time::sleep(Duration::from_millis(150)).await;
    let peer = hub.peer_for(PHONE).expect("peer");
    assert_eq!(peer.audio_packets as usize, sent.len());
    assert!(peer.frames_in >= (sent.len() * 480) as u64, "{peer:?}");

    // The hub is not the only thing that must see it: the engine has to play it.
    let out = render(&eng, 300);
    assert!(loud(&out), "decoded audio must reach the output");
    assert!(
        hub.stats().auth_failures == 0,
        "clean stream must not fail authentication"
    );
}

#[tokio::test]
async fn pcm_fallback_also_reaches_the_engine() {
    // The non-Opus path must stay usable: it is what a build without libopus
    // gets, and what a phone with Opus disabled negotiates.
    let (hub, eng) = spawn("pcm", auto(0)).await;
    let link = UdpLink::bind_any(0).await.unwrap();
    let mut cfg = SenderConfig::new(hub.addr().unwrap(), "Pixel 8");
    cfg.prefer_opus = false;
    cfg.approval_timeout = Duration::from_secs(5);
    let mut s = Sender::new(link, cfg);
    s.connect(&Identity::from_label("phone-pcm"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    assert_eq!(s.stats().codec, Some(bmp_common::CodecId::PcmS16));

    for b in &blocks(&tone(120, 800.0)) {
        s.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    let out = render(&eng, 120);
    assert!(loud(&out));
    // PCM S16 is lossless to within one LSB at this amplitude.
    assert!(
        out.iter().any(|&s| (s - 0.5).abs() < 1.0 / 32_767.0),
        "s16 round trip should reproduce the peak exactly"
    );
}

#[tokio::test]
async fn unauthenticated_audio_is_dropped_and_stays_silent() {
    // A sender cannot be trusted because it says it is paired; the hub must not
    // play anything it cannot authenticate.
    let (hub, eng) = spawn("stranger", auto(0)).await;
    let mut h = Header::new(MsgKind::Audio, 1);
    h.seq = 1;
    let junk = encode_packet_plain(&h, &[7u8; 960]);
    let from = "127.0.0.1:55999".parse().unwrap();
    for _ in 0..10 {
        hub.handle_packet(&junk, from);
    }
    hub.poll();
    assert!(hub.peers().is_empty(), "a stranger cannot create a source");
    assert_eq!(slots(&eng), 0);
    assert!(quiet(&render(&eng, 60)), "nothing may be played");
    assert!(hub.stats().auth_failures > 0 || hub.stats().rejected > 0);
}

#[tokio::test]
async fn every_audio_datagram_on_the_wire_is_sealed() {
    // AC 2's crypto claim, stated directly: the header advertises encryption and
    // a single flipped payload bit destroys the packet.
    let (hub, _eng) = spawn("seal", auto(0)).await;
    let mut s = sender(hub.addr().unwrap(), "seal", Duration::from_secs(5)).await;
    s.connect(&Identity::from_label("phone-seal"), DeviceId(PHONE), None)
        .await
        .expect("pair");

    // Build the datagram the sender would have put on the wire.
    let packet = s
        .audio_datagram(&tone(10, 440.0))
        .expect("seal audio");
    let h = decode_header(&packet).expect("header");
    assert!(h.encrypted(), "FLAG_ENCRYPTED must be set: {h:?}");
    assert_eq!(h.kind, MsgKind::Audio as u8);
    assert_eq!(h.seq, 0);

    // The hub opens it...
    let (h2, body) = hub.open_from(PHONE, &packet).expect("authenticate");
    assert_eq!(h2.kind, MsgKind::Audio as u8);
    assert_eq!(h2.seq, 0);
    // payload_len counts the 16 byte GCM tag; open() returns only the plaintext.
    assert_eq!(body.len() + 16, h.payload_len as usize);
    assert!(body.iter().any(|&b| b != 0), "payload is the encoded block");

    // ... and refuses it once tampered with. The last byte is inside the tag.
    let mut bad = packet.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0x01;
    assert!(
        hub.open_from(PHONE, &bad).is_err(),
        "AES-GCM tag must fail on a flipped bit"
    );

    // Tampering with the *header* also fails: magic..ts_us is authenticated data,
    // so a relay cannot move the sequence number or the stream id.
    let mut bad = packet.clone();
    let seq_at = bmp_common::HEADER_LEN - 16;
    bad[seq_at] ^= 0x80;
    assert!(hub.open_from(PHONE, &bad).is_err(), "header must be bound");

    // A plaintext audio datagram with no session behind it is not audio.
    let mut forged = Header::new(MsgKind::Audio, 99);
    forged.seq = 0;
    let forged = encode_packet_plain(&forged, &[0u8; 48]);
    assert!(hub.open_from(PHONE, &forged).is_err());
}

// ----------------------------------------------------------- disconnecting ----

#[tokio::test]
async fn goodbye_releases_the_slot_and_reconnect_resumes_it() {
    // AC 7, the happy path: unplug the phone, plug it back in.
    let (hub, eng) = spawn("reconnect", auto(0)).await;
    let mut s = sender(hub.addr().unwrap(), "reconnect", Duration::from_secs(5)).await;
    let id = Identity::from_label("phone-reconnect");
    s.connect(&id, DeviceId(PHONE), None).await.expect("pair");
    for b in &blocks(&tone(100, 500.0)) {
        s.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let first = render(&eng, 100).len();
    assert!(first > 0, "the sink must have been asked for samples");

    s.disconnect().await.expect("goodbye");
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(hub.peers().is_empty(), "goodbye must release the slot");
    assert_eq!(hub.stats().streaming, 0);
    assert_eq!(slots(&eng), 0, "no orphaned source");

    // Reconnect with the same identity: no user interaction, one slot again.
    let mut s2 = sender(hub.addr().unwrap(), "reconnect", Duration::from_secs(5)).await;
    s2.connect(&id, DeviceId(PHONE), None).await.expect("re-pair");
    assert_eq!(hub.peers().len(), 1);
    assert!(hub.peer_for(PHONE).expect("peer").token_ok);

    // Stale audio was flushed, so the second stream starts from silence.
    let before = eng.lock().unwrap().samples().len();
    for b in &blocks(&tone(200, 500.0)) {
        s2.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    render(&eng, 200);
    let after = eng.lock().unwrap().samples();
    assert!(after.len() > before, "audio must resume after reconnect");
    assert!(!after[before..].iter().all(|&s| s == 0.0));
}

#[tokio::test]
async fn a_live_reconnect_reuses_the_slot_and_flushes_stale_audio() {
    // AC 7, the harder half: the phone roams to another access point and its UDP
    // address changes while the hub still holds the slot. The new session must take
    // the same playback slot and must not play the audio buffered before the drop.
    let (hub, eng) = spawn("resume", auto(0)).await;
    let id = Identity::from_label("phone-resume");
    let mut a = sender(hub.addr().unwrap(), "resume", Duration::from_secs(5)).await;
    a.connect(&id, DeviceId(PHONE), None).await.expect("pair");
    for b in &blocks(&tone(300, 1_000.0)) {
        a.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(loud(&render(&eng, 150)));

    // A second sender, same device id, without the first saying goodbye.
    let mut b = sender(hub.addr().unwrap(), "resume", Duration::from_secs(5)).await;
    b.connect(&id, DeviceId(PHONE), None).await.expect("reconnect");
    let peer = hub.peer_for(PHONE).expect("one peer");
    assert!(peer.resumed, "the existing slot must be taken over");
    assert_eq!(hub.peers().len(), 1, "no second slot for one phone");
    assert_eq!(slots(&eng), 1, "the engine must not grow a source");
    // The old stream is gone: the jitter buffer was reset at the handover.
    assert!(peer.audio_packets == 0 || peer.last_seq.is_none(), "{peer:?}");

    // and the new one plays
    for blk in &blocks(&tone(200, 250.0)) {
        b.send_pcm(blk).await.expect("send after reconnect");
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(loud(&render(&eng, 200)), "audio must resume");
}

#[tokio::test]
async fn a_replayed_hello_cannot_take_over_a_live_stream() {
    // A Hello travels in the clear, so anyone on the network can record one and send
    // it again. Only a peer that then proves it holds the session key may replace a
    // stream that is playing.
    let (hub, eng) = spawn("replay", auto(0)).await;
    let id = Identity::from_label("phone-replay");
    let mut phone = sender(hub.addr().unwrap(), "replay", Duration::from_secs(5)).await;
    phone.connect(&id, DeviceId(PHONE), None).await.expect("pair");
    for b in &blocks(&tone(100, 440.0)) {
        phone.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(80)).await;
    let before = hub.peer_for(PHONE).expect("live");

    let (_, recorded) = bmp_networking::pairing::source_hello(
        &id,
        DeviceId(PHONE),
        "Pixel 8",
        "android",
        bmp_networking::CAPABILITIES,
        &mut rand::thread_rng(),
    );
    let attacker: SocketAddr = "127.0.0.1:55998".parse().unwrap();
    for _ in 0..3 {
        hub.handle_packet(&recorded, attacker);
    }

    let after = hub.peer_for(PHONE).expect("still live");
    assert_eq!(after.addr, before.addr, "the stream must not follow the attacker");
    assert!(after.accepted && after.token_ok, "{after:?}");
    for b in &blocks(&tone(300, 440.0)) {
        phone.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(loud(&render(&eng, 200)), "the phone must still be heard");
}

#[tokio::test]
async fn a_replayed_ping_cannot_move_the_hub_to_another_address() {
    let (hub, _eng) = spawn("ping", auto(0)).await;
    let id = Identity::from_label("phone-ping");
    let tap = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let hub_addr = hub.addr().unwrap();
    let mut phone = sender(tap.local_addr().unwrap(), "ping", Duration::from_secs(5)).await;
    let seen = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        let mut source = None;
        while let Ok((n, from)) = tap.recv_from(&mut buf).await {
            let to = if from == hub_addr {
                source
            } else {
                source = Some(from);
                log.lock().unwrap().push(buf[..n].to_vec());
                Some(hub_addr)
            };
            if let Some(to) = to {
                let _ = tap.send_to(&buf[..n], to).await;
            }
        }
    });
    phone.connect(&id, DeviceId(PHONE), None).await.expect("pair");
    phone.keepalive().await.expect("ping");
    tokio::time::sleep(Duration::from_millis(60)).await;
    let before = hub.peer_for(PHONE).expect("live").addr;

    let recorded = seen.lock().unwrap().clone();
    assert!(recorded.len() >= 3, "hello, confirm and ping");
    for p in &recorded {
        hub.handle_packet(p, "127.0.0.1:55997".parse().unwrap());
    }
    assert_eq!(hub.peer_for(PHONE).expect("live").addr, before);
}

#[tokio::test]
async fn a_silent_source_is_timed_out_and_can_come_back() {
    // The Wi-Fi died without a goodbye: the hub must notice and free the slot,
    // otherwise the next reconnect is stuck behind a ghost.
    let cfg = HubConfig {
        drop_after: Duration::from_millis(200),
        startup_grace: Duration::from_millis(200),
        ..auto(0)
    };
    let (hub, _eng) = spawn("stale", cfg).await;
    let mut s = sender(hub.addr().unwrap(), "stale", Duration::from_secs(5)).await;
    s.connect(&Identity::from_label("phone-stale"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    assert_eq!(hub.peers().len(), 1);

    drop(s);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        hub.peers().is_empty() || hub.peer_for(PHONE).unwrap().stale,
        "the ghost slot must be reclaimed: {:?}",
        hub.peers()
    );

    let mut back = sender(hub.addr().unwrap(), "stale", Duration::from_secs(5)).await;
    back.connect(&Identity::from_label("phone-stale"), DeviceId(PHONE), None)
        .await
        .expect("reconnect");
    assert_eq!(hub.peers().len(), 1);
}

#[tokio::test]
async fn a_keepalive_keeps_the_hub_interested() {
    let cfg = HubConfig {
        drop_after: Duration::from_millis(400),
        ..auto(0)
    };
    let (hub, _eng) = spawn("keepalive", cfg).await;
    let mut s = sender(hub.addr().unwrap(), "keepalive", Duration::from_secs(5)).await;
    s.connect(&Identity::from_label("phone-ka"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    for _ in 0..6 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        s.keepalive().await.expect("ping");
    }
    assert_eq!(hub.peers().len(), 1, "pings must hold the slot open");
    assert!(hub.peer_for(PHONE).unwrap().packets > 1);
}

#[tokio::test]
async fn an_accepted_source_that_has_not_streamed_yet_gets_a_startup_grace() {
    // AC 1/5: the phone is paired and live, but the user is still working through
    // the Android capture-consent sheet, so no audio has arrived. The hub must not
    // release the slot inside drop_after, or the first datagrams land on a dead
    // session. Once audio has actually flowed, the tight drop_after comes back.
    let cfg = HubConfig {
        drop_after: Duration::from_millis(200),
        startup_grace: Duration::from_millis(1500),
        ..auto(0)
    };
    let (hub, _eng) = spawn("grace", cfg).await;
    let mut s = sender(hub.addr().unwrap(), "grace", Duration::from_secs(5)).await;
    s.connect(&Identity::from_label("phone-grace"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    assert_eq!(hub.peers().len(), 1);

    // Past drop_after but inside startup_grace: still held, waiting for consent.
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        hub.peers().len(),
        1,
        "a never-streamed source must survive drop_after during consent: {:?}",
        hub.peers(),
    );

    // Now it streams once, so going silent afterwards is a real loss and the tight
    // drop_after applies again.
    for b in &blocks(&tone(100, 500.0)) {
        s.send_pcm(b).await.expect("send");
    }
    drop(s);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(
        hub.peers().is_empty() || hub.peer_for(PHONE).unwrap().stale,
        "a source that streamed then went silent must still be reclaimed: {:?}",
        hub.peers(),
    );
}

#[tokio::test]
async fn a_source_reported_as_trusted_survives_a_hub_restart() {
    // The store is on disk, so "remember this device" survives the app closing.
    let tag = "restart";
    let (hub, _eng) = spawn(tag, HubConfig::loopback(0)).await;
    let mut s = sender(hub.addr().unwrap(), tag, Duration::from_millis(300)).await;
    let id = Identity::from_label("phone-disk");
    s.connect(&id, DeviceId(PHONE), None).await.expect("pair");
    let dev = hub.pending()[0].0;
    hub.accept(dev.0);
    assert!(s.wait_for_ready().await.unwrap());
    let trusted = hub.trusted();
    assert_eq!(trusted.len(), 1);
    assert_eq!(trusted[0].device_id, PHONE);
    assert_eq!(trusted[0].name, "Pixel 8");

    // A second hub on the same store file knows the phone already. This is what
    // makes "allow once, reconnect forever" survive closing the app.
    let eng2 = engine();
    let hub2 = Hub::bind(
        HubConfig::loopback(0),
        Identity::from_label(&format!("hub-{tag}")),
        DeviceId(OTHER),
        store_path("restart"),
        Arc::new(EngineSink::new(eng2)),
    )
    .await
    .expect("reopen store");
    assert_eq!(hub2.trusted().len(), 1);
    assert_eq!(hub2.fingerprint(), hub.fingerprint());
}

#[tokio::test]
async fn a_trusted_device_reconnects_after_a_hub_restart_without_asking_again() {
    // AC 7, the "restart both apps" half. The store is on disk, so a second hub
    // process must let an already-approved phone straight back in. There is no
    // accept() anywhere below: if the phone needs a second approval, or is left
    // waiting until it times out, this test has to fail.
    let path = fresh_path("restart-live");
    let id = Identity::from_label("phone-restart-live");

    async fn hub_on(path: PathBuf) -> (Arc<Hub>, Arc<Mutex<AudioEngine>>) {
        let eng = engine();
        let sink = Arc::new(EngineSink::new(eng.clone()));
        let hub = Arc::new(
            Hub::bind(
                HubConfig::loopback(0),
                Identity::from_label("hub-restart-live"),
                DeviceId(OTHER),
                path,
                sink,
            )
            .await
            .expect("bind hub"),
        );
        let stop = Arc::new(AtomicBool::new(false));
        tokio::spawn(Arc::clone(&hub).run(stop));
        tokio::time::sleep(Duration::from_millis(20)).await;
        (hub, eng)
    }

    // First run: pair, approve by hand, go live.
    let (hub, _eng) = hub_on(path.clone()).await;
    let mut s = sender(hub.addr().unwrap(), "restart-live", Duration::from_millis(600)).await;
    let state = s.connect(&id, DeviceId(PHONE), None).await.expect("handshake");
    assert_eq!(state, SenderState::AwaitingHub);
    let dev = hub.pending()[0].0;
    hub.accept(dev.0);
    assert!(
        s.wait_for_ready().await.expect("ready"),
        "the first, manual approval must work"
    );
    drop(s);

    // Second run: a brand new hub on the same store, and nobody to click Allow.
    let (hub2, eng2) = hub_on(path.clone()).await;
    let mut s2 = sender(hub2.addr().unwrap(), "restart-live", Duration::from_secs(2)).await;
    let state2 = s2.connect(&id, DeviceId(PHONE), None).await.expect("reconnect");
    assert!(
        state2 == SenderState::Live || s2.wait_for_ready().await.expect("ready"),
        "a device already in the trust store must not need a second approval (state {state2:?})"
    );
    assert!(s2.is_live());
    assert!(
        hub2.pending().is_empty(),
        "nothing should be left waiting for a click"
    );

    for b in &blocks(&tone(200, 1_000.0)) {
        s2.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(
        loud(&render(&eng2, 200)),
        "audio must resume after a hub restart"
    );
}

// ---------------------------------------------------------------- plumbing ----

/// Reject reasons are user-facing text, so they must not be empty or vague.
#[test]
fn reject_reasons_are_explainable() {
    for r in [
        RejectReason::NotPaired,
        RejectReason::KeyChanged,
        RejectReason::Busy,
        RejectReason::VersionMismatch,
        RejectReason::RateLimited,
    ] {
        let text = r.as_str();
        assert!(text.len() > 10, "{text:?}");
        assert!(text.chars().next().unwrap().is_ascii_lowercase());
    }
}

fn loud(out: &[f32]) -> bool {
    let mut n = 0usize;
    for window in out.chunks(480) {
        if bmp_common::peak(window) > 0.05 {
            n += 1;
        }
    }
    n >= 4
}

fn quiet(out: &[f32]) -> bool {
    out.iter().all(|&s| s.abs() < 1e-6)
}

