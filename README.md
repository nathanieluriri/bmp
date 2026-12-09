# BMP — Bluetooth Multipoint

An Android phone plays its media audio through the Bluetooth headphones that are
already paired to the Windows PC — without touching the PC's own audio.

Media audio captured on Android is sent over the LAN to a hub app on Windows. The
hub decrypts and decodes it, mixes it into its own audio graph, and hands the mix
to the Windows output device the user selected (usually a Bluetooth A2DP endpoint).
Because BMP is just another WASAPI render client, the Windows mixer keeps playing
everything else natively; BMP never takes over the device.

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
    engine.rs                  render pump, per-source ring buffers, resampling
    mixer.rs                   sum + per-source gain/mute + master gain + limiter
    source.rs                  RemoteAudioSource: the handle the network layer feeds
    jitter.rs                  adaptive depth, PLC (fade, not clicks), drop policy
    resample.rs                linear + band-limited ratio conversion to 48 kHz
    sink.rs                    CPAL/WASAPI sink trait + a null/offline sink
    devices.rs                 enumerate outputs, human-readable names
    generator.rs               test tones used by the CLI
    wav.rs                     16-bit and float WAV read/write
    stats.rs                   counters surfaced to the UI
  bmp-networking/              the LAN half
    transport.rs               UDP sockets, datagram framing, retransmit budget
    codec.rs                   Opus encode/decode, PCM-S16 fallback
    pairing.rs                 PAKE-ish handshake, consent, trust store (JSON)
    hub.rs                     the receiver: auth, per-peer state, goodbye, timeouts
    sender.rs                  the transmitter: capture feed, queue, pacing, stats
    discovery.rs               mDNS announce / browse for _bmp._udp.local.
  bmp-bridge/                  flutter_rust_bridge surface — the ONLY crate Flutter links
    api.rs                     DTOs + start_hub/stop_hub/push_pcm/… (§5 API design)
    frb_generated.rs           codegen output, committed
  bmp-cli/                     devices / tone / wav / hub / source / selftest
packages/bmp_bridge/           Dart package wrapping the generated bindings
  lib/bmp_bridge.dart          public exports
  lib/src/models.dart          UI-facing value types + snapshot parsing
  lib/testing.dart             fake bridge used by widget tests
  lib/src/rust/                codegen output, committed
  flutter_rust_bridge.yaml     codegen config (rust_input: crate::api)
apps/desktop/                  Flutter Windows hub app (Dart UI, Rust engine)
  lib/main.dart                entry + bridge library load
  lib/hub_page.dart            device picker, consent list, mixers, live stats
  windows/CMakeLists.txt       builds cargo + copies bmp_bridge.dll next to the exe
apps/mobile/                   Flutter Android sender app
  lib/main.dart                entry
  lib/source_page.dart         scan/pair/approve/SAS/meter UI
  lib/capture.dart             Dart side of the AudioPlaybackCapture channel
  android/…/CaptureService.kt  MediaProjection + AudioPlaybackCapture, 48 kHz blocks
  android/…/MainActivity.kt    channel glue, consent result, multicast lock
```

Rust: 12 846 lines (excluding the 1 259 generated `frb_generated.rs`). Hand-written
Dart: 3 438 lines across the two apps and `packages/bmp_bridge` (3 733 more lines
are generated bindings). Kotlin: 458 lines.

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
cargo test  --workspace          # 183 unit + integration tests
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
(1578518116); if they ever disagree, the bridge refuses to load, which is the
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

### Android sender app

```sh
cd apps/mobile
flutter pub get
flutter build apk --release
```

`minSdk = 29` (Android 10) — `AudioPlaybackCapture` was added in API 29. On
Android 14+ the capture runs in a foreground service declared with
`foregroundServiceType="mediaProjection"`, started only after the user grants a
`MediaProjection` consent dialog; that is a Play-policy requirement, not a
preference. `POST_NOTIFICATIONS` is requested for that notification.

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
- **Per-source ring + adaptive jitter target**, not a fixed delay. The engine
  measures fill, moves the target by ±1 ms per block, and on a real gap rides out
  up to one full block. `jitter.rs` is unit-tested against synthetic loss,
  reordering and burst gaps, because a lost UDP datagram must never become a click.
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

- `Sender::connect` takes a numeric `host:port`; mDNS results are resolved to an
  IPv4 address before they reach it. Bare hostnames are not resolved.
- The desktop app is the only consumer of `list_devices`; the engine cannot rename
  or reconfigure the Bluetooth endpoint itself — Windows owns that.
- No AAC/LC3/aptX: BMP carries Opus/PCM and lets Windows carry the Bluetooth
  codec, exactly as the spec's §4 non-goal list requires.
- Nothing here has produced an audible sound: this container has no `/dev/snd`, no
  WASAPI, and no Bluetooth radio. The evidence is the rendered WAVs and the
  measurements described in [`docs/TESTING.md`](docs/TESTING.md).
