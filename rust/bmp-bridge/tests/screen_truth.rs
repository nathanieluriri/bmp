//! Phase B item 7, read out of the row the phone app renders.
//!
//! The owner task already publishes an honest view: `source_owner.rs` shows the snapshot
//! turning "streaming" off until the PC reports fresh audio, and `state_sync.rs` shows a
//! refusal reaching the sender as a refusal. This file asks the same questions one level up,
//! of the `SourceStateDto` row, because that flattened row is what a screen actually reads
//! and nothing forces it to keep the view's word. `state_dto` is hand-written, so a field can
//! be true in the view and missing from the row, and the word can be the sender's rather than
//! the screen's. Item 7 says one enum drives the UI; this is the boundary where that either
//! holds or does not.
//!
//! One test, for the reason `source_lifecycle.rs` gives: the source lives in a process-wide
//! slot. It collects findings instead of asserting at the first one, so a single CI run names
//! every word a person holding the phone would have to live with.

use bmp_audio_engine::{AudioEngine, EngineConfig, FileSink};
use bmp_bridge::api::{self, SourceStateDto, SourceStartDto};
use bmp_common::{DeviceId, Identity, PcmFormat};
use bmp_networking::{EngineSink, Hub, HubConfig};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HUB_DEVICE: [u8; 8] = [9, 9, 9, 9, 9, 9, 9, 9];

/// Words that belong to the sender's machinery. Item 7 gives a screen its own vocabulary, so
/// any of these in a row means the UI is reading the transport instead of its own state.
const SENDER_ONLY: [&str; 5] = ["live", "verifying", "rejected", "disconnected", "lost"];

fn fresh_path(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("bmp-screen-truth-{tag}.json"));
    let _ = std::fs::remove_file(&p);
    let _ = std::fs::remove_file(p.with_extension("tmp"));
    p
}

/// A hub that waits for a person. It is the only configuration where "allowed" and "I can hear
/// you" come apart, which is the gap this item is about.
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

