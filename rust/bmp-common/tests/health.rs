//! Phase B item 9: one health value, graded the same way on both ends, and slow
//! enough to change its mind that a screen does not flicker.
//!
//! These tests pin the bands the work order gave as starting points (great under 1%
//! loss, good under 3%) and the hysteresis around them. The point of the streaks is
//! that a person reading the word "great" is being told something the last half second
//! supports, and that one dropped datagram does not make the link look broken.

use bmp_common::{Health, HealthTracker, LinkSample, SOURCE_STALE_MS};

/// A live peer whose newest audio is `audio_age_ms` old, with no measured round trip.
fn link(loss_bp: u16, audio_age_ms: u32) -> LinkSample {
    LinkSample {
        loss_bp,
        audio_age_ms,
        rtt_ms: None,
        peer_speaking: true,
    }
}

/// Take the same reading until the tracker stops moving, then report the word.
fn settle(t: &mut HealthTracker, s: LinkSample) -> Health {
    let mut last = t.update(&s);
    for _ in 0..12 {
        last = t.update(&s);
    }
    last
}

#[test]
fn a_clean_link_takes_four_readings_before_it_says_great() {
    let mut t = HealthTracker::default();
    let good = link(0, 40);
    // Three readings is 1.5 s of heartbeats: long enough to notice a link, short enough
    // that one which was only briefly clean never gets to print the best word.
    for _ in 0..3 {
        assert_eq!(
            t.update(&good),
            Health::Weak,
            "the word rose before it was owed"
        );
    }
    assert_eq!(t.update(&good), Health::Great);
}

#[test]
fn one_bad_reading_does_not_change_the_word() {
    let mut t = HealthTracker::default();
    assert_eq!(settle(&mut t, link(0, 40)), Health::Great);
    let bad = link(900, 40);
    assert_eq!(
        t.update(&bad),
        Health::Great,
        "a single reading fell straight to the floor"
    );
    assert_ne!(
        t.update(&bad),
        Health::Great,
        "two readings of 9% loss still say great"
    );
}

#[test]
fn a_peer_that_stopped_talking_is_offline_at_once() {
    let mut t = HealthTracker::default();
    assert_eq!(settle(&mut t, link(0, 40)), Health::Great);
    let mut gone = link(0, 40);
    gone.peer_speaking = false;
    assert_eq!(
        t.update(&gone),
        Health::Offline,
        "silence is not a link quality, it is the absence of one"
    );
}

#[test]
fn a_peer_that_comes_back_is_not_made_to_wait_for_a_streak() {
    let mut t = HealthTracker::default();
    let mut gone = link(0, 40);
    gone.peer_speaking = false;
    t.update(&gone);
    assert_ne!(
        t.update(&link(0, 40)),
        Health::Offline,
        "the link is visibly alive again and the word still says offline"
    );
}

#[test]
fn loss_bands_are_one_percent_and_three_percent() {
    assert_eq!(
        settle(&mut HealthTracker::default(), link(50, 40)),
        Health::Great
    );
    assert_eq!(
        settle(&mut HealthTracker::default(), link(250, 40)),
        Health::Good
    );
    assert_eq!(
        settle(&mut HealthTracker::default(), link(500, 40)),
        Health::Weak
    );
}

#[test]
fn audio_that_arrives_late_is_capped_and_audio_that_stopped_is_weak() {
    // Nothing is being lost, and yet this is not a live-feeling link: 400 ms of audio
    // sitting somewhere before the speakers is a buffer, and the word has to admit it.
    assert_eq!(
        settle(&mut HealthTracker::default(), link(0, 400)),
        Health::Good
    );
    assert_eq!(
        settle(&mut HealthTracker::default(), link(0, 40)),
        Health::Great
    );
    // Older than the point where the hub calls a source silent is not a degraded link,
    // it is an absent one, however clean the counters look.
    assert_eq!(
        settle(&mut HealthTracker::default(), link(0, (SOURCE_STALE_MS + 500) as u32)),
        Health::Weak
    );
    // Zero audio ever and ancient audio are different facts for a screen to word, but
    // the same grade: no loss was counted because there was nothing here to lose.
    assert_eq!(
        settle(&mut HealthTracker::default(), link(0, u32::MAX)),
        Health::Weak
    );
}

#[test]
fn a_measured_round_trip_is_part_of_the_grade() {
    let mut slow = link(0, 40);
    slow.rtt_ms = Some(120);
    assert_eq!(settle(&mut HealthTracker::default(), slow), Health::Weak);

    let mut middling = link(0, 40);
    middling.rtt_ms = Some(50);
    assert_eq!(
        settle(&mut HealthTracker::default(), middling),
        Health::Good,
        "a measured 50 ms round trip cannot be graded as great"
    );

    // A number nobody took must not lift a grade either: with no measurement the bars
    // that decide are loss and how late the audio lands.
    assert_eq!(
        settle(&mut HealthTracker::default(), link(0, 40)),
        Health::Great
    );
}

#[test]
fn the_words_are_the_ones_the_screens_print() {
    assert_eq!(Health::Great.as_str(), "great");
    assert_eq!(Health::Good.as_str(), "good");
    assert_eq!(Health::Weak.as_str(), "weak");
    assert_eq!(Health::Offline.as_str(), "offline");
}

#[test]
fn the_wire_byte_survives_a_round_trip_and_refuses_a_lie() {
    for h in [Health::Offline, Health::Weak, Health::Good, Health::Great] {
        assert_eq!(Health::from_wire(h.to_wire()), Some(h));
    }
    assert_eq!(Health::from_wire(4), None, "an unknown grade must not default");
}
