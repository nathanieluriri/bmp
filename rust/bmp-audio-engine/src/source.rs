//! Per-source state: the network side feeds it, the render side drains it.
//!
//! Split deliberately:
//!
//! * [`SourceEndpoint`] is handed to the networking layer and writes into the
//!   reorder buffer.
//! * [`SourceHandle`] is the shared control/status view used by the UI: volume,
//!   mute, level, depth, counters. Every field the UI reads is an atomic, so a
//!   polling Flutter frame never contends with audio.
//! * [`Player`] is the read half, owned by whatever thread mixes. It reads the
//!   reorder buffer directly, so a late packet has the whole buffer depth to turn
//!   up before anything is concealed, and running dry rebuilds that depth.
//!
//! The mutex between the two halves is only ever held for a copy. The OS audio
//! callback is on the far side of the output ring and never touches it.

use crate::jitter::{JitterBuffer, Push};
use crate::stats::{LatencyTracker, SourceSnapshot};
use bmp_common::{
    rms, BmpResult, PcmFormat, FRAMES_PER_PACKET, MAX_BUFFER_MS, STANDARD_SAMPLE_RATE,
    SOURCE_STALE_MS,
};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

/// Loudest a single source can be set.
pub const MAX_GAIN: f32 = 2.0;

/// Wall clock at first use, advanced monotonically so a clock change on the PC
/// can never make a stream look stale or its jitter look enormous.
pub fn now_us() -> u64 {
    static START: OnceLock<(Instant, u64)> = OnceLock::new();
    let (at, wall) = START.get_or_init(|| {
        let wall = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_micros() as u64)
            .unwrap_or(0);
        (Instant::now(), wall)
    });
    wall + at.elapsed().as_micros() as u64
}

