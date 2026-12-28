//! # bmp-audio-engine
//!
//! The real-time half of BMP. It knows how to *play* canonical PCM on a device,
//! how to keep several remote sources in time, and how to survive packet loss.
//! It deliberately knows **nothing** about sockets, codecs or pairing: those
//! feed it PCM through [`AudioEngine::source`], which keeps the render path
//! testable without a network.
//!
//! ## Why this is structured the way it is
//!
//! An audio callback must not lock, allocate or block. So the graph is split
//! across three contexts:
//!
//! ```text
//! network thread ──push──▶ reorder buffer ───┐
//!                                            ├─▶ pump thread (5 ms cadence)
//!                              gain/mute ────┘        │ mixes, resamples,
//!                                                     ▼ limits
//!                                            SPSC ring (lock-free)
//!                                                     │
//!                                     audio callback ─┴─▶ device
//! ```
//!
//! The callback only drains a single lock-free ring. If that ring is empty the
//! callback emits silence and counts an underrun rather than waiting on a mutex.
//! The pump keeps only a short lead in it, because everything queued there is
//! delay a pause or a volume change has to wait out.
//! On Windows this ring is filled by the pump thread and drained by WASAPI.

pub mod devices;
pub mod engine;
pub mod generator;
pub mod jitter;
pub mod loopback;
#[cfg(all(windows, feature = "device"))]
mod process_tap;
pub mod quiet;
pub mod mixer;
pub mod resample;
pub mod sink;
pub mod source;
pub mod stats;
pub mod thread;
pub mod wav;

pub use devices::{default_device, list_devices, select_device, DeviceInfo, OutputStatus};
pub use engine::{AudioEngine, DeviceStatus, EngineConfig, LocalSource};
pub use generator::{Generator, Signal};
pub use jitter::{JitterBuffer, JitterReport, Pulled, Push};
pub use loopback::{Link, Local, Loopback};
pub use mixer::{mix_into, MixStrategy, Mixer};
pub use resample::Resampler;
pub use sink::{
    device_sink, has_audio_backend, AudioSink, FileSink, HostPull, HostSink, NullSink, RenderStream, SinkCounters,
    SinkStats,
};
pub use source::{Player, SourceEndpoint, SourceHandle, SourceStats, MAX_GAIN};
pub use stats::{EngineStats, LatencyStats, SourceSnapshot};
pub use wav::{read_wav, write_wav, WavData};

pub use bmp_common::{PcmFormat, SampleFormat};

/// Frames per 10 ms block at the canonical rate.
pub const BLOCK_FRAMES: usize = bmp_common::FRAMES_PER_PACKET;

/// Interleaved f32 samples for one 10 ms block, stereo.
pub const BLOCK_SAMPLES: usize = BLOCK_FRAMES * 2;

/// Initialise the engine, returning the handle used by the UI and networking.
pub fn spawn_engine(cfg: EngineConfig) -> Result<AudioEngine, bmp_common::BmpError> {
    AudioEngine::start(cfg)
}
