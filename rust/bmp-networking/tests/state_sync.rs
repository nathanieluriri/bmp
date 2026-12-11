//! Reproductions for the Phase B connection-state defects: the phone's view of
//! the link drifts away from the hub's, and nothing on either side notices.
//!
//! Every test here is written against the public API as it stands, so the failures
//! are behavioural rather than a missing symbol. The exceptions are deliberate and named
//! at the test: item 7's one UI state word, item 9's one health value and item 4's jitter
//! figure are new API, and their absence is the defect.
//!
//! Each one describes what the user would have to be able to rely on: the phone may
//! only claim what the hub has confirmed, and a pairing that is merely waiting must
//! survive the time it takes a person to press a button.

use bmp_audio_engine::{AudioEngine, EngineConfig, FileSink};
use bmp_common::{
    decode_header, DeviceId, EndReason, Health, Identity, MsgKind, PcmFormat, RejectReason,
};
use bmp_networking::pairing::reject_packet;
use bmp_networking::{
    spawn_source, EngineSink, Hub, HubConfig, Sender, SenderConfig, SenderState, SourceHandle,
    UiState, UdpLink,
};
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

/// The same phone run the way an app runs it: one task owns the socket, and this side only ever
/// reads what that task published. The repair ladder cannot live in `Sender`, because a new
/// handshake needs the identity and the trust record, and a `Sender` deliberately holds neither.
///
/// `approval` is how long that task will wait for a person to press Allow, so a generous value is
/// free here: the wait ends the moment the session is live, and these tests auto-accept. The thing
/// that has to be short is the handshake. A repair attempt against a PC that is gone comes back on
/// its own timeout, and a test measuring the pace of several attempts would otherwise spend its
/// whole budget sitting inside one of them.
async fn source(hub_addr: SocketAddr, tag: &str, approval: Duration) -> SourceHandle {
    let link = UdpLink::bind_any(0).await.expect("bind sender");
    let mut cfg = SenderConfig::new(hub_addr, format!("Pixel 8 {tag}"));
    cfg.approval_timeout = approval;
    cfg.handshake_timeout = Duration::from_millis(400);
    spawn_source(
        link,
        cfg,
        Arc::new(Identity::from_label(&format!("phone-{tag}"))),
        DeviceId(PHONE),
        None,
    )
}

