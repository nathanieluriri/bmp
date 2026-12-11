//! # bmp-networking
//!
//! The Wi-Fi half of BMP. Everything that crosses the air between an Android
//! source and the Windows hub lives here: the UDP transport, mDNS discovery, the
//! pairing state machine, the wire codecs, and the two roles — [`Hub`] (receive
//! side, feeds the audio engine) and [`Sender`] (send side, takes captured audio).
//! A running source is [`SourceHandle`]: one task that owns the sender and publishes
//! snapshots, so no screen ever has to reach into a session it does not own.
//!
//! Design rules, in order of how much they cost to break:
//!
//! 1. **Every payload is authenticated.** After the handshake, all messages are
//!    sealed with the session's AES-256-GCM key, and the datagram header is
//!    additional authenticated data, so a neighbour cannot inject, reorder or
//!    replay audio (see [`bmp_common::Session`]).
//! 2. **The render path never blocks.** The hub's receive loop only does:
//!    decrypt → decode → hand N samples to a lock-free ring. Mixing happens on
//!    the engine's own thread.
//! 3. **Loss is expected.** A dropped packet is a jitter-buffer problem, not an
//!    error to report to the user; a *stalled* stream is, and that is what
//!    keepalives and the stale timeout are for.
//! 4. **A reconnect is not a re-pair.** The source's long-lived identity is
//!    stored on both ends, so reconnecting skips the SAS confirmation.

pub mod codec;
pub mod discovery;
pub mod hub;
pub mod pairing;
pub mod sender;
pub mod source;
pub mod transport;

pub use codec::{select_codec, BlockCodec, PcmS16Codec, MAX_DATAGRAM_BYTES};
#[cfg(feature = "opus")]
pub use codec::OpusCodec;
pub use discovery::{
    build_announce, build_goodbye, build_query, hub_info, hubs_from_message, parse, DiscoveredHub,
    Message, MDNS_GROUP_V4, MDNS_PORT,
};
pub use bmp_common::HubInfo;
pub use hub::{EngineSink, Hub, HubConfig, HubPeer, HubStats, SourceSink};
pub use pairing::{HubEstablished, Negotiated};
pub use sender::{into_blocks, Sender, SenderConfig, SenderState, SenderStats, UiState};
pub use source::{spawn_source, SourceHandle, SourceView, SOURCE_QUEUE_MS};
pub use transport::{PeerKey, UdpLink};

/// The capabilities this build advertises. PCM S16, encryption and namespaced
/// sequence numbers are always on; Opus is only advertised when it was actually
/// compiled in, so a hub can see the difference between "cannot do Opus" and
/// "chose not to".
pub const CAPABILITIES: u32 = bmp_common::CAP_PCM_S16
    | bmp_common::CAP_ENCRYPTION
    | bmp_common::CAP_SEQ_NAMESPACE
    | bmp_common::CAP_STATUS
    | if cfg!(feature = "opus") {
        bmp_common::CAP_OPUS
    } else {
        0
    };
