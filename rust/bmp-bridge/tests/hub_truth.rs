//! Phase B item 9, read out of the two rows the two screens render.
//!
//! Item 9 asks for one health value for one link, graded the same way at both ends. The grade
//! itself is measured and pinned one level down: `bmp-common/tests/health.rs` holds the bars and
//! the hysteresis, and `source_owner.rs` shows that a published row carries a grade that agrees
//! with its own state word. What nothing holds is the boundary. `SourceStateDto` has no grade and
//! none of the four figures the PC reported, and `PeerDto` has no grade either, so both apps
//! today would have to invent a word from packet counters, which is exactly how two screens end
//! up disagreeing about one link.
//!
//! This file runs a real hub and a real phone in one process, through the same entry points the
//! apps call, and asks the plan's own question: while the network is up, do the two sides agree
//! within three seconds? It is a separate test binary rather than a second test in
//! `screen_truth.rs` because the source and the hub each live in a process-wide slot, so two
//! tests in one process would fight over them.
//!
//! Findings are collected and asserted once, the way `screen_truth.rs` does it, so one CI run
//! names every half of the boundary that is missing rather than only the first.

use bmp_bridge::api::{self, HubStartDto, SourceStartDto};
use std::net::UdpSocket;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The only four words item 9 allows for a link, spelled as `Health::as_str` spells them.
const HEALTH_WORDS: [&str; 4] = ["offline", "weak", "good", "great"];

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

/// A port for this run, asked of the OS rather than hardcoded to the default one. `start_hub`
/// turns `port: 0` into `DEFAULT_PORT` on purpose (a hub that is to be announced needs a fixed
/// port), and that port belongs to a real receiver: a desktop hub or the e2e scripts holding it on
/// the same machine would make this test fail with "no link", which is a lie about item 9.
fn free_port() -> u16 {
    let sock =
        UdpSocket::bind("127.0.0.1:0").expect("this machine hands out an ephemeral UDP port");
    sock.local_addr().expect("the port it bound").port()
}

/// A hub keeps its private key beside the trust store, so a stale directory here would mean a
/// stale trust record, which would auto-approve this phone and skip the pairing being measured.
fn fresh_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bmp-hub-truth-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