/// Poll a claim until it holds or the bound runs out. Sleeping with `tokio` rather than the
/// thread is not a detail: the owner task and the hub task are the only reason anything moves
/// here, and a blocked runtime thread would make these fail for the wrong reason.
async fn reaches(what: impl Fn() -> bool, within: Duration) -> bool {
    let until = Instant::now() + within;
    loop {
        if what() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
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

/// How many audio packets the hub has counted so far. The hub reads its socket on its
/// own task, so a claim about what it received has to wait for that task instead of
/// assuming it already ran; the bound is generous, not a substitute for the assertion.
async fn audio_at(hub: &Hub, dev: [u8; 8]) -> u64 {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let got = hub.peer_for(dev).map(|p| p.audio_packets).unwrap_or(0);
        if got > 0 || Instant::now() >= until {
            return got;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

// -------------------------------------------------------------------- relay --

/// A UDP relay that can be told to blackhole the hub's `Ready`, which is how a
/// lost datagram looks from the phone's side. The phone and the hub each talk only
/// to the relay, so the relay sees the wire as a sniffer on the LAN would.
struct Relay {
    addr: SocketAddr,
    drop_ready: Arc<AtomicBool>,
    drop_confirm: Arc<AtomicBool>,
    mute: Arc<AtomicBool>,
    mute_up: Arc<AtomicBool>,
    saw: Arc<Mutex<Vec<Option<MsgKind>>>>,
    /// What the phone put on the wire, and when. The time is what makes a claim about pace
    /// possible: a count can show that a phone asked again, only the spacing shows whether it
    /// is backing off or hammering.
    sent: Arc<Mutex<Vec<(Option<MsgKind>, Instant)>>>,
    /// The newest heartbeat the relay let through, kept whole. A sniffer on the LAN gets the same
    /// thing for nothing, and it does not need the session key to send it back.
    kept: Arc<Mutex<Option<Vec<u8>>>>,
    sock: Arc<UdpSocket>,
    phone: Arc<Mutex<Option<SocketAddr>>>,
}

impl Relay {
    fn allow(&self) {
        self.drop_ready.store(false, Ordering::Relaxed);
    }

    /// Never let the phone's proof of key possession reach the PC. The handshake still
    /// completes, so the PC holds a candidate it will age out, but nothing ever turns it
    /// into a session the user could act on.
    fn set_drop_confirm(&self, on: bool) {
        self.drop_confirm.store(on, Ordering::Relaxed);
    }

    /// Stop delivering anything the hub sends, in both directions of the pairing: a
    /// phone keeps transmitting, but the PC might as well not exist.
    fn set_mute(&self, on: bool) {
        self.mute.store(on, Ordering::Relaxed);
    }

    /// Stop delivering what the phone sends, while the PC goes on answering. The
    /// uplink is dead and the control link is not: the case a screen must never call
    /// streaming, because no audio anyone will hear is moving.
    fn set_mute_up(&self, on: bool) {
        self.mute_up.store(on, Ordering::Relaxed);
    }

    /// Put one datagram on the wire to the phone, sent from the address the phone believes.
    /// The relay *is* the hub as far as this sender is configured, so a test can hand the
    /// phone something the PC never sent. That is not a cheat: so can anything else on the
    /// LAN, which is exactly why plaintext has to be treated as evidence and not a verdict.
    async fn to_phone(&self, bytes: &[u8]) {
        let Some(to) = *self.phone.lock().unwrap() else {
            panic!("the phone never spoke through this relay");
        };
        self.sock.send_to(bytes, to).await.expect("inject");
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

    /// How many datagrams of this kind the phone put on the wire. Recorded as the phone sends,
    /// so it still counts when a test has blackholed the uplink: the question a probe raises is
    /// whether the phone asked, not whether anyone bothered to answer.
    fn sent_up(&self, kind: MsgKind) -> usize {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| *k == Some(kind))
            .count()
    }

    /// When the phone put a datagram of this kind on the wire, oldest first.
    fn sent_at(&self, kind: MsgKind) -> Vec<Instant> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| *k == Some(kind))
            .map(|(_, at)| *at)
            .collect()
    }

    /// One sealed heartbeat this hub actually sent, or `None` until it has sent one. Handing it
    /// back to the phone later is the replay, and the replay is the case a guard has to survive.
    fn captured_status(&self) -> Option<Vec<u8>> {
        self.kept.lock().unwrap().clone()
    }
}

async fn relay(hub_addr: SocketAddr, drop_ready: bool) -> Relay {
    let sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.expect("bind relay"));
    let addr = sock.local_addr().expect("relay addr");
    let drop_ready = Arc::new(AtomicBool::new(drop_ready));
    let drop_confirm = Arc::new(AtomicBool::new(false));
    let mute = Arc::new(AtomicBool::new(false));
    let mute_up = Arc::new(AtomicBool::new(false));
    let saw: Arc<Mutex<Vec<Option<MsgKind>>>> = Arc::new(Mutex::new(Vec::new()));
    let sent: Arc<Mutex<Vec<(Option<MsgKind>, Instant)>>> = Arc::new(Mutex::new(Vec::new()));
    let kept: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
    let phone: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));

    let (s, d, dc, m, mu, v, up, k, p) = (
        Arc::clone(&sock),
        Arc::clone(&drop_ready),
        Arc::clone(&drop_confirm),
        Arc::clone(&mute),
        Arc::clone(&mute_up),
        Arc::clone(&saw),
        Arc::clone(&sent),
        Arc::clone(&kept),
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
                if m.load(Ordering::Relaxed) {
                    continue;
                }
                v.lock().unwrap().push(kind);
                if kind == Some(MsgKind::Status) {
                    *k.lock().unwrap() = Some(bytes.to_vec());
                }
                let to = *p.lock().unwrap();
                if let Some(to) = to {
                    let _ = s.send_to(bytes, to).await;
                }
            } else {
                *p.lock().unwrap() = Some(from);
                up.lock().unwrap().push((kind, Instant::now()));
                if dc.load(Ordering::Relaxed) && kind == Some(MsgKind::PairConfirm) {
                    continue;
                }
                if mu.load(Ordering::Relaxed) {
                    continue;
                }
                let _ = s.send_to(bytes, hub_addr).await;
            }
        }
    });

    Relay {
        addr,
        drop_ready,
        drop_confirm,
        mute,
        mute_up,
        saw,
        sent,
        kept,
        sock,
        phone,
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
    assert_eq!(s.ui_state(), UiState::WaitingForApproval);
    assert!(
        s.ui_state().shows_pairing_code(),
        "a pairing waiting on a human is the only moment the code is the whole screen"
    );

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
    let heard = audio_at(&hub, PHONE).await;
    assert!(
        heard > 0,
        "the hub allowed this phone and then dropped every packet it sent"
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 3 and item 5, the half nobody presses anything for. A phone that is waiting keeps
/// its slot warm by pinging, which is what item 3 asked for, and the hub's approval row
/// separately runs out at `pending_ttl`. Today only the row goes: the session is left
/// holding an engine source, and the phone goes on reporting "waiting for approval" with
/// its 6 digit code for a pairing the PC has already forgotten. The pairing has to end on
/// both screens, and the phone has to be told which clock beat it.
#[tokio::test]
async fn a_pairing_nobody_answers_expires_on_both_screens() {
    let cfg = HubConfig {
        require_pairing: true,
        // The real clock is 60 s; the only thing being tested is that the row and the
        // session end together, so a short one is honest here. `startup_grace` stays at
        // its default 20 s, which this phone's 250 ms pings comfortably beat: the
        // expiring pairing is the subject, not a phone that went silent.
        pending_ttl: Duration::from_millis(400),
        ..HubConfig::loopback(0)
    };
    let (hub, stop) = spawn("expire", cfg).await;
    let mut s = sender(hub.addr().expect("hub addr"), Duration::from_millis(300)).await;
    s.connect(&Identity::from_label("phone-expire"), DeviceId(PHONE), None)
        .await
        .expect("handshake");
    assert_eq!(s.state(), SenderState::AwaitingHub);
    assert_eq!(hub.stats().pending_pairings, 1, "the PC is offering this pairing");
    assert_eq!(hub.stats().peers, 1, "and it holds a slot for it");

    // The human never answers. This is what the phone's own loop does meanwhile.
    let until = Instant::now() + Duration::from_millis(1_200);
    while Instant::now() < until && !matches!(s.state(), SenderState::Disconnected(_)) {
        s.pump(Duration::from_millis(100)).await;
    }

    assert_eq!(
        hub.stats().pending_pairings, 0,
        "the PC's own pairing clock must run out on an unanswered request"
    );
    assert!(
        matches!(s.state(), SenderState::Disconnected(EndReason::Expired)),
        "the PC forgot this pairing and told the phone nothing: state {:?}, rows {}, slots {}",
        s.state(),
        hub.pending().len(),
        hub.stats().peers
    );
    assert_eq!(
        s.ui_state(),
        UiState::Ended(EndReason::Expired),
        "an expired pairing has to read as finished, not as a link that might come back"
    );
    assert!(
        !s.ui_state().shows_pairing_code(),
        "the PC cannot allow this pairing any more, and the code is still on the screen"
    );
    assert_eq!(
        hub.stats().peers, 0,
        "a pairing nobody answered is still squatting on a source slot"
    );
    assert!(
        s.send_pcm(&tone(10, 440.0)).await.is_err(),
        "a phone cannot promise audio for a pairing that expired"
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 5's last silent removal, and item 7's wrong word. A handshake that never proves
/// key possession is bounded by `candidate_ttl`, and the PC has been holding one the whole
/// time. Today the candidate simply disappears, so the phone's next ping draws a plaintext
/// `Reject` from an address that now owns nothing, and a phone that is not live has no
/// reason to distrust that: it ends as *refused*. Nothing refused it. The PC aged a pairing
/// out, and the phone has to hear that from the PC rather than infer the wrong thing from a
/// stranger's silence.
#[tokio::test]
async fn a_candidate_that_ages_out_is_told_rather_than_refused() {
    let cfg = HubConfig {
        // The real ceiling is 15 s for a handshake that never proves its key. Only the
        // ending is under test, so a short one is honest here, and the phone's 250 ms
        // pings make the difference between being told and being refused.
        candidate_ttl: Duration::from_millis(400),
        ..HubConfig::loopback(0)
    };
    let (hub, stop) = spawn("agedcand", cfg).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    wire.set_drop_confirm(true);
    let mut s = sender(wire.addr, Duration::from_millis(300)).await;
    s.connect(&Identity::from_label("phone-aged"), DeviceId(PHONE), None)
        .await
        .expect("handshake");
    assert_eq!(s.state(), SenderState::AwaitingHub);
    assert_eq!(hub.candidate_count(), 1, "the PC is holding this handshake");
    assert_eq!(
        hub.stats().pending_pairings, 0,
        "an unconfirmed handshake is not something a user can allow"
    );
    assert_eq!(hub.stats().peers, 0, "and it owns no source slot");

    let until = Instant::now() + Duration::from_millis(1_200);
    while Instant::now() < until && !matches!(s.state(), SenderState::Disconnected(_)) {
        s.pump(Duration::from_millis(100)).await;
    }

    assert_eq!(hub.candidate_count(), 0, "the PC aged this handshake out");
    assert!(
        !matches!(s.state(), SenderState::Rejected(_)),
        "nobody refused this phone, and it is reporting a refusal: {:?}",
        s.state()
    );
    assert!(
        matches!(s.state(), SenderState::Disconnected(EndReason::Expired)),
        "a pairing the PC aged out has to arrive as the PC saying so: {:?}",
        s.state()
    );
    assert_eq!(
        s.ui_state(),
        UiState::Ended(EndReason::Expired),
        "aged out and refused are different sentences on the screen"
    );
    assert!(
        !s.ui_state().shows_pairing_code(),
        "the code is pointless once the PC has dropped the handshake"
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 6's other half, and the PC-restart row of "Done when". A phone waiting for a human used
/// to be exempt from the silence ladder, because `note_silence` only ever demoted a sender that
/// was already `Live`. So when the PC was killed or rebooted mid-wait, the phone went on printing
/// "waiting for approval" and a 6 digit code for a machine no longer there to read either, and
/// nothing could ever change the screen. This phone *was* being answered: the hub advertises
/// `CAP_STATUS` and heartbeats a pending slot, so the silence is a promise broken rather than an
/// absence of information, and the phone is entitled to say so.
#[tokio::test]
async fn a_waiting_phone_whose_pc_stops_answering_says_so() {
    let (hub, stop) = spawn("losthub", HubConfig::loopback(0)).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let mut s = sender(wire.addr, Duration::from_millis(300)).await;
    s.connect(&Identity::from_label("phone-losthub"), DeviceId(PHONE), None)
        .await
        .expect("handshake");
    assert_eq!(s.state(), SenderState::AwaitingHub);
    assert_eq!(s.ui_state(), UiState::WaitingForApproval);

    // Prove the promise first, so the silence later is evidence rather than a gap in what
    // this hub ever promised. Without this, the test would be asking a phone to guess.
    let until = Instant::now() + Duration::from_millis(700);
    while wire.delivered(MsgKind::Status) == 0 && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    assert!(
        wire.delivered(MsgKind::Status) > 0,
        "the hub has to have been heartbeating this pending slot"
    );

    // The PC goes away without saying anything: killed, rebooted, asleep, walked out of
    // range. The uplink stays, so the pairing is genuinely still there, unreachable.
    wire.set_mute(true);
    let until = Instant::now() + Duration::from_secs(3);
    while matches!(s.state(), SenderState::AwaitingHub) && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    assert!(
        !matches!(s.state(), SenderState::AwaitingHub),
        "3 s without one answer and the phone is still waiting for a human: {:?}",
        s.state()
    );
    assert_eq!(
        s.ui_state(),
        UiState::Reconnecting,
        "the screen has to say the PC cannot be seen, not that somebody must press Allow"
    );
    assert!(
        !s.ui_state().shows_pairing_code(),
        "a code is only worth printing while there is a PC to show it to"
    );

    // The PC comes back. The row was never dropped, so the wait resumes rather than turning
    // into a second pairing that a person would have to approve twice.
    wire.set_mute(false);
    let until = Instant::now() + Duration::from_secs(3);
    while !matches!(s.state(), SenderState::AwaitingHub) && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    assert_eq!(
        s.state(),
        SenderState::AwaitingHub,
        "a phone that lost a waiting PC and heard from it again must go back to waiting: {:?}",
        s.state()
    );
    assert_eq!(
        hub.pending().len(),
        1,
        "the PC still has to hold the one row this phone is waiting on"
    );

    let dev = hub.pending()[0].0;
    hub.accept(dev.0);
    assert!(
        s.wait_for_ready().await.expect("ready"),
        "a resumed wait has to be as good as one that never dropped"
    );
    assert!(s.is_live());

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
    // Item 7: the refusal is one word with a reason attached, not a state the screen
    // has to guess a sentence for.
    match s.ui_state() {
        UiState::Refused(r) => assert!(
            !r.as_str().is_empty(),
            "a refusal nobody can explain is a dead end: {r:?}"
        ),
        other => panic!("a refused pairing must reach the screen as a refusal: {other:?}"),
    }
    assert!(
        !s.ui_state().shows_pairing_code(),
        "the PC said no, and the pairing code is still on the screen"
    );
    assert!(s.send_pcm(&tone(10, 440.0)).await.is_err());

    stop.store(true, Ordering::Relaxed);
}

/// Item 4. Once the stream is up the phone knows nothing more: the hub answers no
/// packet, so "connected" is a claim about a datagram that arrived seconds ago. The
/// PC has to keep saying what it sees, and the phone has to listen.
#[tokio::test]
async fn a_streaming_phone_knows_the_hub_is_answering_it() {
    let (hub, stop) = spawn("answer", auto()).await;
    let mut s = sender(hub.addr().expect("hub addr"), Duration::from_millis(500)).await;
    s.connect(&Identity::from_label("phone-answer"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    assert!(s.is_live());

    // One and a half seconds of a normal, healthy uplink, read the way the sender
    // loop reads it.
    let until = Instant::now() + Duration::from_millis(1_500);
    while Instant::now() < until {
        stream(&mut s, 100).await;
        s.pump(Duration::from_millis(50)).await;
    }
    let age = s.hub_age().unwrap_or(Duration::from_secs(u64::MAX));
    assert!(
        age < Duration::from_millis(1_000),
        "the phone streamed for 1.5 s and heard nothing back from the PC for {age:?}",
    );
    assert!(
        s.stats().packets > 0,
        "this test is only meaningful if audio went out"
    );

    // Not just that the PC answered, but that it said something true. A heartbeat that
    // arrives and says nothing is the same silence as no heartbeat at all.
    let st = s
        .hub_status()
        .expect("a hub that answers must say what it sees about this session");
    assert!(
        st.approved(),
        "an auto-accepting hub must report that it is playing this phone: {st:?}"
    );
    assert!(
        st.audio_recent(),
        "audio was fed for the whole loop, so the hub must call it fresh: {st:?}"
    );
    assert!(
        st.loss_bp == 0,
        "a loopback uplink cannot be lossy; the hub is counting its own gaps: {st:?}"
    );
    assert!(
        st.rev > 0 && st.echo_us > 0,
        "news must move the revision and the newest audio has to be echoed back: {st:?}"
    );
    assert!(
        s.stats().echo_age_us > 0,
        "the echoed timestamp is what the phone measures its own staleness with"
    );
    assert_eq!(
        s.ui_state(),
        UiState::Streaming,
        "a hub that confirms fresh audio is the one case streaming may be claimed: {:?}",
        s.ui_state()
    );
    assert!(
        !s.ui_state().shows_pairing_code(),
        "the stream is up, so the code must be off the screen"
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 7, the case a phone cannot see from inside: the PC keeps answering, so the
/// session looks perfect from here, and not one packet of audio is getting there.
/// "Streaming" is a claim about sound, and there is none, so the word has to be the
/// quiet one. This needs the hub's own freshness bar to be the stale bar rather than
/// the slot timeout, or the phone learns about a dead uplink only when it is kicked.
#[tokio::test]
async fn a_phone_the_hub_cannot_hear_stops_claiming_it_is_streaming() {
    let (hub, stop) = spawn("deaf", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let mut s = sender(wire.addr, Duration::from_millis(500)).await;
    s.connect(&Identity::from_label("phone-deaf"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    stream(&mut s, 300).await;
    s.pump(Duration::from_millis(800)).await;
    assert_eq!(
        s.ui_state(),
        UiState::Streaming,
        "the setup needs a stream the hub can hear: {:?}",
        s.hub_status()
    );

    // The uplink dies while the control link does not.
    wire.set_mute_up(true);
    let until = Instant::now() + Duration::from_millis(2_400);
    while Instant::now() < until {
        stream(&mut s, 100).await;
        s.pump(Duration::from_millis(100)).await;
    }

    let st = s.hub_status().expect("the PC is still speaking");
    assert!(
        st.approved() && !st.audio_recent(),
        "the fresh-audio flag must fall at the stale bar, not at the slot timeout: {st:?}"
    );
    assert_eq!(
        s.ui_state(),
        UiState::ConnectedQuiet,
        "the phone claims audio is playing while the hub says none has arrived"
    );
    assert_ne!(
        s.health(),
        Health::Great,
        "a link carrying nothing grades as the best word: {:?}",
        s.health()
    );
    assert!(
        s.is_live(),
        "a dead uplink is not a dead session, so the phone must not go looking again: {:?}",
        s.state()
    );

    stop.store(true, Ordering::Relaxed);
}

/// Items 6 and 1. The Wi-Fi sleeps: the phone keeps transmitting into a relay that
/// delivers, but nothing comes back. A phone that cannot see the PC must stop saying
/// it is streaming, and when the network returns it must find the session again with
/// nobody pressing anything.
#[tokio::test]
async fn a_phone_that_stops_hearing_the_hub_says_so_and_finds_it_again() {
    let (hub, stop) = spawn("dropout", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let id = Identity::from_label("phone-drop");
    let mut s = sender(wire.addr, Duration::from_millis(400)).await;
    s.connect(&id, DeviceId(PHONE), None).await.expect("pair");
    assert!(s.is_live());
    stream(&mut s, 100).await;

    wire.set_mute(true);
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    assert!(
        !matches!(s.state(), SenderState::Live),
        "after 3 s with no answer at all the phone still says it is streaming: {:?}",
        s.state()
    );
    assert_eq!(
        s.health(),
        Health::Offline,
        "the PC cannot be seen at all and the link is still graded as a link: {:?}",
        s.health()
    );

    // The network comes back. Recovery is the sender's job, not a second pairing.
    wire.set_mute(false);
    let until = Instant::now() + Duration::from_secs(15);
    while !s.is_live() && Instant::now() < until {
        if matches!(
            s.state(),
            SenderState::Reconnecting | SenderState::Disconnected(_)
        ) {
            let _ = s.connect(&id, DeviceId(PHONE), None).await;
        }
        s.pump(Duration::from_millis(200)).await;
    }
    assert!(
        s.is_live(),
        "a phone that lost the PC and found the network again must recover on its own: {:?}",
        s.state()
    );
    stream(&mut s, 200).await;
    let heard = audio_at(&hub, PHONE).await;
    assert!(
        heard > 0,
        "the phone says it recovered, but the PC never got the audio"
    );
    assert_ne!(
        s.health(),
        Health::Offline,
        "the PC is audible again and the word still says offline"
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 5, the PC kill. The hub's loop is ending, so it says so under the session
/// key, and the phone reports the reason instead of a timeout it has to guess at.
#[tokio::test]
async fn a_phone_reports_that_the_pc_closed() {
    let (hub, stop) = spawn("closed", auto()).await;
    let mut s = sender(hub.addr().expect("hub addr"), Duration::from_millis(500)).await;
    s.connect(&Identity::from_label("phone-closed"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    assert!(s.is_live());
    stream(&mut s, 100).await;

    stop.store(true, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let live = s.wait_for_ready().await.unwrap_or(true);
    assert!(!live, "the PC is gone and the phone still says it is streaming");
    assert_eq!(
        s.state(),
        SenderState::Disconnected(EndReason::HubStopping),
        "closing BMP has to be distinguishable from a dropout: {:?}",
        s.state()
    );
    assert_eq!(s.stats().end_reason, EndReason::HubStopping);
    assert_eq!(
        s.ui_state(),
        UiState::Ended(EndReason::HubStopping),
        "closing BMP has to read differently from being refused at the door"
    );
}

/// Item 5, the last removal path that says nothing. When the same device reconnects from
/// a new address, the hub drops the session that was in the slot and keeps the slot. It
/// tells the new session nothing is wrong, and it tells the old one nothing at all: the
/// only reply its keepalives get is a plaintext `Reject`, which a live phone must not
/// believe, and which resets its silence timer, so the phone that lost the race goes on
/// claiming a stream for as long as it keeps asking for one.
#[tokio::test]
async fn a_replaced_phone_is_told_its_session_is_over() {
    let (hub, stop) = spawn("replaced", auto()).await;
    let id = Identity::from_label("phone-replaced");
    let mut old = sender(hub.addr().expect("hub addr"), Duration::from_millis(500)).await;
    old.connect(&id, DeviceId(PHONE), None).await.expect("pair");
    stream(&mut old, 100).await;
    assert!(old.is_live());

    // A second socket for the same device, without the first saying anything: what a
    // Wi-Fi roam or an app restart looks like from the PC.
    let mut fresh = sender(hub.addr().expect("hub addr"), Duration::from_millis(500)).await;
    fresh
        .connect(&id, DeviceId(PHONE), None)
        .await
        .expect("reconnect");
    assert!(
        hub.peer_for(PHONE).expect("a peer row").resumed,
        "the new session must take the existing slot"
    );
    assert_eq!(hub.peers().len(), 1, "one phone, one row");

    // Shorter than the hub-silence ladder, so this is about what the PC said and not
    // about what the phone inferred from nobody speaking.
    let until = Instant::now() + Duration::from_millis(1_500);
    while old.is_live() && Instant::now() < until {
        old.pump(Duration::from_millis(100)).await;
    }
    assert_eq!(
        old.state(),
        SenderState::Disconnected(EndReason::Replaced),
        "the phone that lost its slot is still claiming a stream: {:?}",
        old.state()
    );
    assert_eq!(
        old.stats().end_reason,
        EndReason::Replaced,
        "a taken-over session has to say so, not go quiet"
    );
    assert_eq!(
        old.ui_state(),
        UiState::Ended(EndReason::Replaced),
        "being replaced must not read like a dropout"
    );
    assert!(
        old.send_pcm(&tone(10, 440.0)).await.is_err(),
        "audio pushed into a dropped session cannot reach anyone"
    );

    // The session that won the slot is untouched by any of it, which is the reason the
    // farewell has to be sealed under the old key rather than shouted at the device id.
    assert!(fresh.is_live(), "the new session must still be live");
    stream(&mut fresh, 100).await;
    assert!(
        audio_at(&hub, PHONE).await > 0,
        "the hub must hear the session that holds the slot"
    );

    stop.store(true, Ordering::Relaxed);
}

/// The Done-when bar itself: within three seconds of the PC changing its mind, the
/// two screens have to say the same thing, because a person is looking at both.
#[tokio::test]
async fn the_two_ends_agree_within_three_seconds() {
    let (hub, stop) = spawn("agree", auto()).await;
    let mut s = sender(hub.addr().expect("hub addr"), Duration::from_millis(400)).await;
    s.connect(&Identity::from_label("phone-agree"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    stream(&mut s, 100).await;
    assert_eq!(
        hub.peer_for(PHONE).expect("peer").accepted,
        s.is_live(),
        "the two ends disagree about a healthy link"
    );

    // Now the hub ends it, alone, and the phone has to catch up on its own.
    hub.disconnect(PHONE);
    let until = Instant::now() + Duration::from_secs(3);
    while s.is_live() && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    assert!(
        !s.is_live(),
        "three seconds after the PC released the slot, the phone still says it is streaming: {:?}",
        s.state()
    );
    assert!(
        hub.peers().iter().all(|p| p.device_id != PHONE),
        "the hub kept the slot it just released"
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 6's ground rules, the half nobody has written down. A plaintext `Reject` is something
/// anyone on the LAN can send, so it is evidence rather than a verdict, and the sender already
/// knows that about a `Live` phone: the reject branch spares a stream and nothing else. Which
/// leaves a phone that holds a verdict from the PC open to an unsigned byte arriving afterwards,
/// turning a sealed farewell ("the stream ended, and here is why") into a refusal ("you were
/// never paired"). The `Goodbye` branch refuses to reinterpret a refusal it acted on first; a
/// rumour must not get the better of a verdict in either direction.
#[tokio::test]
async fn a_plaintext_reject_cannot_rewrite_a_sealed_farewell() {
    let (hub, stop) = spawn("spoof", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let mut s = sender(wire.addr, Duration::from_millis(400)).await;
    s.connect(&Identity::from_label("phone-spoof"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    stream(&mut s, 100).await;
    assert!(s.is_live(), "there has to be a session before one can be forged over");

    // The PC ends the session properly, and says so under the session key.
    hub.disconnect(PHONE);
    let until = Instant::now() + Duration::from_secs(2);
    while !matches!(s.state(), SenderState::Disconnected(_)) && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    assert_eq!(
        s.state(),
        SenderState::Disconnected(EndReason::Kicked),
        "the sealed farewell did not arrive: {:?}",
        s.state()
    );
    assert_eq!(
        s.ui_state(),
        UiState::Ended(EndReason::Kicked),
        "the PC let go of a running stream, and the screen says that"
    );

    // Nothing else can now reach this phone but the byte under test, because the hub has
    // already said everything it means to about a session it just released.
    wire.set_mute(true);
    wire.to_phone(&reject_packet(RejectReason::NotPaired, 0)).await;
    let until = Instant::now() + Duration::from_millis(500);
    while Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }

    assert_eq!(
        s.state(),
        SenderState::Disconnected(EndReason::Kicked),
        "an unsigned reject turned the PC's farewell into a refusal it never sent: {:?}",
        s.state()
    );
    assert_eq!(
        s.ui_state(),
        UiState::Ended(EndReason::Kicked),
        "a refusal and a farewell are different screens, and only the sealed one is evidence"
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 6's remaining clause. A plaintext `Reject` is something anyone on the LAN can send, so a
/// live phone may not act on it, but it is still word that its session was just called unknown,
/// and holding that until the next scheduled ping is not "doubt the link" in any useful sense.
/// What the plan asks for instead is a probe: ask the hub now, keep the claim, read the answer.
/// Today the branch warns and drops the packet, so a phone whose hub really has forgotten it goes
/// on pushing audio into a dead slot for up to a second before anything it sent could say so.
#[tokio::test]
async fn a_forged_reject_while_live_makes_the_phone_ask() {
    let (hub, stop) = spawn("probe", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let mut s = sender(wire.addr, Duration::from_millis(400)).await;
    s.connect(&Identity::from_label("phone-probe"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    stream(&mut s, 100).await;
    assert!(
        s.is_live(),
        "there has to be a session before one can be rumoured about: {:?}",
        s.state()
    );

    // Anchor the window on a ping the phone was due to send anyway. `beat` re-arms its own timer
    // when it sends, and a live phone pings once a second, so from that instant the next scheduled
    // ping is a full second away: whatever the relay sees sooner was provoked by the reject rather
    // than by the clock. Skipping this would let the test pass on timing instead of behaviour.
    let seen = wire.sent_up(MsgKind::Keepalive);
    let until = Instant::now() + Duration::from_secs(3);
    while wire.sent_up(MsgKind::Keepalive) == seen && Instant::now() < until {
        s.pump(Duration::from_millis(50)).await;
    }
    assert!(
        wire.sent_up(MsgKind::Keepalive) > seen,
        "a live phone keeps the hub warm when nothing is wrong, or silence proves nothing"
    );
    let before = wire.sent_up(MsgKind::Keepalive);

    wire.to_phone(&reject_packet(RejectReason::NotPaired, 0)).await;
    let until = Instant::now() + Duration::from_millis(250);
    while Instant::now() < until {
        s.pump(Duration::from_millis(50)).await;
    }

    assert!(
        wire.sent_up(MsgKind::Keepalive) > before,
        "the phone was told its session is unknown and answered with nothing: it should ask"
    );
    assert!(
        s.is_live(),
        "a probe is a question, not an answer: a byte anyone could forge must not end it: {:?}",
        s.state()
    );

    stop.store(true, Ordering::Relaxed);
}

/// The other half of the same clause, and the reason a probe is not enough on its own. The
/// silence ladder measures how long it is since the hub last had a chance to speak, and
/// `apply_datagram` starts that clock for every datagram from the hub's address, including the
/// plaintext `Reject` that the very next lines refuse to believe. A hub which has forgotten this
/// phone does not go quiet: it answers every audio packet with an unsigned reject. So being
/// refused is the one case where the ladder can never fire, and the phone goes on claiming a
/// stream for a PC that says it has no such slot. That is B1's symptom with a better excuse: a
/// rumour cannot be the evidence that a silence was only a pause.
#[tokio::test]
async fn being_rejected_is_not_being_answered() {
    let (hub, stop) = spawn("rumour", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let mut s = sender(wire.addr, Duration::from_millis(400)).await;
    s.connect(&Identity::from_label("phone-rumour"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    stream(&mut s, 100).await;
    assert!(s.is_live(), "a refusal is only a rumour during a session");

    // Prove the promise before reading anything into its absence, as the wait case does: a hub
    // that was never heartbeating says nothing all session, and that is not a dropout.
    let until = Instant::now() + Duration::from_millis(700);
    while wire.delivered(MsgKind::Status) == 0 && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    assert!(
        wire.delivered(MsgKind::Status) > 0,
        "the hub has to have been answering this session before its silence can mean anything"
    );

    // The PC stops saying anything sealed but keeps talking: an unsigned reject arrives about as
    // often as a hub that no longer holds this slot would answer each audio packet.
    wire.set_mute(true);
    let began = Instant::now();
    let mut last_said = Instant::now();
    let until = began + Duration::from_millis(4_500);
    while s.is_live() && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
        // Stop arguing once the ladder has moved the state, so this test says nothing about what a
        // reject ought to do to a phone that is already reconnecting. That is a different question
        // and it needs its own answer rather than being settled by whatever this loop last sent.
        if !s.is_live() {
            break;
        }
        if last_said.elapsed() >= Duration::from_millis(250) {
            wire.to_phone(&reject_packet(RejectReason::NotPaired, 0)).await;
            last_said = Instant::now();
        }
    }
    let took = began.elapsed();

    assert!(
        !s.is_live(),
        "rejects kept refreshing the silence clock: the phone still says {:?} after {took:?}",
        s.state()
    );
    assert_eq!(
        s.state(),
        SenderState::Reconnecting,
        "only a sealed message may say refused, a plaintext one may only cause doubt: {:?}",
        s.state()
    );
    assert!(
        took < Duration::from_millis(3_500),
        "the plan demotes after two seconds of no status; this took {took:?}"
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 6's last hole, and the same class as the two above it. `Reconnecting` is a state the phone
/// reached by inference from silence: the session key is still in hand, and a sealed heartbeat can
/// put the claim back, so the phone is still holding a session rather than describing a finished
/// one. The `Reject` branch spares `Live`, `Disconnected` and `Rejected` and then falls through, so
/// anyone on the LAN can turn a dropout into "the PC would not pair with this device" with one
/// unsigned packet, sent at the moment the phone has decided to doubt its own link.
#[tokio::test]
async fn a_reject_cannot_end_a_reconnect_the_phone_is_still_trying() {
    let (hub, stop) = spawn("doubt", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let mut s = sender(wire.addr, Duration::from_millis(400)).await;
    s.connect(&Identity::from_label("phone-doubt"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    stream(&mut s, 100).await;
    assert!(s.is_live(), "this test is about a session that started");

    // Arrive at the doubtful state the honest way: the PC stops answering, and the ladder moves.
    wire.set_mute(true);
    let until = Instant::now() + Duration::from_millis(3_500);
    while !matches!(s.state(), SenderState::Reconnecting) && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    assert_eq!(
        s.state(),
        SenderState::Reconnecting,
        "the ladder has to move first, or nothing here is about a phone still holding a session"
    );

    // One packet that nobody signed, and the screen can say the PC refused a pairing.
    wire.to_phone(&reject_packet(RejectReason::NotPaired, 0)).await;
    let until = Instant::now() + Duration::from_millis(400);
    while Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    assert_eq!(
        s.state(),
        SenderState::Reconnecting,
        "an unsigned reject ended a session the phone is still holding: {:?}",
        s.state()
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 6's clock has one more hole, and it is in the word "authentic". `apply_datagram` stamps
/// the silence clock where a datagram opens under the session key and only afterwards asks the
/// replay guard whether it is news. So a sealed heartbeat that was captured off the wire and sent
/// back again refreshes a clock the hub stopped moving, and a phone whose PC has gone quiet goes on
/// claiming a stream because of words the PC said once. Getting those bytes costs nothing: the hub
/// heartbeats every five hundred milliseconds while the session lives, and anyone on the LAN sees
/// them. This is the original symptom arriving through the door the last fix opened.
#[tokio::test]
async fn a_replayed_heartbeat_is_not_news_about_the_hub() {
    let (hub, stop) = spawn("echo", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let mut s = sender(wire.addr, Duration::from_millis(400)).await;
    s.connect(&Identity::from_label("phone-echo"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    stream(&mut s, 100).await;
    assert!(s.is_live(), "this test is about a session that started");

    // Let the hub's own traffic run until a heartbeat has reached the phone, then pump a little
    // longer, so the packet about to come back is certainly one the phone has already believed.
    // An echo of something unseen would be news, and this test is about an echo that is not.
    let until = Instant::now() + Duration::from_millis(1_500);
    while wire.captured_status().is_none() && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
    }
    let echo = wire
        .captured_status()
        .expect("a live hub heartbeats the phone it is playing");
    s.pump(Duration::from_millis(300)).await;

    // The PC goes silent, in both directions. Everything the phone hears after this it heard
    // before, and a phone that cannot tell the difference is a phone that cannot tell at all.
    wire.set_mute(true);
    let began = Instant::now();
    let mut last_said = began;
    let until = began + Duration::from_millis(4_500);
    while s.is_live() && Instant::now() < until {
        s.pump(Duration::from_millis(100)).await;
        if last_said.elapsed() >= Duration::from_millis(500) {
            wire.to_phone(&echo).await;
            last_said = Instant::now();
        }
    }
    let took = began.elapsed();

    assert!(
        !s.is_live(),
        "an echo kept refreshing the silence clock: the phone still says {:?} after {took:?}",
        s.state()
    );
    assert_eq!(
        s.state(),
        SenderState::Reconnecting,
        "the hub said this once and nothing since, only an echo: {:?}",
        s.state()
    );
    assert!(
        took < Duration::from_millis(3_500),
        "the plan demotes after two seconds of no status; this took {took:?}"
    );

    stop.store(true, Ordering::Relaxed);
}

/// Item 6's last rung, and the only clause of the whole phase that has never been tested. The plan
/// says six seconds of silence ends in a new handshake, and that ladder cannot live in `Sender`: a
/// handshake needs the identity and the trust record, which the owner task holds and the session
/// deliberately does not. Every dropout test above drives a `Sender` by hand and calls `connect`
/// again itself, which is exactly what a screen cannot do. So this runs the real task, reads only
/// what it publishes, and asks whether the phone finds its own way back.
#[tokio::test]
async fn a_phone_nobody_answers_for_six_seconds_pairs_again_by_itself() {
    let (hub, stop) = spawn("repair", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let h = source(wire.addr, "repair", Duration::from_secs(5)).await;

    let lived = reaches(
        || h.snapshot().stats.state == SenderState::Live,
        Duration::from_secs(6),
    )
    .await;
    let opened = h.snapshot();
    assert!(
        lived,
        "the owner task never brought the session up on its own: {:?}",
        opened.stats.state
    );
    h.push_pcm(&tone(200, 500.0));

    wire.set_mute(true);
    let began = Instant::now();
    let doubtful = reaches(
        || h.snapshot().stats.state == SenderState::Reconnecting,
        Duration::from_secs(4),
    )
    .await;
    let quiet = h.snapshot();
    assert!(
        doubtful,
        "the ladder does not run when nobody is holding a Sender by hand: {:?}",
        quiet.stats.state
    );

    // Counted after the outage began, so every hello below is one the task chose to send.
    let paired = wire.sent_up(MsgKind::Hello);
    let asked = reaches(
        || wire.sent_up(MsgKind::Hello) > paired,
        Duration::from_secs(11),
    )
    .await;
    let at = began.elapsed();
    let fresh = wire.sent_up(MsgKind::Hello) - paired;
    assert!(
        asked,
        "after {at:?} of silence it had sent {fresh} new handshakes: the last rung never ran"
    );
    assert!(
        at >= Duration::from_millis(7_000),
        "the phone re-paired after {at:?}; the plan waits six seconds of doubt before that"
    );

    // The answer comes back on its own. Nobody presses anything, so either the attempt already
    // in flight finishes or the next one does. Generous on purpose: by now the ladder is widening,
    // so the attempt that succeeds is the one whose turn the backoff comes round to, and asking it
    // to happen on schedule would only test the runner's speed.
    wire.set_mute(false);
    let back = reaches(
        || h.snapshot().stats.state == SenderState::Live,
        Duration::from_secs(12),
    )
    .await;
    let after = h.snapshot();
    h.stop();
    stop.store(true, Ordering::Relaxed);
    assert!(
        back,
        "the network returned and the phone still says {:?}: recovering was the caller's job",
        after.stats.state
    );
}

/// The same rung's pace, which is the half of the clause that a count cannot show. A loop that
/// re-paired every tick would recover just as fast on a laptop and would take a phone's battery
/// and radio with it, and a PC that is simply switched off does not deserve to be asked again
/// every second forever. Three attempts is the smallest sample that can show a rate changing at
/// all: two give one interval, and one interval is not a trend.
#[tokio::test]
async fn the_repair_ladder_widens_the_gap_between_handshakes() {
    let (hub, stop) = spawn("widen", auto()).await;
    let wire = relay(hub.addr().expect("hub addr"), false).await;
    let h = source(wire.addr, "widen", Duration::from_secs(5)).await;
    let lived = reaches(
        || h.snapshot().stats.state == SenderState::Live,
        Duration::from_secs(6),
    )
    .await;
    let opened = h.snapshot();
    assert!(
        lived,
        "the owner task never brought the session up on its own: {:?}",
        opened.stats.state
    );

    wire.set_mute(true);
    let paired = wire.sent_up(MsgKind::Hello);
    let began = Instant::now();
    let mut marks: Vec<Duration> = Vec::new();
    // Long enough for three attempts at the planned pace (about 8 s, 10 s, 14 s after the silence
    // begins) plus room for a runner that is slower than the arithmetic.
    let window = began + Duration::from_secs(20);
    while marks.len() < 3 && Instant::now() < window {
        marks = wire
            .sent_at(MsgKind::Hello)
            .iter()
            .skip(paired)
            .take(3)
            .map(|at| at.saturating_duration_since(began))
            .collect();
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let total = wire.sent_up(MsgKind::Hello) - paired;
    let span = began.elapsed();
    let after = h.snapshot();
    h.stop();
    stop.store(true, Ordering::Relaxed);

    assert!(
        marks.len() >= 3,
        "only {total} attempts by {span:?}, still saying {:?}",
        after.stats.state
    );
    let first = marks[1] - marks[0];
    let second = marks[2] - marks[1];
    assert!(
        second > first,
        "the retry gap went from {first:?} to {second:?}: a lost PC asked again at a fixed rate"
    );
    assert!(
        total <= 5,
        "{total} new handshakes in {span:?} is a hammer, not a backoff"
    );
}

/// Item 4's field that was never added. The plan lists jitter beside loss in the heartbeat, and
/// the hub is the only end that can measure it: uneven arrival is a fact about the stream it is
/// hearing, not about the one this phone is sending. The status carries the loss the hub counted,
/// the depth it is holding and the age of the newest audio, and no figure at all for how regularly
/// any of it turned up, so a phone has nothing to publish and a log has nothing to say about a link
/// that arrives in bursts. What is promised here is smaller than a cure: the number the PC measured
/// reaches the view a screen reads, and a PC that has not measured it is not reporting a flat link.
#[tokio::test]
async fn the_phone_publishes_the_jitter_the_hub_measured() {
    let (hub, stop) = spawn("jitter", auto()).await;
    let mut s = sender(hub.addr().expect("hub addr"), Duration::from_millis(500)).await;
    s.connect(&Identity::from_label("phone-jitter"), DeviceId(PHONE), None)
        .await
        .expect("pair");
    assert!(
        s.is_live(),
        "a hub has to be playing this phone before it can grade how: {:?}",
        s.state()
    );

    // The first heartbeat can only be silence about this. Nothing has reached the hub twice, and
    // "not measured" has to stay distinguishable from "measured, and even", or a phone reports a
    // perfect link on the strength of no observation at all.
    let until = Instant::now() + Duration::from_millis(900);
    while s.hub_status().is_none() && Instant::now() < until {
        s.pump(Duration::from_millis(50)).await;
    }
    let first = s
        .hub_status()
        .expect("an auto-accepting hub heartbeats inside 500 ms of a session");
    assert_eq!(first.jitter(), None, "no audio had been sent: {first:?}");
    assert_eq!(
        s.stats().hub_jitter_ms,
        None,
        "the phone publishes what the PC said, and the PC had not looked yet"
    );

    // A normal uplink, long enough for the hub to have pairs of arrivals to compare.
    let until = Instant::now() + Duration::from_millis(2_500);
    while s.stats().hub_jitter_ms.is_none() && Instant::now() < until {
        stream(&mut s, 100).await;
        s.pump(Duration::from_millis(50)).await;
    }
    let st = s
        .hub_status()
        .expect("the hub has been heartbeating for the whole loop");
    let said = s.stats().hub_jitter_ms;
    assert!(
        matches!(said, Some(ms) if ms < 1_000),
        "loopback audio ran for 2.5 s, the hub said {st:?}, published as {said:?}"
    );

    // A session that is gone takes its measurements with it, or the next pairing inherits a figure
    // taken against a stream nobody is sending any more.
    s.forget();
    assert_eq!(
        s.stats().hub_jitter_ms,
        None,
        "the number outlived the session it was measured on"
    );

    stop.store(true, Ordering::Relaxed);
}
