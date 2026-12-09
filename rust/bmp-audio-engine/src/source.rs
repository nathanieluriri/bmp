//! Per-source state: the network side feeds it, the render side drains it.
//!
//! Split deliberately:
//!
//! * [`SourceEndpoint`] is handed to the networking layer. It owns the reorder
//!   buffer and the write half of a lock-free ring.
//! * [`SourceHandle`] is the shared control/status view used by the UI: volume,
//!   mute, level, depth, counters. Every field the UI reads is an atomic, so a
//!   polling Flutter frame never contends with audio.
//! * [`Player`] is the read half, owned by whatever thread renders.

use crate::jitter::{JitterBuffer, Push};
use crate::stats::{LatencyTracker, SourceSnapshot};
use bmp_common::{apply_gain, rms, BmpResult, PcmFormat, SOURCE_STALE_MS};
use ringbuf::traits::{Consumer as _, Observer as _, Producer as _, Split as _};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Monotonic wall clock in milliseconds, used for staleness checks.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Monotonic clock in microseconds, used for latency measurement.
pub fn now_us() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Default)]
pub struct SourceStats {
    pub packets_in: u64,
    pub frames_in: u64,
    pub frames_dropped_full: u64,
    pub frames_played: u64,
    pub last_seq: Option<u64>,
    pub last_rx_unix_ms: u64,
    pub underruns: u64,
}

/// UI-visible control and status for one remote source.
#[derive(Debug)]
pub struct SourceHandle {
    pub id: u32,
    /// What the hub shows in its list, e.g. "Pixel 8".
    pub label: String,
    pub device_name: String,
    pub format: PcmFormat,
    gain: AtomicU32,
    mute: AtomicBool,
    streaming: AtomicBool,
    depth_frames: AtomicU32,
    level: AtomicU32,
    last_rx_ms: AtomicU64,
    flush: AtomicBool,
    stats: Mutex<SourceStats>,
    latency: Mutex<LatencyTracker>,
}

impl SourceHandle {
    fn new(id: u32, label: String, device_name: String, format: PcmFormat) -> Arc<Self> {
        Arc::new(Self {
            id,
            label,
            device_name,
            format,
            gain: AtomicU32::new(1.0f32.to_bits()),
            mute: AtomicBool::new(false),
            streaming: AtomicBool::new(true),
            depth_frames: AtomicU32::new(0),
            level: AtomicU32::new(0),
            last_rx_ms: AtomicU64::new(0),
            flush: AtomicBool::new(false),
            stats: Mutex::new(SourceStats::default()),
            latency: Mutex::new(LatencyTracker::default()),
        })
    }

    /// Linear gain 0.0..1.5, clamped. 1.0 is unity.
    pub fn set_gain(&self, gain: f32) {
        let g = if gain.is_finite() { gain.clamp(0.0, 1.5) } else { 0.0 };
        self.gain.store(g.to_bits(), Ordering::Relaxed);
    }

