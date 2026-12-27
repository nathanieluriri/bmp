//! What an app runs to send audio: capture in one end, a hub on the other.
//!
//! The capture thread calls [`Uplink::push`] and never waits. One task encodes and
//! sends the moment a block is complete, so there is no pacing timer to beat
//! against the capture clock. The same task answers the hub, measures the round
//! trip, and reconnects by itself when the hub goes away.
//!
//! Pausing is explicit. When the user, the media player or plain digital silence
//! says the music stopped, the hub is told to drop what it has queued instead of
//! playing it out.

use crate::sender::{Incoming, Sender, SenderConfig, SenderState};
use crate::transport::UdpLink;
use bmp_audio_engine::source::now_us;
use bmp_common::{
    peak, BmpError, CodecId, DeviceId, Identity, MediaCommand, PeerStore, RejectReason,
    FRAMES_PER_PACKET, STANDARD_CHANNELS,
};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

const BLOCK: usize = FRAMES_PER_PACKET * STANDARD_CHANNELS as usize;
/// Blocks waiting to be sent. Older ones are dropped: late audio is worthless.
const QUEUE_BLOCKS: usize = 20;
/// Below this a block counts as digital silence (one 16-bit step is 3e-5).
const SILENCE: f32 = 2.0e-5;
/// Digital silence for this long means the player stopped.
const SILENT_BLOCKS: u32 = 30;
/// After the player reports a pause, audio still in the capture path is ignored.
const PAUSE_TAIL: Duration = Duration::from_millis(250);
const PING: Duration = Duration::from_millis(500);
/// No answer for this long and the hub is considered gone.
const LINK_LOST: Duration = Duration::from_secs(3);

/// Snapshot for the UI.
#[derive(Clone, Debug, Default)]
pub struct UplinkState {
    pub state: SenderState,
    /// Why the uplink is not live, in words for the user.
    pub error: Option<String>,
    pub sas: String,
    pub hub_name: String,
    pub hub_fingerprint: String,
    pub codec: Option<CodecId>,
    pub buffer_ms: u32,
    pub packets: u64,
    pub bytes: u64,
    pub encode_us: u64,
    /// Blocks dropped because the network could not keep up.
    pub dropped: u64,
    pub rtt_ms: Option<f32>,
    /// Reconnections since the uplink was started.
    pub reconnects: u32,
    pub level: f32,
    /// The user paused sending from this device.
    pub paused: bool,
    /// Nothing is playing, so nothing is being sent.
    pub idle: bool,
    pub queued: usize,
}

struct Block {
    pcm: Vec<f32>,
    ts_us: u64,
}

#[derive(Default)]
struct Queue {
    partial: Vec<f32>,
    blocks: VecDeque<Block>,
    /// Capture timeline: when the next sample should have been captured.
    clock_us: u64,
    silent_run: u32,
    idle: bool,
    ignore_until: Option<Instant>,
    last_push: Option<Instant>,
}

struct Shared {
    queue: Mutex<Queue>,
    view: Mutex<UplinkState>,
    wake: Notify,
    stop: AtomicBool,
    paused: AtomicBool,
    dropped: AtomicU64,
    media: AtomicU8,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Handle on a running uplink. Cheap to clone; every method returns at once.
#[derive(Clone)]
pub struct Uplink {
    shared: Arc<Shared>,
}

/// Everything needed to (re)connect.
pub struct UplinkConfig {
    pub sender: SenderConfig,
    pub identity: Identity,
    pub device_id: DeviceId,
    /// Remembers hubs and their keys. `None` keeps nothing.
    pub pins: Option<PathBuf>,
}

impl Uplink {
    /// Start connecting on the current tokio runtime.
    pub fn spawn(cfg: UplinkConfig) -> Self {
        let up = Self {
            shared: Arc::new(Shared {
                queue: Mutex::default(),
                view: Mutex::new(UplinkState {
                    state: SenderState::Connecting,
                    ..Default::default()
                }),
                wake: Notify::new(),
                stop: AtomicBool::new(false),
                paused: AtomicBool::new(false),
                dropped: AtomicU64::new(0),
                media: AtomicU8::new(0),
            }),
        };
        tokio::spawn(run(up.shared.clone(), cfg));
        up
    }

