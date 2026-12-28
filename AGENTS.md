# AGENTS.md — standing brief for anyone (human or agent) working on BMP

This file is the operating manual for this repository. It exists so that a new
contributor — or a fresh agent session — does not have to rediscover constraints
that were already learned the hard way. Read it before you touch code.

---

## 1. What BMP is

BMP plays one device's audio through another over Wi-Fi (UDP, AES-256-GCM, Opus).
Either app can be either side: the **hub** receives and plays, the **source** captures
and sends. The usual pair is an Android phone sending (`AudioPlaybackCapture`) to a
Windows PC that plays it through Bluetooth headphones while Windows' own audio keeps
playing. On Windows BMP is one shared-mode WASAPI render client; it never takes the
device over. One device is never both sides at once: that would feed back.

Spec: `BMP_Product_and_Technical_Specification_v0.1.docx` (§13 = the 8 acceptance
criteria). `docs/TESTING.md` records what has actually been proven and what still
needs hardware. `README.md` has the architecture and build recipes.

---

## 2. Non-negotiable invariants

1. **WASAPI shared mode, always.** BMP must never set the system default device,
   never request exclusive mode, and never mix anything belonging to the OS.
   Acceptance criterion 5 holds by construction — do not "improve" it away.
2. **Never weaken a check to make something green.** `hub --record` failing on a
   silent recording is a feature. Tests, silence detection and the bridge content
   hash are all load-bearing.
3. **`Cargo.lock` is committed on purpose.** Do not delete it, do not run
   `cargo update`. CI builds with `--locked`.
4. **The flutter_rust_bridge pair must stay in sync.**
   `rust/bmp-bridge/src/frb_generated.rs` and
   `packages/bmp_bridge/lib/src/rust/frb_generated.dart` carry the same content
   hash (`-1411350690`). If they disagree the bridge refuses to load: that is the
   point of the check. Codegen is only needed after editing
   `rust/bmp-bridge/src/api.rs`.
5. **Do not "modernise" the Material import.** Flutter 3.50 deprecates
   `package:flutter/material.dart` in favour of `material_ui`; the apps stay on
   in-SDK Material with `// ignore_for_file: deprecated_member_use`.
6. **Identity is a random persisted key, never a label.** `bmp-hub.key` (hub) and
   the phone's private-preferences secret are the real private identities; a PC that
   sends keeps `bmp-source.key`.
   `Identity::from_label` exists for tests only and must warn when used.
7. **Android builds must pass `--target-platform android-arm64`.** A plain
   `flutter build apk` emits a universal APK with armeabi-v7a/x86_64 Flutter code
   and no `libbmp_bridge.so` for those ABIs: the app installs and then shows a
   startup error. `ndk.abiFilters` and `splits.abi` were tried and are ignored on
   Flutter 3.50 / AGP 9.3 — do not retry them.
8. **libopus must be cross-built for the Android target and handed to the crate**
   (`OPUS_NO_PKG=1 OPUS_STATIC=1 LIBOPUS_LIB_DIR=<prefix>/lib`). `audiopus_sys`'s
   bundled CMake build silently produces host objects and the link then dies with
   `libopus.a(decode_indices.c.o) is incompatible with aarch64linux`.
9. **Audio never crosses Dart.** On Android, Kotlin's audio threads call
   `bmp-bridge/src/native.rs` directly through `Native.kt`; on Windows, Rust owns both
   devices. Putting PCM back on a platform channel brings the stutter back.
10. **Every way of ending a capture must reach `CaptureService.onDestroy`.** That is
    where `MediaProjection.stop()` happens, and until it does Android keeps showing
    the phone as being recorded.
11. **The AES-GCM nonce is direction + kind + sequence.** Any new sealed message needs
    its own `MsgKind`, or its own counter, so that no nonce is used twice.
12. **Wire changes bump `PROTOCOL_VERSION`** (now 2). A hub answers an older peer with
    a rejection in the peer's own version, so it can say "update" instead of hanging.

---

## 3. Where things are built

The machine this repo was handed over on has **no Rust toolchain, no Visual
Studio, and a Flutter (3.44.2 / Dart 3.12.2) older than the `sdk: ^3.14.2` the
packages require**, and there is no disk budget to install toolchains.
**All builds and all gates run in GitHub Actions.**

