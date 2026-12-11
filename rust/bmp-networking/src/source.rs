//! The phone's half of a session, run as one task that owns it.
//!
//! Everything a screen needs about a running source comes from [`SourceHandle::snapshot`]:
//! a copy of what the task last saw, never a peek at a lock someone else is holding. That
//! separation is the whole point. A `Sender` is only usable by whoever holds its socket, and
//! the wait for a human to press Allow is bounded by a person rather than by a network, so a
//! design that hands the sender to the UI's poll either freezes the screen or serves a cache
//! of unknown age. Here the task publishes on every tick and the reader only ever copies.
//!
//! The task also owns the queue. Capture callbacks push samples in (see
//! [`SourceHandle::push_pcm`]) and the wall clock decides how much of it may go, so a stalled
//! network costs backlog and a bounded drop of the oldest audio, never a blocked recorder.

use crate::sender::{Sender, SenderConfig, SenderState, SenderStats, UiState};
use crate::transport::UdpLink;
use bmp_common::{
    DeviceId, Health, Identity, PeerRecord, Status, FRAMES_PER_PACKET, STANDARD_CHANNELS,
    STANDARD_SAMPLE_RATE,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How much captured audio may sit un-sent before the oldest goes. Past this the network is
/// stalled, and audio that arrives four seconds late is worth less than the live moment.
pub const SOURCE_QUEUE_MS: u32 = 4_000;

/// One block, in floats and in milliseconds: what `Sender::send_pcm` takes.
const BLOCK_FRAMES: usize = FRAMES_PER_PACKET;
const BLOCK_FLOATS: usize = BLOCK_FRAMES * STANDARD_CHANNELS as usize;
const BLOCK_MS: u64 = BLOCK_FRAMES as u64 * 1_000 / STANDARD_SAMPLE_RATE as u64;

/// Queue ceiling in floats.
const QUEUE_FLOATS: usize =
    STANDARD_SAMPLE_RATE as usize * (SOURCE_QUEUE_MS as usize) / 1000 * STANDARD_CHANNELS as usize;

/// How often the task ticks: read the socket, publish, send what the clock says is due.
/// Fifty milliseconds is comfortably faster than any screen polls and comfortably slower
/// than the beat intervals the sender enforces on its own. It is also how quickly a `stop`
/// lands, because every wait the task takes is bounded and each one is followed by a check.
const TICK: Duration = Duration::from_millis(50);

/// How many ticks between the counters line. Item 10 moved these numbers out of the UI and
/// into the log file, and one line every five seconds is the fastest thing that still shows a
/// stutter starting while leaving room in a rotated file for the state changes around it.
const COUNTER_TICKS: u32 = 100;

/// The wait for `Ready` that [`Sender::connect`] is allowed to make on its own. The task does
/// the actual waiting for a human, in ticks, so it can publish and be interrupted; this only
/// has to be long enough to catch an answer that arrives immediately.
const CONNECT_WAIT: Duration = Duration::from_millis(300);

/// Most audio one tick may put on the wire, and the ceiling on how much is held back before
/// the oldest goes. The window follows the hub's own playout target, exactly as the bridge's
/// loop did: a hub that asked for a deep buffer would otherwise be handed 100 ms and stall on
/// its first jitter, and a hub that pulled for low latency should shed stale audio twice as
/// fast. Phase D is where these two numbers get argued over with measurements.
const LEAD_MIN_MS: u64 = 120;
const LEAD_MAX_MS: u64 = 250;

/// How long the hub may stay silent before this task re-pairs instead of hoping. Re-handshaking
/// needs the identity, which a `Sender` deliberately does not own, so the ladder lives here.
const REPAIR_AFTER: Duration = Duration::from_secs(6);
const REPAIR_GAP_FIRST: Duration = Duration::from_secs(1);
const REPAIR_GAP_MAX: Duration = Duration::from_secs(20);

/// What the owner task last saw. Cheap to copy, which is the point: a screen reads a value.
///
/// Every field was true at `updated_unix_ms`, and that timestamp is the only way a reader has
/// to tell a current answer from an old one. The name avoids `SourceSnapshot`, which the
/// mixer already uses for a hub's per-source row: this is the source's own view of its session.
#[derive(Clone, Debug)]
pub struct SourceView {
    /// The sender's own numbers: state, packets, bytes, loss, the hub's last report.
    pub stats: SenderStats,
    /// The one word the UI prints, derived from the sender's state and the hub's heartbeat.
    pub ui: UiState,
    /// This phone's grade of the link, capped by whatever the PC said about it, and `Offline`
    /// whenever the word above says there is no session to grade. See [`graded`].
    pub health: Health,
    /// The PC's newest sealed heartbeat, kept private on purpose: read
    /// [`SourceView::hub_heartbeat`], which is the version of it that agrees with `ui`.
    ///
    /// The four figures a screen shows beside a grade come out of this one message, so its
    /// absence is a single fact rather than four zeroes that a hub which never looked and a hub
    /// that measured a perfect link have in common. Item 9.
    hub_status: Option<Status>,
    /// The 6 digit pairing code, empty until keys are derived.
    pub sas: String,
    /// Bytes one audio datagram carries for the negotiated codec, 0 before there is one.
    pub datagram_bytes: u32,
    /// Why the task gave up, empty while it has not.
    pub error: String,
    /// Captured audio waiting to go out, in milliseconds.
    pub queue_ms: u32,
    /// Samples thrown away rather than queued past [`SOURCE_QUEUE_MS`]. One sample is one
    /// channel of one frame, which is what the queue actually holds.
    pub dropped_frames: u64,
    /// When the task wrote this snapshot, so a reader can tell current from stale.
    pub updated_unix_ms: u64,
}

impl SourceView {
    /// Streaming is a claim about the PC, not about this phone's intentions: it is only true
    /// while the hub says it is hearing this phone right now. Derived rather than stored, so
    /// a view cannot carry a `ui` that contradicts its own `streaming`.
    pub fn streaming(&self) -> bool {
        matches!(self.ui, UiState::Streaming)
    }

    /// How long ago the newest word in this snapshot was true.
    pub fn age_ms(&self) -> u64 {
        now_ms().saturating_sub(self.updated_unix_ms)
    }

    /// What the PC last sealed about this stream, or nothing if this row no longer claims a
    /// session.
    ///
    /// The second half matters as much as the first. A phone that said goodbye keeps the last
    /// heartbeat it received, and printing its loss and depth beside a word that says the link is
    /// over is item 9's two-vocabulary bug with numbers instead of words. The grade beside it is
    /// already `Offline` for the same reason, through [`UiState::has_session`].
    pub fn hub_heartbeat(&self) -> Option<Status> {
        if self.ui.has_session() {
            self.hub_status
        } else {
            None
        }
    }

    /// Stop claiming anything that needs somebody to be running this session.
    ///
    /// The handle calls this on a read, not the task on its way out, because a task cannot report
    /// its own death. The alternative is a guard that publishes while unwinding, and the deaths
    /// this exists for are ones where unwinding is exactly what may not have happened.
    ///
    /// `Idle` is deliberately the same word a stopped phone reports rather than a new one: it is
    /// what the bridge already turns into `running: false`, and inventing a state would put a word
    /// on screen that item 7 has not agreed to yet. The reason goes in `error`, and only if the
    /// task never got to give one.
    ///
    /// `updated_unix_ms` is left alone on purpose. A row nobody is writing has to keep aging, since
    /// age is how a reader tells a dead owner from a slow one.
    fn owner_gone(&mut self) {
        if !self.ui.has_session() {
            return;
        }
        self.stats.end_session();
        self.ui = UiState::Idle;
        // A grade is a reading of a link somebody is watching. With nobody watching, the honest
        // answer is that this phone does not know, not the last thing it thought.
        self.health = Health::Offline;
        // A pairing code is only on screen while a person has something to do with it, and after
        // the task is gone nobody is comparing it anywhere.
        self.sas.clear();
        if self.error.is_empty() {
            self.error = "the source task ended without saying why".to_string();
        }
    }
}

/// Shared state between the caller's thread and the task.
struct Inner {
    snap: Mutex<SourceView>,
    queue: Mutex<VecDeque<f32>>,
    stop: AtomicBool,
    dropped: AtomicU64,
    error: Mutex<String>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// A running source: hand it captured audio, read its snapshot, stop it.
///
/// Cloning is not supported on purpose; the session has exactly one owner, and the handle is
/// how the rest of the program talks to that owner.
pub struct SourceHandle {
    inner: Arc<Inner>,
}

impl SourceHandle {
    /// Copy the last published state. Never waits for the task and never blocks on the socket.
    ///
    /// A task that ended without publishing an ending left its last word behind, so the read is
    /// where a dead owner stops being reported as a live session. See [`SourceView::owner_gone`].
    pub fn snapshot(&self) -> SourceView {
        let mut view = held(&self.inner.snap).clone();
        if !self.alive() {
            view.owner_gone();
        }
        view
    }

    /// Queue captured audio. Called from the OS capture callback, so it must not block: it
    /// appends and, past the ceiling, drops the *oldest* audio and counts it, because the
    /// newest sample is the one still worth hearing. Returns the backlog in milliseconds.
    pub fn push_pcm(&self, samples: &[f32]) -> u32 {
        let mut q = held(&self.inner.queue);
        for s in samples {
            if q.len() >= QUEUE_FLOATS {
                q.pop_front();
                self.inner.dropped.fetch_add(1, Ordering::Relaxed);
            }
            q.push_back(*s);
        }
        queue_ms(q.len())
    }

    /// Ask the task to stop and return at once. The task sends its own goodbye, so the PC's
    /// row clears without the caller having to touch a session it does not own.
    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::Relaxed);
    }

    /// Whether the task is still running. After [`SourceHandle::stop`] this goes false once
    /// the task has said goodbye; a task that never ends is holding a socket.
    pub fn alive(&self) -> bool {
        held(&self.inner.task)
            .as_ref()
            .map(|t| !t.is_finished())
            .unwrap_or(false)
    }
}