    /// Queue captured canonical audio of any length. Called from the capture
    /// thread.
    pub fn push(&self, pcm: &[f32]) {
        let s = &self.shared;
        let level = peak(pcm);
        let mut q = lock(&s.queue);
        let frames = (pcm.len() / STANDARD_CHANNELS as usize) as u64;
        let span = frames * 1_000_000 / 48_000;
        let start = now_us().saturating_sub(span);
        // Follow the sample count, not the wake-ups, so late or batched reads show
        // up as jitter. Re-anchor when the two have really parted.
        if q.clock_us.abs_diff(start) > 150_000 {
            q.clock_us = start;
            q.partial.clear();
        }
        q.clock_us += span;
        q.last_push = Some(Instant::now());

        let ignore = q.ignore_until.is_some_and(|t| Instant::now() < t);
        if s.paused.load(Ordering::Relaxed) || ignore {
            q.partial.clear();
        } else {
            q.partial.extend_from_slice(pcm);
            let mut left = q.partial.len();
            let mut at = 0;
            while left >= BLOCK {
                let behind = (left / STANDARD_CHANNELS as usize) as u64 * 1_000_000 / 48_000;
                let block = Block {
                    pcm: q.partial[at..at + BLOCK].to_vec(),
                    ts_us: q.clock_us.saturating_sub(behind),
                };
                at += BLOCK;
                left -= BLOCK;
                self.enqueue(&mut q, block);
            }
            q.partial.drain(..at);
        }
        let idle = q.idle;
        drop(q);
        {
            let mut v = lock(&s.view);
            v.level = level;
            v.idle = idle;
        }
        s.wake.notify_one();
    }

    fn enqueue(&self, q: &mut Queue, block: Block) {
        if peak(&block.pcm) > SILENCE {
            q.silent_run = 0;
            q.idle = false;
        } else {
            q.silent_run = q.silent_run.saturating_add(1);
            if q.silent_run >= SILENT_BLOCKS {
                q.idle = true;
            }
        }
        if q.idle {
            return;
        }
        if q.blocks.len() >= QUEUE_BLOCKS {
            q.blocks.pop_front();
            self.shared.dropped.fetch_add(1, Ordering::Relaxed);
        }
        q.blocks.push_back(block);
    }

    /// The media player started or stopped. This arrives well before the captured
    /// audio goes silent, which is what makes a pause feel instant.
    pub fn media_playing(&self, playing: bool) {
        let mut q = lock(&self.shared.queue);
        if playing {
            q.ignore_until = None;
        } else {
            q.ignore_until = Some(Instant::now() + PAUSE_TAIL);
            q.blocks.clear();
            q.partial.clear();
            q.idle = true;
            q.silent_run = SILENT_BLOCKS;
        }
        drop(q);
        self.shared.wake.notify_one();
    }

    /// Pause sending without ending the capture.
    pub fn set_paused(&self, on: bool) {
        self.shared.paused.store(on, Ordering::Relaxed);
        lock(&self.shared.view).paused = on;
        if on {
            let mut q = lock(&self.shared.queue);
            q.blocks.clear();
            q.partial.clear();
        }
        self.shared.wake.notify_one();
    }

    /// The media key the hub asked this device to press, once.
    pub fn take_media(&self) -> Option<MediaCommand> {
        MediaCommand::from_u8(self.shared.media.swap(0, Ordering::Relaxed))
    }

    pub fn state(&self) -> UplinkState {
        let mut v = lock(&self.shared.view).clone();
        v.dropped = self.shared.dropped.load(Ordering::Relaxed);
        v.queued = lock(&self.shared.queue).blocks.len();
        v
    }

    /// Say goodbye to the hub and end the task.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.wake.notify_one();
    }

    pub fn stopped(&self) -> bool {
        self.shared.stop.load(Ordering::Relaxed)
    }
}

enum Outcome {
    Stopped,
    /// Try again: the hub or the network went away.
    Lost(String),
    /// Retrying would only repeat the refusal.
    Refused(String),
}

async fn run(s: Arc<Shared>, mut cfg: UplinkConfig) {
    let mut wait = Duration::from_millis(300);
    loop {
        let began = Instant::now();
        let outcome = session(&s, &cfg).await;
        // Reconnect only to the hub the user chose, not to whatever took its address.
        let known = lock(&s.view).hub_fingerprint.clone();
        if cfg.sender.expect_fingerprint.is_empty() {
            cfg.sender.expect_fingerprint = known;
        }
        if s.stop.load(Ordering::Relaxed) {
            break;
        }
        match outcome {
            Outcome::Stopped => break,
            Outcome::Refused(why) => {
                lock(&s.view).error = Some(why);
                s.stop.store(true, Ordering::Relaxed);
                return;
            }
            Outcome::Lost(why) => {
                let mut v = lock(&s.view);
                v.state = SenderState::Lost;
                v.error = Some(why);
                v.rtt_ms = None;
                v.reconnects += 1;
            }
        }
        if began.elapsed() > Duration::from_secs(20) {
            wait = Duration::from_millis(300);
        }
        let until = Instant::now() + wait;
        while Instant::now() < until && !s.stop.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        wait = (wait * 2).min(Duration::from_secs(5));
    }
    let mut v = lock(&s.view);
    v.state = SenderState::Idle;
    v.level = 0.0;
}

fn refusal(e: &BmpError, state: &SenderState) -> bool {
    match state {
        SenderState::Rejected(RejectReason::Busy | RejectReason::RateLimited) => false,
        SenderState::Rejected(_) => true,
        _ => matches!(e, BmpError::Pairing(m) if !m.contains("no free source slot")),
    }
}

