//! Phase B item 1, through the API the phone app uses.
//!
//! There is one test here on purpose: `api.rs` keeps the source in a process-wide slot,
//! so a second test in the same binary would fight over it. It also collects its findings
//! instead of asserting at the first problem, because one CI run should name every lie a
//! screen would have to live with, not only the first one.
//!
//! The demands, in the order a person meets them. Asking to pair has to answer while the
//! pairing is still open, because what the caller wants is the code to read off the other
//! screen, not the verdict; every poll after that has to say the same word, show the same
//! code, and stay quick. Cancelling has to end the task, and an ended task has to leave
//! the PC with nothing to show and nothing to hear. Before the owner task, `start_source`
//! ran `Sender::connect` on its own caller, which waits out the whole `approval_timeout`
//! for a human, so there was no source slot to read during the wait; `stop_source` then
//! waited 500 ms for a task parked in `Sender::wait_for_ready`, gave up, and returned
//! `idle` while that task went on beating the pairing, so the PC kept hearing a phone the
//! app had already reported stopped. Both halves were reproduced red on CI first.

use bmp_audio_engine::{AudioEngine, EngineConfig, FileSink};
use bmp_bridge::api::{self, SourceStartDto};
use bmp_common::{DeviceId, Identity, PcmFormat};
use bmp_networking::{EngineSink, Hub, HubConfig};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HUB_DEVICE: [u8; 8] = [9, 9, 9, 9, 9, 9, 9, 9];

fn fresh_path(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("bmp-lifecycle-{tag}.json"));
    let _ = std::fs::remove_file(&p);
    let _ = std::fs::remove_file(p.with_extension("tmp"));
    p
}

/// A hub that waits for a person, which is the only configuration where the approval
/// timeout matters.
async fn pairing_hub(tag: &str) -> (Arc<Hub>, SocketAddr, Arc<AtomicBool>) {
    let engine = Arc::new(Mutex::new(
        AudioEngine::new(
            EngineConfig::offline(),
            Box::new(FileSink::memory(PcmFormat::standard())),
        )
        .expect("engine"),
    ));
    engine.lock().expect("engine lock").play().expect("play");
    let cfg = HubConfig {
        require_pairing: true,
        ..HubConfig::loopback(0)
    };
    let hub = Arc::new(
        Hub::bind(
            cfg,
            Identity::from_label(&format!("hub-{tag}")),
            DeviceId(HUB_DEVICE),
            fresh_path(tag),
            Arc::new(EngineSink::new(engine)),
        )
        .await
        .expect("bind hub"),
    );
    let addr = hub.addr().expect("hub addr");
    let stop = Arc::new(AtomicBool::new(false));
    tokio::spawn(Arc::clone(&hub).run(Arc::clone(&stop)));
    tokio::time::sleep(Duration::from_millis(20)).await;
    (hub, addr, stop)
}

