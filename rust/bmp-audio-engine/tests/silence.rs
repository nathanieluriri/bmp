//! Needs Windows, a sound card and another program that plays a steady tone.
//! The windows workflow sets that up; see docs/TESTING.md.
#![cfg(all(windows, feature = "device"))]

use bmp_audio_engine::loopback::{Link, Local, Loopback};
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
        || Link::Live,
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

/// What the capture would be without going around the driver.
#[test]
#[ignore = "needs a sound card and a tone"]
fn the_outputs_own_loopback_under_the_same_mute() {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let output = cpal::default_host().default_output_device().unwrap();
    let format: cpal::StreamConfig = output.default_output_config().unwrap().into();
    let peak = Arc::new(Mutex::new(0f32));
    let p = peak.clone();
    let stream = output
        .build_input_stream(
            &format,
            move |d: &[f32], _: &_| {
                let mut p = p.lock().unwrap();
                *p = d.iter().fold(*p, |a, s| a.max(s.abs()));
            },
            |e| println!("{e}"),
            None,
        )
        .unwrap();
    stream.play().unwrap();
    let mute = Endpoint::default_output();
    for on in [false, true, false] {
        mute.set(on);
        std::thread::sleep(Duration::from_millis(500));
        *peak.lock().unwrap() = 0.0;
        std::thread::sleep(Duration::from_secs(2));
        println!(
            "loopback of the output, muted {on}: peak {:.3}, a program is playing {:?}",
            peak.lock().unwrap(),
            mute.playing()
        );
        assert_eq!(mute.playing(), Some(true));
    }
}

#[test]
#[ignore = "needs a sound card and nothing playing"]
fn the_mute_is_left_alone_while_nothing_plays() {
    let taken = Arc::new(Mutex::new(0usize));
    let sink = taken.clone();
    let tap = Loopback::start(Box::new(move |pcm| *sink.lock().unwrap() += pcm.len()), || Link::Live).unwrap();
    tap.set_quiet(true);
    std::thread::sleep(Duration::from_secs(1));
    let mute = Endpoint::default_output();
    let mut open = 0;
    for _ in 0..1_500 {
        open += (mute.get() != Some(true)) as u32;
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("{} ms captured, not muted at {open} of 1500 looks", *taken.lock().unwrap() / 96);
    assert_eq!(open, 0);
    drop(tap);
    assert_eq!(mute.get(), Some(false), "the sound has to come back");
}

#[test]
#[ignore = "needs a sound card and a tone"]
fn a_mute_by_hand_is_got_around_as_well_and_stays() {
    let peak = Arc::new(Mutex::new(0f32));
    let p = peak.clone();
    let tap = Loopback::start(
        Box::new(move |pcm| {
            let mut p = p.lock().unwrap();
            *p = pcm.iter().fold(*p, |a, s| a.max(s.abs()));
        }),
        || Link::Live,
    )
    .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    // Not through `Endpoint`, which would take it for BMP's own.
    keyboard_mute();
    std::thread::sleep(Duration::from_secs(1));
    let mute = Endpoint::default_output();
    assert_eq!(mute.get(), Some(true));
    *peak.lock().unwrap() = 0.0;
    std::thread::sleep(Duration::from_secs(2));
    println!("muted by hand: peak {:.3}", *peak.lock().unwrap());
    assert!(*peak.lock().unwrap() > 0.01);
    drop(tap);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(mute.get(), Some(true), "that mute is not BMP's to undo");
    keyboard_mute();
}

fn keyboard_mute() {
    let sent = std::process::Command::new("powershell")
        .args(["-Command", "(New-Object -ComObject WScript.Shell).SendKeys([char]173)"])
        .status();
    assert!(sent.unwrap().success());
}

#[test]
#[ignore = "needs a sound card"]
fn a_mute_left_by_a_crash_is_given_back() {
    let mute = Endpoint::default_output();
    assert!(mute.set(true));
    // What a new process finds, minus the claim that this one still has on it.
    std::fs::copy(
        std::env::temp_dir().join("bmp-muted-outputs"),
        std::env::temp_dir().join("bmp-muted-outputs.kept"),
    )
    .unwrap();
    mute.set(false);
    std::fs::rename(
        std::env::temp_dir().join("bmp-muted-outputs.kept"),
        std::env::temp_dir().join("bmp-muted-outputs"),
    )
    .unwrap();
    keyboard_mute();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(mute.get(), Some(true));
    bmp_audio_engine::quiet::give_back();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(mute.get(), Some(false));
}

#[test]
#[ignore = "needs a sound card"]
fn the_sound_comes_back_when_the_other_side_ends_it() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let link = Arc::new(AtomicUsize::new(0));
    let c = link.clone();
    let tap = Loopback::start(Box::new(|_| {}), move || {
        [Link::Live, Link::Away, Link::Ended][c.load(Ordering::Relaxed)]
    }).unwrap();
    tap.set_quiet(true);
    std::thread::sleep(Duration::from_secs(1));
    let mute = Endpoint::default_output();
    assert_eq!(mute.get(), Some(true));
    link.store(1, Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(mute.get(), Some(false), "the phone is gone");
    link.store(0, Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(mute.get(), Some(true), "and back");
    link.store(2, Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(mute.get(), Some(false));
    assert_eq!(tap.local(), Local::Audible);
}

#[test]
#[ignore = "needs a sound card"]
fn the_sound_comes_back_when_windows_shuts_down() {
    let tap = Loopback::start(Box::new(|_| {}), || Link::Live).unwrap();
    tap.set_quiet(true);
    std::thread::sleep(Duration::from_secs(1));
    let mute = Endpoint::default_output();
    assert_eq!(mute.get(), Some(true));
    bmp_audio_engine::quiet::give_back_now();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(mute.get(), Some(false), "and it is not muted again");
}
