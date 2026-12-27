//! # bmp-common
//!
//! The contract shared by every BMP platform: the canonical PCM format, the
//! wire protocol, and the pairing/session crypto.
//!
//! Design rule for this crate: **no platform dependencies**. It must compile
//! for Windows, Android (via `flutter_rust_bridge`), Linux and macOS
//! unchanged, because the same code path runs on the sender and the receiver.
//! Anything OS-specific belongs in `bmp-audio-engine` or `bmp-networking`.

pub mod constants;
pub mod error;
pub mod pcm;
pub mod protocol;
pub mod security;

pub use constants::*;
pub use error::{BmpError, BmpResult};
pub use pcm::{
    apply_gain, f32_to_s16, interleave2, mono_to_stereo, peak, rms, s16_to_f32, PcmBuffer,
    PcmFormat, SampleFormat,
};
pub use protocol::{
    decode_header, encode_header, encode_packet, foreign_version, pack_frames, restamp_version,
    unpack_frames, CodecId, Control, Header, Hello, MediaCommand, MsgKind, PairConfirm, Reader, Ready, RejectReason, Stats, Writer, CAP_ENCRYPTION, CAP_OPUS, CAP_PCM_S16,
    FLAG_CODEC_MASK, FLAG_ENCRYPTED, FLAG_MARKER, FLAG_STREAM_END, HEADER_LEN,
};
pub use security::{
    encode_packet_plain, DeviceId, Handshake, Identity, PeerRecord, PeerStore, Session, AAD_LEN,
    ROLE_HUB, ROLE_SOURCE,
};

/// Crate version string, surfaced in mDNS TXT records so a peer can report
/// exactly which build it is talking to.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Everything a hub needs to describe itself to a browsing source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubInfo {
    pub name: String,
    pub version: String,
    pub fingerprint: String,
    pub port: u16,
    pub protocol_version: u8,
}

impl HubInfo {
    pub fn text_pairs(&self) -> Vec<(String, String)> {
        vec![
            ("nm".into(), self.name.clone()),
            ("vr".into(), self.version.clone()),
            ("fp".into(), self.fingerprint.clone()),
            ("pr".into(), self.protocol_version.to_string()),
        ]
    }
}
