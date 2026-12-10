//! Reproductions for the Phase B connection-state defects: the phone's view of
//! the link drifts away from the hub's, and nothing on either side notices.
//!
//! Every test here is written against the public API as it stands, so the failures
//! are behavioural rather than a missing symbol. Each one describes what the user
//! would have to be able to rely on: the phone may only claim what the hub has
//! confirmed, and a pairing that is merely waiting must survive the time it takes
//! a person to press a button.

use bmp_audio_engine::{AudioEngine, EngineConfig, FileSink};
use bmp_common::{decode_header, DeviceId, Identity, MsgKind, PcmFormat};
use bmp_networking::{EngineSink, Hub, HubConfig, Sender, SenderConfig, SenderState, UdpLink};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

const PHONE: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
const OTHER: [u8; 8] = [9, 9, 9, 9, 9, 9, 9, 9];

// ------------------------------------------------------------------ harness --

fn fresh_path(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("bmp-state-{tag}.json"));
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

async fn spawn(tag: &str, cfg: HubConfig) -> (Arc<Hub>, Arc<AtomicBool>) {
    let sink = Arc::new(EngineSink::new(engine()));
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
    (hub, stop)
}

/// Auto-accept, so a test can get to a live session without a UI.
fn auto() -> HubConfig {
    HubConfig {
        require_pairing: false,
        ..HubConfig::loopback(0)
    }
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

async fn stream(s: &mut Sender, ms: usize) {
    for b in &blocks(&tone(ms, 500.0)) {
        s.send_pcm(b).await.expect("send");
    }
}

// -------------------------------------------------------------------- relay --

/// A UDP relay that can be told to blackhole the hub's `Ready`, which is how a
/// lost datagram looks from the phone's side. The phone and the hub each talk only
/// to the relay, so the relay sees the wire as a sniffer on the LAN would.
struct Relay {
    addr: SocketAddr,
    drop_ready: Arc<AtomicBool>,
    saw: Arc<Mutex<Vec<Option<MsgKind>>>>,
}

impl Relay {
    fn allow(&self) {
        self.drop_ready.store(false, Ordering::Relaxed);
    }

    /// How many datagrams the hub sent actually reached the phone.
    fn delivered(&self, kind: MsgKind) -> usize {
        self.saw
            .lock()
            .unwrap()
            .iter()
            .filter(|k| **k == Some(kind))
            .count()
    }
}

async fn relay(hub_addr: SocketAddr, drop_ready: bool) -> Relay {
    let sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.expect("bind relay"));
    let addr = sock.local_addr().expect("relay addr");
    let drop_ready = Arc::new(AtomicBool::new(drop_ready));
    let saw: Arc<Mutex<Vec<Option<MsgKind>>>> = Arc::new(Mutex::new(Vec::new()));
    let phone: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));

    let (s, d, v, p) = (
        Arc::clone(&sock),
        Arc::clone(&drop_ready),
        Arc::clone(&saw),
        Arc::clone(&phone),
    );
    tokio::spawn(async move {
        let mut buf = vec![0u8; 4096];
        while let Ok((n, from)) = s.recv_from(&mut buf).await {
            let bytes = &buf[..n];
            let kind = decode_header(bytes)
                .ok()
                .and_then(|h| MsgKind::from_u8(h.kind).ok());
            if from == hub_addr {
                // Dropped on purpose: recorded, never delivered to the phone.
                if d.load(Ordering::Relaxed) && kind == Some(MsgKind::Ready) {
                    continue;
                }
                v.lock().unwrap().push(kind);
                let to = *p.lock().unwrap();
                if let Some(to) = to {
                    let _ = s.send_to(bytes, to).await;
                }
            } else {
                *p.lock().unwrap() = Some(from);
                let _ = s.send_to(bytes, hub_addr).await;
            }
        }
    });

    Relay {
        addr,
        drop_ready,
        saw,
    }
}

// ------------------------------------------------------------------- state ----

