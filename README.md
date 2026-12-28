# BMP — Bluetooth Multipoint

Play one device's sound through another, over your own Wi-Fi. A phone can play through
the Bluetooth headphones already paired to a Windows PC, without touching the PC's own
audio. It works the other way around too: **either app can send, and either can be the
server**, phone to phone and PC to PC included.

The first screen asks **Play or listen?** Tap Play on one device and Listen on the other.

- **Play** finds the devices that are listening, pairs with a six digit code, and sends
  what this device is playing. Nothing else leaves your network, and no account is
  involved.
- **Listen** makes the device a hub. It plays whatever paired devices send, several at
  once if you like, each with its own volume, mute, pause and track buttons.

The last device you played on stays one tap away at the bottom of that screen. Buffer,
output and connection details live on their own Settings page.

On Windows BMP is just another shared-mode WASAPI client: the Windows mixer keeps
playing everything else, and BMP never takes over the device.

### How it stays smooth

- Every packet carries the two before it, so one or two lost in a row cost nothing.
  Only longer gaps are concealed.
- The buffer grows when the Wi-Fi gets worse and shrinks again when it recovers. Small
  clock differences between devices are absorbed by playing up to 0.4 percent faster
  or slower, which is not audible.
- Captured audio goes straight from the audio thread into Rust. It never waits for the
  user interface.
- Pausing is a message, not the absence of data: the hub drops what it had queued, so
  it goes quiet at once and resumes without playing old audio.
- A lost connection comes back by itself.

This tree implements **Milestone 1 through Milestone 4** of the product and
technical specification (§12): repository layout, the Rust audio engine, the
network receiver, the Android sender, the Flutter↔Rust bridge, and both app shells.
Milestone 5 (on-hardware acceptance) needs real Windows + Android + Bluetooth
gear; see [`docs/TESTING.md`](docs/TESTING.md) for what has already been proven by
machine here and what is still a manual checklist.

---

## Repository layout

```
Cargo.toml                     Rust workspace (5 crates, no build metadata drift)
rust/
  bmp-common/                  wire protocol, constants, crypto/identity, PCM helpers
    constants.rs               ports, sizes, frame counts, codec IDs, mDNS service name
    protocol.rs                framed messages, handshake/pair/auth/stream packet types
    security.rs                HKDF session keys, AES-256-GCM, X25519, SAS, device IDs
    pcm.rs                     sample formats, peak/RMS, block types
    error.rs                   one error type across the stack
  bmp-audio-engine/            the piece that touches the sound card
    engine.rs                  render pump, output lead that adapts to underruns, resampling
    mixer.rs                   sum + per-source gain/mute + master gain + limiter
    source.rs                  one sender's playout: adaptive target, drift, hold, fades
    jitter.rs                  reorder window, holes, resync, drop policy
    loopback.rs                what this PC is playing, for a PC that sends
    process_tap.rs             the same without going through the sound driver (Windows)
    quiet.rs                   silence this PC meanwhile
    resample.rs                linear + band-limited ratio conversion to 48 kHz
    sink.rs                    CPAL/WASAPI, null/offline, and HostSink for Android
    devices.rs                 enumerate outputs, human-readable names
    generator.rs               test tones used by the CLI
    wav.rs                     16-bit and float WAV read/write
    stats.rs                   counters surfaced to the UI
  bmp-networking/              the LAN half
    transport.rs               UDP sockets, datagram framing, voice priority (DSCP EF)
    codec.rs                   Opus encode/decode, PCM-S16 fallback
    pairing.rs                 PAKE-ish handshake, consent, trust store (JSON)
    hub.rs                     the receiver: auth, per-peer state, goodbye, timeouts
    sender.rs                  one session with a hub: pairing, encoding, redundancy
    uplink.rs                  what apps run: capture queue, pausing, reconnecting
    discovery.rs               mDNS and broadcast discovery for _bmp._udp.local.
  bmp-bridge/                  flutter_rust_bridge surface — the ONLY crate Flutter links
    api.rs                     DTOs + start_hub/start_source/… (§5 API design)
    native.rs                  PCM in and out for the platform's audio threads (JNI)
    frb_generated.rs           codegen output, committed
  bmp-cli/                     devices / tone / wav / hub / source / selftest
packages/bmp_bridge/           Dart package wrapping the generated bindings
  lib/bmp_bridge.dart          public exports
  lib/src/models.dart          UI-facing value types + snapshot parsing
  lib/testing.dart             fake bridge used by widget tests
  lib/src/rust/                codegen output, committed
  flutter_rust_bridge.yaml     codegen config (rust_input: crate::api)
packages/bmp_ui/               the whole UI, shared by both apps
  lib/src/app.dart             shell: intro, home, play here / send; one device is never both
  lib/src/intro.dart           animated splash that picks up from Android 12's own
  lib/src/home_page.dart       "Play or listen?" and the last device
  lib/src/hub_page.dart        ready, pairing request, per-device controls
  lib/src/source_page.dart     choose a device, compare the numbers, sending
  lib/src/settings_page.dart   delay, output, trusted devices, connection details
  lib/src/theme.dart           flat colours (teal plays, yellow listens) and Figtree
  lib/src/art.dart             the 3D icons, coins and devices, and sound going from one device to another
  lib/src/art_atlas.g.dart     where each effect piece is in fx.webp, written by tool/art/pack.py
  lib/src/{controls,effects,motion}.dart   controls, Sakuga VFX effects, springs
apps/desktop/                  Windows shell
  windows/CMakeLists.txt       builds cargo + copies bmp_bridge.dll next to the exe
apps/mobile/                   Android shell
  lib/android.dart             Dart side of the one platform channel
  android/…/CaptureService.kt  MediaProjection + AudioPlaybackCapture
  android/…/HubService.kt      AudioTrack, media session, audio focus, locks
  android/…/Native.kt          the audio threads' direct line to Rust
```