/// Start the task that owns one source session.
///
/// `cfg.approval_timeout` is how long this phone is willing to wait for a human before it
/// gives up saying "waiting for approval"; the task spends that patience in ticks rather than
/// in one blocking read, so the screen has a current answer the whole time. Must be called
/// from inside a tokio runtime.
pub fn spawn_source(
    link: UdpLink,
    mut cfg: SenderConfig,
    id: Arc<Identity>,
    device_id: DeviceId,
    record: Option<PeerRecord>,
) -> SourceHandle {
    let patience = cfg.approval_timeout;
    cfg.approval_timeout = CONNECT_WAIT;
    let inner = Arc::new(Inner {
        // "connecting" rather than "idle", because a handle that exists has a task about to
        // send its Hello. A screen that polls the instant the user tapped Pair must not be told
        // there is nothing there, which is the blank-row failure this task exists to end.
        snap: Mutex::new(SourceView {
            stats: SenderStats {
                state: SenderState::Connecting,
                ..SenderStats::default()
            },
            ui: UiState::Connecting,
            health: Health::Offline,
            hub_status: None,
            sas: String::new(),
            datagram_bytes: 0,
            error: String::new(),
            queue_ms: 0,
            dropped_frames: 0,
            updated_unix_ms: now_ms(),
        }),
        queue: Mutex::new(VecDeque::with_capacity(QUEUE_FLOATS)),
        stop: AtomicBool::new(false),
        dropped: AtomicU64::new(0),
        error: Mutex::new(String::new()),
        task: Mutex::new(None),
    });
    let sender = Sender::new(link, cfg);
    let task = tokio::spawn(run(
        Arc::clone(&inner),
        sender,
        id,
        device_id,
        record,
        patience,
    ));
    *held(&inner.task) = Some(task);
    SourceHandle { inner }
}

