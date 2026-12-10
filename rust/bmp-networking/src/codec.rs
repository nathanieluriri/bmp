//! Wire codecs. The canonical in-process format is always 48 kHz stereo f32
//! ([`bmp_common::PcmFormat::standard`]); this module only decides how a 10 ms
//! block looks *on the wire*.
//!
//! Two codecs, negotiated during the handshake from the peer's capabilities:
//!
//! * [`PcmS16Codec`] — uncompressed S16LE. Always available, needs no native
//!   library, and is what the tests use. A 10 ms stereo block is 1920 bytes of
//!   payload, which exceeds the 1400 byte target, so PCM is sent as one datagram
//!   that may be IP-fragmented. That is acceptable for a fallback on a clean LAN
//!   and unacceptable for Wi-Fi in the real world — which is exactly why the
//!   product codec is Opus.
//! * `OpusCodec` — 10 ms low-latency Opus, ~40..80 bytes per block, one MTU.
//!   Available with the `opus` feature.

use bmp_common::{
    BmpError, BmpResult, CodecId, FRAMES_PER_PACKET, STANDARD_CHANNELS, STANDARD_SAMPLE_RATE,
};
// Only the Opus encoder sizes its scratch buffer from the packet target.
#[cfg(feature = "opus")]
use bmp_common::MAX_PACKET_BYTES;

/// Hard ceiling for one UDP datagram: the 34 byte header plus the largest PCM
/// block payload, rounded up. Anything bigger is a bug or an attack, not audio.
pub const MAX_DATAGRAM_BYTES: usize = 2048;

/// One direction of audio for one stream.
pub trait BlockCodec: Send {
    fn id(&self) -> CodecId;

    /// Payload bytes this codec produces for a canonical block.
    fn encode(&mut self, pcm: &[f32]) -> BmpResult<Vec<u8>>;

    /// Decode a payload back into canonical interleaved f32. `out` must hold
    /// `FRAMES_PER_PACKET * channels` samples; returns the frames written.
    fn decode(&mut self, payload: &[u8], out: &mut [f32]) -> BmpResult<usize>;

    /// Nominal compressed bitrate, for the UI and for the encoder setting.
    fn bitrate_bps(&self) -> u32 {
        0
    }

    /// Bytes one datagram occupies on the wire with this codec.
    fn packet_bytes(&self) -> usize {
        bmp_common::HEADER_LEN + self.bitrate_bps() as usize / 8 * 10 / 1000
    }

    /// Trade error resilience for latency on the encoder side. In low-latency mode
    /// an Opus encoder stops bundling in-band FEC, so a dropped packet is
    /// concealed immediately instead of forcing the receiver to hold a packet back
    /// to rebuild it. Best-effort: an unsupported codec or a rejected setting
    /// leaves the encoder on its robust defaults. PCM has no FEC, so the default
    /// is a no-op.
    fn set_low_latency(&mut self, _on: bool) {}
}

fn check_block(pcm: &[f32]) -> BmpResult<usize> {
    let want = FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
    if pcm.len() < want {
        return Err(BmpError::Codec(format!(
            "codec needs {want} samples per block, got {}",
            pcm.len()
        )));
    }
    Ok(want)
}

/// Uncompressed S16LE fallback. Self-describing, lossless, and cheap.
pub struct PcmS16Codec;

impl PcmS16Codec {
    pub fn new() -> Self {
        Self
    }

    /// Payload size for one canonical block.
    pub const PAYLOAD: usize = FRAMES_PER_PACKET * STANDARD_CHANNELS as usize * 2;
}

impl Default for PcmS16Codec {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockCodec for PcmS16Codec {
    fn id(&self) -> CodecId {
        CodecId::PcmS16
    }

