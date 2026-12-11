//! Phase B item 1: one task owns the phone's socket, session and queue, and the UI
//! only ever reads what that task published.
//!
//! The contract pinned here is *publish often, never block a reader, and say so when you
//! stop*. It went in first as a red test, and the red was a compile error: there was no
//! owner task to ask. Until `spawn_source` existed the bridge polled a `Sender` through a
//! lock that its own loop held for as long as a human took to press Allow, so a screen
//! read either waited on someone else's session or served a cache of unknown age, and a
//! source the UI had stopped could keep its socket open behind the answer.

use bmp_audio_engine::{AudioEngine, EngineConfig, FileSink};
use bmp_common::{DeviceId, Health, Identity, PcmFormat};
use bmp_networking::{
    spawn_source, EngineSink, Hub, HubConfig, SenderConfig, SenderState, SourceHandle,
    UiState, UdpLink, SOURCE_QUEUE_MS,
};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PHONE: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
const HUB: [u8; 8] = [9, 9, 9, 9, 9, 9, 9, 9];

// ------------------------------------------------------------------ harness --

fn fresh_path(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("bmp-owner-{tag}.json"));
    let _ = std::fs::remove_file(&p);
    let _ = std::fs::remove_file(p.with_extension("tmp"));
    p
}

async fn spawn(tag: &str, cfg: HubConfig) -> (Arc<Hub>, Arc<AtomicBool>) {
    let engine = Arc::new(Mutex::new(
        AudioEngine::new(
            EngineConfig::offline(),
            Box::new(FileSink::memory(PcmFormat::standard())),
        )
        .expect("engine"),
    ));
    engine
        .lock()
        .expect("engine lock")
        .play()
        .expect("play");
    let hub = Arc::new(
        Hub::bind(
            cfg,
            Identity::from_label(&format!("hub-{tag}")),
            DeviceId(HUB),
            fresh_path(tag),
            Arc::new(EngineSink::new(engine)),
        )
        .await
        .expect("bind hub"),
    );
    let stop = Arc::new(AtomicBool::new(false));
    tokio::spawn(Arc::clone(&hub).run(Arc::clone(&stop)));
    tokio::time::sleep(Duration::from_millis(20)).await;
    (hub, stop)
}

/// Auto-accept, so a test can reach a live session without a UI.
fn auto() -> HubConfig {
    HubConfig {
        require_pairing: false,
        ..HubConfig::loopback(0)
    }
}

/// A hub that waits for a person: the state a phone sits in for however long a
/// human needs, which is exactly what an owner loop must survive being useful in.
fn pairing() -> HubConfig {
    HubConfig {
        require_pairing: true,
        ..HubConfig::loopback(0)
    }
}

async fn source(hub_addr: SocketAddr, tag: &str, approval: Duration) -> SourceHandle {
    let link = UdpLink::bind_any(0).await.expect("bind sender");
    let mut cfg = SenderConfig::new(hub_addr, format!("Pixel 8 {tag}"));
    cfg.approval_timeout = approval;
    cfg.handshake_timeout = Duration::from_secs(3);
    spawn_source(
        link,
        cfg,
        Arc::new(Identity::from_label(&format!("phone-{tag}"))),
        DeviceId(PHONE),
        None,
    )
}

