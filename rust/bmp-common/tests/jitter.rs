//! Phase B item 4: the PC is the end that hears the stream, so the unevenness of a source's
//! arrivals is something it has to say rather than something the phone guesses.
//!
//! Two things are pinned here. The first is the measurement: a stream that arrives as evenly as
//! it was spoken has no jitter to report, one packet that comes late has to move the number and
//! then let it settle again, because a figure that only ever climbs is an alarm rather than a
//! measurement, and a phone that corrects its own clock must not be reported as a link that fell
//! apart. The second is the shape of the answer on the wire, which is the part that decides
//! whether a phone and a PC built from different commits can still talk: the figure sits at the
//! end of a `Status`, an older heartbeat that stops before it must still parse, and stopping early
//! must not be read as "zero", because that would turn a PC that never looked into a PC that found
//! a perfect link.

use bmp_common::{
    Health, JitterEstimator, Reader, Status, Writer, JITTER_UNMEASURED, STATUS_APPROVED,
};

/// Packets spoken 10 ms apart, seen by a host that agrees, except that the arrival clock is
/// pushed `late` microseconds off for every packet from `late_from` onwards.
fn feed(e: &mut JitterEstimator, n: usize, late_from: usize, late: u64) {
    let start = 1_700_000_000_000_000u64;
    for i in 0..n {
        let spoken = start + i as u64 * 10_000;
        let shift = if i >= late_from { late } else { 0 };
        // The sender's stamp and the receiver's clock start at different places, which is the
        // whole reason the estimate differences them rather than comparing them.
        e.observe(spoken, start + 4_000_000 + i as u64 * 10_000 + shift);
    }
}

#[test]
fn a_single_packet_is_not_a_jitter_reading() {
    // One arrival has no spacing to compare against. Reporting zero here would be the same lie
    // as reporting it for a hub that has never looked, so the answer has to be "nothing yet".
    let mut e = JitterEstimator::new();
    assert_eq!(e.us(), None);
    e.observe(1_000_000, 1_010_000);
    assert_eq!(e.us(), None);
}

#[test]
fn an_even_stream_measures_nothing_to_complain_about() {
    let mut e = JitterEstimator::new();
    feed(&mut e, 20, usize::MAX, 0);
    assert_eq!(e.us(), Some(0), "arrivals spaced exactly as spoken");
}

#[test]
fn a_constant_offset_is_not_jitter() {
    // A link that adds half a second in one direction has a delay, not a jitter. Nothing on this
    // end knows the sender's clock, so the only defence is that the estimate works on the spacing
    // between successive arrivals rather than reading any single one.
    let mut e = JitterEstimator::new();
    let start = 1_700_000_000_000_000u64;
    for i in 0..20 {
        e.observe(
            start + i as u64 * 10_000,
            start + 500_000_000 + i as u64 * 10_000,
        );
    }
    assert_eq!(e.us(), Some(0), "a fixed half second trip");
}

#[test]
fn a_step_on_the_senders_clock_is_not_a_rough_link() {
    // The stamp compared here is the phone's wall clock, and phones correct their clocks: an NTP
    // step after a suspend, or a person who landed somewhere else. One such step putting hours of
    // wander on the screen would be a catastrophe no network caused, so a spacing beyond the
    // hub's own staleness bar is dropped as the clock event it is rather than averaged in.
    let mut e = JitterEstimator::new();
    feed(&mut e, 10, usize::MAX, 0);
    let before = e.us().expect("ten arrivals in step have been compared");
    let start = 1_700_000_000_000_000u64;
    for i in 10..16 {
        e.observe(
            start + i as u64 * 10_000 + 3_600_000_000,
            start + 4_000_000 + i as u64 * 10_000,
        );
    }
    assert_eq!(
        e.us(),
        Some(before),
        "an hour of clock step moved the figure to {:?}",
        e.us()
    );
}

#[test]
fn a_late_packet_moves_the_figure_and_a_return_to_rhythm_lets_it_settle() {
    let mut e = JitterEstimator::new();
    feed(&mut e, 12, 11, 50_000);
    let peak = e.us().expect("twelve packets with one of them out of step is a reading");
    assert!(
        peak > 0 && peak < 50_000,
        "a 50 ms slip reported {peak} us: the number is either uncopied or undamped"
    );
    // Sixteen further packets in step is one time constant of the smoothing, so the figure has
    // to have fallen a long way by now without reaching zero by fiat.
    feed_more(&mut e, 12, 16);
    let after = e.us().expect("it keeps measuring while the stream runs");
    assert!(
        after < peak,
        "the estimate went from {peak} us to {after} us across sixteen packets that were on time"
    );
}

/// Keep the rhythm going from where `feed` left it, so a test can watch the average move.
fn feed_more(e: &mut JitterEstimator, from: usize, n: usize) {
    let start = 1_700_000_000_000_000u64;
    for i in from..from + n {
        e.observe(start + i as u64 * 10_000, start + 4_000_000 + i as u64 * 10_000);
    }
}

#[test]
fn the_jitter_figure_is_the_last_field_of_a_status() {
    // Field order is the compatibility contract, so it is asserted as a length as well as a
    // value. Everything before it keeps its place: a phone that cannot read the new field can
    // still read the old ones.
    let s = Status {
        rev: 11,
        flags: STATUS_APPROVED,
        audio_age_ms: 30,
        loss_bp: 80,
        depth_ms: 55,
        echo_us: 1_200_000,
        health: Health::Good.to_wire(),
        jitter_ms: 42,
    };
    let mut w = Writer::new();
    s.write(&mut w);
    let body = w.finish();
    assert_eq!(body.len(), 4 + 2 + 4 + 2 + 2 + 8 + 1 + 2, "wire size");
    let back = Status::read(&mut Reader::new(&body)).expect("a whole heartbeat reads");
    assert_eq!(back, s);
    assert_eq!(back.jitter(), Some(42));
}

#[test]
fn a_heartbeat_without_the_field_is_silence_rather_than_zero() {
    // This is the payload an older PC sends: the same heartbeat, two bytes shorter. Refusing it
    // would cost the phone everything the status carries, including the heartbeat its silence
    // ladder counts, so it has to read, and read as "this PC never measured it".
    let mut w = Writer::new();
    Status {
        rev: 4,
        flags: STATUS_APPROVED,
        audio_age_ms: 20,
        loss_bp: 0,
        depth_ms: 40,
        echo_us: 800_000,
        health: Health::Weak.to_wire(),
        jitter_ms: 7,
    }
    .write(&mut w);
    let body = w.finish();
    let old = &body[..body.len() - 2];
    let back = Status::read(&mut Reader::new(old)).expect("an older heartbeat still parses");
    assert_eq!(back.rev, 4);
    assert_eq!(back.loss_bp, 0);
    assert_eq!(back.echo_us, 800_000);
    assert_eq!(back.jitter(), None);
    assert_eq!(back.jitter_ms, JITTER_UNMEASURED);
}

#[test]
fn a_status_nobody_filled_in_says_nothing_about_jitter() {
    // The default has to mean "not reported" too, or a hub built by `Default` claims a flat link.
    let none = Status::default();
    assert_eq!(none.jitter(), None);
    assert_eq!(none.jitter_ms, JITTER_UNMEASURED);
}
