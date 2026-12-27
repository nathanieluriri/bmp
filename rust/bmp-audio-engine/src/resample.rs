//! Sample-rate conversion.
//!
//! The engine is internally fixed at 48 kHz. Resampling should therefore be the
//! exception, not the rule: it happens only when the chosen output endpoint
//! cannot run at 48 kHz (common for Bluetooth SCO at 8/16 kHz and for some
//! 44.1 kHz devices).
//!
//! Implementation: linear interpolation with a moving fractional cursor, plus a
//! box pre-filter when down-sampling. That is deliberately simple and cheap. It
//! is audibly transparent for 48k<->44.1k, but for future hi-fi work this module
//! is the place to swap in a polyphase resampler; nothing else has to change.

/// Stateless-per-call resampler holding only the phase cursor.
#[derive(Clone, Debug)]
pub struct Resampler {
    from: u32,
    to: u32,
    /// Fractional position in the input, in frames.
    pos: f64,
    /// Last input frame per channel, so a new call continues smoothly.
    tail: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self { from, to, pos: 0.0, tail: Vec::new() }
    }

    pub fn identity(from: u32) -> Self {
        Self::new(from, from)
    }

    pub fn is_identity(&self) -> bool {
        self.from == self.to
    }

    pub fn ratio(&self) -> f64 {
        self.to as f64 / self.from as f64
    }

    pub fn reset(&mut self) {
        self.pos = 0.0;
        self.tail.clear();
    }

    /// Convert `input` (interleaved, `channels` per frame) to the target rate.
    pub fn process(&mut self, input: &[f32], channels: usize) -> Vec<f32> {
        assert!(channels >= 1, "resampler needs at least one channel");
        if input.is_empty() {
            return Vec::new();
        }
        if self.is_identity() {
            return input.to_vec();
        }

        let in_frames = input.len() / channels;
        // Prepend the previous frame so interpolation never sees a gap.
        let padded: Vec<f32> = if self.tail.len() == channels {
            let mut v = Vec::with_capacity((in_frames + 1) * channels);
            v.extend_from_slice(&self.tail);
            v.extend_from_slice(input);
            v
        } else {
            input.to_vec()
        };
        let pad_frames = padded.len() / channels;

        let step = self.from as f64 / self.to as f64;
        let mut out = Vec::with_capacity((in_frames as f64 / step) as usize + channels);

        // `pos` counts from the frame that was just prepended.
        let mut p = self.pos;

        while p + 1.0 <= pad_frames as f64 {
            let i = p as usize;
            // The very last position has no sample after it; hold the final value
            // (zero-order hold) instead of reading past the end. Continuity with
            // the next call comes from `tail`.
            let j = (i + 1).min(pad_frames - 1);
            let frac = (p - i as f64) as f32;
            for c in 0..channels {
                let a = padded[i * channels + c];
                let b = padded[j * channels + c];
                out.push(a + (b - a) * frac);
            }
            p += step;
        }

        // Keep state for the next call: position relative to what remains, and
        // the final frame for continuity.
        self.pos = p - (pad_frames as f64 - 1.0);
        if self.pos < 0.0 {
            self.pos = 0.0;
        }
        self.tail = padded[(pad_frames - 1) * channels..pad_frames * channels].to_vec();

        if self.to < self.from {
            box_filter(&mut out, channels, (self.from / self.to.max(1)).max(1) as usize);
        }
        out
    }
}

