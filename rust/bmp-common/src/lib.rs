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
pub mod health;
pub mod pcm;
pub mod protocol;
pub mod security;

pub use constants::*;
pub use error::{BmpError, BmpResult};
pub use health::{Health, HealthTracker, LinkSample};
pub use pcm::{
    apply_gain, f32_to_s16, interleave2, mono_to_stereo, peak, rms, s16_to_f32, PcmBuffer,
    PcmFormat, SampleFormat,
};
pub use protocol::{
    decode_header, encode_header, encode_packet, seq_class_matches, seq_counter, seq_namespace,
    CodecId, EndReason, Header, Hello, JitterEstimator, MsgKind, PairConfirm, Reader, Ready,
    RejectReason, Stats, Status, Writer, AUDIO_AGE_UNMEASURED, CAP_ENCRYPTION, CAP_OPUS,
    CAP_PCM_S16, CAP_SEQ_NAMESPACE, CAP_STATUS, FLAG_CODEC_MASK, FLAG_ENCRYPTED, FLAG_MARKER,
    FLAG_STREAM_END, HEADER_LEN, JITTER_UNMEASURED, SEQ_CLASS_BIT, SEQ_COUNTER_MASK, SEQ_DIR_BIT,
    SEQ_NAMESPACES, STATUS_APPROVED, STATUS_AUDIO_RECENT, STATUS_MUTED, STATUS_PAUSED,
    STATUS_PENDING,
};
pub use security::{
    encode_packet_plain, DeviceId, Handshake, Identity, PeerRecord, PeerStore, ReplayGuard,
    ReplayVerdict, SendSeq, Session, AAD_LEN, ROLE_HUB, ROLE_SOURCE,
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
