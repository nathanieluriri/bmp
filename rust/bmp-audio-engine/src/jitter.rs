//! Reordering and loss concealment for a single remote audio stream.
//!
//! Wi-Fi delivers packets out of order and loses some of them. Play order must
//! follow the sender's *sequence numbers*, not arrival order, and a hole must be
//! filled with something smoother than a hard discontinuity (which is heard as a
//! click).
//!
//! Packets are fixed size ([`bmp_common::FRAMES_PER_PACKET`] frames per channel),
//! which keeps the bookkeeping exact: sequence `n` always starts at
//! `n * frames_per_packet`.
//!
//! Bounds: at most `window` packets and `max_frames` total. Anything beyond that
//! is dropped oldest-first, so a burst (or a sender that outruns the receiver)
//! cannot grow memory without limit.

use bmp_common::{FRAMES_PER_PACKET, MAX_BUFFER_MS};

/// Per-packet decision returned by [`JitterBuffer::push`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Push {
    Accepted,
    /// Already played or already queued: a duplicate.
    Duplicate,
    /// Sequence number behind the play head: too late to be useful.
    Late,
    /// Further ahead than the reorder window allows.
    TooFarAhead,
    /// Buffer at its ceiling; oldest queued packet was discarded to make room.
    Overflowed,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct JitterReport {
    pub accepted: u64,
    pub duplicates: u64,
    pub late: u64,
    pub too_far_ahead: u64,
    pub overflowed: u64,
    pub concealed_packets: u64,
    pub concealed_frames: u64,
}

/// What one pull from the buffer produced.
#[derive(Clone, Debug)]
pub struct Pulled {
    pub seq: u64,
    /// Sender timestamp in microseconds, used for latency measurement.
    pub ts_us: u64,
    /// `true` when the packet never arrived and this is concealment.
    pub concealed: bool,
    pub samples: Vec<f32>,
}

#[derive(Debug)]
pub struct JitterBuffer {
    channels: usize,
    frames_per_packet: usize,
    /// Packets held for reordering before the play head.
    window: usize,
    /// Depth in packets the buffer tries to reach before starting playback.
    prefill_packets: usize,
    max_frames: usize,
    packets: std::collections::BTreeMap<u64, Vec<f32>>,
    timestamps: std::collections::BTreeMap<u64, u64>,
    next_seq: Option<u64>,
    /// Interleaved samples left over from a partially consumed packet.
    carry: Vec<f32>,
    pub report: JitterReport,
    started: bool,
}

impl JitterBuffer {
    pub fn new(channels: usize, target_ms: u32) -> Self {
        Self::with_limits(channels, target_ms, MAX_BUFFER_MS)
    }