/// The device id the hub is holding for this phone, once the handshake landed.
async fn wait_pending(hub: &Hub) -> [u8; 8] {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(dev) = hub.pending().first().map(|p| p.0 .0) {
            return dev;
        }
        assert!(
            Instant::now() < until,
            "the PC never listed the pairing it was told to wait for"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Poll a published snapshot until the claim holds or the bound runs out.
///
/// Sleeping with `tokio` rather than the thread is not a detail: the owner task and
/// the hub task are the only reason anything moves, and a blocked runtime thread
/// would make every one of these tests fail for the wrong reason.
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

/// How many packets the hub counted from this phone, stopped or not.
fn packets_at(hub: &Hub, dev: [u8; 8]) -> u64 {
    hub.peer_for(dev).map(|p| p.packets).unwrap_or(0)
}

/// How many audio packets the hub counted. It reads its socket on its own task, so
/// a claim about what it received has to wait for that task.
async fn audio_at(hub: &Hub, dev: [u8; 8]) -> u64 {
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        let got = hub.peer_for(dev).map(|p| p.audio_packets).unwrap_or(0);
        if got > 0 || Instant::now() >= until {
            return got;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

// -------------------------------------------------------------------- tests --

/// Item 1, first sentence: a read must be a read, not a hand-off to the task.
///
/// The phone is parked waiting for a human here, which is the only moment the old
/// design held the sender long enough for a poll to have to decide between waiting
/// and lying.
#[tokio::test]
async fn a_screen_poll_never_waits_for_the_task_that_owns_the_sender() {
    let (hub, stop) = spawn("owner-poll", pairing()).await;
    let h = source(hub.addr().expect("hub addr"), "owner-poll", Duration::from_secs(30)).await;
    let dev = wait_pending(&hub).await;

    let began = Instant::now();
    let mut reads = 0u32;
    let mut publishes = 0u32;
    let mut slowest = Duration::ZERO;
    let mut stamp = 0u64;
    while began.elapsed() < Duration::from_millis(1_500) {
        let at = Instant::now();
        let snap = h.snapshot();
        slowest = slowest.max(at.elapsed());
        if snap.updated_unix_ms > stamp {
            stamp = snap.updated_unix_ms;
            publishes += 1;
        }
        assert!(
            !snap.streaming(),
            "the phone is calling itself a stream that nobody has approved"
        );
        reads += 1;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert!(
        reads >= 30,
        "the snapshot could only be read {reads} times in 1.5 s"
    );
    assert!(
        slowest < Duration::from_millis(50),
        "one UI read waited {slowest:?} for the task that owns the sender"
    );
    assert!(
        publishes >= 5,
        "the task published {publishes} snapshots in 1.5 s of waiting; a reader that keeps \
         getting the same cached answer is B5 with a timestamp on it"
    );

    let snap = h.snapshot();
    assert_eq!(snap.stats.state, SenderState::AwaitingHub);
    assert_eq!(snap.ui, UiState::WaitingForApproval);
    assert_eq!(snap.error, "", "a healthy wait should not print a failure");
    assert!(snap.age_ms() < 1_000, "the newest word is {:?} ms old", snap.age_ms());
    assert!(h.alive(), "the owner task gave up while the pairing waited");

    // A late Allow works on its own: the task is listening, so nobody has to poke it.
    hub.accept(dev);
    let lived = reaches(|| h.snapshot().stats.state == SenderState::Live, Duration::from_secs(3))
        .await;
    let after = h.snapshot();
    h.stop();
    stop.store(true, Ordering::Relaxed);
    assert!(
        lived,
        "three seconds after the PC approved, the phone still says {:?}",
        after.stats.state
    );
    assert!(
        !after.streaming(),
        "the PC granted a slot and the phone is already claiming sound it has not captured"
    );
}

/// Items 7 and 9 at the task boundary: the published word follows the PC's heartbeat.
#[tokio::test]
async fn the_phone_says_streaming_only_once_the_pc_reports_fresh_audio() {
    let (hub, stop) = spawn("owner-live", auto()).await;
    let h = source(hub.addr().expect("hub addr"), "owner-live", Duration::from_secs(5)).await;

    let lived = reaches(|| h.snapshot().stats.state == SenderState::Live, Duration::from_secs(5))
        .await;
    let quiet = h.snapshot();
    assert!(
        lived,
        "an auto-accepting hub never made the owner task live: {:?}",
        quiet.stats.state
    );
    assert!(
        !quiet.streaming(),
        "the session is open and the phone says streaming before a single sample exists"
    );

    for _ in 0..40 {
        h.push_pcm(&tone(50, 500.0));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let snap = h.snapshot();
    let heard = hub.peer_for(PHONE).map(|p| p.audio_packets).unwrap_or(0);
    assert!(
        snap.streaming(),
        "the PC decoded {heard} audio packets and the phone still will not say streaming: {:?}",
        snap.ui
    );
    assert_ne!(
        snap.health,
        Health::Offline,
        "a working uplink is graded as though the PC had vanished"
    );
    assert!(snap.stats.packets > 0, "the task sent nothing it counted");
    h.stop();
    stop.store(true, Ordering::Relaxed);
}

/// B6, at the boundary the UI uses: audio captured while nobody had answered still
/// has to reach the speakers, and the backlog has to stay bounded.
#[tokio::test]
async fn audio_captured_before_the_answer_is_queued_and_then_sent() {
    let (hub, stop) = spawn("owner-queue", pairing()).await;
    let h = source(hub.addr().expect("hub addr"), "owner-queue", Duration::from_secs(30)).await;
    let dev = wait_pending(&hub).await;

    // Six seconds of capture, pushed faster than a microphone would deliver it, with
    // room for the task to notice between chunks.
    for _ in 0..120 {
        h.push_pcm(&tone(50, 440.0));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let snap = h.snapshot();
    let queued = snap.queue_ms;
    assert!(
        queued > 0,
        "the published backlog reads {queued} ms after six seconds of capture, so either the \
         audio went nowhere or the task stopped publishing it"
    );
    assert!(
        queued <= SOURCE_QUEUE_MS + 400,
        "the backlog reached {queued} ms against a {SOURCE_QUEUE_MS} ms ceiling"
    );
    assert!(
        snap.dropped_frames > 0,
        "six seconds of audio went into a {SOURCE_QUEUE_MS} ms queue and nothing was dropped, \
         so the samples that had to go were the newest ones"
    );

    hub.accept(dev);
    let heard = audio_at(&hub, PHONE).await;
    h.stop();
    stop.store(true, Ordering::Relaxed);
    assert!(
        heard > 0,
        "the phone went live holding {queued} ms of queued audio and the PC received none of it"
    );
}

/// Item 1's last sentence, from the other side: stopping has to reach both ends.
#[tokio::test]
async fn stopping_a_waiting_phone_ends_the_task_and_clears_the_pc() {
    let (hub, stop) = spawn("owner-stop", pairing()).await;
    let h = source(hub.addr().expect("hub addr"), "owner-stop", Duration::from_secs(30)).await;
    let dev = wait_pending(&hub).await;

    h.stop();
    let ended = reaches(|| !h.alive(), Duration::from_secs(2)).await;
    let snap = h.snapshot();
    let cleared = reaches(
        || hub.pending().iter().all(|p| p.0 .0 != dev),
        Duration::from_secs(2),
    )
    .await;
    assert!(
        ended,
        "the owner task was still running two seconds after being stopped; it still holds \
         the socket and keeps the pairing warm behind the UI's back"
    );
    assert_eq!(
        snap.stats.state,
        SenderState::Idle,
        "a stopped phone is still reporting itself"
    );
    assert!(!snap.streaming());
    assert!(
        cleared,
        "the PC is still showing a pairing the phone stopped"
    );

    // The PC is the witness. A task that outlived its own stop keeps beating, and every
    // beat is a packet counted after the user was told the phone had stopped. Counting
    // packets rather than rows matters: a hub is *allowed* to hold an accepted slot that no
    // one is feeding (a phone takes seconds to open a microphone), so only the phone's own
    // traffic can show whether a stopped source really stopped.
    let heard = packets_at(&hub, dev);
    tokio::time::sleep(Duration::from_millis(800)).await;
    let quiet = packets_at(&hub, dev) == heard;

    // And an Allow that arrives afterwards must not revive a task nobody owns.
    hub.accept(dev);
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let revived = packets_at(&hub, dev) > heard;
    let row = hub.peer_for(dev);
    stop.store(true, Ordering::Relaxed);
    assert!(
        quiet,
        "the PC counted {} packets from this phone in 800 ms after it was stopped, so a task \
         is still holding the socket and the session behind the UI's back",
        packets_at(&hub, dev).saturating_sub(heard)
    );
    assert!(
        !revived,
        "the phone had stopped, then a press of Allow put it back on the wire; only the person \
         on the phone decides to stream"
    );
    assert!(
        row.as_ref().map(|p| p.audio_packets == 0).unwrap_or(true),
        "a stopped phone handed the PC {} audio packets after Allow",
        row.map(|p| p.audio_packets).unwrap_or(0)
    );
}

/// Item 1's last sentence, for the ending nobody asks for: the task dies.
///
/// Every way out of the owner loop publishes an ending, so a phone that was stopped, refused or
/// simply tired of waiting reports `Idle`. A task that dies is the case with nobody left to
/// say so. Its last snapshot stays the answer to every later read, and while that snapshot says
/// `Live` the bridge reports `running: true`, so a phone whose owner is gone goes on claiming
/// sound on a socket nobody reads, beside a pairing code nobody can confirm.
///
/// A panic cannot be provoked from outside the task without a hook that only tests would use, and
/// abandoning the runtime is the same observable event with a cleaner cause: the task's future is
/// dropped where it stands, with none of its exit paths run.
#[test]
fn a_source_whose_owner_task_died_stops_claiming_sound() {
    let rt = tokio::runtime::Runtime::new().expect("a runtime to abandon");
    let h = rt.block_on(async {
        let (hub, _stop) = spawn("owner-died", auto()).await;
        let h = source(hub.addr().expect("hub addr"), "owner-died", Duration::from_secs(5)).await;
        let lived = reaches(
            || h.snapshot().stats.state == SenderState::Live,
            Duration::from_secs(5),
        )
        .await;
        assert!(
            lived,
            "an auto-accepting hub never made the owner task live, so there is no claim here to \
             take back"
        );
        for _ in 0..40 {
            h.push_pcm(&tone(50, 500.0));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let warm = h.snapshot();
        assert!(
            warm.streaming(),
            "the row never claimed sound in the first place, so this test would prove nothing: \
             {:?}",
            warm.ui
        );
        h
    });

    rt.shutdown_timeout(Duration::ZERO);
    let died = Instant::now() + Duration::from_secs(2);
    while h.alive() && Instant::now() < died {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !h.alive(),
        "the owner task is still running after its runtime was abandoned, so the row below is \
         being kept current by something"
    );

    let snap = h.snapshot();
    assert!(
        !snap.streaming(),
        "nothing owns this session any more, and the row still says sound is moving"
    );
    assert_eq!(
        snap.stats.state,
        SenderState::Idle,
        "a source whose task died is still reporting a session, which the bridge hands to a \
         screen as `running: true`"
    );
    assert!(
        !snap.error.is_empty(),
        "the row says nothing about the one thing a person needs to know: nobody is running it"
    );
}

/// Item 9, at the boundary item 1 built: a grade is a claim about a link, and a phone that has
/// said goodbye has no link left to grade.
///
/// `HealthTracker::default` is `Weak` on purpose - before a first reading, "offline" would be a
/// claim about a peer nobody has asked about yet. `forget` reuses that reset to throw away a
/// finished session's history, which is right for the tracker and wrong for the published row.
/// Once the goodbye is on the wire the honest word is the one `state_sync.rs` already insists on
/// for a PC that cannot be seen: there is nothing to grade. The bridge is about to put this field
/// in front of a person, so the two have to agree before it crosses.
#[tokio::test]
async fn a_phone_that_said_goodbye_stops_grading_the_link() {
    let (hub, stop) = spawn("owner-grade", auto()).await;
    let h = source(hub.addr().expect("hub addr"), "owner-grade", Duration::from_secs(5)).await;
    for _ in 0..40 {
        h.push_pcm(&tone(50, 500.0));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let warm = h.snapshot();
    assert!(
        warm.streaming(),
        "premise: the row never claimed sound, so there is no earned grade to take back: {:?}",
        warm.ui
    );
    assert_ne!(
        warm.health,
        Health::Offline,
        "premise: a working uplink was never graded, so the row below cannot show a grade being \
         left behind"
    );

    h.stop();
    let ended = reaches(|| !h.alive(), Duration::from_secs(2)).await;
    let snap = h.snapshot();
    stop.store(true, Ordering::Relaxed);
    assert!(
        ended,
        "the owner task was still running two seconds after being stopped, so something still \
         owns this session and the grade below is its own"
    );
    assert_eq!(
        snap.stats.state,
        SenderState::Idle,
        "a stopped phone is still reporting a session"
    );
    assert_eq!(
        snap.health,
        Health::Offline,
        "the goodbye was sent and the row still describes a link rather than the absence of one: \
         {:?}",
        snap.health
    );
}

/// Item 9's other half: the word and the grade are one claim, not two.
///
/// A refusal is published with the verdict pinned, because the PC's "no" stays true after the
/// session is gone. The grade was not part of that pin, so the row reads "refused" beside a word
/// that says a link exists and is merely poor.
#[tokio::test]
async fn a_refused_phone_has_no_link_to_grade() {
    let (hub, stop) = spawn("owner-refused-grade", pairing()).await;
    let h = source(
        hub.addr().expect("hub addr"),
        "owner-refused-grade",
        Duration::from_secs(30),
    )
    .await;
    let dev = wait_pending(&hub).await;
    hub.deny(dev);
    let refused = reaches(
        || matches!(h.snapshot().ui, UiState::Refused(_)),
        Duration::from_secs(5),
    )
    .await;
    let snap = h.snapshot();
    stop.store(true, Ordering::Relaxed);
    assert!(
        refused,
        "premise: the phone never published the refusal it was given, so there is nothing to \
         check beside it"
    );
    assert_eq!(
        snap.health,
        Health::Offline,
        "the PC said no, and the row reports a link that is poor rather than no link at all: \
         {:?}",
        snap.health
    );
}
