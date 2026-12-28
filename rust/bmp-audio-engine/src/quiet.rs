//! Silence this computer's own output while what it plays is sent elsewhere.
//!
//! The capture is supposed to go on, but a driver can mute it as well. That cannot
//! be asked for, only heard, so [`Quiet`] listens and gives up if it must.

use std::time::{Duration, Instant};

/// The mute of one output.
pub trait Mute {
    fn get(&self) -> Option<bool>;
    fn set(&self, on: bool) -> bool;
    /// Whether a mute that is found is left over from BMP itself.
    fn left_over(&self) -> bool {
        false
    }
    /// Whether a program is playing something right now, muted or not.
    fn playing(&self) -> Option<bool> {
        None
    }
}

/// What the capture delivered since the last look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// Nothing is playing, so Windows sends no data at all.
    Nothing,
    /// Data, all of it zero.
    Silence,
    Sound,
}

/// Audio captured before a change of the mute is still on its way for this long.
const SETTLE: Duration = Duration::from_millis(300);
/// Silence this long, while muted, is suspicious.
const DOUBT: Duration = Duration::from_millis(700);
/// An app that plays silence looks the same, so checks get rarer.
const RAREST: Duration = Duration::from_secs(30);
/// A sound can end by itself right when it is checked, but hardly twice.
const STRIKES: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Muted,
    /// Unmuted for a moment, to hear whether there is anything to hear.
    Checking,
    /// There was. It should still be there now that the mute is back.
    Confirming,
    /// Sound was captured while muted, so it works on this output.
    Proven,
    /// Someone else set the mute, and it is theirs.
    NotOurs,
    Refused,
    /// Something plays aloud and the capture does not hear it.
    Deaf,
}

pub struct Quiet<M: Mute> {
    mute: M,
    phase: Phase,
    since: Instant,
    silent_since: Option<Instant>,
    patience: Duration,
    strikes: u32,
    unheard: u32,
}

impl<M: Mute> Quiet<M> {
    pub fn new(mute: M, now: Instant) -> Self {
        let phase = match mute.get() {
            Some(true) if mute.left_over() => Phase::Muted,
            Some(true) => Phase::NotOurs,
            Some(false) if mute.set(true) => Phase::Muted,
            _ => Phase::Refused,
        };
        Self {
            mute,
            phase,
            since: now,
            silent_since: None,
            patience: DOUBT,
            strikes: 0,
            unheard: 0,
        }
    }

    /// Muting this output would silence the other device too, so it plays on.
    pub fn refused(&self) -> bool {
        self.phase == Phase::Refused
    }

    /// The capture is at fault and not the mute, so another one is needed.
    pub fn deaf(&self) -> bool {
        self.phase == Phase::Deaf
    }

    pub fn silent(&self) -> bool {
        match self.phase {
            Phase::Refused | Phase::Deaf => false,
            Phase::NotOurs => self.mute.get() == Some(true),
            _ => true,
        }
    }

    fn enter(&mut self, phase: Phase, now: Instant) {
        self.phase = phase;
        self.since = now;
        self.silent_since = None;
    }