/// The pairing the hub is holding for this phone, once the handshake landed.
async fn pending_device(hub: &Hub) -> DeviceId {
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        if let Some(dev) = hub.pending().first().map(|p| p.0) {
            return dev;
        }
        assert!(
            Instant::now() < until,
            "the PC never listed the pairing it was told to wait for"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// How many packets the hub has counted from this phone. It is the only honest witness
/// of whether a stopped source is still talking.
fn heard(hub: &Hub, dev: DeviceId) -> u64 {
    hub.peer_for(dev.0).map(|p| p.packets).unwrap_or(0)
}

#[tokio::test]
async fn a_phone_stopped_while_waiting_for_approval_stays_stopped() {
    let (hub, addr, hub_stop) = pairing_hub("stop-while-waiting").await;
    // Six digits to read and a button to press: the app has to stay useful for all of it.
    let approval = Duration::from_millis(2_500);
    let cfg = SourceStartDto {
        hub: addr.ip().to_string(),
        port: addr.port() as u32,
        name: "Pixel 8".into(),
        identity: "pixel-install-secret".into(),
        approval_timeout_ms: approval.as_millis() as u64,
        ..SourceStartDto::default()
    };
    let mut lies: Vec<String> = Vec::new();

    // Phase 1: asking to pair has to answer. Spawning it rather than cancelling it is
    // deliberate: dropping `start_source` halfway through the handshake would abandon the
    // pairing and leave phase 4 with nothing to stop.
    let began = Instant::now();
    let started = tokio::spawn(api::start_source(cfg.clone()));

    // Phase 2: the screen polls while the pairing is open, and must never lose the row. The
    // short settle is not a concession: a read taken before the runtime has even scheduled
    // `start_source` is a screen polling a fraction of a second after the tap, not one that
    // has lost the session. What this phase counts is the ~900 ms after it, which the current
    // code cannot cover at all: `start_source` has not returned, so no source exists to read.
    tokio::time::sleep(Duration::from_millis(5)).await;
    let mut polls = 0u32;
    let mut blank = 0u32;
    let mut slowest = Duration::ZERO;
    while began.elapsed() < Duration::from_millis(900) {
        let at = Instant::now();
        let s = api::source_state();
        slowest = slowest.max(at.elapsed());
        if s.state.is_empty() || s.state == "idle" {
            blank += 1;
        }
        polls += 1;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let answered_in = began.elapsed();
    let answered = started.is_finished();

    let outcome = started.await.expect("the pairing task vanished");
    if let Err(e) = &outcome {
        lies.push(format!("pairing itself failed: {e}"));
    }
    let dev = pending_device(&hub).await;
    if !answered {
        lies.push(format!(
            "start_source had not answered {answered_in:?} after being asked to pair; it waits \
             out the whole approval timeout, so the screen cannot show the code the wait is for"
        ));
    }
    if blank > 0 {
        lies.push(format!(
            "a poll while the phone was pairing reported nothing {blank} times out of {polls}, \
             so the pairing code the user has to compare was not on screen"
        ));
    }
    if slowest >= Duration::from_millis(50) {
        lies.push(format!(
            "one screen read waited {slowest:?} for the task that owns the sender"
        ));
    }

    // Phase 3: the wait itself, once the code exists. A person spends seconds here, and the
    // screen has to hold still through it: the same word, the same code, every read quick. No
    // honest implementation can already be saying "waiting for approval" the millisecond it was
    // asked, which is why this is measured from the handshake rather than from the request, and
    // why phase 2 above only insists that the row exist.
    let mut polls3 = 0u32;
    let mut blank3 = 0u32;
    let mut waiting3 = 0u32;
    let mut coded3 = 0u32;
    let mut slowest3 = Duration::ZERO;
    for _ in 0..10 {
        let at = Instant::now();
        let s = api::source_state();
        slowest3 = slowest3.max(at.elapsed());
        if s.state.is_empty() || s.state == "idle" {
            blank3 += 1;
        }
        if s.state.contains("approval") {
            waiting3 += 1;
        }
        if s.sas.len() == 6 {
            coded3 += 1;
        }
        polls3 += 1;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    if blank3 > 0 {
        lies.push(format!(
            "the row vanished on {blank3} of {polls3} polls while a person was deciding, so the \
             pairing code blinked out"
        ));
    }
    if waiting3 != polls3 - blank3 {
        lies.push(format!(
            "only {waiting3} of {} polls during the wait said the phone is waiting for approval",
            polls3 - blank3
        ));
    }
    if coded3 != polls3 {
        lies.push(format!(
            "{} of {polls3} polls had no 6 digit code while the phone was waiting, so there was \
             nothing to compare with the PC",
            polls3 - coded3
        ));
    }
    if slowest3 >= Duration::from_millis(50) {
        lies.push(format!(
            "one poll of the wait waited {slowest3:?} for the task that owns the sender"
        ));
    }

    // Phase 4: the user cancels. First give the loop time to enter its wait for a human,
    // which is the state a person actually cancels from. Cancelling the instant pairing
    // returns lets the task notice the flag before it ever parks, and the test passes on a
    // lucky schedule instead of on the behaviour it is meant to require.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let heard_before = heard(&hub, dev);
    let began_stop = Instant::now();
    let stopped = api::stop_source().await;
    let stop_took = began_stop.elapsed();
    if let Err(e) = &stopped {
        lies.push(format!("stopping the phone failed: {e}"));
    }
    tokio::time::sleep(Duration::from_millis(800)).await;
    let still_listed = hub.pending().iter().any(|p| p.0 == dev);
    let still_talking = hub.peer_for(dev.0).map(|p| p.packets > heard_before).unwrap_or(false);
    let after = api::source_state();
    hub_stop.store(true, Ordering::Relaxed);

    if stop_took >= Duration::from_millis(400) {
        lies.push(format!(
            "stop_source spent {stop_took:?} waiting for a task it then abandoned anyway, and \
             returned a state to a UI that was already gone"
        ));
    }
    if still_listed {
        lies.push("the PC is still offering a pairing for a phone the app stopped".into());
    }
    if still_talking {
        lies.push(format!(
            "the PC counted more packets from a phone that says it stopped ({heard_before} \
             before, {} after): the owner task outlived its own stop and keeps the session warm \
             behind the UI's back",
            heard(&hub, dev)
        ));
    }
    if after.running || !after.state.is_empty() && after.state != "idle" {
        lies.push(format!(
            "the app said stopped but a later poll says running={} state={:?}",
            after.running, after.state
        ));
    }

    assert!(
        lies.is_empty(),
        "a phone stopped while waiting for approval did not stay stopped:\n{}",
        lies.join("\n")
    );
}
