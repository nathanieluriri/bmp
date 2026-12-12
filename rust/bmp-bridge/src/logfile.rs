//! The app's log file, written off the audio path.
//!
//! An app loads this crate and nothing else, so this is where a logger has to
//! live. Before it there was none: the `log::` sentences the hub and the sender
//! already write had no listener in a Flutter process, and the numbers a person
//! needs when sound stops were only ever on a screen.
//!
//! Two rules hold the design together.
//!
//!  * A caller never waits and never touches a file. [`log`] builds one line,
//!    `try_send`s it, and drops it when the queue is full. One worker thread owns
//!    the handle, the flush and the rotation, so an audio thread pays for an
//!    allocation and nothing else.
//!  * Nothing secret is written. The bridge registers the strings it knows are
//!    secret - a pairing code, every time a DTO shows one - and the writer blanks
//!    those, plus any run of characters shaped like a key.
//!
//! What that does not cover, said plainly: a secret handed to the writer as
//! something it was never told about, or split across two lines, gets through. A
//! six-digit code is far too short to catch by shape without also eating the
//! counters this file exists to keep, which is why the registry is there rather
//! than a pattern for digits.
//!
//! Rotation keeps three files of a megabyte: `bmp.log`, `bmp.log.1`,
//! `bmp.log.2`.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Mutex, OnceLock};
use std::thread;

/// One file holds this much before the writer rotates it aside.
const MAX_BYTES: u64 = 1024 * 1024;
/// The live file plus this many older ones.
const KEEP: usize = 3;
/// Lines allowed to be waiting for the writer. Past it a line is dropped.
const QUEUE: usize = 512;
/// Codes come and go with sessions; this is several sessions of them.
const MAX_SECRETS: usize = 32;
/// The log is always called this, whatever folder it lands in.
const FILE: &str = "bmp.log";

struct Sink {
    /// The sending half of the queue, or `None` when this process is not writing.
    tx: Option<SyncSender<String>>,
    path: PathBuf,
}

static SINK: OnceLock<Sink> = OnceLock::new();
static SECRETS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
/// Lines the writer never got. Counted by whoever was turned away.
static DROPPED: AtomicU64 = AtomicU64::new(0);

/// The sink behind the `log` facade. It does no I/O.
struct FileLogger;

/// Installed whole rather than boxed, because `set_logger` needs no feature of
/// `log` while `set_boxed_logger` sits behind `alloc`, and this crate is built on
/// its own by the desktop app's CMake step, where nothing else switches that on.
static LOGGER: FileLogger = FileLogger;

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        // Debug is the ceiling the writer will accept. What is actually asked for
        // is the facade's own level, which [`set_verbose`] moves.
        metadata.level() <= log::Level::Debug
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let Some(sink) = SINK.get() else {
            return;
        };
        let Some(tx) = &sink.tx else {
            return;
        };
        let line = format!(
            "{} {:>5} {}: {}\n",
            stamp(),
            record.level(),
            record.target(),
            record.args()
        );
        match tx.try_send(line) {
            Ok(()) => {}
            // Full or gone: either way the caller is not the one that waits.
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn flush(&self) {}
}

/// Starts the file logger and returns where it writes. The empty string means it
/// could not start. Calling this twice is fine and answers twice the same.
pub fn init(dir: &str) -> String {
    SINK.get_or_init(|| start(dir));
    path()
}

/// Where the log is, or the empty string when there is no log.
pub fn path() -> String {
    match SINK.get() {
        Some(sink) if sink.tx.is_some() => sink.path.display().to_string(),
        _ => String::new(),
    }
}

/// Turns the pairing chatter up and down, and says whether anything was there to
/// turn. The screen's debug-log switch is this: `log::debug!` sentences about
/// hellos, candidates and refusals are already written in the hub, and at the
/// normal level the facade drops them before the writer ever sees them.
pub fn set_verbose(on: bool) -> bool {
    if SINK.get().and_then(|sink| sink.tx.as_ref()).is_none() {
        return false;
    }
    log::set_max_level(if on {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    });
    true
}