    pub fn tick(&mut self, now: Instant, heard: Heard) {
        let ours = matches!(self.phase, Phase::Muted | Phase::Confirming | Phase::Proven);
        if ours && self.mute.get() == Some(false) {
            // Settles what BMP still owes this output.
            self.mute.set(false);
            self.enter(Phase::NotOurs, now);
        }
        if matches!(
            self.phase,
            Phase::Proven | Phase::NotOurs | Phase::Refused | Phase::Deaf
        ) {
            return;
        }
        let elapsed = now.duration_since(self.since);
        if self.phase == Phase::Checking {
            if heard == Heard::Sound {
                self.mute.set(true);
                self.enter(Phase::Confirming, now);
            } else if elapsed >= SETTLE {
                self.unheard += (self.mute.playing() == Some(true)) as u32;
                if self.unheard >= STRIKES {
                    return self.enter(Phase::Deaf, now);
                }
                self.mute.set(true);
                self.patience = (self.patience * 2).min(RAREST);
                self.enter(Phase::Muted, now);
            }
            return;
        }
        if elapsed < SETTLE {
            return;
        }
        match heard {
            Heard::Sound => return self.enter(Phase::Proven, now),
            Heard::Nothing if self.mute.playing() != Some(true) => {
                self.silent_since = None;
                if self.phase == Phase::Confirming && elapsed >= SETTLE + DOUBT {
                    self.enter(Phase::Muted, now);
                }
                return;
            }
            Heard::Nothing | Heard::Silence => {}
        }
        let silent_for = now.duration_since(*self.silent_since.get_or_insert(now));
        if self.phase == Phase::Muted && silent_for >= self.patience {
            if self.mute.playing() == Some(false) {
                self.silent_since = None;
                return;
            }
            self.mute.set(false);
            self.enter(Phase::Checking, now);
        } else if self.phase == Phase::Confirming && silent_for >= DOUBT {
            self.strikes += 1;
            self.mute.set(false);
            if self.strikes >= STRIKES {
                self.enter(Phase::Refused, now);
            } else {
                self.enter(Phase::Checking, now);
            }
        }
    }
}

impl<M: Mute> Drop for Quiet<M> {
    fn drop(&mut self) {
        let ours = matches!(self.phase, Phase::Muted | Phase::Confirming | Phase::Proven);
        if ours && self.mute.get() == Some(true) {
            self.mute.set(false);
        }
    }
}

#[cfg(all(windows, feature = "device"))]
pub use endpoint::{give_back, give_back_now, Endpoint};

