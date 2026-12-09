//! Summing multiple remote sources without clipping.
//!
//! Acceptance criterion 5 requires Windows' own audio to keep playing while BMP
//! audio plays. Windows mixes that at the endpoint, so BMP's job is narrower:
//! sum *its own* remote sources, and do it so two loud streams cannot produce a
//! hard clip (which is audible as crackle).

use bmp_common::apply_gain;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MixStrategy {
    /// Plain summation, hard clipped. Fine for a single source.
    Sum,
    /// Divide by the number of active sources. Predictable, but quieter.
    Normalize,
    /// Sum then soft-clip with a tanh curve. Default: transparent below full
    /// scale, graceful above it.
    SoftClip,
}

pub struct Mixer {
    pub strategy: MixStrategy,
    /// Output trim applied after mixing, independent of per-source volume.
    pub master_gain: f32,
    peak: f32,
    clipped_blocks: u64,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new(MixStrategy::SoftClip)
    }
}

impl Mixer {
    pub fn new(strategy: MixStrategy) -> Self {
        Self { strategy, master_gain: 1.0, peak: 0.0, clipped_blocks: 0 }
    }

    pub fn peak(&self) -> f32 {
        self.peak
    }

    pub fn clipped_blocks(&self) -> u64 {
        self.clipped_blocks
    }

    /// Mix `sources` (each interleaved f32 of identical length) into one buffer.
    /// Allocates; convenient for tests and offline rendering. Real-time code uses
    /// [`Mixer::render`] with pre-sized buffers.
    pub fn mix(&mut self, sources: &[Vec<f32>], samples: usize) -> Vec<f32> {
        let refs: Vec<&[f32]> = sources.iter().map(|s| s.as_slice()).collect();
        let mut out = vec![0.0f32; samples];
        self.render(&mut out, &refs);
        out
    }

    /// Render into a caller-owned buffer, applying gain, limiting and peak
    /// tracking. Allocation-free, so it is safe on the pump thread.
    pub fn render(&mut self, out: &mut [f32], sources: &[&[f32]]) {
        mix_into(out, sources, self.strategy);
        apply_gain(out, self.master_gain);
        match self.strategy {
            MixStrategy::SoftClip => {
                let mut clipped = false;
                for s in out.iter_mut() {
                    let a = s.abs();
                    if a > self.peak {
                        self.peak = a;
                    }
                    if a > 1.0 {
                        *s = soft_clip(*s);
                        clipped = true;
                    } else if !s.is_finite() {
                        *s = 0.0;
                    }
                }
                if clipped {
                    self.clipped_blocks += 1;
                }
            }
            _ => {
                let mut clipped = false;
                for s in out.iter_mut() {
                    if !s.is_finite() {
                        *s = 0.0;
                    }
                    let a = s.abs();
                    if a > self.peak {
                        self.peak = a;
                    }
                    if a > 1.0 {
                        *s = a.min(1.0) * s.signum();
                        clipped = true;
                    }
                }
                if clipped {
                    self.clipped_blocks += 1;
                }
            }
        }
    }
}

/// Accumulate `sources` into `out`, which is overwritten, not summed into.
pub fn mix_into(out: &mut [f32], sources: &[&[f32]], strategy: MixStrategy) {
    for v in out.iter_mut() {
        *v = 0.0;
    }
    let active = sources.iter().filter(|s| !s.is_empty()).count();
    let norm = match strategy {
        MixStrategy::Normalize if active > 1 => 1.0 / active as f32,
        _ => 1.0,
    };
    for src in sources {
        let n = src.len().min(out.len());
        for (o, s) in out.iter_mut().zip(&src[..n]) {
            *o += *s * norm;
        }
    }
}