/// Copies the live file and its rotations into `dest_dir` - empty means the
/// folder the log already lives in - and returns the copy of the live one.
///
/// The writer flushes every line, so anything already handed over is on disk. A
/// line still sitting in the queue is not in the copy. That is the honest price
/// of a writer the audio path never waits for.
pub fn export(dest_dir: &str) -> Result<String, String> {
    let Some(sink) = SINK.get() else {
        return Err("logging never started, so there is no log file".to_string());
    };
    if sink.tx.is_none() {
        return Err(format!("cannot write to {}", sink.path.display()));
    }
    let mut dir = PathBuf::from(dest_dir);
    if dest_dir.is_empty() {
        dir = sink
            .path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
    }
    fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let mut copied = 0;
    let mut live = String::new();
    for index in 0..KEEP {
        let from = if index == 0 {
            sink.path.clone()
        } else {
            sibling(&sink.path, index)
        };
        if !from.is_file() {
            continue;
        }
        let name = from
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("{index}-{FILE}"));
        let to = dir.join(name);
        match fs::copy(&from, &to) {
            Ok(_) => {
                if copied == 0 {
                    live = to.display().to_string();
                }
                copied += 1;
            }
            Err(e) => {
                return Err(format!(
                    "cannot copy {} to {}: {e}",
                    from.display(),
                    to.display()
                ))
            }
        }
    }
    if copied == 0 {
        return Err(format!("{} does not exist yet", sink.path.display()));
    }
    Ok(live)
}

/// Notes a string that must never reach the file. Called with the pairing code
/// wherever a DTO puts one on screen.
pub fn register_secret(value: &str) {
    // A code is six digits and a key is far longer; anything shorter than a code
    // would blank ordinary words out of the log.
    if value.chars().count() < 6 {
        return;
    }
    let mut list = SECRETS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if list.iter().any(|held| held == value) {
        return;
    }
    if list.len() >= MAX_SECRETS {
        list.remove(0);
    }
    list.push(value.to_string());
}

/// Opens the file, starts the writer, and takes the `log` facade. A step that
/// fails leaves this process without a file rather than without an app.
fn start(dir: &str) -> Sink {
    let path = file_for(dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let file = match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(file) => file,
        Err(e) => {
            warn(&format!("cannot open {}: {e}", path.display()));
            return Sink { tx: None, path };
        }
    };
    let (tx, rx) = sync_channel::<String>(QUEUE);
    let named = path.clone();
    let spawned = thread::Builder::new()
        .name("bmp-logfile".to_string())
        // The thread owns the handle: nothing outside it opens the file.
        .spawn(move || drain(rx, file, named));
    if let Err(e) = spawned {
        warn(&format!("cannot start the log thread: {e}"));
        return Sink { tx: None, path };
    }
    if log::set_logger(&LOGGER).is_err() {
        // Something else got here first - a CLI that installed its own logger in
        // the same process. Its sink is not ours to displace.
        warn(&format!("a logger was already installed, {} stays empty", path.display()));
        return Sink { tx: None, path };
    }
    log::set_max_level(log::LevelFilter::Info);
    Sink {
        tx: Some(tx),
        path,
    }
}

/// An empty `dir` is the first folder this process is allowed to write in, which
/// is not the same folder on a phone as on a PC.
fn file_for(dir: &str) -> PathBuf {
    let named = |base: PathBuf| {
        let mut path = base;
        path.push(FILE);
        path
    };
    if !dir.is_empty() {
        return named(PathBuf::from(dir));
    }
    for base in default_dirs() {
        if fs::create_dir_all(&base).is_ok() {
            return named(base);
        }
    }
    named(std::env::temp_dir())
}

/// Folders worth writing into when nobody named one, in order of preference.
///
/// Android gives an app process no usable `TMPDIR`, so the package's own cache
/// folder is taken from `/proc/self/cmdline`. The app owns that directory, so it
/// is the one place a phone is sure to be allowed to keep a log.
fn default_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(pkg) = package_name() {
        for root in ["/data/user/0", "/data/data"] {
            out.push(Path::new(root).join(pkg.as_str()).join("cache"));
        }
    }
    out.push(std::env::temp_dir());
    out
}

/// The Android package this process belongs to, which is also argv[0] there. A
/// desktop process names its binary in the same file, and a binary name with a
/// slash in it is not a folder anybody should be making.
fn package_name() -> Option<String> {
    let raw = fs::read("/proc/self/cmdline").ok()?;
    let end = raw.iter().position(|byte| *byte == 0).unwrap_or(raw.len());
    let name = String::from_utf8_lossy(&raw[..end]).trim().to_string();
    let looks_like_package =
        name.contains('.') && !name.contains('/') && !name.contains(' ');
    looks_like_package.then_some(name)
}