| Workflow | Runner | What it does | Artifact |
|---|---|---|---|
| `.github/workflows/gates.yml` | ubuntu | `cargo test --workspace`, `cargo build --release -p bmp-cli`, `flutter test` ×4, `flutter analyze` | — |
| `.github/workflows/windows.yml` | windows | `bmp-cli.exe` (MSVC) and `flutter build windows --release` for the hub GUI | `bmp-cli-windows`, `bmp-desktop-windows` |
| `.github/workflows/android.yml` | ubuntu | cross-builds libopus + `bmp-bridge` for arm64-v8a, then `flutter build apk --release --target-platform android-arm64` | `bmp-android-apk` |

Push to `main` runs everything. Otherwise:

```sh
gh workflow run gates.yml
gh run list --limit 5
gh run download <run-id> -n bmp-android-apk
```

Flutter is pinned to **3.50.2 stable (Dart 3.14.2)** — the version the tree was
verified against and the oldest that satisfies `sdk: ^3.14.2`.

---

## 4. The gates and the numbers they are expected to produce

```sh
cargo test --workspace                 # 230 passed / 0 failed
                                       # bmp-common 26+33, bmp-audio-engine 79+25,
                                       # bmp-networking 36+19+10, bmp-bridge 1, bmp-cli 1
cargo build --release -p bmp-cli       # warning-free
(cd packages/bmp_bridge && flutter test)   # 50
(cd packages/bmp_ui     && flutter test)   # 64
(cd apps/desktop        && flutter test)   # 5
(cd apps/mobile         && flutter test)   # 6
flutter analyze --no-pub apps/desktop apps/mobile packages/bmp_bridge packages/bmp_ui   # No issues found
```

Gotchas that are already paid for:

- `flutter test` at the workspace ROOT fails with "No pubspec.yaml file found".
  Run it from each package/app directory. `flutter analyze` does take paths.
- A debug bridge is 8–30 % slower through the pump than release. Always test and
  ship release.
- `bmp-cli selftest --ms 800` is the cheapest proof a binary runs at all:
  pairing, AES-256-GCM, Opus, jitter buffer, decode, mix, gain — no network, no
  sound device. Expected last line: `ALL CHECKS PASSED`.
- `e2e/run-ab.ps1` checks a **built exe** (not the source tree) for AC 7: it seeds
  `bmp-peers.json` with one approval, restarts the hub and reconnects without asking.
  Run it on any exe you are about to hand to a tester — the version string does not
  distinguish builds, so this is the only way to catch a stale artifact. Pass
  `-Exe <path>`; output lands in `e2e/work-*/`.

---

## 5. Acceptance criteria and the evidence rule

- **Audibility is the only evidence that counts for AC1 / AC4 / AC5.** A headless
  agent cannot close them: write `NOT TESTED` and say why. Do not infer a pass
  from a green test, a non-silent WAV, or code that "looks right".
- Everything else needs a measurement or a log line from a real run on real
  hardware. "The code looks right" is not a pass.
- `bmp-cli hub --record <file>.wav --seconds N` is the headless fallback: it
  writes the exact PCM the mixer produced and exits non-zero on silence.
  Non-silent WAV + no sound = Windows/device problem. Silent WAV = streaming or
  pairing problem. Keep the file — it is the evidence to attach to a bug report.
- The AC table lives in `docs/TESTING.md` §B; findings go in §C. Update both
  whenever you close or fail something.

---

## 6. Commit rules

- One commit per finding. The message says WHAT FAILED and WHY, not just "fix".
- Never modify git config. Never force-push. Never amend or rebase commits that
  already exist — add new ones.
- If something is broken in a way you cannot fix in the session, leave a failing
  test or a `// TODO(hardware)` marker rather than a silent workaround.

---

## 7. Repo map

