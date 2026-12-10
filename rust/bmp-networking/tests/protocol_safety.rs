//! Reproductions for the two protocol-safety defects the Phase A work order
//! describes.
//!
//! Both are written against the public API only, so they compile against the
//! tree as it stands and fail on behaviour rather than on a missing symbol. They
//! are expected to fail until the namespaced sequence counters, the replay guards
//! and the candidate handshakes land.

use bmp_audio_engine::{AudioEngine, EngineConfig, FileSink};
use bmp_common::{decode_header, DeviceId, Identity, MsgKind, PcmFormat};
use bmp_networking::{EngineSink, Hub, HubConfig, Sender, SenderConfig, SenderState, UdpLink};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

const PHONE: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
const OTHER: [u8; 8] = [9, 9, 9, 9, 9, 9, 9, 9];

// ------------------------------------------------------------------ harness --

fn store_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("bmp-safety-{tag}.json"))
}

fn fresh_path(tag: &str) -> PathBuf {
    let p = store_path(tag);
    let _ = std::fs::remove_file(&p);
    let _ = std::fs::remove_file(p.with_extension("tmp"));
    p
}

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

fn loud(out: &[f32]) -> bool {
    let mut n = 0usize;
    for window in out.chunks(480) {
        if bmp_common::peak(window) > 0.05 {
            n += 1;
        }
    }
    n >= 4
}

async fn spawn(tag: &str, cfg: HubConfig) -> (Arc<Hub>, Arc<Mutex<AudioEngine>>, Arc<AtomicBool>) {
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
    tokio::spawn(Arc::clone(&hub).run(Arc::clone(&stop)));
    tokio::time::sleep(Duration::from_millis(20)).await;
    (hub, eng, stop)
}

async fn sender(hub_addr: SocketAddr, approval: Duration) -> Sender {
    let link = UdpLink::bind_any(0).await.expect("bind sender");
    let mut cfg = SenderConfig::new(hub_addr, "Pixel 8");
    cfg.approval_timeout = approval;
    cfg.handshake_timeout = Duration::from_secs(3);
    Sender::new(link, cfg)
}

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

// -------------------------------------------------------------------- relay --

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dir {
    ToHub,
    ToPhone,
}

#[derive(Clone)]
struct Recorded {
    dir: Dir,
    bytes: Vec<u8>,
}

impl Recorded {
    fn header(&self) -> Option<bmp_common::Header> {
        decode_header(&self.bytes).ok()
    }

    fn kind(&self) -> Option<MsgKind> {
        self.header().and_then(|h| MsgKind::from_u8(h.kind).ok())
    }

    /// The kind, but only for a datagram that claims to be sealed.
    fn sealed_kind(&self) -> Option<MsgKind> {
        let h = self.header()?;
        if !h.encrypted() {
            return None;
        }
        MsgKind::from_u8(h.kind).ok()
    }
}

struct Relay {
    addr: SocketAddr,
    log: Arc<Mutex<Vec<Recorded>>>,
}

/// A UDP relay that records every datagram in both directions. Both ends talk to
/// it rather than to each other, so a test can read the wire exactly as a
/// sniffer on the LAN would.
async fn relay(hub_addr: SocketAddr) -> Relay {
    let sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.expect("bind relay"));
    let addr = sock.local_addr().expect("relay addr");
    let log: Arc<Mutex<Vec<Recorded>>> = Arc::new(Mutex::new(Vec::new()));
    let phone: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));

    let (s, l, p) = (Arc::clone(&sock), Arc::clone(&log), Arc::clone(&phone));
    tokio::spawn(async move {
        let mut buf = vec![0u8; 4096];
        while let Ok((n, from)) = s.recv_from(&mut buf).await {
            let bytes = buf[..n].to_vec();
            if from == hub_addr {
                l.lock().unwrap().push(Recorded {
                    dir: Dir::ToPhone,
                    bytes: bytes.clone(),
                });
                let to = *p.lock().unwrap();
                if let Some(to) = to {
                    let _ = s.send_to(&bytes, to).await;
                }
            } else {
                *p.lock().unwrap() = Some(from);
                l.lock().unwrap().push(Recorded {
                    dir: Dir::ToHub,
                    bytes: bytes.clone(),
                });
                let _ = s.send_to(&bytes, hub_addr).await;
            }
        }
    });

    Relay { addr, log }
}

