//! Phase B item 9: one health value for one link, graded the same way at both ends.
//!
//! A screen is allowed one word about the link, and the word has to be true of the last
//! couple of seconds rather than of the last datagram. Both ends therefore share this
//! enum and this grader, and each feeds it the numbers it can actually see: the phone
//! sees the hub's heartbeat, which carries the hub's own loss and freshness counts, and
//! the hub sees the audio arriving. That is also why the grade crosses the wire as one
//! byte: the PC's view of a stream is a fact the phone cannot derive for itself, and a
//! second vocabulary for it on either side is how two screens end up disagreeing.

use std::cmp::Ordering;

/// The four words a screen may print, ranked worst to best so [`Ord`] is the ranking and
/// the wire byte order matches it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Health {
    /// No way to tell: the peer is not audible at all.
    #[default]
    Offline,
    /// Something is arriving, but too late or too patchily to trust.
    Weak,
    /// Arriving, with room to spare.
    Good,
    /// Arriving as fresh as the link can make it.
    Great,
}

impl Health {
    /// The word itself. Fixed, because the bridge carries it to two UIs and the golden
    /// screenshots of Phase E depend on the spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Health::Offline => "offline",
            Health::Weak => "weak",
            Health::Good => "good",
            Health::Great => "great",
        }
    }

    pub fn to_wire(self) -> u8 {
        match self {
            Health::Offline => 0,
            Health::Weak => 1,
            Health::Good => 2,
            Health::Great => 3,
        }
    }

    /// An unknown byte is not a grade. A caller that has to show something shows the
    /// absence of one rather than guessing the peer is fine.
    pub fn from_wire(v: u8) -> Option<Health> {
        match v {
            0 => Some(Health::Offline),
            1 => Some(Health::Weak),
            2 => Some(Health::Good),
            3 => Some(Health::Great),
            _ => None,
        }
    }
}

/// One side's observation of a link, as input to a grade.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkSample {
    /// Holes the receiving end counted in the sender's sequence numbers.
    pub loss_bp: u16,
    /// ms since the newest audio decoded, or the largest value the field holds when none
    /// ever has. Nothing and nothing-yet-but-late are different facts to word.
    pub audio_age_ms: u32,
    /// A measured round trip, or `None` while no honest one exists. The bars below are
    /// dormant until Phase D makes a round trip measurable; an unmeasured number must not
    /// lift a grade any more than it should sink one.
    pub rtt_ms: Option<u32>,
    /// This side is hearing from the peer at all: a sealed heartbeat, an open session.
    pub peer_speaking: bool,
}

/// Great is loss under 1% and audio landing within this.
const GREAT_LOSS_BP: u16 = 100;
/// Good is loss under 3%.
const GOOD_LOSS_BP: u16 = 300;
/// Audio this late is buffered rather than live, whatever the loss counter says.
const GREAT_AUDIO_MS: u32 = 150;
/// Past this the stream is behind a person's hands, so it cannot be good either.
const GOOD_AUDIO_MS: u32 = 600;
const GREAT_RTT_MS: u32 = 30;
const GOOD_RTT_MS: u32 = 80;

/// Readings needed to raise the word, and to lower it.
///
/// Rising is slower than falling on purpose: about two seconds of heartbeats have to
/// argue for "great" before a screen prints it, while a second of them arguing against is
/// enough to stop printing it. The counts are read against the peer's own reporting
/// interval, so they mean seconds rather than however often a UI happened to poll.
const RISE_AFTER: u8 = 4;
const FALL_AFTER: u8 = 2;

impl LinkSample {
    /// What this reading argues for, ignoring history.
    pub fn grade(&self) -> Health {
        if !self.peer_speaking {
            return Health::Offline;
        }
        // A bar with no measurement behind it is not passed and not failed: it is left
        // out, and the two bars that are always measurable decide.
        let fast = |bar: u32| self.rtt_ms.map_or(true, |r| r < bar);
        let fresh = |bar: u32| self.audio_age_ms <= bar;
        if self.loss_bp < GREAT_LOSS_BP && fresh(GREAT_AUDIO_MS) && fast(GREAT_RTT_MS) {
            Health::Great
        } else if self.loss_bp < GOOD_LOSS_BP && fresh(GOOD_AUDIO_MS) && fast(GOOD_RTT_MS) {
            Health::Good
        } else {
            Health::Weak
        }
    }
}

/// The hysteresis around [`LinkSample::grade`].
#[derive(Clone, Debug)]
pub struct HealthTracker {
    health: Health,
    /// Consecutive readings arguing better, then worse, than `health`.
    better: u8,
    worse: u8,
}

impl Default for HealthTracker {
    /// A tracker with no readings yet claims `Weak`: too little known for "good", and
    /// "offline" would be a claim about a peer nobody has asked about yet.
    fn default() -> Self {
        Self {
            health: Health::Weak,
            better: 0,
            worse: 0,
        }
    }
}

impl HealthTracker {
    pub fn value(&self) -> Health {
        self.health
    }

    /// Forget the history without claiming anything new. Used when a session key is
    /// thrown away, because the next session's numbers have no relation to these.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Move one reading through the streaks and report the word a screen may print.
    pub fn update(&mut self, s: &LinkSample) -> Health {
        let target = s.grade();
        if target == Health::Offline || self.health == Health::Offline {
            // Neither going dark nor coming back is a gradient. A word that lags here is
            // a person reading "great" about a PC that stopped existing seconds ago, or
            // reading "offline" while standing next to it.
            self.health = target;
            self.better = 0;
            self.worse = 0;
            return target;
        }
        match target.cmp(&self.health) {
            Ordering::Greater => {
                self.worse = 0;
                self.better = self.better.saturating_add(1);
                if self.better >= RISE_AFTER {
                    self.health = target;
                    self.better = 0;
                }
            }
            Ordering::Less => {
                self.better = 0;
                self.worse = self.worse.saturating_add(1);
                if self.worse >= FALL_AFTER {
                    self.health = target;
                    self.worse = 0;
                }
            }
            Ordering::Equal => {
                self.better = 0;
                self.worse = 0;
            }
        }
        self.health
    }
}
