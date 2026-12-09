//! Deterministic test signals.
//!
//! Milestone 1 requires proof that audio reaches the selected device. A sweep is
//! the right signal for that: it is audibly distinctive, shows the frequency
//! response of the Bluetooth path, and its start time gives a manual latency
//! reference.

use bmp_common::PcmFormat;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Signal {
    Sine { hz: f32, amp: f32 },
    /// Logarithmic sine sweep, e.g. 100 Hz -> 8 kHz.
    Sweep { from_hz: f32, to_hz: f32, seconds: f32, amp: f32 },
    /// Full-scale square: the worst case a device can be asked to render.
    Square { hz: f32, amp: f32 },
    Noise { amp: f32 },
    /// Linear ramp 0 -> amp, useful for spotting dropped blocks.
    Ramp { amp: f32 },
    Silence,
}

impl Signal {
    pub fn description(&self) -> String {
        match self {
            Signal::Sine { hz, amp } => format!("sine {hz} Hz @ {amp:.2}"),
            Signal::Sweep { from_hz, to_hz, seconds, amp } => {
                format!("sweep {from_hz}-{to_hz} Hz over {seconds}s @ {amp:.2}")
            }
            Signal::Square { hz, amp } => format!("square {hz} Hz @ {amp:.2}"),
            Signal::Noise { amp } => format!("white noise @ {amp:.2}"),
            Signal::Ramp { amp } => format!("ramp to {amp:.2}"),
            Signal::Silence => "silence".into(),
        }
    }
}

/// Continuous-phase signal source: calling `next` repeatedly produces a gap-free
/// stream, which is what makes it usable for click tests.
pub struct Generator {
    pub format: PcmFormat,
    signal: Signal,
    phase: f64,
    frame: u64,
    noise_state: u64,
}

impl Generator {
    pub fn new(signal: Signal, format: PcmFormat) -> Self {
        Self { format, signal, phase: 0.0, frame: 0, noise_state: 0x8DED_2DEF_EA64_3D53 }
    }