fn publish(s: &Shared, tx: &Sender) {
    let st = tx.stats();
    let mut v = lock(&s.view);
    v.state = st.state.clone();
    v.sas = tx.sas();
    v.hub_name = st.hub_name.clone();
    v.hub_fingerprint = st.hub_fingerprint.clone();
    v.codec = st.codec;
    v.buffer_ms = tx.buffer_ms();
    v.packets = st.packets;
    v.bytes = st.bytes;
    v.encode_us = st.encode_us;
}

async fn session(s: &Shared, cfg: &UplinkConfig) -> Outcome {
    let link = match UdpLink::bind_any(0).await {
        Ok(l) => l,
        Err(e) => return Outcome::Lost(format!("cannot open a socket: {e}")),
    };
    let mut quick = cfg.sender.clone();
    // The code has to reach the screen while the hub waits for a human, so the
    // approval is polled instead of awaited in one go.
    quick.approval_timeout = Duration::from_millis(300);
    let mut tx = Sender::new(link, quick);
    if let Some(p) = cfg.pins.as_ref() {
        match PeerStore::open(p) {
            Ok(store) => tx = tx.with_pins(store),
            Err(e) => log::warn!("bmp source: hub list unreadable: {e}"),
        }
    }
    publish(s, &tx);
    lock(&s.view).state = SenderState::Connecting;

    let failed = |tx: &Sender, e: BmpError| {
        publish(s, tx);
        if refusal(&e, &tx.state()) {
            Outcome::Refused(e.to_string())
        } else if matches!(e, BmpError::Timeout) {
            Outcome::Lost("the hub did not answer".into())
        } else {
            Outcome::Lost(e.to_string())
        }
    };
    if let Err(e) = tx.connect(&cfg.identity, cfg.device_id, None).await {
        return failed(&tx, e);
    }
    let asked = Instant::now();
    while !tx.is_live() {
        publish(s, &tx);
        if s.stop.load(Ordering::Relaxed) {
            let _ = tx.disconnect().await;
            return Outcome::Stopped;
        }
        if asked.elapsed() > cfg.sender.approval_timeout {
            let _ = tx.disconnect().await;
            return Outcome::Refused("nobody allowed this device on the hub".into());
        }
        if let Err(e) = tx.wait_for_ready().await {
            return failed(&tx, e);
        }
    }
    lock(&s.view).error = None;
    publish(s, &tx);
    let out = live(s, &mut tx).await;
    if !matches!(out, Outcome::Lost(_)) {
        let _ = tx.disconnect().await;
    }
    out
}

async fn live(s: &Shared, tx: &mut Sender) -> Outcome {
    let link = tx.link().clone();
    let mut buf = vec![0u8; crate::MAX_DATAGRAM_BYTES + 64];
    let mut ping = tokio::time::interval(PING);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut heard = Instant::now();
    let mut quiet = false;
    lock(&s.queue).blocks.clear();
    loop {
        if s.stop.load(Ordering::Relaxed) {
            return Outcome::Stopped;
        }
        let (blocks, silent) = {
            let mut q = lock(&s.queue);
            let silent = q.idle || s.paused.load(Ordering::Relaxed);
            (std::mem::take(&mut q.blocks), silent)
        };
        for b in blocks {
            quiet = false;
            if let Err(e) = tx.send_pcm_at(&b.pcm, b.ts_us).await {
                log::debug!("bmp source: send: {e}");
            }
        }
        if silent && !quiet {
            let _ = tx.send_paused();
        }
        quiet = silent;
        publish(s, tx);

        tokio::select! {
            _ = s.wake.notified() => {}
            _ = ping.tick() => {
                {
                    // Windows delivers no loopback audio at all while nothing plays.
                    let mut q = lock(&s.queue);
                    if q.last_push.is_some_and(|t| t.elapsed() > PING) {
                        q.idle = true;
                        q.silent_run = SILENT_BLOCKS;
                    }
                }
                if heard.elapsed() > LINK_LOST {
                    return Outcome::Lost("lost the hub, reconnecting".into());
                }
                let _ = tx.keepalive().await;
            }
            r = link.recv(&mut buf) => {
                let Ok((n, from)) = r else {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    continue;
                };
                match tx.on_incoming(&buf[..n], from) {
                    Some(Incoming::Pong { rtt_us }) => {
                        heard = Instant::now();
                        let ms = rtt_us as f32 / 1000.0;
                        let mut v = lock(&s.view);
                        v.rtt_ms = Some(v.rtt_ms.map_or(ms, |p| p * 0.8 + ms * 0.2));
                    }
                    Some(Incoming::Media(c)) => {
                        s.media.store(c as u8, Ordering::Relaxed);
                    }
                    Some(Incoming::Goodbye { kicked: true }) => {
                        return Outcome::Refused("the hub disconnected this device".into());
                    }
                    Some(Incoming::Goodbye { kicked: false }) => {
                        return Outcome::Lost("the hub closed, waiting for it to come back".into());
                    }
                    Some(Incoming::Unknown) => {
                        return Outcome::Lost("the hub restarted, reconnecting".into());
                    }
                    None => {}
                }
            }
        }
    }
}