`bmp-networking/src/discovery.rs` is a hand-rolled mDNS responder/browser (raw
multicast socket on 224.0.0.251:5353, own label compression and record encoding)
rather than a crate dependency, because the service needs to be announced *and*
browsed from the same socket with no async runtime assumptions beyond tokio.

---

## Toolchain used to build and test this tree

| Tool | Version |
|---|---|
| rustc / cargo | 1.99.1 |
| Flutter | 3.50.2 stable / Dart 3.14.2 |
| flutter_rust_bridge_codegen | 2.13.0 |
| x86_64-w64-mingw32 cross toolchain | 10-posix |

Third-party Rust: `cpal` 0.15 (WASAPI on Windows), `audiopus` (Opus), `tokio`,
`aes-gcm`, `x25519-dalek`, `hkdf`, `ringbuf`, `hound`, `mdns-resolver`-style
hand-rolled mDNS, `clap` 4.

---

## Build

### Rust engine (any OS)

```sh
cargo build --workspace
cargo test  --workspace          # 233 unit + integration tests
cargo build --release -p bmp-cli
```

Only `bmp-cli` and `bmp-bridge` are binaries/cdylibs; the three library crates are
pure and test everywhere, including containers with no sound card.

### Regenerate the bridge (only after touching `rust/bmp-bridge/src/api.rs`)

```sh
cd packages/bmp_bridge
flutter_rust_bridge_codegen generate
```

The generated Dart and Rust are committed, so a normal build never needs the
codegen binary. `rust/bmp-bridge/src/frb_generated.rs` and
`packages/bmp_bridge/lib/src/rust/frb_generated.dart` carry the same content hash
(-1411350690); if they ever disagree, the bridge refuses to load, which is the
point of the check.

### Windows desktop app

```sh
cd apps/desktop
flutter pub get
flutter build windows --release
```

`windows/CMakeLists.txt` has a `# === Rust engine ===` block that runs
`cargo build --manifest-path <repo>/rust/bmp-bridge/Cargo.toml --target-dir
<repo>/target [--release]` as an add-custom-target, makes the app depend on it, and
copies `bmp_bridge.dll` next to `bmp_desktop.exe` (and into the install tree). So
`flutter build windows` is genuinely one command; no manual cargo step, no manual
DLL placement. The block is `find_program(cargo REQUIRED)` +
`add_custom_target(bmp_bridge ALL …)` + `add_dependencies(${BINARY_NAME}
bmp_bridge)` + a POST_BUILD `copy_if_different`, plus an `install(FILES …)` entry.
Debug builds cargo debug and Profile/Release builds cargo `--release`, sharing one
`<repo>/target` directory with the CLI and the tests. The block was validated by
extracting it into a throwaway CMake project on Linux: configure resolved the paths
and `cmake --build . --target bmp_bridge` ran cargo and produced
`libbmp_bridge.{so,a,rlib}`.

