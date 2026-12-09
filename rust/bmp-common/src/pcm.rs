//! Canonical PCM representation.
//!
//! The engine's standard format is **interleaved `f32`, 48 kHz, stereo**.
//! Sources convert into it once, as early as possible; the render path then
//! performs no further conversions except an optional resample when the
//! selected output device cannot run at 48 kHz.

use crate::constants::{STANDARD_CHANNELS, STANDARD_SAMPLE_RATE};
use crate::error::{BmpError, BmpResult};
use serde::{Deserialize, Serialize};

/// Sample layout of a PCM buffer.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SampleFormat {
    F32,
    S16Le,
}

impl SampleFormat {
    pub fn bytes_per_sample(self) -> usize {
        match self {
            SampleFormat::F32 => 4,
            SampleFormat::S16Le => 2,
        }
    }
}

/// The canonical audio format flowing through the engine.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcmFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub format: SampleFormat,
}

impl Default for PcmFormat {
    fn default() -> Self {
        Self {
            sample_rate: STANDARD_SAMPLE_RATE,
            channels: STANDARD_CHANNELS,
            format: SampleFormat::F32,
        }
    }
}

impl PcmFormat {
    pub fn new(sample_rate: u32, channels: u16, format: SampleFormat) -> BmpResult<Self> {
        if !(8_000..=192_000).contains(&sample_rate) {
            return Err(BmpError::InvalidSampleRate(sample_rate));
        }
        if channels == 0 || channels > 8 {
            return Err(BmpError::InvalidChannels(channels as usize));
        }
        Ok(Self {
            sample_rate,
            channels,
            format,
        })
    }

    pub fn standard() -> Self {
        Self::default()
    }

    pub fn is_standard(&self) -> bool {
        *self == Self::default()
    }

    /// Bytes occupied by `frames` per-channel frames.
    pub fn bytes_per_sample(&self) -> usize {
        self.format.bytes_per_sample()
    }

    pub fn byte_len(&self, frames: usize) -> usize {
        frames * self.channels as usize * self.format.bytes_per_sample()
    }

    /// Milliseconds represented by `frames` per-channel frames.
    pub fn ms_of_frames(&self, frames: usize) -> u64 {
        (frames as u64 * 1000) / self.sample_rate as u64
    }

    pub fn frames_of_ms(&self, ms: u64) -> usize {
        (ms as usize * self.sample_rate as usize / 1000).max(1)
    }
}

impl std::fmt::Display for PcmFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let fmt = match self.format {
            SampleFormat::F32 => "f32",
            SampleFormat::S16Le => "s16",
        };
        write!(f, "{} Hz, {} ch, {}", self.sample_rate, self.channels, fmt)
    }
}

/// A self-contained chunk of PCM audio in a known format.
#[derive(Clone, Debug)]
pub struct PcmBuffer {
    pub format: PcmFormat,
    pub data: Vec<u8>,
}

impl PcmBuffer {
    pub fn from_f32(format: PcmFormat, samples: &[f32]) -> Self {
        debug_assert_eq!(format.format, SampleFormat::F32);
        let mut data = Vec::with_capacity(samples.len() * 4);
        for s in samples {
            data.extend_from_slice(&s.to_le_bytes());
        }
        Self { format, data }
    }

    pub fn to_f32(&self) -> Vec<f32> {
        match self.format.format {
            SampleFormat::F32 => self
                .data
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect(),
            SampleFormat::S16Le => self
                .data
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
                .collect(),
        }
    }

    pub fn frames(&self) -> usize {
        self.data.len()
            / self.format.channels as usize
            / self.format.bytes_per_sample()
    }
}

/// Convert a 16-bit signed interleaved buffer to the canonical f32 range.
///
/// Divides by 32768 so `i16::MIN` maps to exactly `-1.0`.
pub fn s16_to_f32(src: &[i16]) -> Vec<f32> {
    src.iter().map(|&s| s as f32 / 32768.0).collect()
}

/// Convert canonical f32 samples to 16-bit signed, hard-clipped.
///
/// Uses the same 32768 scale factor as [`s16_to_f32`] so the pair is a true
/// inverse: round-trip error is bounded by half an LSB (1.53e-5). `+1.0`
/// saturates to `i16::MAX` rather than wrapping to `i16::MIN`, and non-finite
/// input becomes silence.
pub fn f32_to_s16(src: &[f32]) -> Vec<i16> {
    src.iter()
        .map(|&s| {
            if !s.is_finite() {
                return 0i16;
            }
            let v = (s.clamp(-1.0, 1.0) * 32768.0).round();
            v.clamp(-32768.0, 32767.0) as i16
        })
        .collect()
}

/// Expand mono to stereo by duplicating each frame.
pub fn mono_to_stereo(src: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(src.len() * 2);
    for &s in src {
        out.push(s);
        out.push(s);
    }
    out
}

/// Interleave two channel planes. Panics if the planes differ in length.
pub fn interleave2(l: &[f32], r: &[f32]) -> Vec<f32> {
    assert_eq!(l.len(), r.len());
    let mut out = Vec::with_capacity(l.len() * 2);
    for (a, b) in l.iter().zip(r) {
        out.push(*a);
        out.push(*b);
    }
    out
}

/// Peak absolute amplitude, used by level meters and clipping checks.
pub fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0f32, |acc, s| acc.max(if s.is_finite() { s.abs() } else { 0.0 }))
}