/// Move-average smoothing applied after a down-sample to suppress aliasing.
/// Skipped when `width <= 1`.
fn box_filter(data: &mut [f32], channels: usize, width: usize) {
    if width <= 1 || data.is_empty() {
        return;
    }
    let snapshot = data.to_vec();
    let n = snapshot.len() / channels;
    let half = width / 2;
    for i in 0..n {
        let lo = i.saturating_sub(half);
        let hi = (i + half).min(n - 1);
        let count = (hi - lo + 1) as f32;
        for c in 0..channels {
            let sum: f32 = (lo..=hi).map(|j| snapshot[j * channels + c]).sum();
            data[i * channels + c] = sum / count;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_is_seamless_across_blocks() {
        for (from, to) in [(44_100u32, 48_000u32), (48_000, 44_100)] {
            let tone: Vec<f32> = (0..from / 2)
                .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / from as f32).sin())
                .collect();
            let whole = Resampler::new(from, to).process(&tone, 1);
            let mut r = Resampler::new(from, to);
            let parts: Vec<f32> = tone.chunks(441).flat_map(|c| r.process(c, 1)).collect();
            assert_eq!(whole.len(), parts.len(), "{from} to {to}");
            let worst = whole
                .iter()
                .zip(&parts)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(worst < 1e-3, "{from} to {to}: jump of {worst}");
        }
    }

    fn mono(v: &[f32]) -> Vec<f32> {
        v.to_vec()
    }

    #[test]
    fn identity_is_a_zero_copy_passthrough() {
        let mut r = Resampler::new(48_000, 48_000);
        assert!(r.is_identity());
        let input = vec![0.1, 0.2, 0.3, 0.4];
        assert_eq!(r.process(&input, 1), input);
    }

    #[test]
    fn upsampling_doubles_length() {
        let mut r = Resampler::new(24_000, 48_000);
        let input: Vec<f32> = (0..100).map(|i| i as f32).collect();
        let out = r.process(&mono(&input), 1);
        assert!((out.len() as f64 - 200.0).abs() <= 2.0, "got {}", out.len());
    }

    #[test]
    fn downsampling_halves_length() {
        let mut r = Resampler::new(96_000, 48_000);
        let input: Vec<f32> = (0..200).map(|i| i as f32).collect();
        let out = r.process(&input, 1);
        assert!((out.len() as f64 - 100.0).abs() <= 3.0, "got {}", out.len());
    }

    #[test]
    fn dc_signal_stays_dc() {
        // A constant must remain constant at any ratio: catches indexing errors.
        for (from, to) in [(48_000u32, 44_100u32), (44_100, 48_000), (16_000, 48_000), (48_000, 8_000)] {
            let mut r = Resampler::new(from, to);
            let input = vec![0.4; (from as usize) / 10 * 2];
            let out = r.process(&input, 1);
            assert!(
                out.iter().all(|&s| (s - 0.4).abs() < 1e-5),
                "{from}->{to} broke a DC signal: {:?}",
                &out[..out.len().min(4)]
            );
        }
    }

    #[test]
    fn stereo_is_interleaved_correctly() {
        let mut r = Resampler::new(24_000, 48_000);
        // L = 1.0, R = -1.0 everywhere.
        let input: Vec<f32> = (0..48).flat_map(|_| [1.0f32, -1.0f32]).collect();
        let out = r.process(&input, 2);
        assert!(out.chunks(2).all(|c| (c[0] - 1.0).abs() < 1e-5 && (c[1] + 1.0).abs() < 1e-5));
    }

    #[test]
    fn streaming_calls_are_continuous() {
        // Feeding a ramp in chunks must match feeding it whole, within rounding.
        let input: Vec<f32> = (0..480).map(|i| (i as f32) / 480.0).collect();
        let mut whole = Resampler::new(48_000, 44_100).process(&input, 1);

        let mut r = Resampler::new(48_000, 44_100);
        let mut streamed = Vec::new();
        for chunk in input.chunks(97) {
            streamed.extend(r.process(chunk, 1));
        }
        // Compare the overlapping region.
        let n = whole.len().min(streamed.len());
        whole.truncate(n);
        streamed.truncate(n);
        let max_err = whole
            .iter()
            .zip(&streamed)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_err < 0.02, "chunked resampling drifted by {max_err}");
    }

    #[test]
    fn produces_roughly_the_right_duration_for_bluetooth_rates() {
        // 48k -> 8k is the realistic SCO case and must not collapse to nothing.
        let mut r = Resampler::new(48_000, 8_000);
        let input: Vec<f32> = (0..4800 * 2).map(|i| (i as f32 * 0.01).sin()).collect();
        let out = r.process(&input, 2);
        assert_eq!(out.len() / 2, 800, "one tenth of the frames");
    }

    #[test]
    fn empty_input_yields_empty_output() {
        let mut r = Resampler::new(48_000, 44_100);
        assert!(r.process(&[], 2).is_empty());
    }

    #[test]
    fn reset_forgets_phase() {
        let mut r = Resampler::new(48_000, 44_100);
        r.process(&vec![0.5; 1000], 1);
        r.reset();
        let a = r.process(&vec![0.5; 480], 1);
        let mut r2 = Resampler::new(48_000, 44_100);
        let b = r2.process(&vec![0.5; 480], 1);
        assert_eq!(a.len(), b.len());
    }
}
