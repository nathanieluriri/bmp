//! Reproductions for Phase B item 1, through the API the phone app uses today.
//!
//! There is one test here on purpose: `api.rs` keeps the source in a process-wide slot,
//! so a second test in the same binary would fight over it. It also collects its findings
//! instead of asserting at the first problem, because one CI run should name every lie a
//! screen would have to live with, not only the first one.
//!
//! What is wrong today, in the order a person meets it. `start_source` runs
//! `Sender::connect`, and `connect` waits out the entire `approval_timeout` for someone to
//! press Allow, so the call that is supposed to put a pairing code on screen cannot return
//! until a human has finished deciding. Until it does there is no source slot at all, which
//! is why every poll during that window reports nothing. Then `stop_source` waits 500 ms for
//! the owner task, gives up, and returns `idle` while that task is still parked in
//! `Sender::wait_for_ready` (which never looks at a stop flag) beating the pairing: the PC
//! goes on hearing a phone the app has already reported as stopped.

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
    // pairing and leave phase 3 with nothing to stop.
    let began = Instant::now();
    let started = tokio::spawn(api::start_source(cfg.clone()));

    // Phase 2: the screen polls while a person decides, and must keep showing the wait.
    let mut polls = 0u32;
    let mut blank = 0u32;
    let mut waiting = 0u32;
    let mut slowest = Duration::ZERO;
    while began.elapsed() < Duration::from_millis(900) {
        let at = Instant::now();
        let s = api::source_state();
        slowest = slowest.max(at.elapsed());
        if s.state.is_empty() || s.state == "idle" {
            blank += 1;
        }
        if s.state.contains("approval") {
            waiting += 1;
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
    if waiting != polls - blank {
        lies.push(format!(
            "only {waiting} of {} live polls said the phone is waiting for approval",
            polls - blank
        ));
    }
    if slowest >= Duration::from_millis(50) {
        lies.push(format!(
            "one screen read waited {slowest:?} for the task that owns the sender"
        ));
    }

    // Phase 3: the user cancels. The app says stopped, so the PC has to stop hearing from
    // this phone and stop holding its pairing, and has to say so quickly.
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