#[cfg(all(windows, feature = "device"))]
mod endpoint {
    use super::Mute;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;
    use windows::core::{Interface, Result, HSTRING};
    use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };

    /// The outputs BMP has muted, by id. In a file, because an output can be unplugged,
    /// and BMP can be killed, before the sound is back.
    fn owed(change: impl FnOnce(&mut Vec<String>)) -> Vec<String> {
        static LOCK: Mutex<()> = Mutex::new(());
        let _lock = LOCK.lock();
        let path = std::env::temp_dir().join("bmp-muted-outputs");
        let file = std::fs::read_to_string(&path).unwrap_or_default();
        let before: Vec<String> = file.lines().map(str::to_owned).collect();
        let mut after = before.clone();
        change(&mut after);
        if after != before {
            if let Err(e) = std::fs::write(&path, after.join("\n")) {
                log::warn!("bmp: cannot note a muted output: {e}");
            }
        }
        after
    }

    /// Unmute what an earlier run or an unplugged output left muted, as soon as it is
    /// there. Call it while BMP mutes nothing.
    pub fn give_back() {
        static WAITING: AtomicBool = AtomicBool::new(false);
        if owed(|_| {}).is_empty() || WAITING.swap(true, Ordering::SeqCst) {
            return;
        }
        let waiting = std::thread::Builder::new()
            .name("bmp-give-back".into())
            .spawn(|| {
                while !owed(|_| {}).is_empty() {
                    for id in owed(|_| {}) {
                        if IN_USE.load(Ordering::SeqCst) == 0 {
                            Endpoint::by_id(&id).set(false);
                        }
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                WAITING.store(false, Ordering::SeqCst);
            });
        if waiting.is_err() {
            WAITING.store(false, Ordering::SeqCst);
        }
    }

    /// For when Windows is about to end BMP. The mute counts as undone by the user then.
    pub fn give_back_now() {
        for id in owed(|_| {}) {
            Endpoint::by_id(&id).set(false);
        }
    }

    /// How many outputs BMP holds muted right now.
    static IN_USE: AtomicU32 = AtomicU32::new(0);

    /// An output's own mute, the one the Windows volume panel shows.
    pub struct Endpoint {
        id: String,
        volume: Option<IAudioEndpointVolume>,
        programs: Option<IAudioSessionManager2>,
        holds: Cell<bool>,
    }

    impl Endpoint {
        pub fn default_output() -> Self {
            // SAFETY: plain COM calls. Nothing is shared with another thread, and
            // initialising twice, as cpal does too, only counts up.
            Self::of(|all| unsafe { all.GetDefaultAudioEndpoint(eRender, eConsole) })
        }

        fn by_id(id: &str) -> Self {
            // SAFETY: as above, and the string outlives the call.
            Self::of(|all| unsafe { all.GetDevice(&HSTRING::from(id)) })
        }

        fn of(find: impl FnOnce(&IMMDeviceEnumerator) -> Result<IMMDevice>) -> Self {
            // SAFETY: as above. The id is copied before its memory is freed.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let output: Result<IMMDevice> =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).and_then(|e| find(&e));
                let id = output.as_ref().ok().and_then(|d| d.GetId().ok()).map(|p| {
                    let id = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0.cast()));
                    id
                });
                let output = output.as_ref();
                Self {
                    id: id.unwrap_or_default(),
                    volume: output.ok().and_then(|d| d.Activate(CLSCTX_ALL, None).ok()),
                    programs: output.ok().and_then(|d| d.Activate(CLSCTX_ALL, None).ok()),
                    holds: Cell::new(false),
                }
            }
        }

        fn hold(&self, on: bool) {
            if self.holds.replace(on) != on {
                if on {
                    IN_USE.fetch_add(1, Ordering::SeqCst);
                } else {
                    IN_USE.fetch_sub(1, Ordering::SeqCst);
                }
            }
        }
    }

    impl Drop for Endpoint {
        fn drop(&mut self) {
            if self.holds.get() {
                self.hold(false);
                give_back();
            }
        }
    }

    impl Mute for Endpoint {
        fn get(&self) -> Option<bool> {
            // SAFETY: the interface is alive for as long as `self` is.
            unsafe { self.volume.as_ref()?.GetMute() }.ok().map(|m| m.as_bool())
        }

        fn set(&self, on: bool) -> bool {
            let Some(volume) = &self.volume else {
                return false;
            };
            if on {
                self.hold(true);
                owed(|o| {
                    if !o.contains(&self.id) {
                        o.push(self.id.clone());
                    }
                });
            }
            // SAFETY: as above, and a null event context is allowed.
            let done = unsafe { volume.SetMute(on, std::ptr::null()) }.is_ok();
            if done && !on {
                owed(|o| o.retain(|id| *id != self.id));
                self.hold(false);
            }
            done
        }

        fn left_over(&self) -> bool {
            let left = owed(|_| {}).contains(&self.id);
            if left {
                self.hold(true);
            }
            left
        }

        fn playing(&self) -> Option<bool> {
            // SAFETY: as above.
            unsafe {
                let programs = self.programs.as_ref()?.GetSessionEnumerator().ok()?;
                let peak = |i| {
                    let meter: IAudioMeterInformation = programs.GetSession(i).ok()?.cast().ok()?;
                    meter.GetPeakValue().ok()
                };
                Some((0..programs.GetCount().ok()?).any(|i| peak(i).is_some_and(|p| p > 1e-4)))
            }
        }
    }
}

#[cfg(not(all(windows, feature = "device")))]
pub fn give_back() {}
#[cfg(not(all(windows, feature = "device")))]
pub fn give_back_now() {}

/// Nothing to mute on systems BMP does not capture on.
#[cfg(not(all(windows, feature = "device")))]
pub struct Endpoint;

#[cfg(not(all(windows, feature = "device")))]
impl Endpoint {
    pub fn default_output() -> Self {
        Self
    }
}

#[cfg(not(all(windows, feature = "device")))]
impl Mute for Endpoint {
    fn get(&self) -> Option<bool> {
        None
    }

