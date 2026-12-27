//! Status types handed to the UI (and serialised across flutter_rust_bridge).

use serde::{Deserialize, Serialize};

/// Rolling latency measurement for one source.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LatencyStats {
    pub last_ms: f32,
    pub mean_ms: f32,
    pub max_ms: f32,
    pub p95_ms: f32,
    pub samples: u64,
}

#[derive(Debug, Default)]
pub(crate) struct LatencyTracker {
    recent: Vec<f32>,
    sum: f64,
    max: f32,
    count: u64,
}

impl LatencyTracker {
    const WINDOW: usize = 256;

    pub fn add(&mut self, ms: f32) {
        if !ms.is_finite() {
            return;
        }
        if self.recent.len() >= Self::WINDOW {
            self.recent.remove(0);
        }
        self.recent.push(ms);
        self.sum += ms as f64;
        self.count += 1;
        if ms > self.max {
            self.max = ms;
        }
    }

    pub fn summary(&self) -> LatencyStats {
        if self.recent.is_empty() {
            return LatencyStats::default();
        }
        let last = *self.recent.last().unwrap();
        let mean = self.recent.iter().map(|&v| v as f64).sum::<f64>() / self.recent.len() as f64;
        let mut sorted = self.recent.clone();
        sorted.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let idx = ((sorted.len() as f64) * 0.95).floor() as usize;
        let p95 = sorted[idx.min(sorted.len() - 1)];
        LatencyStats {
            last_ms: last,
            mean_ms: mean as f32,
            // max is over the session, the rest over the sliding window.
            max_ms: self.max,
            p95_ms: p95,
            samples: self.count,
        }
    }
}

/// Everything the hub UI shows for one connected source.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SourceSnapshot {
    pub id: u32,
    pub label: String,
    pub device_name: String,
    pub gain: f32,
    pub muted: bool,
    pub streaming: bool,
    /// Paused from the hub.
    pub held: bool,
    /// Paused by the sender.
    pub paused: bool,
    pub depth_ms: u64,
    /// Depth being steered for, which grows with measured jitter.
    pub target_ms: u32,
    pub level: f32,
    /// No packet for longer than the stale threshold.
    pub stale: bool,
    pub last_rx_unix_ms: u64,
    pub packets_in: u64,
    pub frames_in: u64,
    pub frames_played: u64,
    pub frames_dropped_full: u64,
    pub last_seq: Option<u64>,
    pub underruns: u64,
    /// Packets that never arrived and had to be concealed.
    pub lost_packets: u64,
    /// Packets lost on the network but rebuilt from redundancy.
    pub recovered_packets: u64,
    pub latency: LatencyStats,
}

impl Default for SourceSnapshot {
    fn default() -> Self {
        Self {
            id: 0,
            label: String::new(),
            device_name: String::new(),
            gain: 1.0,
            muted: false,
            streaming: false,
            held: false,
            paused: false,
            depth_ms: 0,
            target_ms: 0,
            level: 0.0,
            stale: false,
            last_rx_unix_ms: 0,
            packets_in: 0,
            frames_in: 0,
            frames_played: 0,
            frames_dropped_full: 0,
            last_seq: None,
            underruns: 0,
            lost_packets: 0,
            recovered_packets: 0,
            latency: LatencyStats::default(),
        }
    }
}

/// Whole-engine status, polled by the UI.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct EngineStats {
    pub running: bool,
    pub device: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub resampling: bool,
    pub master_gain: f32,
    pub frames_output: u64,
    /// Callback blocks that had to be padded: the audible dropout counter.
    pub underruns: u64,
    pub peak: f32,
    pub clipped_blocks: u64,
    /// Mixed blocks where no source had any audio (silence, not a dropout).
    pub starved_blocks: u64,
    /// Blocks produced by the mix path.
    pub mix_blocks: u64,
    /// Frames of padding written into the output.
    pub silence_frames: u64,
    pub mean_latency_ms: f32,
    pub max_latency_ms: f32,
    /// True when a pump thread feeds a ring instead of mixing in the callback.
    pub decoupled: bool,
    /// Audio queued between the mixer and the device.
    pub output_ms: f32,
    pub sources: Vec<SourceSnapshot>,
}

impl EngineStats {
    /// Seconds of audio the hub has rendered since start, for the status line.
    pub fn uptime_seconds(&self) -> f64 {
        if self.sample_rate == 0 {
            0.0
        } else {
            self.frames_output as f64 / self.sample_rate as f64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_tracker_reports_zeroes() {
        let t = LatencyTracker::default();
        let s = t.summary();
        assert_eq!(s.samples, 0);
        assert_eq!(s.mean_ms, 0.0);
    }

    #[test]
    fn tracker_reports_mean_and_max() {
        let mut t = LatencyTracker::default();
        for v in [10.0f32, 20.0, 30.0] {
            t.add(v);
        }
        let s = t.summary();
        assert_eq!(s.samples, 3);
        assert!((s.mean_ms - 20.0).abs() < 0.01);
        assert!((s.max_ms - 30.0).abs() < 0.01);
        assert!((s.last_ms - 30.0).abs() < 0.01);
        assert!(s.p95_ms >= 20.0);
    }

    #[test]
    fn tracker_window_stays_bounded() {
        let mut t = LatencyTracker::default();
        for i in 0..5_000 {
            t.add(i as f32);
        }
        let s = t.summary();
        // mean is windowed, so it must not have drifted to the session average.
        assert!(s.mean_ms > 4_800.0, "mean {s:?}");
        assert_eq!(s.max_ms, 4_999.0, "max is session-wide");
        assert_eq!(s.samples, 5_000);
    }

    #[test]
    fn non_finite_measurements_are_ignored() {
        let mut t = LatencyTracker::default();
        t.add(f32::NAN);
        t.add(f32::INFINITY);
        t.add(12.0);
        assert_eq!(t.summary().samples, 1);
    }

    #[test]
    fn snapshots_serialise_for_flutter() {
        let s = SourceSnapshot {
            id: 1,
            label: "Pixel 8".into(),
            gain: 0.5,
            ..Default::default()
        };
        let j = serde_json::to_string(&s).unwrap();
        assert!(j.contains("\"label\":\"Pixel 8\""), "{j}");
        assert!(j.contains("\"depth_ms\":0"), "{j}");
    }

    #[test]
    fn uptime_is_derived_from_frames() {
        let e = EngineStats { sample_rate: 48_000, frames_output: 48_000 * 3, ..Default::default() };
        assert!((e.uptime_seconds() - 3.0).abs() < 1e-6);
        assert_eq!(EngineStats::default().uptime_seconds(), 0.0);
    }
}