impl Drop for SourceHandle {
    /// A source nobody can reach any more must not keep the pairing warm behind their back.
    /// The goodbye itself is the task's job, so all this can do is tell it to go.
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::Relaxed);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

fn queue_ms(floats: usize) -> u32 {
    (floats as u64 * 1_000 / STANDARD_SAMPLE_RATE as u64 / STANDARD_CHANNELS as u64) as u32
}

/// Take a lock that a reader may not be made to wait for. A panic in the task would otherwise
/// leave every screen read blocked forever, which is a worse failure than a stale row.
fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn stopped(inner: &Inner) -> bool {
    inner.stop.load(Ordering::Relaxed)
}

/// Whether the sender has reached a state that waiting further cannot change. A refusal and a
/// goodbye are answers: sitting in the loop past one would keep publishing "waiting for approval"
/// after the PC had already said no.
fn settled(sender: &Sender) -> bool {
    matches!(
        sender.state(),
        SenderState::Live
            | SenderState::Disconnected(_)
            | SenderState::Rejected(_)
            | SenderState::Lost
    )
}

/// The grade a published row may carry, which is not always the tracker's.
///
/// Item 9. `Sender::forget` resets the health tracker, and a reset lands on `Weak` - the honest
/// default for a session that has not been read yet, because before a first heartbeat "offline"
/// would be a claim about a peer nobody has asked about. Past an ending the same word is the lie
/// in the other direction: a link that exists and is merely poor, printed next to "refused". The
/// three words that mean nothing is streaming here therefore carry the grade that agrees with
/// them, which is the same answer `owner_gone` gives a source whose task died. A stopped phone
/// and a dead one must not report two different nothings.
fn graded(sender: &Sender) -> Health {
    if sender.ui_state().has_session() {
        sender.health()
    } else {
        Health::Offline
    }
}