    pub fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }

    pub fn set_muted(&self, muted: bool) {
        self.mute.store(muted, Ordering::Relaxed);
    }

    pub fn muted(&self) -> bool {
        self.mute.load(Ordering::Relaxed)
    }

    /// False while a paused source keeps its slot.
    pub fn set_streaming(&self, on: bool) {
        self.streaming.store(on, Ordering::Relaxed);
    }

    pub fn streaming(&self) -> bool {
        self.streaming.load(Ordering::Relaxed)
    }

    pub fn depth_frames(&self) -> usize {
        self.depth_frames.load(Ordering::Relaxed) as usize
    }

    pub fn depth_ms(&self) -> u64 {
        (self.depth_frames() as u64 * 1000) / self.format.sample_rate as u64
    }

    /// RMS of the most recent rendered block, for the level meter.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn is_stale(&self) -> bool {
        let last = self.last_rx_ms.load(Ordering::Relaxed);
        last > 0 && now_ms().saturating_sub(last) > SOURCE_STALE_MS
    }

    pub fn snapshot(&self) -> SourceSnapshot {
        let stats = self.stats.lock().map(|s| SourceStatsView {
            packets_in: s.packets_in,
            frames_in: s.frames_in,
            frames_dropped_full: s.frames_dropped_full,
            frames_played: s.frames_played,
            last_seq: s.last_seq,
            underruns: s.underruns,
        }).unwrap_or(SourceStatsView {
            packets_in: 0,
            frames_in: 0,
            frames_dropped_full: 0,
            frames_played: 0,
            last_seq: None,
            underruns: 0,
        });
        let latency = self.latency.lock().map(|l| l.summary()).unwrap_or_default();
        SourceSnapshot {
            id: self.id,
            label: self.label.clone(),
            device_name: self.device_name.clone(),
            gain: self.gain(),
            muted: self.muted(),
            streaming: self.streaming(),
            depth_ms: self.depth_ms(),
            level: self.level(),
            stale: self.is_stale(),
            last_rx_unix_ms: self.last_rx_ms.load(Ordering::Relaxed),
            packets_in: stats.packets_in,
            frames_in: stats.frames_in,
            frames_played: stats.frames_played,
            frames_dropped_full: stats.frames_dropped_full,
            last_seq: stats.last_seq,
            underruns: stats.underruns,
            latency,
        }
    }

    pub(crate) fn record_rx(&self, seq: u64, frames: usize) {
        if let Ok(mut s) = self.stats.lock() {
            s.packets_in += 1;
            s.frames_in += frames as u64;
            s.last_seq = Some(seq);
            s.last_rx_unix_ms = now_ms();
        }
        self.last_rx_ms.store(now_ms(), Ordering::Relaxed);
    }

    pub(crate) fn record_dropped_full(&self, frames: usize) {
        if let Ok(mut s) = self.stats.lock() {
            s.frames_dropped_full += frames as u64;
        }
    }

    pub(crate) fn record_played(&self, frames: usize) {
        if let Ok(mut s) = self.stats.lock() {
            s.frames_played += frames as u64;
        }
    }

    pub(crate) fn record_underrun(&self) {
        if let Ok(mut s) = self.stats.lock() {
            s.underruns += 1;
        }
    }

    pub(crate) fn record_latency(&self, arrival_us: u64) {
        if arrival_us == 0 {
            return;
        }
        let age_ms = now_us().saturating_sub(arrival_us) as f32 / 1000.0;
        if let Ok(mut l) = self.latency.lock() {
            l.add(age_ms);
        }
    }

    pub(crate) fn set_level(&self, rms: f32) {
        self.level.store(rms.to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn set_depth(&self, frames: usize) {
        self.depth_frames.store(frames.min(u32::MAX as usize) as u32, Ordering::Relaxed);
    }

    /// Ask the render side to drop everything buffered for this source, used when
    /// a sender restarts its timeline (reconnect, seek, new stream id).
    pub fn request_flush(&self) {
        self.flush.store(true, Ordering::Relaxed);
    }

    /// Consume a pending flush request. Called by the render side.
    pub fn take_flush(&self) -> bool {
        self.flush.swap(false, Ordering::Relaxed)
    }
}

struct SourceStatsView {
    packets_in: u64,
    frames_in: u64,
    frames_dropped_full: u64,
    frames_played: u64,
    last_seq: Option<u64>,
    underruns: u64,
}

/// Write side, owned by the network thread.
pub struct SourceEndpoint {
    pub handle: Arc<SourceHandle>,
    inner: Mutex<Feed>,
}

struct Feed {
    jitter: JitterBuffer,
    prod: HeapProd<f32>,
}

/// Read side, owned by the thread that renders.
pub struct Player {
    pub handle: Arc<SourceHandle>,
    cons: HeapCons<f32>,
}

/// Split ring capacity: 250 ms of stereo at 48 kHz, a power of two for the ring.
const RING_CAPACITY: usize = 48_000 * 2 / 4;

impl SourceEndpoint {
    pub fn new(
        id: u32,
        label: impl Into<String>,
        device_name: impl Into<String>,
        format: PcmFormat,
        target_ms: u32,
    ) -> BmpResult<(SourceEndpoint, Player)> {
        let label = label.into();
        let device_name = device_name.into();
        let (prod, cons) = HeapRb::<f32>::new(RING_CAPACITY).split();
        let handle = SourceHandle::new(id, label, device_name, format);
        let endpoint = SourceEndpoint {
            handle: handle.clone(),
            inner: Mutex::new(Feed {
                jitter: JitterBuffer::new(format.channels as usize, target_ms),
                prod,
            }),
        };
        let player = Player {
            handle: handle.clone(),
            cons,
        };
        Ok((endpoint, player))
    }

    /// Queue one decoded packet. `pcm` is interleaved f32 in the canonical format.
    ///
    /// Returns the jitter decision so the caller can log loss patterns.
    pub fn feed(&self, seq: u64, sender_ts_us: u64, pcm: &[f32]) -> Push {
        let mut inner = match self.inner.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let ch = self.handle.format.channels as usize;
        let decision = inner.jitter.push(seq, sender_ts_us, pcm.to_vec());
        if decision == Push::Accepted || decision == Push::Overflowed {
            self.handle.record_rx(seq, pcm.len() / ch);
            self.pump_locked(&mut inner);
        }
        self.handle.set_depth(inner.prod.occupied_len() / ch);
        decision
    }

    /// Move everything the jitter buffer has released into the lock-free ring.
    ///
    /// Normally the network side does this as it feeds. The render side calls
    /// [`SourceEndpoint::pump`] when the ring runs dry first — which happens
    /// whenever packets arrive in a burst and stop, exactly the shape of a test
    /// (or a stream that stalls) — so audio can never end up stranded in the
    /// reorder buffer with nobody left to pull it.
    fn pump_locked(&self, inner: &mut Feed) {
        let ch = self.handle.format.channels as usize;
        loop {
            let want = inner.prod.vacant_len() / ch;
            if want == 0 {
                break;
            }
            let pulled = match inner.jitter.pull(want) {
                Some(p) => p,
                None => break,
            };
            let n = pulled.samples.len();
            let written = inner.prod.push_slice(&pulled.samples);
            if written < n {
                self.handle.record_dropped_full((n - written) / ch);
            }
            if pulled.ts_us > 0 {
                // Sender clock: the age of the audio as it enters the ring is
                // the end-to-end figure the UI shows (modulo clock skew).
                self.handle.record_latency(pulled.ts_us);
            }
            if written == 0 {
                break;
            }
        }
    }

    /// Top up the render ring from the reorder buffer. Called by the pump thread,
    /// never from an OS audio callback. Returns the samples moved.
    pub fn pump(&self) -> usize {
        let mut inner = match self.inner.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let before = inner.prod.occupied_len();
        self.pump_locked(&mut inner);
        inner.prod.occupied_len().saturating_sub(before)
    }

    /// Number of packets dropped because they arrived out of window.
    pub fn jitter_report(&self) -> crate::jitter::JitterReport {
        self.inner
            .lock()
            .map(|i| i.jitter.report)
            .unwrap_or_default()
    }

    /// Called when a source reconnects and restarts its sequence numbering.
    pub fn reset(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.jitter.reset();
        }
        // The unread half of the ring belongs to the render side, so ask for it.
        self.handle.request_flush();
        self.handle.set_depth(0);
    }
}