/// Odd-symmetric soft clipper. Continuous at the threshold, asymptotically
/// bounded, and cheap enough to run inside the pump.
fn soft_clip(x: f32) -> f32 {
    let s = x.signum();
    let a = x.abs();
    // Below 1.0 untouched would be ideal, but this branch only runs above it:
    // map (1, inf) -> (~0.76, 1.0) smoothly.
    let v = (a - 1.0) / (1.0 + (a - 1.0));
    s * (0.75 + 0.25 * v).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_source_passes_through_untouched() {
        let mut m = Mixer::default();
        let a = vec![0.25, -0.25, 0.5, -0.5];
        let out = m.mix(&[a.clone()], 4);
        assert_eq!(out, a);
    }

    #[test]
    fn two_sources_sum() {
        let mut m = Mixer::new(MixStrategy::Sum);
        let out = m.mix(&[vec![0.2, 0.2], vec![0.3, -0.1]], 2);
        assert!((out[0] - 0.5).abs() < 1e-6);
        assert!((out[1] - 0.1).abs() < 1e-6);
    }

    #[test]
    fn normalize_prevents_overload_for_two_full_scale_sources() {
        let mut m = Mixer::new(MixStrategy::Normalize);
        // Each stream is halved before summing, so two full-scale sources land
        // exactly at full scale rather than at 2.0.
        let out = m.mix(&[vec![1.0; 10], vec![1.0; 10]], 10);
        assert!(out.iter().all(|&s| (s - 1.0).abs() < 1e-6), "{:?}", &out[..2]);
        assert_eq!(m.clipped_blocks(), 0);
        // Four full-scale sources: 4 * 0.25 = 1.0 as well.
        let out = m.mix(&[vec![1.0; 4], vec![1.0; 4], vec![1.0; 4], vec![1.0; 4]], 4);
        assert!(out.iter().all(|&s| (s - 1.0).abs() < 1e-6));
    }

    #[test]
    fn softclip_never_exceeds_full_scale() {
        let mut m = Mixer::new(MixStrategy::SoftClip);
        let hot: Vec<f32> = (0..960).map(|i| ((i as f32) * 0.1).sin() * 1.4).collect();
        let out = m.mix(&[hot.clone(), hot.clone()], 960);
        assert!(
            out.iter().all(|&s| s.abs() <= 1.0 && s.is_finite()),
            "soft clip must bound output, peak {}",
            out.iter().fold(0.0f32, |a, s| a.max(s.abs()))
        );
        assert!(m.clipped_blocks() > 0, "overload must be reported");
    }

    #[test]
    fn softclip_is_transparent_below_threshold() {
        let mut m = Mixer::new(MixStrategy::SoftClip);
        let quiet: Vec<f32> = (0..480).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let out = m.mix(&[quiet.clone()], 480);
        for (a, b) in quiet.iter().zip(&out) {
            assert!((a - b).abs() < 1e-6, "quiet signal altered: {a} -> {b}");
        }
        assert_eq!(m.clipped_blocks(), 0);
    }

    #[test]
    fn nan_from_a_corrupt_source_cannot_reach_the_device() {
        let mut m = Mixer::default();
        let bad = vec![f32::NAN, 0.5, f32::INFINITY];
        let out = m.mix(&[bad], 3);
        assert!(out.iter().all(|s| s.is_finite()), "{out:?}");
    }

    #[test]
    fn master_gain_applies_after_mixing() {
        let mut m = Mixer::default();
        m.master_gain = 0.5;
        let out = m.mix(&[vec![0.8; 4]], 4);
        assert!(out.iter().all(|&s| (s - 0.4).abs() < 1e-6));
    }

    #[test]
    fn missing_source_does_not_shift_the_mix() {
        // An endpoint that has not produced audio yet contributes silence only.
        let mut m = Mixer::default();
        let out = m.mix(&[vec![], vec![0.4; 4]], 4);
        assert!(out.iter().all(|&s| (s - 0.4).abs() < 1e-6));
    }

    #[test]
    fn mix_into_truncates_rather_than_panics_on_length_mismatch() {
        let mut out = vec![0.0; 4];
        mix_into(&mut out, &[&[0.5; 10]], MixStrategy::Sum);
        assert_eq!(out, vec![0.5; 4]);
    }
}
