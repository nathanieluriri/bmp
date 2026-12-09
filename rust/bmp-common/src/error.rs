//! Errors shared by every BMP crate.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum BmpError {
    #[error("invalid sample rate {0}: BMP standard is 48000 Hz")]
    InvalidSampleRate(u32),

    #[error("invalid channel count {0}: expected 1 or 2")]
    InvalidChannels(usize),

    #[error("audio format mismatch: expected {expected}, got {got}")]
    FormatMismatch { expected: String, got: String },

    #[error("wire protocol error: {0}")]
    Protocol(&'static str),

    #[error("codec error: {0}")]
    Codec(String),

    #[error("wire buffer too small: need {needed} bytes, have {have}")]
    BufferTooSmall { needed: usize, have: usize },

    #[error("pairing failed: {0}")]
    Pairing(String),

    #[error("operation timed out")]
    Timeout,

    #[error("authentication tag invalid (packet dropped, seq hint {seq:?})")]
    AuthFailed { seq: Option<u64> },

    #[error("unknown key id {0}")]
    UnknownKeyId(u32),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("unsupported platform action: {0}")]
    Unsupported(&'static str),
}

pub type BmpResult<T> = Result<T, BmpError>;