/// The pairing a phone asks for. The approval timeout is deliberately far longer than the
/// test: a phone that gave up on its own would make every later finding about the wrong thing.
fn start_cfg(addr: SocketAddr, tag: &str) -> SourceStartDto {
    SourceStartDto {
        hub: addr.ip().to_string(),
        port: addr.port() as u32,
        name: format!("Pixel 8 {tag}"),
        identity: format!("pixel-{tag}-secret"),
        approval_timeout_ms: 20_000,
        ..SourceStartDto::default()
    }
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

/// 48 kHz stereo samples, which is what `push_pcm` takes.
fn tone(ms: usize, freq: f32) -> Vec<f32> {
    let n = 48 * ms;
    (0..n * 2)
        .map(|i| {
            let t = (i / 2) as f32 / 48_000.0;
            0.5 * (2.0 * std::f32::consts::PI * freq * t).sin()
        })
        .collect()
}

/// Words that mean a person still has something to do with the pairing. Item 7 spells two of
/// them; the sender's synonym is included so that a wrong word is named by the vocabulary check
/// at the end rather than by an assertion about the wrong moment.
fn is_a_decision(word: &str) -> bool {
    matches!(word, "waiting for approval" | "comparing code" | "verifying")
}

/// Read the row the way a screen does: on a timer, keeping every answer.
async fn poll(times: u32) -> Vec<SourceStateDto> {
    let mut out = Vec::with_capacity(times as usize);
    for _ in 0..times {
        out.push(api::source_state());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    out
}

/// Poll until the row describes something other than an outstanding decision, or the bound runs
/// out. This is the moment the item is about: everything after it is an answer, not a wait.
async fn after_the_decision(within: Duration) -> Option<SourceStateDto> {
    let until = Instant::now() + within;
    loop {
        let s = api::source_state();
        if !s.state.is_empty() && !is_a_decision(&s.state) {
            return Some(s);
        }
        if Instant::now() >= until {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn a_phone_screen_says_only_what_the_pc_can_confirm() {
    let mut lies: Vec<String> = Vec::new();
    let mut words: Vec<String> = Vec::new();

    // ------------------------------------------------------------ allowed, quiet --
    let (hub, addr, hub_stop) = pairing_hub("screen-approve").await;
    if let Err(e) = api::start_source(start_cfg(addr, "screen-approve")).await {
        lies.push(format!("the phone could not start pairing: {e}"));
    }
    let dev = pending_device(&hub).await;

    // The decision window: the word says a person is needed, and the code is why they are.
    let deciding = poll(10).await;
    for s in &deciding {
        words.push(s.state.clone());
    }
    let undecided: Vec<&str> = deciding
        .iter()
        .map(|s| s.state.as_str())
        .filter(|w| !is_a_decision(w))
        .collect();
    if !undecided.is_empty() {
        lies.push(format!(
            "{} of {} reads while a person was still deciding did not say so: {undecided:?}",
            undecided.len(),
            deciding.len()
        ));
    }
    let coded = deciding.iter().filter(|s| s.sas.len() == 6).count();
    if coded != deciding.len() {
        lies.push(format!(
            "{} of {} reads during the wait carried no 6 digit code, so there was nothing to \
             compare with the PC",
            deciding.len() - coded,
            deciding.len()
        ));
    }

    // Allow, and then nothing: the slot is open and the PC has not said it hears this phone.
    hub.accept(dev.0);
    let quiet: Vec<SourceStateDto> = match after_the_decision(Duration::from_secs(6)).await {
        Some(first) => {
            let mut v = vec![first];
            v.extend(poll(30).await);
            v
        }
        None => {
            lies.push(
                "six seconds after the PC allowed the pairing the row still described an open \
                 pairing decision, so the phone never learned the answer"
                .to_string(),
            );
            Vec::new()
        }
    };
    for s in &quiet {
        words.push(s.state.clone());
    }
    let not_quiet: Vec<&str> = quiet
        .iter()
        .map(|s| s.state.as_str())
        .filter(|w| *w != "connected")
        .collect();
    if !quiet.is_empty() && !not_quiet.is_empty() {
        lies.push(format!(
            "a paired phone with no captured audio anywhere is not shown as \"connected\": \
             across {} reads the row said {not_quiet:?}. Item 7 reserves \"streaming\" for \
             sound the PC confirms, and this session has none, so the honest word is the quiet \
             one. The row is carrying the sender's word for its own state instead of the \
             screen's word for the session.",
            quiet.len()
        ));
    }
    let after_the_answer = quiet.iter().filter(|s| s.sas.len() == 6).count();
    if after_the_answer > 0 {
        lies.push(format!(
            "{after_the_answer} of {} reads kept printing the 6 digit pairing code after the PC \
             had answered. A code on screen means there is still something to compare; once the \
             verdict is in, leaving it up claims the wait is still going.",
            quiet.len()
        ));
    }

    // Now capture, which is the only thing that can make "streaming" true.
    let mut streamed = false;
    let mut heard = 0u64;
    for _ in 0..60 {
        api::push_pcm(tone(50, 500.0)).expect("feed the running source");
        heard = hub.peer_for(dev.0).map(|p| p.audio_packets).unwrap_or(0);
        let s = api::source_state();
        words.push(s.state.clone());
        if s.state == "streaming" {
            streamed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    if !streamed {
        lies.push(format!(
            "the PC counted {heard} audio packets from this phone and no read of the row ever \
             said \"streaming\"; it last said {:?}",
            api::source_state().state
        ));
    }

    let stopped = api::stop_source().await;
    match &stopped {
        Ok(s) => {
            words.push(s.state.clone());
            if s.sas.len() == 6 {
                lies.push(
                    "the phone stopped and the row it returned still carries a pairing code"
                        .to_string(),
                );
            }
        }
        Err(e) => lies.push(format!("stopping the phone failed: {e}")),
    }

    // ------------------------------------------------------------------ refused --
    // A refusal has to reach the screen as one, and it has to outlive the task that saw it.
    let (hub2, addr2, hub2_stop) = pairing_hub("screen-deny").await;
    if let Err(e) = api::start_source(start_cfg(addr2, "screen-deny")).await {
        lies.push(format!("the phone could not start its second pairing: {e}"));
    }
    let dev2 = pending_device(&hub2).await;
    hub2.deny(dev2.0);
    let refused: Vec<SourceStateDto> = match after_the_decision(Duration::from_secs(6)).await {
        Some(first) => {
            let mut v = vec![first];
            v.extend(poll(8).await);
            v
        }
        None => {
            lies.push(
                "six seconds after the PC denied the pairing the row still said the phone was \
                 waiting for approval"
                .to_string(),
            );
            Vec::new()
        }
    };
    for s in &refused {
        words.push(s.state.clone());
    }
    let not_refused = refused.iter().filter(|s| s.state != "refused").count();
    if !refused.is_empty() && not_refused > 0 {
        let said: Vec<&str> = refused.iter().map(|s| s.state.as_str()).collect();
        lies.push(format!(
            "the PC said no, and {} of {} later reads did not put a refusal on the screen: the \
             row said {said:?}. Item 7 has one word for this. A task that has finished is \
             allowed to stop reporting numbers, but the answer it was given is the thing a \
             person is still looking at.",
            not_refused,
            refused.len()
        ));
    }
    let reasoned = refused.iter().filter(|s| !s.error.is_empty()).count();
    if !refused.is_empty() && reasoned != refused.len() {
        lies.push(format!(
            "only {reasoned} of {} reads of a refused pairing carried the reason, so a person \
             is told no without being told why",
            refused.len()
        ));
    }

    let _ = api::stop_source().await;
    hub_stop.store(true, Ordering::Relaxed);
    hub2_stop.store(true, Ordering::Relaxed);

    // The vocabulary, rather than any one moment: a screen is meant to read exactly one set
    // of words, and the sender's internal states are not in it.
    let internal: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| SENDER_ONLY.contains(w))
        .collect();
    if !internal.is_empty() {
        let mut uniq = internal.clone();
        uniq.sort_unstable();
        uniq.dedup();
        lies.push(format!(
            "{} screen reads printed a word from the sender's machinery rather than item 7's \
             vocabulary: {uniq:?}. One enum is supposed to drive the UI.",
            internal.len()
        ));
    }

    assert!(
        lies.is_empty(),
        "the row a phone screen renders does not say what the PC can confirm:\n{}",
        lies.join("\n")
    );
}