    fn encode(&mut self, pcm: &[f32]) -> BmpResult<Vec<u8>> {
        let n = check_block(pcm)?;
        let mut out = Vec::with_capacity(Self::PAYLOAD);
        for &s in &pcm[..n] {
            // Hard clip then quantise: a source that sends full-scale music must
            // not wrap around into a burst of noise.
            let v = if !s.is_finite() {
                0i32
            } else {
                (s.clamp(-1.0, 1.0) * 32768.0).round() as i32
            };
            let q = v.clamp(-32768, 32767) as i16;
            out.extend_from_slice(&q.to_le_bytes());
        }
        Ok(out)
    }

    fn decode(&mut self, payload: &[u8], out: &mut [f32]) -> BmpResult<usize> {
        let frames = payload.len() / 2 / STANDARD_CHANNELS as usize;
        if frames == 0 || payload.len() % 2 != 0 {
            return Err(BmpError::Protocol("short PCM payload"));
        }
        let want = frames * STANDARD_CHANNELS as usize;
        if out.len() < want {
            return Err(BmpError::Codec(format!(
                "decode buffer holds {}, need {want}",
                out.len()
            )));
        }
        const SCALE: f32 = 1.0 / 32768.0;
        for i in 0..want {
            let v = i16::from_le_bytes([payload[i * 2], payload[i * 2 + 1]]);
            out[i] = v as f32 * SCALE;
        }
        Ok(frames)
    }

    fn bitrate_bps(&self) -> u32 {
        STANDARD_SAMPLE_RATE * STANDARD_CHANNELS as u32 * 16
    }

    fn packet_bytes(&self) -> usize {
        bmp_common::HEADER_LEN + Self::PAYLOAD
    }
}

// ---------------------------------------------------------------------------
// Opus
// ---------------------------------------------------------------------------

/// 10 ms low-latency Opus. Only exists with the `opus` feature; the rest of the
/// crate is written so that a hub or source can run without it.
#[cfg(feature = "opus")]
pub struct OpusCodec {
    enc: opus::Encoder,
    dec: opus::Decoder,
    bitrate: u32,
    last_bytes: usize,
}

#[cfg(feature = "opus")]
impl OpusCodec {
    /// `bitrate` is the encoder target in bits per second (48_000..128_000 is a
    /// sane range for music over a home Wi-Fi link).
    pub fn new(bitrate: u32) -> BmpResult<Self> {
        let bitrate = bitrate.clamp(6_000, 512_000);
        let mut enc = opus::Encoder::new(
            STANDARD_SAMPLE_RATE,
            opus::Channels::Stereo,
            // The whole point of BMP is that the phone is not the loudspeaker:
            // nothing may be buffered to smooth quality.
            opus::Application::LowDelay,
        )
        .map_err(enc_err)?;
        let dec = opus::Decoder::new(STANDARD_SAMPLE_RATE, opus::Channels::Stereo)
            .map_err(enc_err)?;
        enc.set_bitrate(opus::Bitrate::Bits(bitrate as i32))
            .map_err(enc_err)?;
        // In-band forward error correction: a lost packet is recovered from the
        // *next* one, which is far better than concealment on a lossy Wi-Fi link.
        enc.set_inband_fec(true).map_err(enc_err)?;
        enc.set_packet_loss_perc(10).map_err(enc_err)?;
        enc.set_signal(opus::Signal::Music).map_err(enc_err)?;
        Ok(Self {
            enc,
            dec,
            bitrate,
            last_bytes: 0,
        })
    }

    /// Bytes produced by the most recent [`OpusCodec::encode`].
    pub fn last_payload_bytes(&self) -> usize {
        self.last_bytes
    }
}

#[cfg(feature = "opus")]
fn enc_err(e: opus::Error) -> BmpError {
    BmpError::Codec(format!("opus: {}", e.description()))
}

#[cfg(feature = "opus")]
impl BlockCodec for OpusCodec {
    fn id(&self) -> CodecId {
        CodecId::Opus
    }