fn publish(inner: &Inner, sender: &mut Sender) {
    let snap = SourceView {
        stats: sender.stats().clone(),
        ui: sender.ui_state(),
        health: graded(sender),
        hub_status: sender.hub_status(),
        sas: sender.sas(),
        datagram_bytes: sender.datagram_bytes() as u32,
        error: held(&inner.error).clone(),
        queue_ms: queue_ms(held(&inner.queue).len()),
        dropped_frames: inner.dropped.load(Ordering::Relaxed),
        updated_unix_ms: now_ms(),
    };
    *held(&inner.snap) = snap;
}

fn give_up(inner: &Arc<Inner>, sender: &mut Sender, why: &str) {
    if let Ok(mut e) = inner.error.lock() {
        *e = why.to_string();
    }
    log::warn!("bmp source: {why}");
    publish(inner, sender);
}

/// Keep the answer on screen after the session it answered is gone.
///
/// Item 7: a refusal or a closing is the PC's own word about this phone, and it stays true when
/// the task that heard it finishes. `forget` has to clear the session numbers, which takes the
/// sender's state (and with it the derived word) back to `Idle`, so the verdict is put back
/// afterwards rather than preserved by leaving a dead session in place. `owner_gone` keeps the
/// same two words for the same reason: without this, a denied phone rests on "idle" and nobody
/// is ever told the PC said no.
fn keep_verdict(inner: &Arc<Inner>, verdict: UiState) {
    if matches!(verdict, UiState::Refused(_) | UiState::Ended(_)) {
        held(&inner.snap).ui = verdict;
    }
}

/// Take the block that is next due, or `None` if nothing has been captured yet.
fn take_block(inner: &Inner) -> Option<Vec<f32>> {
    let mut q = held(&inner.queue);
    if q.len() < BLOCK_FLOATS {
        return None;
    }
    Some((0..BLOCK_FLOATS).map(|_| q.pop_front().unwrap_or(0.0)).collect())
}

/// Put a block back after the sender refused it, so the sample is not silently lost.
fn put_block(inner: &Inner, block: &[f32]) {
    let mut q = held(&inner.queue);
    for s in block.iter().rev() {
        q.push_front(*s);
    }
}

