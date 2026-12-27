//! The uplink against a hub over a network that loses, repeats and delays
//! datagrams, and against a hub that goes away.

use bmp_audio_engine::{AudioEngine, EngineConfig, FileSink, SourceSnapshot};
use bmp_common::{decode_header, DeviceId, Identity, MediaCommand, MsgKind, PcmFormat};
use bmp_networking::discovery::{discover_packet, read_announce};
use bmp_networking::uplink::UplinkConfig;
use bmp_networking::{
    broadcast_browse, EngineSink, Hub, HubConfig, SenderConfig, SenderState, UdpLink, Uplink,
    UplinkState,
};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

const PHONE: [u8; 8] = [1; 8];

struct Rig {
    hub: Arc<Hub>,
    engine: Arc<Mutex<AudioEngine>>,
    stop: Arc<AtomicBool>,
}

fn temp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("bmp-uplink-{tag}-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&p);
    p
}

impl Rig {
    async fn start(port: u16, store: PathBuf, auto: bool) -> Self {
        let mut e = AudioEngine::new(
            EngineConfig::offline(),
            Box::new(FileSink::memory(PcmFormat::standard())),
        )
        .unwrap();
        e.play().unwrap();
        let engine = Arc::new(Mutex::new(e));
        let cfg = HubConfig {
            require_pairing: !auto,
            ..HubConfig::loopback(port)
        };
        let hub = Arc::new(
            Hub::bind(
                cfg,
                Identity::from_label("hub-uplink"),
                DeviceId([7; 8]),
                store,
                Arc::new(EngineSink::new(engine.clone())),
            )
            .await
            .unwrap(),
        );
        let stop = Arc::new(AtomicBool::new(false));
        tokio::spawn(hub.clone().run(stop.clone()));
        Self { hub, engine, stop }
    }

    fn source(&self) -> SourceSnapshot {
        let s = self.engine.lock().unwrap().source_snapshots();
        s.into_iter().next().expect("a source")
    }

    fn render(&self, ms: u64) -> Vec<f32> {
        let mut e = self.engine.lock().unwrap();
        let from = e.samples().len();
        e.render_ms(ms).unwrap();
        e.samples()[from..].to_vec()
    }
}

fn uplink(hub: SocketAddr, pins: Option<PathBuf>, who: &str) -> Uplink {
    Uplink::spawn(UplinkConfig {
        sender: SenderConfig::new(hub, "Pixel 8"),
        identity: Identity::from_label(who),
        device_id: DeviceId(PHONE),
        pins,
    })
}

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn live(up: &Uplink) -> UplinkState {
    until("live", || up.state().state == SenderState::Live).await;
    up.state()
}

fn tone(block: usize) -> Vec<f32> {
    (0..480)
        .flat_map(|i| {
            let t = (block * 480 + i) as f32 / 48_000.0;
            let v = 0.5 * (t * 440.0 * std::f32::consts::TAU).sin();
            [v, v]
        })
        .collect()
}

async fn play(up: &Uplink, blocks: std::ops::Range<usize>) {
    for b in blocks {
        up.push(&tone(b));
        tokio::time::sleep(Duration::from_millis(4)).await;
    }
    tokio::time::sleep(Duration::from_millis(40)).await;
}

/// A relay in front of `hub` that forwards only what `pass` lets through.
/// `pass` gets the direction (true towards the hub), the kind and a running count.
async fn relay(
    hub: SocketAddr,
    pass: impl Fn(bool, MsgKind, usize) -> bool + Send + 'static,
) -> SocketAddr {
    let front = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let back = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = front.local_addr().unwrap();
    tokio::spawn(async move {
        let mut client = None;
        let mut seen = std::collections::HashMap::new();
        let (mut a, mut b) = (vec![0u8; 4096], vec![0u8; 4096]);
        loop {
            let (up, n) = tokio::select! {
                r = front.recv_from(&mut a) => { let (n, f) = r.unwrap(); client = Some(f); (true, n) }
                r = back.recv_from(&mut b) => (false, r.unwrap().0),
            };
            let bytes = if up { &a[..n] } else { &b[..n] };
            let kind = MsgKind::from_u8(decode_header(bytes).unwrap().kind).unwrap();
            let count = seen.entry((up, kind as u8)).or_insert(0usize);
            *count += 1;
            if !pass(up, kind, *count) {
                continue;
            }
            if up {
                back.send_to(bytes, hub).await.unwrap();
            } else if let Some(c) = client {
                front.send_to(bytes, c).await.unwrap();
            }
        }
    });
    addr
}