    fn set(&self, _: bool) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(Clone)]
    struct Fake(Rc<Cell<bool>>, Option<bool>);

    impl Mute for Fake {
        fn get(&self) -> Option<bool> {
            Some(self.0.get())
        }

        fn set(&self, on: bool) -> bool {
            self.0.set(on);
            true
        }

        fn playing(&self) -> Option<bool> {
            self.1
        }
    }

    struct Bench {
        quiet: Quiet<Fake>,
        muted: Rc<Cell<bool>>,
        now: Instant,
    }

    impl Bench {
        fn new(muted: bool) -> Self {
            Self::with_meter(muted, None)
        }

        fn with_meter(muted: bool, playing: Option<bool>) -> Self {
            let muted = Rc::new(Cell::new(muted));
            let now = Instant::now();
            Self {
                quiet: Quiet::new(Fake(muted.clone(), playing), now),
                muted,
                now,
            }
        }

        /// `heard` gets whether the output is muted at that moment. Returns for how
        /// long the output could be heard.
        fn run(&mut self, ms: u64, heard: impl Fn(bool) -> Heard) -> u64 {
            let mut audible = 0;
            for _ in 0..ms / 20 {
                self.now += Duration::from_millis(20);
                self.quiet.tick(self.now, heard(self.muted.get()));
                audible += if self.muted.get() { 0 } else { 20 };
            }
            audible
        }
    }

    #[test]
    fn stays_muted_while_the_capture_still_hears_it() {
        let mut b = Bench::new(false);
        assert_eq!(b.run(60_000, |_| Heard::Sound), 0);
        // A quiet passage later on must not make it doubt.
        assert_eq!(b.run(60_000, |_| Heard::Silence), 0);
        assert!(b.quiet.silent());
        drop(b.quiet);
        assert!(!b.muted.get(), "the sound has to come back");
    }

    #[test]
    fn gives_up_when_the_mute_reaches_the_capture() {
        let mut b = Bench::new(false);
        b.run(5_000, |muted| if muted { Heard::Silence } else { Heard::Sound });
        assert!(b.quiet.refused());
        assert!(!b.muted.get());
        b.run(5_000, |_| Heard::Sound);
        assert!(!b.muted.get());
    }

    #[test]
    fn an_app_that_plays_silence_is_not_mistaken_for_that() {
        let mut b = Bench::new(false);
        let audible = b.run(60_000, |_| Heard::Silence);
        assert!(!b.quiet.refused());
        assert!(audible < 5_000, "unmuted for {audible} ms");
        b.run(1_000, |_| Heard::Sound);
        assert_eq!(b.run(5_000, |_| Heard::Sound), 0);
        assert!(b.quiet.silent());
    }

    #[test]
    fn nothing_playing_leaves_it_muted() {
        let mut b = Bench::new(false);
        assert_eq!(b.run(60_000, |_| Heard::Nothing), 0);
        assert!(b.quiet.silent());
    }

    /// The volume icon in the taskbar would flicker otherwise.
    #[test]
    fn a_capture_that_delivers_zeros_while_nothing_plays_leaves_it_muted() {
        let mut b = Bench::with_meter(false, Some(false));
        assert_eq!(b.run(60_000, |_| Heard::Silence), 0);
        assert!(b.quiet.silent());
    }

    #[test]
    fn a_silent_capture_of_a_playing_program_is_still_checked() {
        let mut b = Bench::with_meter(false, Some(true));
        b.run(5_000, |muted| if muted { Heard::Silence } else { Heard::Sound });
        assert!(b.quiet.refused());
    }

    #[test]
    fn a_capture_that_hears_nothing_of_what_plays_is_given_up() {
        for dead in [Heard::Nothing, Heard::Silence] {
            let mut b = Bench::with_meter(false, Some(true));
            b.run(10_000, |_| dead);
            assert!(b.quiet.deaf(), "{dead:?}");
            assert!(!b.muted.get());
        }
    }

    #[test]
    fn a_mute_that_was_already_there_stays() {
        let mut b = Bench::new(true);
        b.run(5_000, |_| Heard::Silence);
        assert!(b.quiet.silent());
        drop(b.quiet);
        assert!(b.muted.get());
    }

    #[test]
    fn unmuting_by_hand_wins() {
        let mut b = Bench::new(false);
        b.run(1_000, |_| Heard::Sound);
        b.muted.set(false);
        b.run(5_000, |_| Heard::Sound);
        assert!(!b.muted.get());
        assert!(!b.quiet.silent());
        assert!(!b.quiet.refused());
    }

    #[cfg(not(all(windows, feature = "device")))]
    #[test]
    fn an_output_without_a_mute_says_so() {
        assert!(Quiet::new(Endpoint, Instant::now()).refused());
    }
}
