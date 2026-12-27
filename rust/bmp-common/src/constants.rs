//! Project-wide tunables.
//!
//! Keeping these in one place makes the audio/network contract explicit for
//! every platform implementation (Windows hub, Android source, future Linux).

/// Wire protocol revision. Mismatched peers refuse to pair.
///
/// 2: per-direction nonces, redundant audio frames, pause and media commands,
/// broadcast discovery.
pub const PROTOCOL_VERSION: u8 = 2;

/// Magic at the start of every BMP datagram (`'B' << 8 | 'M'`).
pub const MAGIC: u16 = 0x424D;

/// mDNS service type advertised by a BMP hub.
pub const MDNS_SERVICE_TYPE: &str = "_bmp._udp.local.";

/// Default UDP port for the BMP audio/control channel.
pub const DEFAULT_PORT: u16 = 48_090;

/// The engine's canonical PCM format. Everything is normalised to this before
/// playback so the render path performs no unnecessary conversions.
pub const STANDARD_SAMPLE_RATE: u32 = 48_000;

/// Canonical channel count (stereo).
pub const STANDARD_CHANNELS: u16 = 2;

/// Nominal encode packet size in milliseconds (480 frames at 48 kHz).
pub const PACKET_MS: u32 = 10;

/// Frames per channel per network packet.
pub const FRAMES_PER_PACKET: usize =
    (STANDARD_SAMPLE_RATE as usize * PACKET_MS as usize) / 1000;

/// Default target playback buffer depth in milliseconds. Larger = more robust
/// against Wi-Fi jitter, smaller = lower latency.
pub const DEFAULT_BUFFER_MS: u32 = 80;

/// Hard ceiling for a source's jitter buffer, in milliseconds. A source that
/// bursts beyond this is trimmed rather than allowed to grow unbounded.
pub const MAX_BUFFER_MS: u32 = 500;

/// A source with no packet for this long is reported as stale.
pub const SOURCE_STALE_MS: u64 = 1500;

/// Maximum encrypted payload of a single BMP datagram.
pub const MAX_PACKET_BYTES: usize = 1400;

/// Header bytes preceding the encrypted payload of an audio datagram.
pub const AUDIO_HEADER_BYTES: usize = 34;

/// How often a hub expects audio while a source is actively streaming.
pub const KEEPALIVE_MS: u64 = 500;