/// B1. Once the hub has released the slot, the phone must stop saying it is live:
/// today a live phone never reads its socket, so it goes on streaming into a
/// session nobody owns and every packet of it is rejected.
#[tokio::test]
async fn a_kicked_phone_stops_claiming_it_is_live() {
    let (hub, stop) = spawn("kick", auto()).await;
    let mut s = sender(hub.addr().expect("hub addr"), Duration::from_millis(500)).await;
    s.connect(&Identity::from_label("phone-kick"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    assert!(s.is_live());
    stream(&mut s, 100).await;

    hub.disconnect(PHONE);
    tokio::time::sleep(Duration::from_millis(200)).await;

    // Whatever the phone does next, it must notice. `wait_for_ready` is the call
    // the sender loop makes, and it is allowed to read: the hub has had its say.
    let live = s.wait_for_ready().await.unwrap_or(true);
    assert!(!live, "the hub released this phone and it still reports itself live");
    assert!(
        !matches!(s.state(), SenderState::Live),
        "a phone the hub kicked must not still claim it is streaming: {:?}",
        s.state()
    );
    assert!(
        s.send_pcm(&tone(10, 440.0)).await.is_err(),
        "audio sent after a kick cannot reach anyone"
    );

    stop.store(true, Ordering::Relaxed);
}

/// B2. A pairing that is waiting for a human must survive longer than the hub's
/// startup grace. Today the phone sends nothing while it waits, so the hub frees
/// the slot and a later Allow has nothing to approve.
#[tokio::test]
async fn a_phone_waiting_for_approval_keeps_its_slot_and_survives_a_late_allow() {
    let cfg = HubConfig {
        // Shortened so the test is quick: a phone that stays silent for this long
        // loses the slot, exactly as it would after the real 20 s.
        startup_grace: Duration::from_millis(600),
        ..HubConfig::loopback(0)
    };
    let (hub, stop) = spawn("late", cfg).await;
    let mut s = sender(hub.addr().expect("hub addr"), Duration::from_millis(300)).await;
    let state = s
        .connect(&Identity::from_label("phone-late"), DeviceId(PHONE), None)
        .await
        .expect("handshake");
    assert_eq!(state, SenderState::AwaitingHub);
    let sas = s.sas();
    assert_eq!(sas.len(), 6);

    // The user takes their time. This is what the sender loop does meanwhile.
    let waited = Instant::now();
    while waited.elapsed() < Duration::from_millis(900) {
        let _ = s.wait_for_ready().await;
    }
    assert_eq!(
        hub.peers().len(),
        1,
        "a phone that is still asking for approval lost its slot while it waited"
    );
    assert_eq!(
        hub.pending().len(),
        1,
        "the pairing must still be on the hub's list for the user to act on"
    );

    let dev = hub.pending()[0].0;
    hub.accept(dev.0);
    assert!(
        s.wait_for_ready().await.expect("ready"),
        "a late Allow must still start the stream"
    );
    assert!(s.is_live());
    assert_eq!(s.sas(), sas, "waiting for approval must not re-handshake");
    stream(&mut s, 100).await;
    assert!(hub.peer_for(PHONE).expect("peer").audio_packets > 0);

    stop.store(true, Ordering::Relaxed);
}

/// B3. `Ready` is one UDP datagram. If it is lost, the pairing is stranded unless
/// the phone asks again and the hub answers a repeat confirmation.
#[tokio::test]
async fn a_lost_ready_is_recovered_by_asking_again() {
    let (hub, stop) = spawn("lostready", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), true).await;
    let mut s = sender(wire.addr, Duration::from_millis(700)).await;
    let state = s
        .connect(&Identity::from_label("phone-lostready"), DeviceId(PHONE), None)
        .await
        .expect("handshake");
    assert_eq!(
        state,
        SenderState::AwaitingHub,
        "the ready was blackholed, so the phone cannot be live"
    );
    assert_eq!(wire.delivered(MsgKind::Ready), 0);
    assert!(
        hub.peer_for(PHONE).expect("slot").accepted,
        "the hub approved this phone; only the reply went missing"
    );

    wire.allow();
    let deadline = Instant::now() + Duration::from_secs(4);
    while !s.is_live() && Instant::now() < deadline {
        let _ = s.wait_for_ready().await;
    }
    assert!(
        s.is_live(),
        "a phone that never received its Ready must repeat the confirm, not wait forever"
    );
    assert!(wire.delivered(MsgKind::Ready) >= 1);

    stop.store(true, Ordering::Relaxed);
}

/// B4. A refusal must reach the phone as a refusal. Today the sender loop throws
/// away the error, so a person who pressed Deny leaves the phone showing "waiting
/// for approval" for the rest of the session.
#[tokio::test]
async fn a_refused_pairing_stops_saying_waiting_for_approval() {
    let (hub, stop) = spawn("refused", HubConfig::loopback(0)).await;
    let mut s = sender(hub.addr().expect("hub addr"), Duration::from_millis(400)).await;
    s.connect(&Identity::from_label("phone-refused"), DeviceId(PHONE), None)
        .await
        .expect("handshake");
    assert_eq!(s.state(), SenderState::AwaitingHub);
    let dev = hub.pending()[0].0;

    hub.deny(dev.0);
    tokio::time::sleep(Duration::from_millis(250)).await;
    let _ = s.wait_for_ready().await;

    assert!(
        !matches!(s.state(), SenderState::AwaitingHub),
        "the PC refused this pairing and the phone is still waiting for approval: {:?}",
        s.state()
    );
    assert!(
        matches!(s.state(), SenderState::Rejected(_)),
        "a refusal has to be shown as a refusal: {:?}",
        s.state()
    );
    assert!(s.send_pcm(&tone(10, 440.0)).await.is_err());

    stop.store(true, Ordering::Relaxed);
}