async fn wait_for(relay: &Relay, what: impl Fn(&Recorded) -> bool) -> Recorded {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let found = relay.log.lock().unwrap().iter().find(|r| what(*r)).cloned();
        if let Some(r) = found {
            return r;
        }
        let kinds: Vec<Option<MsgKind>> = relay.log.lock().unwrap().iter().map(|r| r.kind()).collect();
        assert!(
            Instant::now() < deadline,
            "timed out waiting for a datagram; the relay saw {kinds:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn wait_for_count(relay: &Relay, want: usize, what: impl Fn(&Recorded) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let n = relay.log.lock().unwrap().iter().filter(|r| what(*r)).count();
        if n >= want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {want} matching datagrams, saw {n}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

// ----------------------------------------------------------------- A1 nonce --

/// The header sequence number is the AES-GCM nonce, so one session key must
/// never seal two different datagrams under one value.
#[tokio::test]
async fn one_session_never_seals_two_datagrams_under_one_sequence_number() {
    let (hub, _eng, stop) = spawn(
        "nonce",
        HubConfig {
            require_pairing: false,
            ..HubConfig::loopback(0)
        },
    )
    .await;
    let hub_addr = hub.addr().expect("hub addr");
    let relay = relay(hub_addr).await;

    let mut s = sender(relay.addr, Duration::from_secs(5)).await;
    let state = s
        .connect(&Identity::from_label("phone-nonce"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    assert_eq!(state, SenderState::Live);

    // Enough audio that the phone's own counter passes 1.
    for b in &blocks(&tone(120, 500.0)) {
        s.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(150)).await;

    // A resent Ready: approving a device that is already live sends it again.
    hub.accept(PHONE);
    wait_for_count(&relay, 2, |r| {
        r.dir == Dir::ToPhone && r.sealed_kind() == Some(MsgKind::Ready)
    })
    .await;

    // A shutdown Goodbye: the receive loop says goodbye to every live slot.
    stop.store(true, Ordering::Relaxed);
    wait_for(&relay, |r| {
        r.dir == Dir::ToPhone && r.sealed_kind() == Some(MsgKind::Goodbye)
    })
    .await;

    let log = relay.log.lock().unwrap().clone();
    let count = |dir: Dir, kind: MsgKind| {
        log.iter()
            .filter(|r| r.dir == dir && r.sealed_kind() == Some(kind))
            .count()
    };
    assert!(
        count(Dir::ToHub, MsgKind::PairConfirm) >= 1,
        "the phone must have proved key possession"
    );
    assert!(
        count(Dir::ToHub, MsgKind::Audio) >= 2,
        "the phone's audio counter must pass 1"
    );
    assert!(
        count(Dir::ToPhone, MsgKind::Ready) >= 2,
        "the test needs a resent Ready"
    );
    assert!(
        count(Dir::ToPhone, MsgKind::Goodbye) >= 1,
        "the test needs a shutdown Goodbye"
    );

    let mut seen: HashMap<(u32, u64), Recorded> = HashMap::new();
    for r in log.iter() {
        let Some(h) = r.header() else { continue };
        if !h.encrypted() {
            continue;
        }
        let key = (h.session, h.seq);
        let first = seen.entry(key).or_insert_with(|| r.clone());
        assert!(
            first.bytes == r.bytes,
            "one key sealed two different datagrams under session {:#010x} seq {:#018x}: \
             first {:?} {:?}, then {:?} {:?}. The sequence number is the AES-GCM nonce, \
             so a repeat leaks the keystream.",
            h.session,
            h.seq,
            first.dir,
            first.sealed_kind(),
            r.dir,
            r.sealed_kind(),
        );
    }
}

// ------------------------------------------------------------- A2 takeover --

/// A plaintext Hello is unauthenticated, so replaying one from another socket
/// must never be able to take over a live, trusted stream.
#[tokio::test]
async fn a_replayed_hello_cannot_take_over_a_trusted_stream() {
    let (hub, eng, stop) = spawn("takeover", HubConfig::loopback(0)).await;
    let hub_addr = hub.addr().expect("hub addr");
    let relay = relay(hub_addr).await;

    let mut s = sender(relay.addr, Duration::from_millis(400)).await;
    let state = s
        .connect(&Identity::from_label("phone-takeover"), DeviceId(PHONE), None)
        .await
        .expect("handshake");
    assert_eq!(state, SenderState::AwaitingHub);
    assert_eq!(hub.pending().len(), 1, "the hub must queue the pairing");

    let dev = hub.pending()[0].0;
    hub.accept(dev.0);
    assert!(
        s.wait_for_ready().await.expect("ready"),
        "the approval must reach the phone"
    );
    assert!(s.is_live());

    for b in &blocks(&tone(120, 500.0)) {
        s.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    let before = hub.peer_for(PHONE).expect("the phone must have a slot");
    assert!(before.token_ok && before.accepted, "{before:?}");
    assert!(
        before.frames_in > 0,
        "audio must be reaching the engine: {before:?}"
    );
    let live_addr = before.addr;

    // The phone's plaintext Hello, straight off the wire.
    let hello = wait_for(&relay, |r| r.dir == Dir::ToHub && r.kind() == Some(MsgKind::Hello)).await;

    // Replay it from a different socket.
    let attacker = UdpSocket::bind("127.0.0.1:0").await.expect("bind replay socket");
    let replay_addr = attacker.local_addr().expect("replay addr");
    assert_ne!(replay_addr, live_addr, "the replay must come from elsewhere");
    attacker
        .send_to(&hello.bytes, hub_addr)
        .await
        .expect("replay the hello");
    tokio::time::sleep(Duration::from_millis(300)).await;

    // Nothing may be approved without a verified confirm token.
    for p in hub.peers() {
        assert!(
            !p.accepted || p.token_ok,
            "a peer was accepted without proving key possession: {p:?}"
        );
    }

    // The live slot must not have been repointed at the other socket.
    let after = hub.peer_for(PHONE).expect("the real phone must still hold a slot");
    assert_eq!(
        after.addr, live_addr,
        "a replayed hello moved the live slot to {replay_addr}: {after:?}"
    );

    // The replaying socket must never be handed a sealed Ready.
    let mut buf = vec![0u8; 4096];
    let mut handed_ready = false;
    loop {
        let got = tokio::time::timeout(Duration::from_millis(200), attacker.recv_from(&mut buf)).await;
        match got {
            Ok(Ok((n, _))) => {
                let r = Recorded {
                    dir: Dir::ToPhone,
                    bytes: buf[..n].to_vec(),
                };
                if r.sealed_kind() == Some(MsgKind::Ready) {
                    handed_ready = true;
                }
            }
            _ => break,
        }
    }
    assert!(!handed_ready, "the replaying socket was handed a sealed Ready");

    // The real phone's audio must keep flowing.
    let frames = after.frames_in;
    for b in &blocks(&tone(120, 500.0)) {
        s.send_pcm(b).await.expect("send");
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let later = hub.peer_for(PHONE).expect("peer");
    assert!(
        later.frames_in > frames,
        "the replay stopped the real phone's audio: {later:?}"
    );
    assert!(
        loud(&render(&eng, 240)),
        "the real phone's audio must still be played"
    );

    stop.store(true, Ordering::Relaxed);
}
