//! WAV file input and output.
//!
//! Used by the test harness (render to file, then assert on the bytes) and by
//! `bmp-cli` to play a real file through a real device on Windows.

use bmp_common::{BmpError, BmpResult, PcmFormat, SampleFormat};
use std::path::Path;

/// hound has no place in the shared error type, so file failures arrive as IO.
fn io_err(e: hound::Error) -> BmpError {
    BmpError::Io(std::io::Error::other(e.to_string()))
}

#[derive(Clone, Debug)]
pub struct WavData {
    pub format: PcmFormat,
    /// Interleaved f32 in -1.0..1.0.
    pub samples: Vec<f32>,
}

impl WavData {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.format.channels as usize
    }

    pub fn duration_ms(&self) -> u64 {
        (self.frames() as u64 * 1000) / self.format.sample_rate as u64
    }

    /// Resample/repack into the engine's canonical format if necessary.
    pub fn into_standard(self) -> BmpResult<WavData> {
        let mut out = self;
        if out.format.channels == 1 {
            out.samples = bmp_common::mono_to_stereo(&out.samples);
            out.format.channels = 2;
        }
        if out.format.sample_rate != bmp_common::STANDARD_SAMPLE_RATE {
            let mut r = crate::resample::Resampler::new(
                out.format.sample_rate,
                bmp_common::STANDARD_SAMPLE_RATE,
            );
            out.samples = r.process(&out.samples, out.format.channels as usize);
            out.format.sample_rate = bmp_common::STANDARD_SAMPLE_RATE;
        }
        out.format.format = SampleFormat::F32;
        Ok(out)
    }
}

/// Read any PCM/S_FLOAT WAV file and normalise it to interleaved f32.
pub fn read_wav(path: &Path) -> BmpResult<WavData> {
    let mut reader = hound::WavReader::open(path).map_err(io_err)?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as u16;
    let format = PcmFormat::new(spec.sample_rate, channels, SampleFormat::F32)?;
    let samples = match spec.sample_format {
        hound::SampleFormat::Int => {
            let bits = spec.bits_per_sample;
            // hound yields u8 PCM already offset into i16.
            let scale = 1.0 / (1i64 << (bits - 1)) as f32;
            if bits <= 16 {
                reader
                    .samples::<i16>()
                    .map(|s| s.map(|v| v as f32 * scale))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(io_err)?
            } else {
                reader
                    .samples::<i32>()
                    .map(|s| s.map(|v| v as f32 * scale))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(io_err)?
            }
        }
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .map(|s| s.map(|v| if v.is_finite() { v } else { 0.0 }))
            .collect::<Result<Vec<_>, _>>()
            .map_err(io_err)?,
    };
    Ok(WavData { format, samples })
}

/// Write interleaved f32 as a 32-bit float WAV (unambiguous, lossless).
pub fn write_wav(path: &Path, format: PcmFormat, samples: &[f32]) -> BmpResult<()> {
    let spec = hound::WavSpec {
        channels: format.channels,
        sample_rate: format.sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(io_err)?;
    for s in samples {
        w.write_sample(*s).map_err(io_err)?;
    }
    w.finalize().map_err(io_err)?;
    Ok(())
}

/// Write 16-bit PCM WAV, the format most media players and analysis tools expect.
pub fn write_wav_s16(path: &Path, format: PcmFormat, samples: &[f32]) -> BmpResult<()> {
    let spec = hound::WavSpec {
        channels: format.channels,
        sample_rate: format.sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(io_err)?;
    for &s in &bmp_common::f32_to_s16(samples) {
        w.write_sample(s).map_err(io_err)?;
    }
    w.finalize().map_err(io_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("bmp-wav-{}-{}", std::process::id(), name))
    }

    #[test]
    fn f32_roundtrip_is_exact() {
        let path = tmp("f32.wav");
        let f = PcmFormat::standard();
        let data: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.001).sin() * 0.75).collect();
        write_wav(&path, f, &data).unwrap();
        let back = read_wav(&path).unwrap();
        assert_eq!(back.format.sample_rate, 48_000);
        assert_eq!(back.format.channels, 2);
        assert_eq!(back.samples.len(), data.len());
        for (a, b) in data.iter().zip(&back.samples) {
            assert!((a - b).abs() < 1e-6, "{a} vs {b}");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn s16_roundtrip_is_within_one_lsb() {
        let path = tmp("s16.wav");
        let f = PcmFormat::standard();
        let data: Vec<f32> = (0..480).map(|i| (i as f32 * 0.02).sin()).collect();
        write_wav_s16(&path, f, &data).unwrap();
        let back = read_wav(&path).unwrap();
        assert_eq!(back.frames(), 240);
        for (a, b) in data.iter().zip(&back.samples) {
            assert!((a - b).abs() < 1.0 / 32767.0, "{a} vs {b}");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn duration_and_frame_counts_agree() {
        let f = PcmFormat::standard();
        let d = WavData { format: f, samples: vec![0.0; 4800 * 2] };
        assert_eq!(d.frames(), 4800);
        assert_eq!(d.duration_ms(), 100);
    }

    #[test]
    fn into_standard_upmixes_mono_and_resamples() {
        let mono = PcmFormat::new(16_000, 1, SampleFormat::F32).unwrap();
        let mut signal = Vec::new();
        for i in 0..1600 {
            signal.push(((i as f32) * 0.01).sin());
        }
        let d = WavData { format: mono, samples: signal.clone() }.into_standard().unwrap();
        assert_eq!(d.format.channels, 2);
        assert_eq!(d.format.sample_rate, 48_000);
        // 100 ms of audio survives as ~4800 frames of stereo; the resampler keeps
        // the final partial output frame for the next call, so allow 1-2 short.
        assert!((d.frames() as i64 - 4800).abs() <= 2, "frames {}", d.frames());
        // Mono duplicated into both channels: L and R stay equal.
        assert!((d.samples[0] - d.samples[1]).abs() < 1e-6);
        let _ = signal;
    }

    #[test]
    fn missing_file_is_an_error_not_a_panic() {
        assert!(matches!(
            read_wav(Path::new("/nonexistent/x.wav")),
            Err(BmpError::Io(_))
        ));
    }
}
