//! Needs Windows, a sound card and another program that plays a steady tone.
//! The windows workflow sets that up; see docs/TESTING.md.
#![cfg(all(windows, feature = "device"))]

use bmp_audio_engine::loopback::{Local, Loopback};
use bmp_audio_engine::quiet::{Endpoint, Mute};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[test]
#[ignore = "needs a sound card and a tone"]
fn the_output_is_muted_and_the_capture_still_hears() {
    let _ = env_logger::builder().is_test(true).try_init();
    let taken = Arc::new(Mutex::new(Vec::<f32>::new()));
    let sink = taken.clone();
    let tap = Loopback::start(
        Box::new(move |pcm| sink.lock().unwrap().extend_from_slice(pcm)),
        || {},
    )
    .unwrap();
    let listen = |what: &str, ms: u64| {
        taken.lock().unwrap().clear();
        std::thread::sleep(Duration::from_millis(ms));
        let pcm = std::mem::take(&mut *taken.lock().unwrap());
        let silent = pcm
            .chunks(960)
            .filter(|c| c.iter().all(|s| s.abs() < 1e-4))
            .count();
        let peak = pcm.iter().fold(0f32, |a, s| a.max(s.abs()));
        let muted = Endpoint::default_output().get();
        println!(
            "{what}: {} ms captured in {ms}, {silent} silent 10 ms blocks, peak {peak:.3}, \
             output muted {muted:?}, {:?}, error {:?}",
            pcm.len() / 96,
            tap.local(),
            tap.error()
        );
        (pcm.len() as u64 / 96, silent, peak, muted, tap.local())
    };
    listen("before", 2_000);
    tap.set_quiet(true);
    listen("changing over", 1_000);
    let (got, silent, peak, muted, local) = listen("silenced", 8_000);
    tap.set_quiet(false);
    listen("changing back", 500);
    let back = listen("audible again", 2_000);
    assert_eq!((muted, local), (Some(true), Local::Silent));
    assert!(peak > 0.01, "the capture is silent too");
    assert!((7_800..=8_200).contains(&got), "{got} ms of 8000");
    assert_eq!(silent, 0, "gaps");
    assert_eq!((back.3, back.4), (Some(false), Local::Audible));
    assert!(back.2 > 0.01);
}