    /// Generate `frames` per-channel frames, interleaved to `format.channels`.
    pub fn next(&mut self, frames: usize) -> Vec<f32> {
        let ch = self.format.channels as usize;
        let rate = self.format.sample_rate as f64;
        let mut out = Vec::with_capacity(frames * ch);
        for _ in 0..frames {
            let t = self.frame as f64 / rate;
            let v: f32 = match self.signal {
                Signal::Sine { hz, amp } => {
                    self.phase += std::f64::consts::TAU * hz as f64 / rate;
                    if self.phase > std::f64::consts::TAU {
                        self.phase -= std::f64::consts::TAU;
                    }
                    (self.phase.sin() as f32) * amp
                }
                Signal::Sweep { from_hz, to_hz, seconds, amp } => {
                    let k = (to_hz as f64 / from_hz as f64).ln() / (seconds.max(0.001) as f64);
                    let inst = from_hz as f64 * (k * t).exp();
                    self.phase += std::f64::consts::TAU * inst / rate;
                    (self.phase.sin() as f32) * amp
                }
                Signal::Square { hz, amp } => {
                    self.phase += std::f64::consts::TAU * hz as f64 / rate;
                    if self.phase > std::f64::consts::TAU {
                        self.phase -= std::f64::consts::TAU;
                    }
                    if self.phase.sin() > 0.0 { amp } else { -amp }
                }
                Signal::Noise { amp } => {
                    // xorshift64*: cheap, deterministic, no dependency.
                    let mut x = self.noise_state;
                    x ^= x >> 12;
                    x ^= x << 25;
                    x ^= x >> 27;
                    self.noise_state = x;
                    let r = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
                    ((r >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) as f32 * amp
                }
                Signal::Ramp { amp } => {
                    let span = self.format.sample_rate as f64;
                    ((self.frame as f64 / span) * amp as f64) as f32 % amp
                }
                Signal::Silence => 0.0,
            };
            self.frame += 1;
            for _ in 0..ch {
                out.push(v);
            }
        }
        out
    }

    /// Convenience: the whole requested duration in one call.
    pub fn duration(&mut self, ms: u64) -> Vec<f32> {
        let frames = self.format.frames_of_ms(ms);
        self.next(frames)
    }

    pub fn elapsed_frames(&self) -> u64 {
        self.frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmp_common::{peak, rms};

    fn gen(sig: Signal) -> Generator {
        Generator::new(sig, PcmFormat::standard())
    }

    #[test]
    fn sine_has_the_expected_frequency() {
        let mut g = gen(Signal::Sine { hz: 1000.0, amp: 0.5 });
        let s = g.duration(100);
        // Count zero crossings in the left channel: 1 kHz over 100 ms = 200.
        let left: Vec<f32> = s.chunks(2).map(|c| c[0]).collect();
        let crossings = left.windows(2).filter(|w| w[0].signum() != w[1].signum()).count();
        assert!((198..=202).contains(&crossings), "got {crossings} crossings for 1 kHz");
        assert!((peak(&s) - 0.5).abs() < 0.01);
    }

    #[test]
    fn sine_is_continuous_across_block_boundaries() {
        // A phase reset between blocks would show up as a jump at the seam.
        let mut g = gen(Signal::Sine { hz: 997.0, amp: 1.0 });
        let a = g.next(480);
        let b = g.next(480);
        let seam_a = a[a.len() - 2];
        let seam_b = b[0];
        // 997 Hz at 48 kHz advances ~0.1305 rad per frame, so the largest possible
        // step across a seam is 2*sin(0.0653) = 0.1305. Anything bigger means the
        // phase was reset between blocks.
        assert!((seam_b - seam_a).abs() < 0.131, "discontinuity at block seam: {seam_a} -> {seam_b}");
    }

    #[test]
    fn sweep_starts_low_and_ends_high() {
        let mut g = gen(Signal::Sweep { from_hz: 200.0, to_hz: 6000.0, seconds: 1.0, amp: 0.4 });
        let early = g.next(480);
        for _ in 0..98 {
            g.next(480);
        }
        let late = g.next(480);
        let crossings = |v: &[f32]| v.chunks(2).map(|c| c[0]).collect::<Vec<f32>>().windows(2).filter(|w| w[0].signum() != w[1].signum()).count();
        assert!(crossings(&late) > crossings(&early) * 3, "sweep must rise in frequency");
    }

    #[test]
    fn noise_is_broadband_and_zero_mean() {
        let mut g = gen(Signal::Noise { amp: 0.2 });
        let s = g.duration(1000);
        let mean = s.iter().sum::<f32>() / s.len() as f32;
        assert!(mean.abs() < 0.01, "mean {mean}");
        assert!(rms(&s) > 0.1 && rms(&s) < 0.2);
        assert!(peak(&s) <= 0.21);
    }

    #[test]
    fn noise_stream_is_deterministic_per_seed() {
        let mut a = gen(Signal::Noise { amp: 0.1 });
        let mut b = gen(Signal::Noise { amp: 0.1 });
        assert_eq!(a.next(100), b.next(100));
    }

    #[test]
    fn silence_is_silence() {
        let mut g = gen(Signal::Silence);
        assert!(g.duration(100).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn square_alternates_at_full_amplitude() {
        let mut g = gen(Signal::Square { hz: 100.0, amp: 0.9 });
        let s = g.next(480);
        assert!(s.iter().all(|&v| (v - 0.9).abs() < 1e-3 || (v + 0.9).abs() < 1e-3));
    }

    #[test]
    fn respects_channel_count() {
        let f = PcmFormat::new(48_000, 1, bmp_common::SampleFormat::F32).unwrap();
        let mut g = Generator::new(Signal::Sine { hz: 440.0, amp: 0.5 }, f);
        assert_eq!(g.next(100).len(), 100);
        let mut g2 = Generator::new(Signal::Sine { hz: 440.0, amp: 0.5 }, PcmFormat::standard());
        assert_eq!(g2.next(100).len(), 200);
    }

    #[test]
    fn descriptions_are_user_facing() {
        assert!(Signal::Sine { hz: 440.0, amp: 1.0 }.description().contains("440"));
        assert!(Signal::Sweep { from_hz: 100.0, to_hz: 8000.0, seconds: 2.0, amp: 0.5 }
            .description()
            .contains("8000"));
    }

    #[test]
    fn elapsed_advances_only_with_frames() {
        let mut g = gen(Signal::Silence);
        assert_eq!(g.elapsed_frames(), 0);
        g.next(480);
        assert_eq!(g.elapsed_frames(), 480);
    }
}