    pub fn with_limits(channels: usize, target_ms: u32, max_ms: u32) -> Self {
        let packets_10ms = target_ms.max(10) / 10;
        let max_packets = (max_ms.max(target_ms) / 10).max(1) as usize;
        Self {
            channels: channels.max(1),
            frames_per_packet: FRAMES_PER_PACKET,
            // A reorder window of at least the prefill depth: out-of-order
            // arrivals land inside the buffer we are already willing to hold.
            window: (packets_10ms.max(1) as usize * 2).max(4).min(max_packets),
            prefill_packets: packets_10ms.max(1) as usize,
            max_frames: max_packets * FRAMES_PER_PACKET * channels.max(1),
            packets: Default::default(),
            timestamps: Default::default(),
            next_seq: None,
            carry: Vec::new(),
            report: JitterReport::default(),
            started: false,
        }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn frames_per_packet(&self) -> usize {
        self.frames_per_packet
    }

    /// Queue length in interleaved samples.
    pub fn buffered_samples(&self) -> usize {
        self.packets.values().map(|v| v.len()).sum::<usize>() + self.carry.len()
    }

    pub fn depth_frames(&self) -> usize {
        self.buffered_samples() / self.channels
    }

    pub fn depth_ms(&self) -> u64 {
        (self.depth_frames() as u64 * 1000) / 48_000
    }

    /// Has enough data accumulated to start without an immediate underrun?
    pub fn ready(&self) -> bool {
        self.packets.len() >= self.prefill_packets || self.started
    }

    pub fn push(&mut self, seq: u64, ts_us: u64, pcm: Vec<f32>) -> Push {
        debug_assert_eq!(pcm.len() % self.channels, 0);
        if pcm.is_empty() {
            self.report.duplicates += 1;
            return Push::Duplicate;
        }
        if let Some(next) = self.next_seq {
            if seq < next && self.started {
                self.report.late += 1;
                return Push::Late;
            }
            if self.packets.contains_key(&seq) {
                self.report.duplicates += 1;
                return Push::Duplicate;
            }
            // The window is measured from the highest sequence already queued, not
            // from the play head: the head lags by design (that lag *is* the
            // buffer), so a head-relative test would refuse perfectly ordinary
            // in-order packets as soon as the buffer filled up.
            let highest = self
                .packets
                .keys()
                .max()
                .copied()
                .unwrap_or(next)
                .max(next);
            if seq > highest + self.window as u64 - 1 {
                self.report.too_far_ahead += 1;
                return Push::TooFarAhead;
            }
        } else if self.packets.contains_key(&seq) {
            self.report.duplicates += 1;
            return Push::Duplicate;
        }

        let overflow = self.buffered_samples() + pcm.len() > self.max_frames;
        if overflow {
            // Drop the *oldest* queued packet. This costs audio but keeps latency
            // bounded, which is the priority for a live stream.
            let oldest = self
                .packets
                .keys()
                .min()
                .copied()
                .or_else(|| self.next_seq.map(|n| n.wrapping_sub(1)))
                .unwrap_or(seq);
            self.packets.remove(&oldest);
            self.timestamps.remove(&oldest);
            self.report.overflowed += 1;
        }

        self.packets.insert(seq, pcm);
        self.timestamps.insert(seq, ts_us);
        match self.next_seq {
            None => {
                // Playback starts at the oldest packet we hold, not the first one
                // that happened to arrive: a scrambled first window must still
                // play in order.
                self.next_seq = Some(self.packets.keys().min().copied().unwrap_or(seq));
            }
            Some(next) if !self.started && seq < next => {
                self.next_seq = Some(seq);
            }
            Some(_) => {}
        }
        self.report.accepted += 1;
        if overflow {
            Push::Overflowed
        } else {
            Push::Accepted
        }
    }

    /// Consume up to `max_frames` of playback-ready audio.
    ///
    /// Returns `None` while the buffer is still prefilling. When the next packet
    /// in sequence is missing but later ones have arrived, the hole is filled
    /// with concealment so playback stays continuous instead of stalling.
    pub fn pull(&mut self, max_frames: usize) -> Option<Pulled> {
        let want_samples = max_frames * self.channels;
        if want_samples == 0 {
            return None;
        }
        if !self.ready() {
            return None;
        }
        self.started = true;

        let mut out: Vec<f32> = Vec::with_capacity(want_samples);
        let mut head_seq = self.next_seq.unwrap_or(0);
        // Timestamp of the first real packet emitted by this pull, used for the
        // end-to-end latency estimate.
        let mut pull_ts: Option<u64> = None;
        let mut had_concealment = false;

        // Drain any remainder of a previously consumed packet first.
        if !self.carry.is_empty() {
            let take = self.carry.len().min(want_samples);
            out.extend_from_slice(&self.carry[..take]);
            self.carry.drain(..take);
        }

        while out.len() < want_samples {
            if let Some(pcm) = self.packets.remove(&head_seq) {
                if let Some(ts) = self.timestamps.remove(&head_seq) {
                    pull_ts.get_or_insert(ts);
                }
                let need = want_samples - out.len();
                if out.is_empty() {
                    // Common case: the whole packet (or exactly what fits).
                    if pcm.len() <= need {
                        out = pcm;
                    } else {
                        out.extend_from_slice(&pcm[..need]);
                        self.carry.extend_from_slice(&pcm[need..]);
                    }
                } else {
                    let take = pcm.len().min(need);
                    out.extend_from_slice(&pcm[..take]);
                    if take < pcm.len() {
                        self.carry.extend_from_slice(&pcm[take..]);
                    }
                }
                head_seq += 1;
                continue;
            }
            // Hole. If a later packet exists, the missing one is not merely
            // delayed beyond our window: conceal it and move on.
            let has_later = self.packets.keys().next().copied();
            match has_later {
                Some(lowest) if lowest > head_seq => {
                    let gap = (lowest - head_seq) as usize;
                    let frames = (gap * self.frames_per_packet).min(max_frames);
                    let samples = frames * self.channels;
                    if samples == 0 {
                        break;
                    }
                    out.resize(out.len() + samples, 0.0);
                    had_concealment = true;
                    self.report.concealed_packets += gap as u64;
                    self.report.concealed_frames += samples as u64;
                    head_seq += gap as u64;
                }
                _ => break,
            }
        }

        if out.is_empty() {
            return None;
        }
        self.next_seq = Some(head_seq);
        Some(Pulled {
            seq: head_seq,
            ts_us: pull_ts.unwrap_or(0),
            concealed: had_concealment,
            samples: out,
        })
    }

    /// Forget all state, e.g. when a source reconnects and restarts numbering.
    pub fn reset(&mut self) {
        self.packets.clear();
        self.timestamps.clear();
        self.next_seq = None;
        self.carry.clear();
        self.started = false;
    }

    pub fn next_seq(&self) -> Option<u64> {
        self.next_seq
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(fill: f32) -> Vec<f32> {
        vec![fill; FRAMES_PER_PACKET * 2]
    }

    #[test]
    fn starts_only_after_prefill() {
        let mut jb = JitterBuffer::new(2, 40);
        assert!(!jb.ready(), "empty buffer must not claim readiness");
        assert!(jb.pull(480).is_none());
        jb.push(0, 0, pcm(0.5));
        // 40 ms target = 4 packets.
        for i in 1..4 {
            jb.push(i, i * 10_000, pcm(0.5));
        }
        assert!(jb.ready());
        assert!(jb.pull(480).is_some());
    }

    #[test]
    fn plays_in_sequence_order_regardless_of_arrival() {
        let mut jb = JitterBuffer::new(2, 40);
        // Arrive scrambled: 2, 0, 1, 3.
        for seq in [2u64, 0, 1, 3] {
            jb.push(seq, seq * 10_000, pcm(seq as f32));
        }
        let mut seen = Vec::new();
        for _ in 0..4 {
            let p = jb.pull(FRAMES_PER_PACKET).unwrap();
            seen.push(p.samples[0]);
        }
        assert_eq!(seen, vec![0.0, 1.0, 2.0, 3.0], "must play 0,1,2,3 not arrival order");
    }

    #[test]
    fn duplicates_are_dropped_not_replayed() {
        let mut jb = JitterBuffer::new(2, 40);
        for i in 0..4u64 {
            assert_eq!(jb.push(i, i * 10_000, pcm(0.25)), Push::Accepted);
        }
        assert_eq!(jb.push(1, 10_000, pcm(0.25)), Push::Duplicate);
        assert_eq!(jb.report.duplicates, 1);
    }

    #[test]
    fn late_packets_are_dropped() {
        let mut jb = JitterBuffer::new(2, 10);
        for i in 0..3u64 {
            jb.push(i, 0, pcm(0.1));
        }
        jb.pull(FRAMES_PER_PACKET);
        jb.pull(FRAMES_PER_PACKET);
        jb.pull(FRAMES_PER_PACKET);
        assert_eq!(jb.push(0, 0, pcm(0.1)), Push::Late);
        assert_eq!(jb.report.late, 1);
    }

    #[test]
    fn holes_are_concealed_instead_of_stalling() {
        let mut jb = JitterBuffer::new(2, 20);
        jb.push(0, 0, pcm(0.1));
        jb.push(1, 0, pcm(0.2));
        // seq 2 is lost, 3 and 4 arrive.
        jb.push(3, 0, pcm(0.3));
        jb.push(4, 0, pcm(0.4));

        let mut all = Vec::new();
        for _ in 0..6 {
            if let Some(p) = jb.pull(FRAMES_PER_PACKET) {
                all.push(p.samples[0]);
            }
        }
        // 0,1 real; a silent gap where 2 was; then 3,4.
        assert_eq!(all.len(), 5, "gap produces one concealed block: {all:?}");
        assert_eq!(all[2], 0.0, "concealment is silence at the hole");
        assert_eq!(all[3], 0.3);
        assert_eq!(all[4], 0.4);
        assert!(jb.report.concealed_packets >= 1);
    }

    #[test]
    fn pull_stops_when_next_is_simply_not_late_yet() {
        let mut jb = JitterBuffer::new(2, 20);
        jb.push(0, 0, pcm(0.1));
        jb.push(1, 0, pcm(0.2));
        jb.pull(FRAMES_PER_PACKET).unwrap();
        jb.pull(FRAMES_PER_PACKET).unwrap();
        // Nothing queued and no evidence of a gap: must return None, not fake audio.
        assert!(jb.pull(FRAMES_PER_PACKET).is_none());
    }

    #[test]
    fn bounded_memory_under_a_burst() {
        let mut jb = JitterBuffer::with_limits(2, 40, 60);
        // 60 ms ceiling = 6 packets. Feed 40.
        for i in 0..40u64 {
            jb.push(i, i * 10_000, vec![0.5; FRAMES_PER_PACKET * 2]);
        }
        assert!(
            jb.depth_ms() <= 70,
            "buffer grew past its ceiling: {} ms",
            jb.depth_ms()
        );
        assert!(jb.report.overflowed > 0, "overflow must be counted");
    }

    #[test]
    fn far_future_packets_are_refused() {
        let mut jb = JitterBuffer::new(2, 20);
        jb.push(0, 0, pcm(0.1));
        assert_eq!(jb.push(1000, 0, pcm(0.1)), Push::TooFarAhead);
    }

    #[test]
    fn partial_pulls_are_resumed_not_repeated() {
        let mut jb = JitterBuffer::new(2, 10);
        jb.push(0, 0, pcm(0.7));
        jb.push(1, 0, pcm(0.8));
        let a = jb.pull(100).unwrap();
        let b = jb.pull(100).unwrap();
        assert_eq!(a.samples.len(), 200);
        assert_eq!(b.samples.len(), 200);
        assert!(a.samples.iter().all(|&s| (s - 0.7).abs() < 1e-6));
        assert!(b.samples.iter().all(|&s| (s - 0.7).abs() < 1e-6), "remainder of packet 0");
    }

    #[test]
    fn reset_clears_numbering_for_a_reconnect() {
        let mut jb = JitterBuffer::new(2, 20);
        jb.push(50, 0, pcm(0.1));
        jb.push(51, 0, pcm(0.2));
        jb.reset();
        assert_eq!(jb.depth_frames(), 0);
        assert_eq!(jb.next_seq(), None);
        // A reconnecting sender restarting at seq 0 is accepted, not "late".
        assert_eq!(jb.push(0, 0, pcm(0.3)), Push::Accepted);
    }

    #[test]
    fn mono_and_stereo_both_account_frames_correctly() {
        let mut mono = JitterBuffer::new(1, 10);
        mono.push(0, 0, vec![0.5; FRAMES_PER_PACKET]);
        assert_eq!(mono.depth_frames(), FRAMES_PER_PACKET);

        let mut stereo = JitterBuffer::new(2, 10);
        stereo.push(0, 0, vec![0.5; FRAMES_PER_PACKET * 2]);
        assert_eq!(stereo.depth_frames(), FRAMES_PER_PACKET);
    }
}