/// RMS level, the value surfaced to the UI for a source's activity indicator.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sum = 0.0f64;
    let mut n = 0usize;
    for s in samples {
        if s.is_finite() {
            sum += (*s as f64) * (*s as f64);
            n += 1;
        }
    }
    if n == 0 {
        return 0.0;
    }
    (sum / n as f64).sqrt() as f32
}

/// Apply gain, rejecting non-finite input so a bad packet cannot poison the
/// output device with NaN.
pub fn apply_gain(samples: &mut [f32], gain: f32) {
    for s in samples.iter_mut() {
        if !s.is_finite() {
            *s = 0.0;
        } else {
            *s *= gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_format_is_48k_stereo_f32() {
        let f = PcmFormat::standard();
        assert_eq!(f.sample_rate, 48_000);
        assert_eq!(f.channels, 2);
        assert_eq!(f.format, SampleFormat::F32);
        assert!(f.is_standard());
    }

    #[test]
    fn rejects_bad_rates_and_channels() {
        assert!(PcmFormat::new(48_000, 0, SampleFormat::F32).is_err());
        assert!(PcmFormat::new(48_000, 3, SampleFormat::F32).is_ok());
        assert!(PcmFormat::new(0, 2, SampleFormat::F32).is_err());
    }

    #[test]
    fn byte_len_matches_layout() {
        let f = PcmFormat::standard();
        assert_eq!(f.byte_len(480), 480 * 2 * 4);
        let s16 = PcmFormat::new(16_000, 1, SampleFormat::S16Le).unwrap();
        assert_eq!(s16.byte_len(160), 320);
    }

    #[test]
    fn ms_frames_roundtrip() {
        let f = PcmFormat::standard();
        assert_eq!(f.frames_of_ms(10), 480);
        assert_eq!(f.ms_of_frames(480), 10);
        assert_eq!(f.ms_of_frames(4800), 100);
    }

    #[test]
    fn s16_f32_roundtrip_is_within_quantisation_error() {
        let original: Vec<f32> = (0..1000)
            .map(|i| ((i as f32) * 0.01).sin() * 0.9)
            .collect();
        let s16 = f32_to_s16(&original);
        let back = s16_to_f32(&s16);
        assert_eq!(back.len(), original.len());
        // Half an LSB at the 32768 scale used by both directions.
        let tol = 1.0 / 32767.0;
        for (a, b) in original.iter().zip(&back) {
            assert!((a - b).abs() < tol, "{a} vs {b}");
        }
        let worst = original
            .iter()
            .zip(&back)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(worst <= 0.5 / 32767.0 + 1e-6, "quantisation error {worst}");
    }

    #[test]
    fn f32_to_s16_clips_instead_of_wrapping() {
        let hot = [2.0f32, -3.0, 0.0, f32::NAN, f32::INFINITY];
        let s16 = f32_to_s16(&hot);
        assert_eq!(s16[0], i16::MAX);
        assert_eq!(s16[1], i16::MIN);
        assert_eq!(s16[2], 0);
        assert_eq!(s16[3], 0, "NaN must not reach the device");
        assert_eq!(s16[4], 0, "non-finite input becomes silence, not a full-scale click");
        // Exact inverses for the in-range cases.
        assert_eq!(s16_to_f32(&f32_to_s16(&[1.0]))[0], 32767.0 / 32768.0);
        assert_eq!(f32_to_s16(&[-1.0])[0], i16::MIN);
        assert_eq!(f32_to_s16(&[0.0])[0], 0);
    }

    #[test]
    fn pcm_buffer_interleaving_is_preserved() {
        let f = PcmFormat::standard();
        let buf = PcmBuffer::from_f32(f, &[0.1, -0.1, 0.2, -0.2]);
        assert_eq!(buf.frames(), 2);
        let back = buf.to_f32();
        assert_eq!(back.len(), 4);
        assert!((back[1] - -0.1).abs() < 1e-6);
    }

    #[test]
    fn s16_buffer_decodes_via_to_f32() {
        let f = PcmFormat::new(48_000, 2, SampleFormat::S16Le).unwrap();
        let mut data = Vec::new();
        data.extend_from_slice(&(-32_768i16).to_le_bytes());
        data.extend_from_slice(&(16_384i16).to_le_bytes());
        let buf = PcmBuffer { format: f, data };
        let v = buf.to_f32();
        assert_eq!(buf.frames(), 1);
        assert!(v[0] < -0.99);
        assert!((v[1] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn mono_to_stereo_duplicates_frames() {
        assert_eq!(mono_to_stereo(&[1.0, 2.0]), vec![1.0, 1.0, 2.0, 2.0]);
    }

    #[test]
    fn interleave2_orders_left_right() {
        assert_eq!(interleave2(&[1.0, 3.0], &[2.0, 4.0]), vec![1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn level_metrics_ignore_nan() {
        let s = [0.5f32, -0.5, f32::NAN];
        assert_eq!(peak(&s), 0.5);
        assert!(rms(&s).is_finite());
    }

    #[test]
    fn apply_gain_sanitises_nan_and_scales() {
        let mut s = [1.0f32, f32::NAN, -2.0];
        apply_gain(&mut s, 0.5);
        assert_eq!(s, [0.5, 0.0, -1.0]);
    }
}