### Android app

```sh
cd apps/mobile
flutter pub get
flutter build apk --release --target-platform android-arm64
```

`minSdk = 29` (Android 10) — `AudioPlaybackCapture` was added in API 29. On
Android 14+ the capture runs in a foreground service declared with
`foregroundServiceType="mediaProjection"`, started only after the user grants a
`MediaProjection` consent dialog; that is a Play-policy requirement, not a
preference. `POST_NOTIFICATIONS` is requested for that notification.

The notifications say where the sound goes. Sending asks Android 16 for a Live Update
(`POST_PROMOTED_NOTIFICATIONS`, a chip in the status bar); older versions show the
same card. Playing here fills the media session, so the lock screen and Quick
Settings player name the device that is playing. A device asking to play while the
app is out of sight gets a heads-up with its code, hidden on a locked screen, and
Allow and Don't allow buttons (Allow needs the phone unlocked). On Windows the same
request shows a Windows notification and flashes the taskbar button while BMP is not
in front, drawn by the runner with `Shell_NotifyIcon`, so no extra library ships.

A `buildBmpBridge` Gradle task hooked to `preBuild` cross-compiles the engine and
installs `libbmp_bridge.so` into `src/main/jniLibs/arm64-v8a/`, so the APK is
self-contained. This path has been executed end to end on Linux (SDK 36 + NDK
28.2.13676358): `app-release.apk` = 49.7 MB, `lib/arm64-v8a/libbmp_bridge.so`
present with the 14 `frb_*` exports, `aapt2 dump badging` and `apksigner verify`
clean. `apps/mobile/README.md` records the exact toolchain/libopus recipe and the
two Kotlin defects it exposed. The APK has **not** been installed on a phone.

### Cross-compiling the engine for Windows from Linux (CI / this container)

```sh
rustup target add x86_64-pc-windows-gnu
RUSTFLAGS="-l ssp" cargo build --release --target x86_64-pc-windows-gnu -p bmp-bridge
RUSTFLAGS="-l ssp" cargo build --release --target x86_64-pc-windows-gnu -p bmp-cli
```

`-l ssp` is required: `audiopus_sys` builds libopus with CMake, and the mingw C
runtime provides `_chk`-style fortified functions (`__memcpy_chk`,
`__stack_chk_fail`, …) that the bundled `libopus.a` references but does not define.
Without it the link fails with ~43 undefined references. `-l static=ssp` does not
work (the import library is not on the search path), so the shipped Windows folder
carries `libssp-0.dll` next to the exe. The resulting DLL is
`target/x86_64-pc-windows-gnu/release/bmp_bridge.dll` and exports exactly the 14
`frb_*` symbols the frb 2.13 Dart runtime looks up.

The `-p bmp-cli` line yields `bmp-cli.exe` (PE32+ console, 3.06 MB) — the hub,
sender, mixer and `--record` path for Windows, with no Flutter needed. Note that
`flutter build windows` itself cannot run here (Flutter requires a matching host
OS), so the GUI hub has no Linux-produced `.exe`; `bmp-cli.exe hub` is its headless
equivalent and shares the same Rust engine.

---

## Run without any UI (this is how the pipeline was verified here)

```sh
# one process, no network, no device: whole receive path in-process
./target/release/bmp-cli selftest --ms 800

# two processes, real UDP + real pairing
./target/release/bmp-cli hub --port 48099 --record hub.wav --seconds 18 &
./target/release/bmp-cli source --hub 127.0.0.1:48099 --hz 440 --ms 9000

# what BMP would do with each output device
./target/release/bmp-cli devices
```

`hub --record` is the headless substitute for a sound card: it renders through the
real engine and writes a WAV, then fails loudly if the recording is silent.
`source --no-pair` proves the hub refuses unauthenticated traffic. `--allow-all`
skips consent for load testing only.

---

## Design notes worth knowing before you edit

- **Windows audio stays Windows' problem.** BMP renders one WASAPI stream through
  the CPAL/`audiosession` path and never sets the device, never requests an
  exclusive mode, and never mixes anything that belongs to the OS. Acceptance
  criterion 5 is satisfied by construction, and criterion 1 is ordinary A2DP
  playback that Windows already does.