    fn encode(&mut self, pcm: &[f32]) -> BmpResult<Vec<u8>> {
        let n = check_block(pcm)?;
        // Opus takes the frame size from the input length: 960 samples = 10 ms
        // at 48 kHz stereo. Worst case output is ~1275 bytes.
        let mut buf = vec![0u8; MAX_PACKET_BYTES];
        let written = self
            .enc
            .encode_float(&pcm[..n], &mut buf)
            .map_err(enc_err)?;
        buf.truncate(written);
        self.last_bytes = written;
        Ok(buf)
    }

    fn decode(&mut self, payload: &[u8], out: &mut [f32]) -> BmpResult<usize> {
        let want = FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
        if out.len() < want {
            return Err(BmpError::Codec(format!(
                "decode buffer holds {}, need {want}",
                out.len()
            )));
        }
        let frames = if payload.is_empty() {
            // Explicit concealment: the caller knows a packet is missing.
            self.dec
                .decode_float(&[], &mut out[..want], true)
                .map_err(enc_err)?
        } else {
            self.dec
                .decode_float(payload, &mut out[..want], false)
                .map_err(enc_err)?
        };
        Ok(frames)
    }

    fn bitrate_bps(&self) -> u32 {
        self.bitrate
    }

    fn set_low_latency(&mut self, on: bool) {
        // FEC is a latency tax: a lost frame can only be rebuilt from the *next*
        // packet, so the receiver must hold audio back to wait for it. On a clean
        // link the operator pulled for latency, so drop the redundancy and the
        // loss budget that drives it. Best-effort — a rejected setting just keeps
        // the robust defaults rather than failing the stream.
        let _ = self.enc.set_inband_fec(!on);
        let _ = self.enc.set_packet_loss_perc(if on { 0 } else { 10 });
    }
}

/// Choose the codec both ends can use. Opus wins when the peer advertises it,
/// because it is the only one that reliably fits a single Wi-Fi MTU.
pub fn select_codec(peer_capabilities: u32, prefer_opus: bool) -> CodecId {
    if prefer_opus && peer_capabilities & bmp_common::CAP_OPUS != 0 {
        CodecId::Opus
    } else if peer_capabilities & bmp_common::CAP_PCM_S16 != 0 {
        CodecId::PcmS16
    } else {
        CodecId::Opus
    }
}

/// Build the encoder/decoder pair for a negotiated codec id.
pub fn build(id: CodecId, bitrate: u32) -> BmpResult<Box<dyn BlockCodec>> {
    Ok(match id {
        // PcmF32 is the engine's internal format; it is 4 bytes per sample on the
        // wire for no benefit, so it is never negotiated.
        #[allow(unused_variables)]
        CodecId::PcmF32 => {
            return Err(BmpError::Unsupported(
                "pcm f32 is not a wire codec, use pcm s16 or opus",
            ))
        }
        CodecId::PcmS16 => Box::new(PcmS16Codec::new()),
        CodecId::Opus => {
            #[cfg(feature = "opus")]
            {
                Box::new(OpusCodec::new(bitrate)?)
            }
            #[cfg(not(feature = "opus"))]
            {
                let _ = bitrate;
                return Err(BmpError::Unsupported(
                    "this build has no Opus support; rebuild with --features opus",
                ));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmp_common::{CAP_OPUS, CAP_PCM_S16};

    fn ramp() -> Vec<f32> {
        (0..FRAMES_PER_PACKET * 2)
            .map(|i| (i as f32 * 0.01).sin() * 0.5)
            .collect()
    }

    #[test]
    fn pcm16_is_lossless_within_one_lsb() {
        let mut c = PcmS16Codec::new();
        let pcm = ramp();
        let wire = c.encode(&pcm).unwrap();
        assert_eq!(wire.len(), PcmS16Codec::PAYLOAD);
        let mut out = vec![0.0f32; pcm.len()];
        let frames = c.decode(&wire, &mut out).unwrap();
        assert_eq!(frames, FRAMES_PER_PACKET);
        let lsb = 1.0 / 32768.0;
        assert!(
            out.iter()
                .zip(&pcm)
                .all(|(&a, &b)| (a - b).abs() <= lsb * 1.5),
            "PCM16 must round-trip within quantisation error"
        );
    }

    #[test]
    fn pcm16_rejects_a_short_block() {
        let mut c = PcmS16Codec::new();
        assert!(c.encode(&vec![0.0; 100]).is_err());
    }

    #[cfg(feature = "opus")]
    #[test]
    fn opus_round_trips_and_stays_under_the_mtu_target() {
        let mut c = OpusCodec::new(64_000).unwrap();
        let pcm = ramp();
        let wire = c.encode(&pcm).unwrap();
        assert!(
            wire.len() + bmp_common::HEADER_LEN <= MAX_PACKET_BYTES,
            "opus datagram {} must fit the packet target",
            wire.len() + bmp_common::HEADER_LEN
        );
        assert!(
            wire.len() < PcmS16Codec::PAYLOAD / 4,
            "opus should be far smaller than pcm, got {}",
            wire.len()
        );
        let mut out = vec![0.0f32; pcm.len()];
        let frames = c.decode(&wire, &mut out).unwrap();
        assert_eq!(frames, FRAMES_PER_PACKET);
        // Lossy: compare energy rather than samples.
        let e_in: f32 = pcm.iter().map(|s| s * s).sum();
        let e_out: f32 = out.iter().map(|s| s * s).sum();
        assert!(
            (e_in - e_out).abs() / e_in < 0.35,
            "opus changed the signal energy: {e_in} -> {e_out}"
        );
    }

    #[cfg(feature = "opus")]
    #[test]
    fn opus_decodes_a_missing_packet_as_concealment() {
        let mut c = OpusCodec::new(48_000).unwrap();
        let pcm = ramp();
        let _ = c.encode(&pcm).unwrap();
        let mut out = vec![1.0f32; pcm.len()];
        let frames = c.decode(&[], &mut out).unwrap();
        assert_eq!(frames, FRAMES_PER_PACKET, "PLC must fill a whole block");
        assert!(
            out.iter().all(|&s| s.abs() <= 1.0),
            "concealment must stay bounded"
        );
    }

    #[cfg(feature = "opus")]
    #[test]
    fn low_latency_mode_still_round_trips() {
        // The whole point of the toggle is that it must not corrupt the stream:
        // flip FEC off mid-session and the next block still decodes to a full
        // frame count. A strict "packets got smaller" assertion would be flaky
        // (FEC only pads when the encoder expects loss), so we check correctness.
        let mut c = OpusCodec::new(64_000).unwrap();
        let pcm = ramp();
        let _ = c.encode(&pcm).unwrap();
        c.set_low_latency(true);
        let wire = c.encode(&pcm).unwrap();
        assert!(!wire.is_empty(), "a low-latency block still produces payload");
        let mut out = vec![0.0f32; pcm.len()];
        let frames = c.decode(&wire, &mut out).unwrap();
        assert_eq!(frames, FRAMES_PER_PACKET, "a low-latency block must decode fully");
    }

    #[test]
    fn selection_prefers_opus_and_falls_back_to_pcm() {
        assert_eq!(select_codec(CAP_OPUS | CAP_PCM_S16, true), CodecId::Opus);
        assert_eq!(select_codec(CAP_PCM_S16, true), CodecId::PcmS16);
        assert_eq!(select_codec(CAP_OPUS | CAP_PCM_S16, false), CodecId::PcmS16);
        assert_eq!(select_codec(0, true), CodecId::Opus);
    }

    #[test]
    fn build_returns_the_requested_codec() {
        assert_eq!(build(CodecId::PcmS16, 0).unwrap().id(), CodecId::PcmS16);
        // f32 is never a wire codec.
        assert!(build(CodecId::PcmF32, 0).is_err());
        if cfg!(feature = "opus") {
            assert_eq!(build(CodecId::Opus, 48_000).unwrap().id(), CodecId::Opus);
        } else {
            // A build without libopus must say so instead of silently downgrading,
            // so the UI can tell the user why the bitrate slider does nothing.
            assert!(build(CodecId::Opus, 48_000).is_err());
        }
    }
}