/// Throw away whole blocks from the head of the queue until it holds at most `lead` of them,
/// counting what went, and return the number of samples dropped. A live passthrough favours
/// *now* over *complete*: audio sitting beyond the send-ahead window is late by the length of
/// the stall that piled it up, so it is worth less than the live moment behind it.
fn shed_to_lead(inner: &Inner, lead: u64) -> u64 {
    let ceiling = lead * BLOCK_FLOATS as u64;
    let mut q = held(&inner.queue);
    let mut shed = 0u64;
    while q.len() as u64 > ceiling {
        for _ in 0..BLOCK_FLOATS {
            if q.pop_front().is_none() {
                break;
            }
        }
        shed += BLOCK_FLOATS as u64;
    }
    drop(q);
    if shed > 0 {
        inner.dropped.fetch_add(shed, Ordering::Relaxed);
        let ms = (shed / BLOCK_FLOATS as u64 * BLOCK_MS) as u32;
        log::warn!("bmp source: {ms} ms of captured audio had become too late to play");
    }
    shed
}

/// Say goodbye and publish the stopped state, so the last word a reader sees is the truth.
async fn finish(inner: &Arc<Inner>, sender: &mut Sender) {
    let _ = sender.disconnect().await;
    publish(inner, sender);
}

async fn run(
    inner: Arc<Inner>,
    mut sender: Sender,
    id: Arc<Identity>,
    device_id: DeviceId,
    record: Option<PeerRecord>,
    patience: Duration,
) {
    let began = Instant::now();
    // The handshake is not cancelled by a stop, even though it is the one wait here longer than
    // a tick. A goodbye has to be sealed, and the session that seals it is what this call is
    // building: abandoning it partway would leave the PC holding a pairing nobody can retract.
    // The cost is bounded by the caller's own `handshake_timeout`, and past that the hub has
    // heard nothing from us, so there is usually no row to clear anyway.
    if let Err(e) = sender.connect(&id, device_id, record.as_ref()).await {
        // A handshake can be refused rather than merely unanswered - a hub that will not encrypt,
        // or one too old for this pairing - and that verdict belongs on the screen.
        let verdict = sender.ui_state();
        give_up(&inner, &mut sender, &format!("pairing failed: {e}"));
        sender.forget();
        publish(&inner, &mut sender);
        keep_verdict(&inner, verdict);
        return;
    }
    publish(&inner, &mut sender);

    // Waiting for a person, in ticks. `pump` with no budget is the whole wait: it sends
    // whatever beat is due and reads whatever the PC has already sent, without ever blocking
    // on the answer. So the pairing stays warm, a late Allow is picked up on the next tick,
    // and a screen polling this task always gets a snapshot younger than a tick.
    while !stopped(&inner) && !settled(&sender) && began.elapsed() < patience {
        sender.pump(Duration::ZERO).await;
        // The wait is published every tick; an answer is not. A verdict needs two fields to mean
        // what it says - the word, and the reason in `error` - and only the path below writes
        // the reason, so publishing a settled state from here would show a bare refusal for a
        // tick before the sentence arrives with it.
        if settled(&sender) && !sender.is_live() {
            break;
        }
        publish(&inner, &mut sender);
        tokio::time::sleep(TICK).await;
    }
    if stopped(&inner) {
        finish(&inner, &mut sender).await;
        return;
    }
    if !sender.is_live() {
        // The wait ended without a stream, and which reason it was matters to the person holding
        // the phone: "the PC said no" is a different screen from "nobody answered".
        let state = sender.state();
        let verdict = sender.ui_state();
        let why = match state {
            SenderState::Rejected(r) => format!("the PC refused the pairing: {}", r.as_str()),
            SenderState::Disconnected(r) => format!("the PC ended the pairing: {}", r.as_str()),
            SenderState::Lost => "the link went away before the PC answered".to_string(),
            _ => format!(
                "the PC did not answer the pairing in {} s",
                began.elapsed().as_secs()
            ),
        };
        give_up(&inner, &mut sender, &why);
        // Only a wait that nobody answered still owes the PC a goodbye. A refusal has already
        // released the slot, and answering it would be arguing with the verdict. Either way the
        // task is ending, so the published state has to stop claiming a session is running;
        // `error` is what carries the reason after that.
        if matches!(state, SenderState::AwaitingHub | SenderState::Reconnecting) {
            finish(&inner, &mut sender).await;
        } else {
            sender.forget();
            publish(&inner, &mut sender);
            keep_verdict(&inner, verdict);
        }
        return;
    }

    // Live. Pacing is anchored to the wall clock rather than to a fixed sleep per block: a
    // loop that sends one block per tick drifts behind the capture rate by the cost of every
    // send, and the queue creeps to its ceiling while the user hears echo and crackle.
    let clock = Instant::now();
    let mut sent_blocks: u64 = 0;
    let mut doubt: Option<Instant> = None;
    let mut last_try: Option<Instant> = None;
    let mut gap = REPAIR_GAP_FIRST;
    let mut ticks: u32 = 0;
    while !stopped(&inner) {
        // Anything past the send-ahead window goes first, and the clock anchor moves with it:
        // the loop does not owe the wire audio it has just decided is too late to play.
        let lead = (sender.buffer_ms() as u64 * 3).clamp(LEAD_MIN_MS, LEAD_MAX_MS) / BLOCK_MS;
        if shed_to_lead(&inner, lead) > 0 {
            sent_blocks = clock.elapsed().as_millis() as u64 / BLOCK_MS;
        }
        let due = clock.elapsed().as_millis() as u64 / BLOCK_MS;
        let burst = due.saturating_sub(sent_blocks).min(lead);
        for _ in 0..burst {
            let Some(block) = take_block(&inner) else { break };
            match sender.send_pcm(&block).await {
                Ok(_) => sent_blocks += 1,
                // The sender stopped believing the stream. Hand the audio back rather than
                // dropping it: it may still be playable the moment the session is.
                Err(_) => {
                    put_block(&inner, &block);
                    break;
                }
            }
        }
        sender.pump(Duration::ZERO).await;

        // The last rung: past `REPAIR_AFTER` with no answer there is nothing left to wait for,
        // because the stream id and the negotiated codec died with the silence. Only this task
        // can re-pair, since only it holds the identity, and whatever was captured during the
        // outage is late by exactly the outage, so it is dropped instead of played.
        if matches!(sender.state(), SenderState::Reconnecting | SenderState::Lost) {
            let since = doubt.unwrap_or_else(Instant::now);
            doubt = Some(since);
            let retry_now = last_try.map(|t| t.elapsed() >= gap).unwrap_or(true);
            if since.elapsed() >= REPAIR_AFTER && retry_now {
                last_try = Some(Instant::now());
                sender.forget();
                match sender.connect(&id, device_id, record.as_ref()).await {
                    Ok(_) if sender.is_live() => {
                        let cleared = {
                            let mut q = held(&inner.queue);
                            let late = q.len() as u64;
                            q.clear();
                            late
                        };
                        inner.dropped.fetch_add(cleared, Ordering::Relaxed);
                        log::info!("bmp source: paired again after a gap");
                        doubt = None;
                        gap = REPAIR_GAP_FIRST;
                        sent_blocks = clock.elapsed().as_millis() as u64 / BLOCK_MS;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        log::warn!("bmp source: the repair handshake failed: {e}");
                        gap = (gap * 2).min(REPAIR_GAP_MAX);
                    }
                }
            }
        } else {
            doubt = None;
            gap = REPAIR_GAP_FIRST;
        }
        ticks = ticks.wrapping_add(1);
        if ticks % COUNTER_TICKS == 0 {
            let st = sender.stats();
            // The hub's age figure is read through `audio_age()` rather than off the raw
            // counter, because the raw one is the `u32::MAX` sentinel until a heartbeat says
            // otherwise, and printing that would claim the audio stopped an hour ago.
            let age = match sender.hub_status().and_then(|s| s.audio_age()) {
                Some(ms) => ms.to_string(),
                None => "-".to_string(),
            };
            log::info!(
                "bmp source: {} ({}), {} packets, {} ms queued, {} frames dropped, \
                 {} bp loss, {} ms deep, audio age {} ms",
                sender.ui_state().as_str(),
                sender.health().as_str(),
                st.packets,
                queue_ms(held(&inner.queue).len()),
                inner.dropped.load(Ordering::Relaxed),
                st.loss_bp,
                st.depth_ms,
                age,
            );
        }
        publish(&inner, &mut sender);
        tokio::time::sleep(TICK).await;
    }
    finish(&inner, &mut sender).await;
}