#[tokio::test]
async fn pairing_survives_losing_the_first_of_every_message() {
    let rig = Rig::start(0, temp("lossypair"), true).await;
    let via = relay(rig.hub.addr().unwrap(), |_, _, n| n > 1).await;
    let up = uplink(via, None, "phone-lossy");
    let s = live(&up).await;
    assert_eq!(s.reconnects, 0, "a lost datagram must not cost the session");
    assert_eq!(rig.hub.peers().len(), 1);
}

#[tokio::test]
async fn two_lost_datagrams_in_a_row_cost_no_audio() {
    let rig = Rig::start(0, temp("red"), true).await;
    let via = relay(rig.hub.addr().unwrap(), |_, kind, n| {
        kind != MsgKind::Audio || n % 5 == 0 || n % 5 > 2
    })
    .await;
    let up = uplink(via, None, "phone-red");
    live(&up).await;
    play(&up, 0..101).await;
    let s = rig.source();
    assert_eq!(s.lost_packets, 0);
    assert!(s.recovered_packets >= 35, "recovered {}", s.recovered_packets);
    assert!(s.frames_in >= 99 * 480, "{} frames", s.frames_in);
}

#[tokio::test]
async fn a_long_loss_is_counted_and_playback_goes_on() {
    let rig = Rig::start(0, temp("burst"), true).await;
    let via = relay(rig.hub.addr().unwrap(), |_, kind, n| {
        kind != MsgKind::Audio || !(20..26).contains(&n)
    })
    .await;
    let up = uplink(via, None, "phone-burst");
    live(&up).await;
    play(&up, 0..40).await;
    let s = rig.source();
    assert_eq!(s.lost_packets, 4, "six lost, two repeated later");
    let out = rig.render(300);
    assert!(out.iter().any(|s| s.abs() > 0.4));
}

#[tokio::test]
async fn pausing_the_player_silences_the_hub_at_once_and_resuming_brings_it_back() {
    let rig = Rig::start(0, temp("pause"), true).await;
    let up = uplink(rig.hub.addr().unwrap(), None, "phone-pause");
    live(&up).await;
    play(&up, 0..30).await;
    assert!(rig.source().depth_ms > 100, "something is queued");

    up.media_playing(false);
    up.push(&tone(31)); // still in the capture path when the player stopped
    until("the hub to pause", || rig.source().paused).await;
    assert!(rig.render(100)[960..].iter().all(|&s| s == 0.0));
    assert!(up.state().idle);

    up.media_playing(true);
    play(&up, 40..60).await;
    assert!(!rig.source().paused);
    assert!(rig.render(150).iter().any(|s| s.abs() > 0.4));
}