/// The writer, on its own thread.
fn drain(rx: Receiver<String>, mut file: File, path: PathBuf) {
    let mut written = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut told = 0;
    for line in rx.iter() {
        let mut text = redact(&line);
        let lost = DROPPED.load(Ordering::Relaxed);
        if lost != told {
            told = lost;
            text = format!(
                "{text}{} {:>5} bmp_bridge::logfile: {lost} lines were dropped, the queue was full\n",
                stamp(),
                log::Level::Warn,
            );
        }
        let bytes = text.as_bytes();
        if written + bytes.len() as u64 > MAX_BYTES {
            if !rotate(&path) {
                continue;
            }
            match OpenOptions::new().create(true).append(true).open(&path) {
                Ok(next) => {
                    file = next;
                    written = 0;
                }
                Err(e) => {
                    warn(&format!("cannot reopen {}: {e}", path.display()));
                    continue;
                }
            }
        }
        if file.write_all(bytes).is_err() {
            continue;
        }
        // Every line lands, because the point of the file is the state of a
        // process that may not get another chance to say anything.
        let _ = file.flush();
        written += bytes.len() as u64;
    }
}

/// `bmp.log` becomes `bmp.log.1`, that becomes `bmp.log.2`, and the copy that
/// would be third falls off the end.
fn rotate(path: &Path) -> bool {
    let _ = fs::remove_file(sibling(path, KEEP - 1));
    for index in (1..KEEP - 1).rev() {
        let _ = fs::rename(sibling(path, index), sibling(path, index + 1));
    }
    match fs::rename(path, sibling(path, 1)) {
        Ok(()) => true,
        Err(e) => {
            warn(&format!("cannot rotate {}: {e}", path.display()));
            false
        }
    }
}

fn sibling(path: &Path, index: usize) -> PathBuf {
    PathBuf::from(format!("{}.{}", path.display(), index))
}

/// Blanks what the bridge registered, then anything shaped like a key.
fn redact(line: &str) -> String {
    let mut out = line.to_string();
    let list = SECRETS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for held in list.iter() {
        if out.contains(held.as_str()) {
            out = out.replace(held.as_str(), "[redacted]");
        }
    }
    drop(list);
    scrub_runs(&out)
}

/// Replaces a long unbroken run of key-shaped characters: 24 hex is a fingerprint
/// or a key prefix, 40 mixed characters carrying `+`, `/` or `=` is base64. A
/// counter is neither.
fn scrub_runs(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    // Where the text that has been copied out so far stopped. Copying by byte
    // would tear a multi-byte character apart, so whole slices go instead.
    let mut plain = 0;
    while i < bytes.len() {
        if !is_run(bytes[i]) {
            i += 1;
            continue;
        }
        let start = i;
        let mut hexish = true;
        while i < bytes.len() && is_run(bytes[i]) {
            hexish &= bytes[i].is_ascii_hexdigit();
            i += 1;
        }
        out.push_str(&line[plain..start]);
        plain = i;
        let run = &line[start..i];
        let long = run.chars().count();
        let is_base64 = run.contains('+') || run.contains('/') || run.contains('=');
        if (hexish && long >= 24) || (is_base64 && long >= 40) {
            out.push_str("[redacted]");
        } else {
            out.push_str(run);
        }
    }
    out.push_str(&line[plain..]);
    out
}

fn is_run(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/' || byte == b'='
}

/// UTC to the millisecond. Days are counted from 1970 by the civil-from-days
/// arithmetic, because no dependency is worth carrying for a timestamp.
fn stamp() -> String {
    let Ok(since) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
        return "1970-01-01T00:00:00.000Z".to_string();
    };
    let secs = since.as_secs();
    let time_of_day = secs % 86_400;
    // Counted from 0000-03-01 rather than from 1970, which is what makes the floor
    // divisions below line up with a leap year that has no February in it.
    let days = (secs / 86_400) as i64 + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096)
        / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = era * 400 + year_of_era + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        time_of_day / 3600,
        (time_of_day % 3600) / 60,
        time_of_day % 60,
        since.subsec_millis(),
    )
}

/// A logger that cannot report its own failure is not worth trusting, and stderr
/// is where a process that has no file yet can still say so.
fn warn(what: &str) {
    let _ = writeln!(std::io::stderr(), "bmp: {what}");
}
