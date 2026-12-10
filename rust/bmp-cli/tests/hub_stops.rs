//! `bmp-cli hub --seconds N` must stop by itself, even with an operator-shaped stdin.
//!
//! Regression test for the hub that would not exit: `control_loop` was a tokio
//! blocking task parked in `stdin.lines()`, and dropping the runtime waits for
//! blocking tasks, so a hub started in a console window printed its summary and then
//! lived forever. Measured side by side with `--seconds 3`: stdin held open, still
//! running 9 s later; stdin at EOF, gone in 3 s. Because it kept its UDP socket, the
//! next `run-phone.ps1` failed with `os error 10048` and its window closed at once --
//! which is what made the live test look like it had never started.
//!
//! Every scripted run passed before the fix because CI always redirects stdin, and a
//! redirect ends in EOF, which is the one thing that lets `control_loop` return.

use std::net::UdpSocket;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// An ephemeral port, released immediately. A race with another process is possible in
/// principle and would show up as the hub failing to bind, not as a false pass.
fn spare_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0")
        .expect("bind an ephemeral UDP port")
        .local_addr()
        .expect("read it back")
        .port()
}

#[test]
fn hub_exits_at_its_deadline_when_nobody_types_anything() {
    let dir = std::env::temp_dir().join(format!("bmp-hub-stops-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp store directory");
    let record = dir.join("hub.wav");

    // --record keeps the whole thing hermetic: the diagnostic path builds an offline
    // engine with a memory sink, so no output device is opened. A headless runner has
    // none, and this test is about the process exiting, not about audio. With no source
    // the recording is silent, so the hub is expected to leave with an error code; the
    // assertion below is only that it leaves.
    let port = spare_port().to_string();
    let store = dir.join("peers.json");
    let mut child = Command::new(env!("CARGO_BIN_EXE_bmp-cli"))
        .arg("hub")
        .arg("--port")
        .arg(&port)
        .arg("--store")
        .arg(&store)
        .arg("--seconds")
        .arg("2")
        .arg("--stats-ms")
        .arg("0")
        .arg("--no-announce")
        .arg("--record")
        .arg(&record)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn bmp-cli hub");

    // Held open, never written to: an interactive console gives neither EOF nor input,
    // and that is the case that hung. Dropping this immediately would only re-test the
    // EOF path, which already worked.
    let _stdin = child.stdin.take().expect("piped stdin");

    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        match child.try_wait().expect("wait on the hub") {
            Some(status) => break status,
            None if Instant::now() < deadline => sleep(Duration::from_millis(100)),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                drop(_stdin);
                let _ = std::fs::remove_dir_all(&dir);
                panic!(
                    "the hub was still alive 30 s after --seconds 2: something it spawned \
                     blocks on stdin and keeps the process (and its UDP port) running"
                );
            }
        }
    };

    drop(_stdin);
    let _ = std::fs::remove_dir_all(&dir);
    println!("hub finished after its deadline with {status:?}");
}