- **One buffer per source, and it is the jitter buffer.** There used to be a second ring
  behind it, which drained the first one as fast as it filled and left no protection
  at all. The player reads the jitter buffer directly, aims for a target derived from
  the measured arrival jitter, and corrects depth by resampling before it ever cuts.
- **Opus LowDelay has no in-band FEC.** Redundancy is ours: each datagram repeats the two
  previous frames (about 336 kbit/s on the wire for 160 kbit/s of audio).
- **Gains are applied per block in `mixer.rs`** with ramped coefficient updates, so
  the UI can drag a slider while the render callback holds no locks. Mute is a
  per-source flag that still lets stats and the metering path work.
- **Identity and consent.** Each side's long-term key is **random and persisted**,
  never derived from a name: the hub writes `bmp-hub.key` next to its trust store,
  the phone generates 32 bytes into private preferences on first launch
  (`MainActivity.deviceSecret()`). The session key is
  `HKDF-SHA256(dh_secret, salt = sha256(transcript)[..16], "bmp-session-v1")`, and
  the 6-digit SAS is `sha256(key || "bmp-sas" || transcript) mod 1e6` — bound to the
  transcript, so a man-in-the-middle cannot choose a code that matches what the user
  expects. Every datagram after that is AES-256-GCM with a per-stream nonce; auth
  failures are counted and rate-limited, and a paired device presenting a different
  key is flagged `key_changed` rather than trusted. The human compares the two codes,
  and only then is the device written to `bmp-peers.json`. Reconnecting a trusted
  device skips the prompt (criterion 7). `Identity::from_label` still exists for
  tests, and `BMP_IDENTITY_LABEL` / `--identity` opt into it explicitly.
- **`packages/bmp_bridge` is the seam.** No app code calls `DynamicLibrary`
  directly; both apps import `package:bmp_bridge/bmp_bridge.dart`. The widget
  tests inject a fake (`lib/testing.dart`) so UI behaviour is testable with no
  native library at all — that is why the Dart suites run in a container.
- **Opus is the default codec**; PCM-S16 blocks (1954 B) exceed the 1400-byte
  datagram budget and only survive as a fallback with per-block fragmentation.
  `payload_len` covers the 16-byte GCM tag; AAD is 30 bytes.
- **Flutter 3.50 deprecation noise.** This SDK patches
  `package:flutter/material.dart` as deprecated in favour of a new `material_ui`
  package. The apps deliberately stay on in-SDK Material — `material_ui` cannot
  build against the 3.47-generation SDK a contributor is most likely to have, and
  the split is too new to be a stable dependency. The deprecation is silenced with
  an explicit `// ignore_for_file: deprecated_member_use` at the top of each file
  that imports Material. Moving to `material_ui` is a one-commit change once the
  split settles.

## Known limitations

- Both devices must run protocol 2. An older app is recognised and told to update.
- The PC sender captures everything the PC plays; it cannot pick one application.
- A sending PC can silence its own speakers. BMP captures the programs instead of the
  output for that, because some sound drivers mute their loopback with the speakers.
  That needs Windows 10 2004. Where the capture goes silent all the same, BMP hears it,
  turns the speakers back on and says what to install.
- Android apps can opt out of being captured (some streaming services do). They send
  silence, and BMP cannot change that.
- A phone plays through whatever output Android has selected; BMP offers no picker there.
- No AAC/LC3/aptX: BMP carries Opus/PCM and lets Windows carry the Bluetooth
  codec, exactly as the spec's §4 non-goal list requires.
- Nothing here has produced an audible sound: this container has no `/dev/snd`, no
  WASAPI, and no Bluetooth radio. The evidence is the rendered WAVs and the
  measurements described in [`docs/TESTING.md`](docs/TESTING.md).

## Credits

The 3D art is rendered with Blender from the models in [`tool/art`](tool/art/README.md),
using outlines from Material Icons (Apache 2.0) and Bangers (OFL). The effects grew out of [Sakuga VFX](https://sakuga-vfx.vercel.app/gallery/)
by Justin Finkelman (MIT, notice in `packages/bmp_ui/THIRD_PARTY.txt`, also shown in the
app's licences). Ideas, but no code, came from Jellyfin, jellyfin-android and Fishbowl.