impl Player {
    /// Pull up to `frames` per-channel frames, apply gain/mute, and record the
    /// level meter. Returns the number of *samples* (frames * channels) written.
    pub fn drain_into(&mut self, out: &mut [f32], gain: f32, muted: bool) -> usize {
        let ch = self.handle.format.channels as usize;
        let want_frames = out.len() / ch;
        if want_frames == 0 {
            return 0;
        }
        if self.handle.take_flush() {
            self.cons.clear();
            out[..want_frames * ch].fill(0.0);
        }
        let got = self.cons.pop_slice(&mut out[..want_frames * ch]);
        self.handle.set_depth(self.cons.occupied_len() / ch);
        if got == 0 {
            self.handle.set_level(0.0);
            return 0;
        }
        if muted {
            for s in out[..got].iter_mut() {
                *s = 0.0;
            }
        } else if (gain - 1.0).abs() > f32::EPSILON {
            apply_gain(&mut out[..got], gain);
        }
        self.handle.set_level(rms(&out[..got]));
        self.handle.record_played(got / ch);
        got
    }

    /// Drain using the gain/mute currently set on the handle.
    pub fn drain(&mut self, out: &mut [f32]) -> usize {
        let h = &self.handle;
        self.drain_into(out, h.gain(), h.muted())
    }

    pub fn handle(&self) -> &Arc<SourceHandle> {
        &self.handle
    }

    pub fn buffered_frames(&self) -> usize {
        self.cons.occupied_len() / self.handle.format.channels as usize
    }
}