```
Cargo.toml / Cargo.lock     Rust workspace (5 crates)
rust/bmp-common/            wire protocol, pairing handshake, identity, AES-256-GCM, HKDF/SAS
rust/bmp-audio-engine/      jitter buffer, mixer, per-peer gain/mute/hold, cpal (WASAPI) sink,
                            loopback capture, HostSink for Android's AudioTrack
rust/bmp-networking/        UDP transport, hub, sender, uplink (reconnecting sender), mDNS and
                            broadcast discovery
rust/bmp-cli/               main.rs: hub | source | tone | wav | devices | selftest
rust/bmp-bridge/            flutter_rust_bridge surface (api.rs + frb_generated.rs), native.rs = JNI
packages/bmp_bridge/        Dart package: generated bindings + hub/source controllers
packages/bmp_ui/            the whole UI: home, sending, playing, settings, controls, art, effects (Sakuga VFX timing, MIT)
tool/art/                   Blender models of every icon and effect piece; the renders are committed
apps/desktop/               Windows shell around bmp_ui
apps/mobile/                Android shell around bmp_ui + Kotlin CaptureService and HubService
docs/TESTING.md             §A proven in the sandbox, §B the 8 AC, §C findings
```

Constants worth knowing: `DEFAULT_PORT=48090`, 10 ms packets
(`FRAMES_PER_PACKET=480` @ 48 kHz), `DEFAULT_BUFFER_MS=80`, `MAX_BUFFER_MS=500`,
`SOURCE_STALE_MS=1500`, `MAX_PACKET_BYTES=1400`, `AUDIO_HEADER_BYTES=34`,
`bmp_common::VERSION="0.1.0"`. Session key =
`HKDF-SHA256(dh, salt=sha256(transcript)[..16], "bmp-session-v1")`; the 6-digit SAS
is `sha256(key||"bmp-sas"||transcript) mod 1e6`.

---

## 8. Hardware test runbook (a human with the gear)

1. Pair the Bluetooth headphones in Windows Settings, then set them as the default
   output. `bmp-cli.exe devices` must list them.
2. Install the APK from the `bmp-android-apk` artifact onto the phone
   (`adb install -r app-release.apk`). Phone and PC on the same Wi-Fi.
3. On the PC run `bmp-cli.exe hub` (or the desktop app). First run: allow UDP
   48090 and 5353 through Windows Firewall.
4. On the phone tap **Play**, tap the PC in the list and
   accept Android's capture dialog. Compare the 6-digit code on both screens and press **Allow** on the PC (in
   the hub console type `a 1`; `l` list, `d 1` deny, `q` quit).
5. Play music. The meters on both screens must move and the hub's counters climb.
   Then, each on its own: pause in the player, **Pause** in BMP on the phone, and the
   pause button on the PC. Each must go silent at once and resume without a burst of
   old audio.
   Press **Stop** on the phone: the screen-capture icon in the status bar must
   disappear. Repeat with the notification's Stop, the system's own Stop, swiping the
   app away, and Disconnect on the PC (up to 5 s).
6. Play a YouTube video on the PC at the same time — both must be audible and
   neither may stutter. Then turn the phone's Wi-Fi off for 10 s and back on: the
   hub drops the source and re-accepts it **without** a new consent prompt.
7. Swap roles: **Listen** on the phone, **Play** on the PC. Play something on the PC,
   lock the phone, swipe the app away: it must keep playing until Stop in the
   notification. Unplug the phone's headphones: it must pause.
   While it plays, the lock screen player must name the PC. With the app in the
   background, connect a new device: a heads-up must ask to let it play, with its code,
   and its Allow must let the device in (after unlocking, on Android 12 and later).
   With the PC hub minimised, a new phone must raise a Windows notification and flash
   the taskbar button; clicking it must bring the request forward.
   Then tap **Mute here** on the PC: its speakers must go silent while the phone keeps
   playing, and come back after Stop and after closing the window. If the PC says it
   cannot go quiet, note the sound card and the Windows version. The `Silence this PC`
   job of the windows workflow checks the same on a virtual sound card, on demand.
   On Android 16, sending must show a "Sharing" chip in the status bar.
8. If nothing is audible, run `bmp-cli.exe hub --record %TEMP%\hub.wav --seconds 20`
   and keep the file.

---

## 9. Reporting back

1. Gate results on this machine/CI versus the expected numbers.
2. `selftest` output.
3. Each acceptance criterion with its evidence, or `NOT TESTED` and why.
4. One sentence a human wants first: does phone audio actually come out of the
   headphones while the PC keeps playing its own audio — yes / no / not tested.
5. Every bug found, with the exact error text and the `file:line` changed.
6. `git log --oneline` of your commits.
