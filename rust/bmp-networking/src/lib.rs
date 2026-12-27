//! # bmp-networking
//!
//! The Wi-Fi half of BMP. Everything that crosses the air between
//! a source and a hub lives here: the UDP transport, discovery, the pairing state
//! machine, the wire codecs, and the two roles: [`Hub`] (receive side, feeds the
//! audio engine) and [`Uplink`] (send side, takes captured audio). Either role runs
//! on either platform.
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
pub mod transport;
pub mod uplink;

pub use codec::{select_codec, BlockCodec, PcmS16Codec, MAX_DATAGRAM_BYTES};
#[cfg(feature = "opus")]
pub use codec::OpusCodec;
pub use discovery::{
    broadcast_browse, build_announce, build_goodbye, build_query, hub_info, hubs_from_message, parse, DiscoveredHub,
    Message, MDNS_GROUP_V4, MDNS_PORT,
};
pub use bmp_common::HubInfo;
pub use hub::{EngineSink, Hub, HubConfig, HubPeer, HubStats, SourceSink};
pub use pairing::{HubEstablished, Negotiated};
pub use sender::{into_blocks, Sender, SenderConfig, SenderState, SenderStats};
pub use transport::{PeerKey, UdpLink};
pub use uplink::{Uplink, UplinkState};

/// What this device calls itself in the handshake.
pub const PLATFORM: &str = if cfg!(target_os = "android") {
    "android"
} else {
    "windows"
};

/// The capabilities this build advertises. PCM S16 and encryption are always on;
/// Opus is only advertised when it was actually compiled in, so a hub can see the
/// difference between "cannot do Opus" and "chose not to".
pub const CAPABILITIES: u32 = bmp_common::CAP_PCM_S16
    | bmp_common::CAP_ENCRYPTION
    | if cfg!(feature = "opus") {
        bmp_common::CAP_OPUS
    } else {
        0
    };