pub fn now_ms() -> u64 {
    now_us() / 1000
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
    pub lost_packets: u64,
    pub recovered_packets: u64,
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
    held: AtomicBool,
    paused: AtomicBool,
    target_ms: AtomicU32,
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
            held: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            target_ms: AtomicU32::new(0),
            depth_frames: AtomicU32::new(0),
            level: AtomicU32::new(0),
            last_rx_ms: AtomicU64::new(0),
            flush: AtomicBool::new(false),
            stats: Mutex::new(SourceStats::default()),
            latency: Mutex::new(LatencyTracker::default()),
        })
    }

    /// Linear gain 0.0..[`MAX_GAIN`], clamped. 1.0 is unity.
    pub fn set_gain(&self, gain: f32) {
        let g = if gain.is_finite() { gain.clamp(0.0, MAX_GAIN) } else { 0.0 };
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

    /// Paused from the hub: silent at once, nothing kept for later.
    pub fn set_held(&self, on: bool) {
        self.held.store(on, Ordering::Relaxed);
    }

    pub fn held(&self) -> bool {
        self.held.load(Ordering::Relaxed)
    }

    /// Paused by the sending device.
    pub fn set_paused(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn audible(&self) -> bool {
        self.streaming() && !self.held() && !self.paused()
    }

    /// Depth the buffer is currently steering for, which grows with the jitter
    /// measured on the link.
    pub fn target_ms(&self) -> u32 {
        self.target_ms.load(Ordering::Relaxed)
    }

    pub fn note_lost(&self, packets: u64) {
        if let Ok(mut s) = self.stats.lock() {
            s.lost_packets += packets;
        }
    }

    pub fn note_recovered(&self, packets: u64) {
        if let Ok(mut s) = self.stats.lock() {
            s.recovered_packets += packets;
        }
    }

    pub fn note_alive(&self) {
        self.last_rx_ms.store(now_ms(), Ordering::Relaxed);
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
        let mut out = SourceSnapshot {
            id: self.id,
            label: self.label.clone(),
            device_name: self.device_name.clone(),
            gain: self.gain(),
            muted: self.muted(),
            streaming: self.streaming(),
            held: self.held(),
            paused: self.paused(),
            depth_ms: self.depth_ms(),
            target_ms: self.target_ms(),
            level: self.level(),
            stale: self.is_stale(),
            last_rx_unix_ms: self.last_rx_ms.load(Ordering::Relaxed),
            latency: self.latency.lock().map(|l| l.summary()).unwrap_or_default(),
            ..Default::default()
        };
        if let Ok(s) = self.stats.lock() {
            out.packets_in = s.packets_in;
            out.frames_in = s.frames_in;
            out.frames_played = s.frames_played;
            out.frames_dropped_full = s.frames_dropped_full;
            out.last_seq = s.last_seq;
            out.underruns = s.underruns;
            out.lost_packets = s.lost_packets;
            out.recovered_packets = s.recovered_packets;
        }
        out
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

/// How much later than the best case packets arrive, over the last ~20 s.
#[derive(Debug, Default)]
struct ArrivalJitter {
    base: Option<i64>,
    base_next: i64,
    peaks: [u32; 5],
    slot: usize,
    slot_since: u64,
}

impl ArrivalJitter {
    const SLOT_US: u64 = 4_000_000;

    /// Returns the delay spread in milliseconds.
    fn add(&mut self, arrival_us: u64, sender_us: u64) -> u32 {
        let transit = arrival_us as i64 - sender_us as i64;
        match self.base {
            Some(b) if (transit - b).abs() < 2_000_000 => {}
            _ => {
                *self = Self {
                    base: Some(transit),
                    base_next: transit,
                    slot_since: arrival_us,
                    ..Default::default()
                };
            }
        }
        if arrival_us.saturating_sub(self.slot_since) > Self::SLOT_US {
            self.slot_since = arrival_us;
            self.slot = (self.slot + 1) % self.peaks.len();
            self.peaks[self.slot] = 0;
            // Two overlapping minimums follow clock skew between the devices.
            self.base = Some(self.base_next);
            self.base_next = transit;
        }
        self.base_next = self.base_next.min(transit);
        let base = self.base.unwrap_or(transit).min(transit);
        self.base = Some(base);
        let late_ms = ((transit - base) / 1000) as u32;
        let peak = &mut self.peaks[self.slot];
        *peak = (*peak).max(late_ms);
        self.peaks.iter().copied().max().unwrap_or(0)
    }
}

struct Feed {
    jitter: JitterBuffer,
    arrivals: ArrivalJitter,
    base_ms: u32,
    target_ms: u32,
}

impl Feed {
    fn retarget(&mut self, spread_ms: u32) {
        let ceiling = (self.base_ms * 3).min(MAX_BUFFER_MS * 4 / 5).max(self.base_ms);
        let want = if spread_ms < 5 { 0 } else { spread_ms + 10 };
        self.target_ms = want.clamp(self.base_ms, ceiling);
        self.jitter.set_target_ms(self.target_ms);
    }
}

type SharedFeed = Arc<Mutex<Feed>>;

fn lock(feed: &SharedFeed) -> MutexGuard<'_, Feed> {
    feed.lock().unwrap_or_else(|p| p.into_inner())
}

/// Write side, owned by the network thread.
pub struct SourceEndpoint {
    pub handle: Arc<SourceHandle>,
    inner: SharedFeed,
}

impl SourceEndpoint {
    pub fn new(
        id: u32,
        label: impl Into<String>,
        device_name: impl Into<String>,
        format: PcmFormat,
        target_ms: u32,
    ) -> BmpResult<(SourceEndpoint, Player)> {
        let handle = SourceHandle::new(id, label.into(), device_name.into(), format);
        let target_ms = target_ms.clamp(10, MAX_BUFFER_MS);
        handle.target_ms.store(target_ms, Ordering::Relaxed);
        let inner = Arc::new(Mutex::new(Feed {
            jitter: JitterBuffer::new(format.channels as usize, target_ms),
            arrivals: ArrivalJitter::default(),
            base_ms: target_ms,
            target_ms,
        }));
        let player = Player::new(handle.clone(), inner.clone());
        Ok((SourceEndpoint { handle, inner }, player))
    }

    /// Queue one decoded packet. `pcm` is interleaved f32 in the canonical format.
    ///
    /// Returns the jitter decision so the caller can log loss patterns.
    pub fn feed(&self, seq: u64, sender_ts_us: u64, pcm: &[f32]) -> Push {
        let ch = self.handle.format.channels as usize;
        let now = now_us();
        let mut inner = lock(&self.inner);
        if sender_ts_us > 0 {
            let spread = inner.arrivals.add(now, sender_ts_us);
            inner.retarget(spread);
            self.handle.target_ms.store(inner.target_ms, Ordering::Relaxed);
        }
        if !self.handle.audible() {
            self.handle.record_rx(seq, pcm.len() / ch);
            return Push::Accepted;
        }
        let decision = inner.jitter.push(seq, now, pcm.to_vec());
        let depth = inner.jitter.depth_frames();
        drop(inner);
        match decision {
            Push::Accepted => self.handle.record_rx(seq, pcm.len() / ch),
            Push::Overflowed => {
                self.handle.record_rx(seq, pcm.len() / ch);
                self.handle.record_dropped_full(FRAMES_PER_PACKET);
            }
            _ => {}
        }
        self.handle.set_depth(depth);
        decision
    }

    /// The sender paused or resumed. What is queued predates the pause.
    pub fn set_paused(&self, on: bool) {
        if self.handle.paused() == on {
            return;
        }
        lock(&self.inner).jitter.reset();
        self.handle.set_paused(on);
    }

    /// Change the configured buffer depth while playing.
    pub fn set_buffer_ms(&self, ms: u32) {
        let mut inner = lock(&self.inner);
        inner.base_ms = ms.clamp(10, MAX_BUFFER_MS);
        inner.retarget(0);
        self.handle.target_ms.store(inner.target_ms, Ordering::Relaxed);
    }

    /// Number of packets dropped because they arrived out of window.
    pub fn jitter_report(&self) -> crate::jitter::JitterReport {
        lock(&self.inner).jitter.report
    }

    /// Called when a source reconnects and restarts its sequence numbering.
    pub fn reset(&self) {
        let mut inner = lock(&self.inner);
        inner.jitter.reset();
        inner.arrivals = ArrivalJitter::default();
        drop(inner);
        self.handle.request_flush();
        self.handle.set_depth(0);
    }
}

const RATE: usize = STANDARD_SAMPLE_RATE as usize;
/// Length of the ramp that hides a splice: 2.5 ms.
const DECLICK_FRAMES: usize = RATE / 400;
/// Drift is left alone until the stream has settled for this long.
const SETTLE_FRAMES: usize = RATE;
/// Depth error that starts a correction, and the one that ends it.
const DRIFT_START: f32 = RATE as f32 * 0.012;
const DRIFT_STOP: f32 = RATE as f32 * 0.003;
/// Speed change used to correct drift: about 7 cents, not noticeable in music.
const DRIFT_RATIO: f64 = 0.004;
/// Sustained excess that is cut in one step instead of being played off.
const EXCESS_FRAMES: f32 = RATE as f32 * 0.080;

/// Read side, owned by the thread that mixes.
pub struct Player {
    pub handle: Arc<SourceHandle>,
    feed: SharedFeed,
    ch: usize,
    /// Audio pulled from the reorder buffer and not yet rendered.
    stash: Vec<f32>,
    /// Fractional read position in `stash`, in frames. Zero unless correcting.
    frac: f64,
    ratio: f64,
    /// Smoothed depth in frames.
    depth_avg: f32,
    settled: usize,
    playing: bool,
    ever_played: bool,
    waited: usize,
    /// Gain at the end of the last block. `None` adopts the next one at once.
    gain_now: Option<f32>,
    /// Last source frame before gain, for hiding splices.
    last: Vec<f32>,
    /// Offset still decaying after a splice, and how far through the ramp it is.
    bump: Vec<f32>,
    bump_pos: usize,
}

impl Player {
    fn new(handle: Arc<SourceHandle>, feed: SharedFeed) -> Self {
        let ch = handle.format.channels.max(1) as usize;
        Self {
            handle,
            feed,
            ch,
            stash: Vec::with_capacity(FRAMES_PER_PACKET * ch * 4),
            frac: 0.0,
            ratio: 1.0,
            depth_avg: 0.0,
            settled: 0,
            playing: false,
            ever_played: false,
            waited: 0,
            gain_now: None,
            last: vec![0.0; ch],
            bump: vec![0.0; ch],
            bump_pos: DECLICK_FRAMES,
        }
    }

    /// Render up to `out.len()` samples. Returns the number of *samples* written,
    /// including the short tail that ends a stream which ran dry.
    pub fn drain_into(&mut self, out: &mut [f32], gain: f32, muted: bool) -> usize {
        let ch = self.ch;
        let want = out.len() / ch;
        if want == 0 {
            return 0;
        }
        if self.handle.take_flush() {
            self.stash.clear();
            let n = if self.playing { self.tail(out, 0, want) } else { 0 };
            self.stop_playing();
            return self.finish(out, n, 0, gain, muted);
        }

        let audible = self.handle.audible();
        let feed = self.feed.clone();
        let mut feed = lock(&feed);
        if !audible {
            // Whatever is queued belongs to the moment before the pause.
            feed.jitter.reset();
            drop(feed);
            self.stash.clear();
            let n = if self.playing { self.tail(out, 0, want) } else { 0 };
            self.stop_playing();
            self.handle.set_depth(0);
            return self.finish(out, n, 0, gain, muted);
        }

        if !self.playing && !self.try_start(&mut feed, want) {
            self.handle.set_depth(feed.jitter.depth_frames());
            self.handle.set_level(0.0);
            return 0;
        }
        self.steer(&mut feed, want);

        // One extra frame either side for interpolation.
        let need = if self.exact() {
            want
        } else {
            (self.frac + want as f64 * self.ratio).ceil() as usize + 2
        };
        while self.stash.len() / ch < need {
            if !self.refill(&mut feed) {
                break;
            }
        }
        let depth = feed.jitter.depth_frames() + self.stash.len() / ch;
        let mut n = self.render(out, want);
        if n < want {
            feed.jitter.rebuffer();
        }
        let more = feed.jitter.depth_frames() + self.stash.len() / ch;
        drop(feed);
        self.handle.set_depth(depth.saturating_sub(n));

        let real = n;
        if n < want {
            self.handle.record_underrun();
            n = self.tail(out, n, want);
            self.stop_playing();
        }
        let got = self.finish(out, n, real, gain, muted);
        if more == 0 {
            // Nothing follows this block, so a new volume has nothing to glide from.
            self.gain_now = None;
        }
        got
    }

    fn exact(&self) -> bool {
        self.ratio == 1.0 && self.frac == 0.0
    }

    fn stop_playing(&mut self) {
        self.playing = false;
        self.settled = 0;
        self.waited = 0;
        self.ratio = 1.0;
        self.frac = 0.0;
        self.gain_now = None;
    }

    fn try_start(&mut self, feed: &mut Feed, want: usize) -> bool {
        if !feed.jitter.ready() {
            if feed.jitter.depth_frames() == 0 {
                self.waited = 0;
                return false;
            }
            // A stream that stops short of the prefill still gets played.
            self.waited += want;
            if self.waited <= feed.target_ms as usize * RATE / 1000 {
                return false;
            }
            feed.jitter.force_start();
        }
        self.playing = true;
        self.waited = 0;
        self.settled = 0;
        self.depth_avg = feed.jitter.depth_frames() as f32;
        if self.ever_played {
            self.bump_pos = 0;
        }
        self.ever_played = true;
        true
    }

    /// Hold the depth at the target: the two devices' clocks never agree, so an
    /// uncorrected stream slowly drains or slowly falls behind.
    fn steer(&mut self, feed: &mut Feed, want: usize) {
        let depth = (feed.jitter.depth_frames() + self.stash.len() / self.ch) as f32;
        let k = (want as f32 / RATE as f32).min(1.0);
        self.depth_avg += (depth - self.depth_avg) * k;
        if self.settled < SETTLE_FRAMES {
            self.settled += want;
            return;
        }
        let err = self.depth_avg - (feed.target_ms as usize * RATE / 1000) as f32;
        if err > EXCESS_FRAMES && depth > self.depth_avg * 0.5 {
            let cut = err as usize / FRAMES_PER_PACKET;
            let cut = feed.jitter.skip(cut) * FRAMES_PER_PACKET;
            self.depth_avg -= cut as f32;
            return;
        }
        let correcting = self.ratio != 1.0;
        if err.abs() > DRIFT_START {
            self.ratio = if err > 0.0 { 1.0 + DRIFT_RATIO } else { 1.0 - DRIFT_RATIO };
        } else if correcting && err.abs() < DRIFT_STOP {
            self.ratio = 1.0;
            // Under one sample of phase: inaudible, and it restores a bit-exact path.
            self.frac = 0.0;
        }
    }

    fn refill(&mut self, feed: &mut Feed) -> bool {
        let Some(p) = feed.jitter.pull(FRAMES_PER_PACKET) else {
            return false;
        };
        let at = self.stash.len();
        self.stash.extend_from_slice(&p.samples);
        if p.concealed {
            self.handle.note_lost(1);
        }
        if p.spliced || p.concealed {
            // Join the new block to the sample that precedes it.
            for c in 0..self.ch {
                let prev = if at >= self.ch { self.stash[at - self.ch + c] } else { self.last[c] };
                let step = prev - self.stash[at + c];
                for i in 0..DECLICK_FRAMES.min(p.samples.len() / self.ch) {
                    let k = 1.0 - (i + 1) as f32 / DECLICK_FRAMES as f32;
                    self.stash[at + i * self.ch + c] += step * k;
                }
            }
        }
        if p.ts_us > 0 {
            self.handle.record_latency(p.ts_us);
        }
        true
    }

    fn render(&mut self, out: &mut [f32], want: usize) -> usize {
        let ch = self.ch;
        let have = self.stash.len() / ch;
        let n;
        if self.exact() {
            n = want.min(have);
            out[..n * ch].copy_from_slice(&self.stash[..n * ch]);
            self.stash.drain(..n * ch);
        } else {
            let mut pos = self.frac;
            let mut done = 0;
            while done < want {
                let i = pos as usize;
                if i >= have {
                    break;
                }
                let t = (pos - i as f64) as f32;
                for c in 0..ch {
                    let at = |k: usize| self.stash[k.min(have - 1) * ch + c];
                    let p0 = if i == 0 { self.last[c] } else { at(i - 1) };
                    out[done * ch + c] = hermite(p0, at(i), at(i + 1), at(i + 2), t);
                }
                done += 1;
                pos += self.ratio;
            }
            let used = (pos as usize).min(have);
            self.frac = pos - used as f64;
            if used > 0 {
                self.last.copy_from_slice(&self.stash[(used - 1) * ch..used * ch]);
            }
            self.stash.drain(..used * ch);
            n = done;
        }
        if self.bump_pos == 0 && n > 0 {
            for c in 0..ch {
                self.bump[c] = -out[c];
            }
        }
        for i in 0..n {
            if self.bump_pos >= DECLICK_FRAMES {
                break;
            }
            let k = 1.0 - self.bump_pos as f32 / DECLICK_FRAMES as f32;
            for c in 0..ch {
                out[i * ch + c] += self.bump[c] * k;
            }
            self.bump_pos += 1;
        }
        if n > 0 && self.exact() {
            self.last.copy_from_slice(&out[(n - 1) * ch..n * ch]);
        }
        n
    }

    /// Ease from the last sample to silence instead of stopping dead.
    fn tail(&mut self, out: &mut [f32], from: usize, want: usize) -> usize {
        let n = DECLICK_FRAMES.min(want - from);
        for i in 0..n {
            let k = 1.0 - (i + 1) as f32 / n as f32;
            for c in 0..self.ch {
                out[(from + i) * self.ch + c] = self.last[c] * k;
            }
        }
        self.last.fill(0.0);
        from + n
    }

    fn finish(&mut self, out: &mut [f32], n: usize, real: usize, gain: f32, muted: bool) -> usize {
        let ch = self.ch;
        let to = if muted { 0.0 } else { gain };
        let from = self.gain_now.unwrap_or(to);
        let block = &mut out[..n * ch];
        if from != to {
            for (i, f) in block.chunks_exact_mut(ch).enumerate() {
                let g = from + (to - from) * (i + 1) as f32 / n as f32;
                f.iter_mut().for_each(|s| *s *= g);
            }
        } else if to != 1.0 {
            block.iter_mut().for_each(|s| *s *= to);
        }
        if self.playing {
            self.gain_now = Some(to);
        }
        self.handle.set_level(if n == 0 { 0.0 } else { rms(block) });
        self.handle.record_played(real);
        n * ch
    }

    /// Drain using the gain/mute currently set on the handle.
    pub fn drain(&mut self, out: &mut [f32]) -> usize {
        let (gain, muted) = (self.handle.gain(), self.handle.muted());
        self.drain_into(out, gain, muted)
    }

    pub fn handle(&self) -> &Arc<SourceHandle> {
        &self.handle
    }

    pub fn buffered_frames(&self) -> usize {
        lock(&self.feed).jitter.depth_frames() + self.stash.len() / self.ch
    }
}

fn hermite(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let a = 0.5 * (p2 - p0);
    let b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c = 0.5 * (p3 - p0) + 1.5 * (p1 - p2);
    ((c * t + b) * t + a) * t + p1
}