async fn until<T>(within: Duration, mut probe: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + within;
    loop {
        if let Some(v) = probe() {
            return Some(v);
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// How many reads carried a figure rather than an absence of one.
fn spoken(v: &[Option<u32>]) -> usize {
    v.iter().filter(|x| x.is_some()).count()
}

#[tokio::test]
async fn the_two_screens_grade_one_link_the_same_way() {
    let mut lies: Vec<String> = Vec::new();
    let dir = fresh_dir("grade");

    // Diagnostic recording, so the hub needs no output device. Item 9 is about what each end
    // knows about the link, and none of it depends on a sound card.
    let hub = api::start_hub(HubStartDto {
        port: free_port(),
        name: "Hub Truth".into(),
        store_path: dir.join("peers.json").display().to_string(),
        require_pairing: true,
        announce: false,
        record_path: dir.join("mix.wav").display().to_string(),
        ..HubStartDto::default()
    })
    .await
    .expect("a hub starts in diagnostic mode on this machine");
    let port = hub.port;

    api::start_source(SourceStartDto {
        hub: "127.0.0.1".into(),
        port,
        name: "Pixel 8 truth".into(),
        identity: "pixel-truth-secret".into(),
        approval_timeout_ms: 20_000,
        ..SourceStartDto::default()
    })
    .await
    .expect("the phone pairs with a hub on this machine");

    let dev = until(Duration::from_secs(6), || {
        api::hub_state()
            .pending
            .first()
            .map(|p| p.device_id.clone())
    })
    .await
    .expect("the PC listed the pairing it was told to wait for");
    api::approve(dev.clone()).expect("approving the device the PC listed");

    // Feed a little faster than real time, so the phone always has something to send and the PC
    // has a fresh measurement to report. A backlog is item 10's subject, not this one.
    let streaming = until(Duration::from_secs(10), || {
        let _ = api::push_pcm(tone(60, 440.0));
        let s = api::source_state();
        (s.state == "streaming").then_some(s)
    })
    .await;
    let Some(first) = streaming else {
        let hub = api::hub_state();
        let rows: Vec<(&str, bool, bool)> = hub
            .peers
            .iter()
            .map(|p| (p.name.as_str(), p.streaming, p.stale))
            .collect();
        let word = api::source_state().state;
        let _ = api::stop_source().await;
        let _ = api::stop_hub().await;
        let _ = std::fs::remove_dir_all(&dir);
        panic!(
            "the PC never reported fresh audio, so there is no link for either screen to grade: \
             the phone last said {word:?} and the hub's rows are {rows:?}"
        );
    };

    let mut phone_words: Vec<String> = vec![first.health];
    let mut hub_words: Vec<String> = Vec::new();
    let mut ages: Vec<Option<u32>> = Vec::new();
    let mut jitters: Vec<Option<u32>> = Vec::new();
    let mut losses: Vec<Option<u32>> = Vec::new();
    let mut depths: Vec<Option<u32>> = Vec::new();
    let mut peer_losses: Vec<Option<u32>> = Vec::new();
    let began = Instant::now();
    let mut agreed_ms: Option<u128> = None;
    while began.elapsed() < Duration::from_secs(3) {
        let _ = api::push_pcm(tone(60, 440.0));
        let p = api::source_state();
        let h = api::hub_state();
        let peer = h.peers.into_iter().find(|x| x.device_id == dev);
        phone_words.push(p.health.clone());
        ages.push(p.audio_age_ms);
        jitters.push(p.hub_jitter_ms);
        losses.push(p.loss_bp);
        depths.push(p.depth_ms);
        if let Some(peer) = peer {
            hub_words.push(peer.health.clone());
            peer_losses.push(peer.loss_bp);
            // The whole window is walked even once they agree: the findings below are about what
            // the rows carry over time, and stopping early would trade evidence for a faster test.
            if agreed_ms.is_none() && p.health == peer.health && peer.health != "offline" {
                agreed_ms = Some(began.elapsed().as_millis());
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // The vocabulary, before any one moment. The phone always has a grade to show, because its
    // view carries one; the hub has none until it has sealed a heartbeat, and an empty string is
    // how that absence arrives, which the finding below is about rather than this one.
    let stranger: Vec<&str> = phone_words
        .iter()
        .map(String::as_str)
        .filter(|w| !HEALTH_WORDS.contains(w))
        .collect();
    if !stranger.is_empty() {
        lies.push(format!(
            "the phone's row printed {stranger:?} as a link grade, which is not one of item 9's \
             four words {HEALTH_WORDS:?}"
        ));
    }
    let other: Vec<&str> = hub_words
        .iter()
        .map(String::as_str)
        .filter(|w| !HEALTH_WORDS.contains(w) && !w.is_empty())
        .collect();
    if !other.is_empty() {
        lies.push(format!(
            "the hub's row printed {other:?} as a link grade, which is not one of item 9's four \
             words {HEALTH_WORDS:?}"
        ));
    }
    if !hub_words.is_empty() && hub_words.iter().all(|w| w.is_empty()) {
        lies.push(format!(
            "the hub's own peer row carried no grade in {} reads while this phone was streaming, \
             so the desktop screen has nothing to print for a link it is measuring itself",
            hub_words.len()
        ));
    }

    // Both ends agree, which is the plan's own clause for item 9. The clock starts at the read
    // that says the PC is hearing this phone, which is a protocol fact rather than a moment
    // chosen because the words had settled by then.
    if agreed_ms.is_none() {
        lies.push(format!(
            "in {} ms after the PC first reported fresh audio from this phone, the two screens \
             never said the same thing about one link: the phone said {phone_words:?} and the hub \
             said {hub_words:?}",
            began.elapsed().as_millis()
        ));
    }

    // The figures the PC sealed have to reach the phone's row, or the grade is a word nobody can
    // explain and item 10 has no counters to write either.
    if spoken(&losses) == 0 {
        lies.push(format!(
            "the PC counted loss on this uplink and none of the {} phone reads carried the figure",
            losses.len()
        ));
    }
    if spoken(&depths) == 0 {
        lies.push(format!(
            "the PC holds audio for playout and none of the {} phone reads carried the depth",
            depths.len()
        ));
    }
    if spoken(&jitters) == 0 {
        lies.push(format!(
            "item 4 measured this stream's arrival spacing at the PC and none of the {} phone \
             reads carried it",
            jitters.len()
        ));
    }
    if ages.iter().all(|a| a.map_or(true, |ms| ms >= 2_000)) {
        lies.push(format!(
            "no phone read reported the PC decoding this phone's audio within 2 s: {ages:?}, \
             while the same device's row said streaming"
        ));
    }
    if spoken(&peer_losses) == 0 {
        lies.push(
            "the hub measured this uplink's loss and its own peer row does not carry the number, \
             so the screen that made it cannot explain the grade beside it"
                .to_string(),
        );
    }

    // A row that says there is no session must not keep describing one. `stop_source` already
    // forces the word and clears the pairing code; item 9 asks the same of the grade and of the
    // four figures, because "great" beside a stopped session is the two-vocabulary bug with
    // numbers instead of words.
    let stopped = api::stop_source().await.expect("stopping the phone");
    if stopped.health != "offline" {
        lies.push(format!(
            "after the phone stopped, its row still graded the link {:?} while saying {:?}",
            stopped.health, stopped.state
        ));
    }
    let kept: Vec<&str> = [
        ("loss", stopped.loss_bp),
        ("depth", stopped.depth_ms),
        ("audio age", stopped.audio_age_ms),
        ("jitter", stopped.hub_jitter_ms),
    ]
    .into_iter()
    .filter(|(_, v)| v.is_some())
    .map(|(n, _)| n)
    .collect();
    if !kept.is_empty() {
        lies.push(format!(
            "the row a stopped phone returns still carries {} from a session that has ended, \
             beside a word that says it has",
            kept.join(", ")
        ));
    }

    let _ = api::stop_hub().await;
    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        lies.is_empty(),
        "the two screens do not yet share one health value for one link:\n{}",
        lies.join("\n")
    );
}