#[tokio::test]
async fn digital_silence_pauses_by_itself() {
    let rig = Rig::start(0, temp("silence"), true).await;
    let up = uplink(rig.hub.addr().unwrap(), None, "phone-silence");
    live(&up).await;
    play(&up, 0..10).await;
    for _ in 0..40 {
        up.push(&[0.0; 960]);
    }
    until("the hub to pause", || rig.source().paused).await;
    let sent = up.state().packets;
    for _ in 0..20 {
        up.push(&[0.0; 960]);
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(up.state().packets, sent, "silence is not worth sending");
    play(&up, 10..20).await;
    assert!(!rig.source().paused);
}

#[tokio::test]
async fn holding_from_the_hub_is_immediate_and_reaches_the_player() {
    let rig = Rig::start(0, temp("hold"), true).await;
    let up = uplink(rig.hub.addr().unwrap(), None, "phone-hold");
    live(&up).await;
    play(&up, 0..30).await;
    rig.hub.hold(PHONE, true);
    assert!(rig.source().held, "held before any packet travels");
    assert!(rig.render(50)[960..].iter().all(|&s| s == 0.0));
    let mut got = None;
    until("the media key", || {
        got = got.or(up.take_media());
        got.is_some()
    })
    .await;
    assert_eq!(got, Some(MediaCommand::Pause));
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(up.take_media(), None, "repeats must press the key once");
}

#[tokio::test]
async fn the_uplink_comes_back_by_itself_when_the_hub_restarts() {
    let store = temp("restart");
    let rig = Rig::start(0, store.clone(), false).await;
    let addr = rig.hub.addr().unwrap();
    let up = uplink(addr, Some(temp("restart-pins")), "phone-restart");
    until("a pending pairing", || rig.hub.peer_for(PHONE).is_some_and(|p| p.token_ok)).await;
    until("the code to show", || !up.state().sas.is_empty()).await;
    assert_eq!(up.state().sas, rig.hub.peer_for(PHONE).unwrap().sas);
    rig.hub.accept(PHONE);
    live(&up).await;
    assert!(up.state().rtt_ms.is_some() || up.state().packets == 0);

    rig.stop.store(true, Ordering::Relaxed);
    until("the loss to be noticed", || up.state().state != SenderState::Live).await;
    drop(rig);
    let mut again = None;
    for _ in 0..50 {
        if UdpLink::bind(addr).await.is_ok() {
            again = Some(Rig::start(addr.port(), store.clone(), false).await);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let rig = again.expect("port free again");
    live(&up).await;
    assert!(up.state().reconnects >= 1);
    play(&up, 0..20).await;
    assert!(rig.source().frames_in > 0);
}

#[tokio::test]
async fn a_disconnect_from_the_hub_is_final() {
    let rig = Rig::start(0, temp("kick"), true).await;
    let up = uplink(rig.hub.addr().unwrap(), None, "phone-kick");
    live(&up).await;
    rig.hub.disconnect(PHONE);
    until("the uplink to stop", || up.stopped()).await;
    assert!(up.state().error.unwrap().contains("disconnected"));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rig.hub.peers().is_empty(), "it must not sneak back in");
}

#[tokio::test]
async fn an_impostor_hub_is_refused_once_the_real_one_is_known() {
    let pins = temp("pins");
    let rig = Rig::start(0, temp("pins-hub"), true).await;
    let up = uplink(rig.hub.addr().unwrap(), Some(pins.clone()), "phone-pins");
    live(&up).await;
    up.stop();

    let mut e = AudioEngine::new(
        EngineConfig::offline(),
        Box::new(FileSink::memory(PcmFormat::standard())),
    )
    .unwrap();
    e.play().unwrap();
    let fake = Arc::new(
        Hub::bind(
            HubConfig {
                require_pairing: false,
                ..HubConfig::loopback(0)
            },
            Identity::from_label("somebody-else"),
            DeviceId([7; 8]),
            temp("pins-fake"),
            Arc::new(EngineSink::new(Arc::new(Mutex::new(e)))),
        )
        .await
        .unwrap(),
    );
    tokio::spawn(fake.clone().run(Arc::default()));
    let up = uplink(fake.addr().unwrap(), Some(pins), "phone-pins");
    until("a refusal", || up.stopped()).await;
    assert!(up.state().error.unwrap().contains("identity key"));
}

#[tokio::test]
async fn a_hub_answers_a_broadcast_probe_but_never_amplifies_it() {
    let rig = Rig::start(0, temp("probe"), true).await;
    let addr = rig.hub.addr().unwrap();
    let found = broadcast_browse(&[addr], Duration::from_millis(300)).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].addr, addr);
    assert_eq!(found[0].fingerprint, rig.hub.fingerprint());

    let s = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let ask = discover_packet();
    s.send_to(&ask, addr).await.unwrap();
    let mut buf = [0u8; 1024];
    let (n, from) = s.recv_from(&mut buf).await.unwrap();
    assert!(n < ask.len());
    assert!(read_announce(&buf[..n], from).is_ok());
}
