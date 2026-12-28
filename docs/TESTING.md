# BMP testing guide and what has actually been proven

Two audiences:

- **§A** is the record of what was machine-verified in a headless Linux container
  (rustc 1.99.1, Flutter 3.50.2 / Dart 3.14.2, no `/dev/snd`, no Bluetooth radio,
  no Windows). Each claim names the command and the observed numbers.
- **§B** is the checklist that can only be run on real hardware. It maps to the
  eight acceptance criteria in spec §13 one by one.

---

## A. How to run the suites

### 1. Rust

```sh
cargo test --workspace                 # 234 tests
cargo build --release -p bmp-cli       # must be warning-free
```

Result on the current tree:

```
bmp-audio-engine     83 passed (unit) + 25 passed (integration)
bmp-common           26 passed (unit) + 33 passed (integration)
bmp-networking       36 passed (unit) + 19 (stream) + 10 (uplink)
bmp-bridge            1 passed (hub and source through the app-facing API)
bmp-cli               1 passed (hub_stops)
                     234 passed; 0 failed
```

`bmp-networking/tests/uplink.rs` is where the rebuilt link is proven: through a relay
that drops datagrams it covers lost handshake messages, single and double loss repaired
from redundancy, a longer burst concealed, pause, silence, hold plus media key, a hub
restart, a kick, and a hub that is not the one it claims to be.

Coverage worth reading before you trust any of this — real test names:

- `bmp-common`: crypto, protocol and identity:
  `both_peers_derive_the_same_session` (both message-crossing orders),
  `man_in_the_middle_changes_the_sas`,
  `sas_is_six_digits_and_peers_show_the_same_number`,
  `tampered_ciphertext_fails_authentication`,
  `replay_of_an_old_packet_still_decrypts_but_seq_exposes_it`,
  `nonce_is_unique_per_sequence_under_the_same_key`,
  `a_third_party_key_cannot_open_the_stream`,
  `wrong_session_id_is_rejected_before_decryption`,
  `handshake_refuses_a_peer_claiming_our_role`,
  `known_peer_with_a_replaced_key_is_flagged`,
  `identity_persists_and_reloads_with_the_same_public_key`,
  `header_roundtrips` / `detects_single_bit_header_corruption`,
  `apply_gain_sanitises_nan_and_scales`.
- `bmp-audio-engine`: graph, mixer, jitter, sinks:
  `each_source_has_its_own_volume_and_mute`,
  `mute_keeps_the_endpoint_alive_so_windows_audio_still_plays` (acceptance
  criterion 5 as a unit test), `master_gain_applies_after_mixing`,
  `normalize_prevents_overload_for_two_full_scale_sources`,
  `softclip_never_exceeds_full_scale`,
  `nan_from_a_corrupt_source_cannot_reach_the_device`, `two_sources_sum`,
  `removing_a_source_silences_it_without_stopping_the_output`,
  `a_device_at_another_rate_is_resampled_and_reported`,
  `upsampling_doubles_length` / `downsampling_halves_length`,
  `plays_in_sequence_order_regardless_of_arrival`,
  `holes_are_concealed_instead_of_stalling`, `late_packets_are_dropped`,
  `duplicates_are_dropped_not_replayed`,
  `a_burst_that_stops_is_played_out_completely`, `starts_only_after_prefill`,
  `file_sink_counts_underruns_and_pads_with_silence`,
  `file_sink_writes_a_readable_wav_on_finish`,
  `sine_is_continuous_across_block_boundaries`,
  `enumeration_never_panics_without_hardware`,
  `device_sink_fails_gracefully_without_a_backend`,
  `audio_fed_into_the_engine_reaches_the_sink_unchanged`.
- `bmp-networking`: pairing, consent, transport, discovery, codecs:
  `a_phone_pairs_and_goes_live_without_any_ui_input`,
  `a_required_approval_blocks_the_stream_until_somebody_presses_allow`,
  `denying_a_pairing_ends_it_and_leaves_the_hub_clean`,
  `a_known_device_with_a_new_identity_key_is_refused`,
  `a_source_reported_as_trusted_survives_a_hub_restart`,
  `goodbye_releases_the_slot_and_reconnect_resumes_it`,
  `a_live_reconnect_reuses_the_slot_and_flushes_stale_audio`,
  `a_silent_source_is_timed_out_and_can_come_back`,
  `a_second_source_is_refused_when_the_hub_is_full`,
  `encoded_audio_crosses_the_wire_and_reaches_the_engine`,
  `every_audio_datagram_on_the_wire_is_sealed`,
  `unauthenticated_audio_is_dropped_and_stays_silent`,
  `selection_prefers_opus_and_falls_back_to_pcm`,
  `pcm_fallback_also_reaches_the_engine`,
  `opus_decodes_a_missing_packet_as_concealment`,
  `opus_round_trips_and_stays_under_the_mtu_target`,
  `pcm16_is_lossless_within_one_lsb`,
  `a_truncated_message_is_an_error_not_a_panic`,
  `an_announce_carries_the_service_instance_address_and_port`.

### 2. Dart / Flutter

```sh
export PATH="$PATH:/opt/flutter/bin"                       # wherever Flutter lives

# `flutter test` needs the project's own directory as cwd (it refuses to run from a
# workspace root: "No pubspec.yaml file found"). `flutter analyze` does take paths.
(cd packages/bmp_bridge && flutter test)   #   50 passed
(cd packages/bmp_ui     && flutter test)   #   64 passed
(cd apps/desktop        && flutter test)   #    5 passed
(cd apps/mobile         && flutter test)   #    6 passed
flutter analyze --no-pub apps/desktop apps/mobile packages/bmp_bridge packages/bmp_ui   # No issues found!
```

125 Dart tests, all runnable with **no native library present**: they inject the fake
bridge from `packages/bmp_bridge/lib/testing.dart`.

- `packages/bmp_bridge` (50): controllers, formatting, status words, and which network
  address is shown to people.
- `packages/bmp_ui` (64): the home, sending, playing and settings screens and the shell
  around them, including that a device is never both sides at once, that the capture
  ends whenever the sending ends, that the last device is one tap away, that the intro
  plays once and a tap cuts it short, that an effect hits before
  its button acts, and that reduced motion plays no effects.
- `apps/mobile` (6): the platform channel contract with Kotlin.
- `apps/desktop` (4): the app mounts, and the window channel's title and notifications.

The tests for `decodePcm16`, `peakOf` and `pushPcm` went away with that code: PCM no
longer passes through Dart.

Two gotchas worth knowing before adding widget tests here: never call
`pumpAndSettle` (the poll timers make it hang — use 4–6 `pump(10 ms)` steps), and a
mock stream handler's `onListen` callback must be a **block** that returns void;
returning the sink breaks the reply codec.

### 3. End-to-end pipeline, in-process (`selftest`)

```sh
./target/release/bmp-cli selftest --ms 800
```

```
BMP 0.1.0 self-test, 800 ms of audio per path
  codecs: opus, pcm-s16, aes-256-gcm
  PASS Opus: 680 datagrams, 680 received, 332160 output frames, peak 0.543, 0.0 ms latency
  PASS PcmS16: 720 datagrams, 720 received, 351360 output frames, peak 0.500, 0.0 ms latency
  PASS offline render: 800 ms of WAV to bmp-selftest-tone.wav, 35040 frames, peak 0.500
ALL CHECKS PASSED
```

This is the entire receive path — socket, decrypt, jitter queue, decode, resample,
mix, gain, meter — minus the sound card, with zero packet loss between two in-process
endpoints.

### 4. End-to-end pipeline, two real processes over UDP (the important one)

Pairing consent is driven for real: the hub is fed `a 1` on stdin ~4 s after start,
exactly as the UI's "Allow" button would.

```sh
mkfifo cmd && ( (sleep 4; echo "a 1"; sleep 20) > cmd & )
bmp-cli hub --port 48099 --record hub.wav --seconds 18 --stats-ms 2000 < cmd &
bmp-cli source --hub 127.0.0.1:48099 --hz 440 --ms 9000
```

Observed hub log:

```
  identity: created at /tmp/rectest/bmp-hub.key
  fingerprint  : 7723-0C5D-9532-32E1
  peers 1 (1 streaming)  awaiting approval 0  rx 904 pkts / 150 KB  auth-fail 0
    rectest source  db0ed0fb3da2fe3b  opus  802 pk  97145 B  384960 frames in  last rx 2 ms
[INFO bmp_networking::hub] bmp hub: source said goodbye
--- hub stopped ---
  peers 0  packets 904  bytes 150 KB  auth failures 0  rejected 0
  recorded 18000 ms to hub.wav (peak 0.419)
```

Observed source output:

```
  live: opus codec, 188 byte datagrams, stream 2007988251
  sent 900 blocks in 9.00 s  (150 KB, 137 kbit/s, 66.3 us per block encode)
  said goodbye
```

Then `hub.wav` was parsed and analysed with a standalone script
(48 kHz / stereo / f32, 864 000 frames, exactly 18.000 s):

| Measurement | Result | Meaning |
|---|---|---|
| Non-silent 10 ms windows in the active region | **893 of 893** | the source sent 900 blocks and the rendered audio is contiguous |
| Silent gaps **inside** the active region | **0** (longest 0 ms) | no underrun, no dropout, no pacing hiccup |
| Active region | 4.09 s → 13.02 s | starts ~0 s after approval, stops at "goodbye" |
| Window peak level | mean 0.405, min 0.393, max 0.419 | flat; no fades or clipped bursts |
| Global peak | 0.419 | ≈ −7.5 dBFS, matches a 0.4-amplitude sine |
| Dominant frequency (4 s DFT scan, 0.05 Hz refine) | **440.00 Hz** | the received tone *is* the transmitted tone |
| Energy at 220 Hz / 880 Hz | 5.8 / 1.4 vs 13 112 at 440 Hz | no sub-harmonic or aliasing products |

The silent-10 ms-window metric is what the record-pacing fix in `hub_async`
(`rust/bmp-cli/src/main.rs`, 10 ms render steps) buys: before it, recording rendered
in large chunks and the WAV had gaps that looked like dropouts. `hub --record` also
prints `FAIL: the recording is silent` and exits non-zero if nothing reached the
engine — confirmed by running the same command **without** approving the peer:

```
  peers 0 (0 streaming)  awaiting approval 1  rx 2 pkts / 0 KB  auth-fail 0
[INFO bmp_networking::hub] bmp hub: a source timed out; releasing its slot
  recorded 8000 ms to n.wav (peak 0.000)
  FAIL: the recording is silent — no audio reached the engine.
error: wire protocol error: recorded silence
```

and `auth-fail 0 / rejected 0` in that run's stats, with the pending request timing
out on its own (`a source timed out; releasing its slot`). So consent is genuinely
enforced, not merely displayed.

### 5. Windows binary, cross-compiled

```sh
cargo check --target x86_64-pc-windows-gnu -p bmp-bridge        # Finished, 0 warnings
RUSTFLAGS="-l ssp" cargo build --release --target x86_64-pc-windows-gnu -p bmp-bridge
```

→ `target/x86_64-pc-windows-gnu/release/bmp_bridge.dll`, PE32+ executable
(console) x86-64, 5 783 665 bytes, exporting exactly these 14 symbols:

```
frb_init_frb_dart_api_dl
frb_get_rust_content_hash
frb_pde_ffi_dispatcher_primary
frb_pde_ffi_dispatcher_sync
frb_free_wire_sync_rust2dart_dco
frb_free_wire_sync_rust2dart_sse
frb_rust_vec_u8_new
frb_rust_vec_u8_free
frb_rust_vec_u8_resize
frb_dart_opaque_dart2rust_encode
frb_dart_opaque_rust2dart_decode
frb_dart_fn_deliver_output
frb_create_shutdown_callback
frb_dart_opaque_drop_thread_box_persistent_handle
```

and matching content hash 1578518116 against
`packages/bmp_bridge/lib/src/rust/frb_generated.dart`.

`-l ssp` is not optional for a mingw cross-build (see README); MSVC on a real Windows
box does not need it.

### 6. Build wiring

| What | State |
|---|---|
| `apps/desktop/windows/CMakeLists.txt` Rust block | **configure and build executed** by extracting the block into a throwaway CMake project on Linux: configure resolved `BMP_REPO_ROOT`/manifest/target-dir, printed `cd /data/bmp && cargo build --manifest-path /data/bmp/rust/bmp-bridge/Cargo.toml --target-dir /data/bmp/target`, and `cmake --build build --target bmp_bridge` produced `libbmp_bridge.{so,a,rlib}`. Only the `.dll` naming and the POST_BUILD copy into the bundle are Windows-only and untested. |
| `flutter build windows` | **not possible here** — Flutter can only build a Windows app on Windows. The Rust half was cross-built instead: `bmp-cli.exe` (PE32+, 3 059 385 bytes) and `bmp_bridge.dll`, both from the `x86_64-pc-windows-gnu` target. |
| Windows `bmp-cli.exe` | Built and inspected, **never executed** (no Windows box here): PE32+ console, 3 059 385 bytes. Its import table pulls `libssp-0.dll` (from `-l ssp`, the mingw gcc runtime), so the shipped zip carries that DLL — 291 961 bytes — next to the exe; every other import is a system DLL (advapi32, bcrypt, kernel32, msvcrt, ntdll, ole32, oleaut32, ws2_32, api-ms-win-core-synch-l1-2-0). Run `bmp-cli.exe selftest --ms 1000` first: it exercises the whole receive path with no network or device and is the safest proof the binary starts. |
| `apps/mobile/android/app/build.gradle.kts` `buildBmpBridge` task | **executed and corrected.** First version failed script compilation (`project.exec` is not resolvable inside a plain `tasks.register` in Gradle 9.5 / AGP 9.3) and used a wrong repo-root depth (`../../..` → `apps/`, must be `../../../..`). Now uses `ProcessBuilder` and plain `cargo build --target aarch64-linux-android` instead of cargo-ndk, and the run is visible in the log: `bmp: installed 3088248 bytes of libbmp_bridge.so into .../jniLibs/arm64-v8a`. |
| Kotlin (`MainActivity.kt`, `CaptureService.kt`) | **compiled** as part of `flutter build apk --release`. Two real errors surfaced on the first attempt, which is exactly what an untested language is for: a missing `import io.flutter.plugin.common.MethodCall`, and `MediaProjection.registerCallback` needing an explicit `Handler` (the 1-arg overload is API 34+, the app targets 29+). Both fixed. |
| libopus for Android | `audiopus_sys`'s bundled CMake build silently produced **host x86-64 objects** for the Android target and the link failed with `is incompatible with aarch64linux`. Working recipe: build Opus once with `cmake -S <audiopus_sys>/opus -DCMAKE_TOOLCHAIN_FILE=$NDK/build/cmake/android.toolchain.cmake -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-29 -DBUILD_SHARED_LIBS=OFF -DCMAKE_INSTALL_PREFIX=…`, then `OPUS_NO_PKG=1 OPUS_STATIC=1 LIBOPUS_LIB_DIR=… cargo build`. (pkg-config must be bypassed or it finds the host libopus.) |
| Rust → Android | `rustup target add aarch64-linux-android` needed `RUSTUP_DIST_SERVER=https://static.rust-lang.org` (the preconfigured mirror 404s); linking needs the NDK clang as **both** `CC_aarch64_linux_android` and `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER`, otherwise `-lOpenSLES`/`-llog` are not found. Result: `libbmp_bridge.so`, ELF 64-bit ARM aarch64, NEEDED = liblog/libOpenSLES/libdl/libm/libc, 14 `frb_*` exports. |
| **APK** | `flutter build apk --release` → **`app-release.apk`, 49 683 700 bytes**, signed with the debug key (the template's release signingConfig). Verified with `aapt2 dump badging`: package `local.bmp.bmp_mobile`, `minSdkVersion 29`, `targetSdkVersion 36`, all seven permissions present, `native-code: arm64-v8a armeabi-v7a x86_64`, and `lib/arm64-v8a/libbmp_bridge.so` inside (aarch64, stripped, 14 frb exports). **Not installed on a phone** — no device here. |
| Debug vs release bridge | `bmp-cli selftest --ms 1000`: debug 780/620 datagrams (Opus/PCM) vs release 850/890, both fully received and passing — so a debug bridge is functionally correct but ~8–30 % slower through the pump. Ship release/profile. |

### 7. Identity handling

`Identity::from_label` hashes a *label* into a private key. That is only sound when
the label is secret and high-entropy, and both defaults were not: the hub used the
documented string `bmp-hub`, and the phone used `ANDROID_ID` (public, 64-bit,
changes on factory reset). Anyone who knew either value could have rebuilt the peer's
private key and completed the handshake impersonating it. Fixed:

- `start_hub` → `identity_for(label, Some(<trust-store dir>/bmp-hub.key))`: 32 random
  bytes on first run, persisted, reloaded after.
- `start_source` → `identity_for(label, None)`: the label is the phone's own secret,
  now generated by `MainActivity.deviceSecret()` (32 random bytes in private
  preferences) instead of `ANDROID_ID`.
- `bmp-cli hub` / `bmp-cli source` follow the same rule; `--identity <label>` still
  derives deterministically and **prints a warning** that it does so.
- `BMP_IDENTITY_LABEL=<label>` forces derivation everywhere, for tests.

Verified here by running the hub twice against the same store:

```
run 1: identity: created at /tmp/rectest/bmp-hub.key   fingerprint: 7723-0C5D-9532-32E1
run 2: identity: loaded  at /tmp/rectest/bmp-hub.key   fingerprint: 7723-0C5D-9532-32E1
       (--identity bmp-hub)  fingerprint: DB94-0E0F-38ED-9B88  + the warning line
```

So the fingerprint a phone trusts actually survives a restart (criterion 7), and the
key behind it is no longer derivable from anything an attacker can read.

---

## B. Hardware checklist — spec §13 acceptance criteria

You need: a Windows 10/11 PC, any Bluetooth headphones/speaker, an Android 10+
phone, both on the same Wi-Fi.

| # | Criterion | Result on this Windows machine (2026-12-10) | Evidence, or how to close it |
|---|---|---|---|
| 1 | Windows connects to ordinary BT headphones | **NOT TESTED** | No Bluetooth endpoint exists here: `bmp-cli devices` lists only `Speakers (Cirrus Logic High Definition Audio)` and `Virtual Speakers for AudioRelay`. Pair the headphones in Windows Settings and re-run — nothing BMP does is required for this, by design. |
| 2 | Android discovers and connects to the hub | **NOT TESTED** (phone) — hub half measured | Hub half, two real processes on Windows: SAS `079230` on both ends, `a 1` approved, `peers 1 (1 streaming) … rx 904 pkts / 150 KB auth-fail 0`. The phone half needs the APK on a device. |
| 3 | Android streams supported media audio | **NOT TESTED** | Needs the phone's `AudioPlaybackCapture`. The APK now builds in CI and carries `lib/arm64-v8a/libbmp_bridge.so` (2 230 960 bytes, aarch64), but it has never been installed. |
| 4 | Incoming audio plays through the Windows BT output | **NOT TESTED** (audibility) — data path measured | A headless agent cannot hear. Measured instead: `hub --record` → 17.99 s, 891 non-silent 10 ms windows, **0 silent gaps**, peak 0.4197, dominant frequency **440.04 Hz**, energy at 220/880 Hz ≈ 0. |
| 5 | Windows' own audio keeps playing simultaneously | **NOT TESTED** (audibility) | BMP is one shared-mode WASAPI render client by construction, and `bmp-cli devices` now prints `[shared]` per endpoint. Play a YouTube video while the phone streams and listen. |
| 6 | Independent gain/mute for incoming audio | **NOT TESTED** | The desktop app now builds (CI) and ships `bmp_bridge.dll` next to `bmp_desktop.exe`; the mixer API is unit-tested. Needs a live stream to drag a slider on. |
| 7 | Reliable disconnect / reconnect | **hub half PASS**, phone half **NOT TESTED** | Approve once → restart the hub → the trusted device goes live with **no prompt**: `state: live`, 604 pkts, 600/1199 non-silent windows, 0 gaps, 440.04 Hz, peak 0.4176. An untrusted device with no approval is still refused: `FAIL: the recording is silent`, peak 0.000. Wi-Fi off/on needs the phone. |
| 8 | Stable audio on local Wi-Fi | **NOT TESTED** | 30 minutes of streaming needs the phone. Sender measured 228.8 µs/block, 137 kbit/s, 188-byte datagrams, 900 blocks in 9.01 s, 0 gaps. |


Added by the rebuild in §D. None of these has run on hardware:

| Behaviour | Result | How to close it |
|---|---|---|
| Android stops reporting a screen recording after Stop | **NOT TESTED** | Runbook step 5 in `AGENTS.md`: the status bar icon must vanish for each way of stopping. |
| Pause is silent at once, from either end | **NOT TESTED** (audibility) | The hub's playout reaching silence is unit-tested; the ear and the media keys are not. |
| The phone as a hub, screen off, app swiped away | **NOT TESTED** | Runbook step 7. |
| The PC as a source (WASAPI loopback) | **NOT TESTED** | Cross-compiled only. Runbook step 7. |
| Silencing the PC while it sends | **PASS** on a virtual sound card, laptop **NOT TESTED** | The `silence` job of the windows workflow, on demand: a steady tone, the output muted, 8 000 ms captured in 8 000 with no silent block, and the mute given back, also after a crash, when the phone goes away and when Windows shuts down (`tests/silence.rs`). That card's own loopback survives the mute too, so it does not have the fault this works around. A laptop whose driver does mute it still has to be tried. Runbook step 7. |
| Fewer dropouts on real Wi-Fi | **NOT TESTED** | Compare `repaired`, `lost` and `dropouts` under "Under the hood" after 30 minutes. |

### Things to look for that the container cannot show you

- **Device switching.** Unplug/switch the Windows default output while BMP is
  streaming. `CpalSink::on_error` logs the cpal error and marks the sink
  not-running, so the UI must show that rather than a live meter, and picking
  another device (`set_device_selection`, or stop + start with a new `device` in
  `HubStartDto`) has to bring the stream back.
- **A2DP codec switching.** Windows drops to HFP/mono when a mic opens. If the
  headphones start sounding terrible mid-stream, that is the OS's doing — check
  whether anything requested a capture device.
- **Buffer sizing.** `DEFAULT_BUFFER_MS = 80`, `MAX_BUFFER_MS = 500`,
  `SOURCE_STALE_MS = 1500` (`bmp-common/src/constants.rs`); the spec asks for an
  adaptive 40–100 ms start on a stable LAN. §A4 ran with the defaults. On a
  congested 2.4 GHz network, watch `starved blocks` and the adaptive jitter target
  before touching constants — runaway buffering is itself a failure mode (spec §13).
- **Hot-plug and sleep/resume** on the PC; **Doze** and background limits on the
  phone (the capture foreground service should keep the pump alive, but vendor
  battery managers like to kill it — worth checking on Xiaomi/Samsung devices).
- **Latency.** The bridge reports `mean_latency_ms` / `max_latency_ms` per peer and
  for the engine (network-arrival-to-playback, measured inside the engine), plus
  `encodeMicros` on the sender side. Those are the *BMP* contribution; end-to-end
  phone-speaker-to-headphone latency (Opus look-ahead + LAN + jitter buffer +
  A2DP codec) needs a real acoustic measurement, e.g. a recording of the headphones
  compared against the phone's own output.

### Why four criteria are still open

This container has no audio hardware at all:

```
$ ls /dev/snd
ls: cannot access '/dev/snd': No such file or directory
```

CPAL therefore cannot enumerate or open a device, and `flutter build windows`
requires Windows. Rather than fake it, the engine was made testable: `--record`
renders through the real engine and mixes for real, and the analysis above proves
the right samples come out the right side. That is strong evidence for criteria 2,
3, 6, 7 and the data-handling half of 4 and 8. It is **not** evidence for audibility
(1, 4, 5) or for radio behaviour (8). Those need the hardware run.
---

## C. Findings from the first real Windows run (2026-12-10)

1. **A trusted device could never reconnect after a hub restart (AC 7).**
   `rust/bmp-networking/src/hub.rs` set `accepted: trusted && resumed`, and `resumed`
   is true only when a slot for that device already exists *in this hub process*.
   After a restart, a device from the trust store was therefore neither accepted nor
   pending — nobody could approve it and it timed out. Reproduced with two real
   processes (source stuck on `waiting for approval`, recording silent, peak 0.000).
   Fixed: the slot remembers `trusted`, and the peer is accepted in `on_sealed` as
   soon as its `PairConfirm` proves it still holds the session key. Regression test
   `a_trusted_device_reconnects_after_a_hub_restart_without_asking_again` fails
   before the fix and passes after; re-verified with the fixed binary on this machine.

2. **`bmp-cli devices` never reported the share mode**, although the acceptance
   checklist tells the tester to confirm the endpoint is shared. It now prints
   `[shared]` per endpoint and says what that means (never exclusive, never changes
   the default device).

3. **The Windows desktop app had never been built — and could not be.**
   `apps/desktop/windows/CMakeLists.txt` used `add_custom_command(TARGET bmp_desktop …)`
   in the parent directory while the target is created in `runner/CMakeLists.txt`;
   CMake refused with `TARGET 'bmp_desktop' was not created in this directory`.
   Replaced by a `bmp_bridge_bundle` target that depends on the executable.
   `flutter build windows --release` now succeeds and `bmp_bridge.dll` is verified
   next to `bmp_desktop.exe`.

4. **The Android cross-build recipe in `apps/mobile/README.md` was wrong.**
   `audiopus_sys` appends `/lib` to `LIBOPUS_LIB_DIR` itself, so the documented
   `<prefix>/lib` made the linker search `<prefix>/lib/lib` and fail with
   `error: could not find native static library 'opus', perhaps an -L flag is missing?`.
   The README now says `<prefix>`.

5. **The bundled Opus cannot be configured by CMake 4.** `audiopus_sys 0.2.2` ships
   an Opus `CMakeLists.txt` whose `cmake_minimum_required` is below 3.5, which CMake 4
   rejects ("Compatibility with CMake < 3.5 has been removed"). CI builds libopus
   itself — NDK toolchain on Android, MSVC on Windows — with
   `-DCMAKE_POLICY_VERSION_MINIMUM=3.5` and hands it to the crate.

6. **A failed cross-build used to produce a silently broken APK.** `buildBmpBridge`
   only warns when its cargo step fails, so the first APK was built and uploaded with
   no `libbmp_bridge.so`: the sender installs and then shows a startup error. CI now
   builds the bridge explicitly (fatal, with its output in the log) and fails the job
   if the APK does not contain an aarch64 `libbmp_bridge.so`.

7. **Nothing can be built or tested on this machine.** No Rust, no Visual Studio, and
   Flutter 3.44.2 / Dart 3.12.2 is older than the `sdk: ^3.14.2` the packages
   require. All gates and builds run in GitHub Actions with Flutter pinned to 3.50.2.

8. **The shipped Windows test build predates the AC 7 fix, so a tester following
   `RUN-WINDOWS.txt` step 5 reproduces finding 1 as if it were still open.** The zip
   (`BMP-windows-hub-cli-v0.1.0.zip`, a mingw `x86_64-pc-windows-gnu` build) was cut
   before `0a2b0be`, and both binaries print `BMP 0.1.0`, so nothing in the console
   tells the tester which one they are holding. Measured A/B on this machine with one
   script, one trust store and one source identity (`e2e/run-ab.ps1`: approve once,
   restart the hub, reconnect with no approval):

   | reconnect after a hub restart | shipped exe, 3 059 385 B, `3E68…C7BC` | CI exe, 2 446 848 B, `19AB…22E7` |
   |---|---|---|
   | source state | `waiting for approval` | `live` |
   | hub `rx` | 2 pkts | 604 pkts |
   | hub verdict | `a source timed out; releasing its slot` + `FAIL: the recording is silent` | `source said goodbye` |
   | hub exit code | **1** | **0** |
   | `reconnect.wav` | peak 0.000, 0 of 1 200 non-silent windows | peak 0.4176, 593 of 1 200 non-silent windows, 0 gaps, 440.04 Hz |

   So AC 7 is fixed in `main` and the repro is a stale artifact. Do **not** close the
   gap by dropping the CI exe into the shipped folder: that build is MSVC and imports
   `VCRUNTIME140.dll`, whereas `RUN-WINDOWS.txt` promises no Visual C++ redistributable
   is needed. Either publish a `x86_64-pc-windows-gnu` artifact from CI or state the
   dependency in the instructions, and put the commit and the exe's SHA-256 in
   `RUN-WINDOWS.txt` so a stale build is detectable before someone burns an hour on it.

   Resolved: `windows.yml` gained a `cli-static` job that rebuilds libopus with
   `-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded` and links the exe with
   `-C target-feature=+crt-static`, then asserts no redistributable DLL name survives in
   the binary and runs `bmp-cli selftest` before uploading. Artifact
   `bmp-cli-windows-shippable`: 2 608 128 B, SHA-256 `1CB988CE…BE6E`, zero
   redistributable imports, verified here (`selftest` ALL CHECKS PASSED; the AC 7
   reconnect gives `state: live`, hub exit 0, peak 0.418). It ships in `bmp-win/` as
   `bmp-cli-shippable.exe`.

9. **The APK installed cleanly and every control in the sender errored, because
   `libbmp_bridge.so` could not be loaded on the phone.** The device said
   `dlopen failed: cannot locate symbol "__cxa_pure_virtual" referenced by
   ".../base.apk!/lib/arm64-v8a/libbmp_bridge.so"`, so `RustLib.init()` threw and the UI
   fell back to "Bad state: flutter_rust_bridge has not been initialized". That included
   *Find PCs* — "Nothing found" looked like a discovery or firewall failure and was not.
   `bmp-bridge` asked for the engine's `device` feature and `bmp-networking` inherited it
   from the engine's defaults; Cargo unions features across the build graph, so cpal was
   compiled for `aarch64-linux-android`. cpal's Android backend is **oboe** — C++ against
   the `c++_shared` STL — and the APK ships no C++ runtime. Reading the dynamic symbols of
   the `.so` packaged inside the APK: 27 imports readelf listed as unsatisfied — 10 `__cxa_*`
   (including `__cxa_pure_virtual`), 16 `_Z*` (`std::operator new`/`delete`, vtables and
   typeinfo for `std::runtime_error` and `std::length_error`) and `__gxx_personality_v0`
   — plus a `DT_NEEDED` on `libOpenSLES.so`. A sender captures audio through Kotlin
   `AudioPlaybackCapture` and never opens an output device, so the backend was never
   wanted in that binary.

   The first fix (c70bc1f) was a **no-op**: it put `default-features = false` on the
   member dependencies in `bmp-bridge/Cargo.toml` and `bmp-networking/Cargo.toml`, and CI
   stayed red on the identical 27 imports while its own log showed `Compiling cpal v0.15.3`
   inside the step that ran `--no-default-features`. Cargo ignores that flag here — the
   book says a package-level `default-features = false` on an inherited dependency "may be
   ignored or rejected unless the workspace dependency also disables default features",
   and the override only works in edition 2024 / Rust 1.99+ (rust-lang/cargo#11329). This
   workspace is edition 2021. Fixed for real in 53b139a by putting the flag on the
   `[workspace.dependencies]` entry in the root `Cargo.toml`, where Cargo reads it; `device`
   stays a feature of the bridge (on by default) so the desktop receiver and
   `windows/CMakeLists.txt` keep their output devices, and `bmp-cli` still asks for
   `features = ["device"]` explicitly. `Cargo.lock` confirms `bmp-audio-engine` is the only
   edge into cpal, so cutting that edge removes all of them.

   Re-measured on the fixed build (CI run 48494296420): `DT_NEEDED: libdl.so libm.so
   libc.so` — no `libOpenSLES.so`, and the only remaining `__cxa_*` imports are
   `__cxa_atexit@LIBC` and `__cxa_finalize@LIBC`, which bionic's own libc exports (the
   `@LIBC` version tag is the linker naming the library that satisfies them). So the real
   unsatisfiable count in the broken build was 25, not 27: 8 `__cxa_*`, 16 `_Z*`,
   `__gxx_personality_v0`.

   The lesson for finding 6's gate: it proved the `.so` was *present* and *aarch64*, which
   is not the same as *loadable*, and a green gate said nothing about the startup error.
   `android.yml` now reads the symbols of the `.so` **inside the APK** and fails if any
   import only `libc++_shared.so` can satisfy, or a `libOpenSLES`/`libaaudio`/
   `libc++_shared`/`libc++abi`/`liboboe`/`libstdc++` dependency, comes back. The gate
   itself then produced a false positive on those two bionic symbols and was corrected in
   bfc59af; it is now checked locally against both the real broken `.so` from the APK (25
   imports, including `__cxa_pure_virtual`) and a stubbed clean symbol table (passes), so
   it can neither stay silent on a bad build nor fail a good one. **Still not proven on
   the phone** — needs the rebuilt APK installed.

10. **`bmp-cli hub --seconds N` did not exit when nobody typed anything, and kept holding
    its UDP port.** The symptom was the opposite of a hang: the hub window opened and
    closed immediately, and the transcript showed why — `io error: Only one usage of each
    socket address (os error 10048)`, exit code 1. Port 48090 was owned by a
    `hub --seconds 4` from seven minutes earlier. `hub()` builds its own tokio runtime and
    drops it, and dropping a multi-thread runtime joins its blocking pool; `control_loop`
    was a `spawn_blocking` task parked in `stdin.lines()` until EOF, so the drop never
    finished and `std::process::exit` was never reached — after printing
    `--- hub stopped ---`. CI never caught it because a redirected stdin ends in EOF, which
    is the one thing that lets `control_loop` return; only a console nobody types into
    hangs. Measured with `ab/hub-exit-test.ps1` (a throwaway harness in the working
    folder, not committed) on the same binary (`--seconds 3`): stdin
    held open, still running 9 s later; stdin at EOF, gone in 3 s. Fixed in 78acef3 by
    putting `control_loop` on a detached `std::thread`, with `rust/bmp-cli/tests/hub_stops.rs`
    holding stdin open to cover it — that test was replayed against the pre-fix
    `bmp-cli-shippable.exe` (`ab/hub-stop-selftest.ps1`) and fails there, so it is a real
    regression test. Consequence for this round of testing: any hub left running from an
    earlier attempt makes every later hub die on bind, so check
    `Get-NetUDPEndpoint -LocalPort 48090` before reading a silent sender as a discovery
    failure.

### Gate results (GitHub Actions, ubuntu-latest, Flutter 3.50.2 / Dart 3.14.2)

| Gate | Expected | Measured |
|---|---|---|
| `cargo test --workspace` | 183 passed | **184 passed, 0 failed** (183 + the new AC 7 regression test) |
| `cargo build --release -p bmp-cli` | warning-free | passed |
| `flutter test` (3 packages) | 75 passed | passed — 36 + 23 counted in the log, 16 declared in `apps/desktop/test/hub_page_test.dart`, whose per-test lines are missing from the captured log |
| `flutter analyze --no-pub …` | No issues found | **No issues found!** |
| `bmp-cli selftest --ms 800` (CI-built MSVC exe, this machine) | ALL CHECKS PASSED | **ALL CHECKS PASSED**, exit 0 |
| `windows.yml` (cli + desktop, MSVC) | builds | **success** at `e90d325`: `bmp-cli.exe` and `bmp_desktop.exe` + `bmp_bridge.dll` |
| `android.yml` (arm64 APK) | APK carries `libbmp_bridge.so` | **success** at `e90d325` after the explicit cargo step and the `LIBOPUS_LIB_DIR` prefix fix |

---

## D. Findings from the rebuild (December 2026)

What was wrong, found by reading and by failing tests, and what replaced it.

1. **The phone still said it was recording after capture stopped.** `ACTION_STOP` only
   stopped the reading thread. The `MediaProjection` stayed open and the service stayed
   in the foreground. The service's lifetime is now the session's lifetime (invariant 10
   in `AGENTS.md`), and it also ends by itself 5 s after there is nothing left to send to.
2. **The jitter buffer protected nothing.** The engine moved its contents into a second
   ring as fast as they arrived, so depth sat near zero and any late packet was heard.
   There is one buffer now, with an adaptive target and drift correction.
3. **The error correction did not exist.** Opus has no in-band FEC in LowDelay mode, so the
   setting was accepted and ignored. Datagrams now carry the two previous frames.
4. **A click at every block on outputs not running at 48 kHz.** The resampler skipped one
   input frame per call. `a_stream_is_seamless_across_blocks` fails before the fix.
5. **Audio went through the UI.** Capture thread, Android main thread, platform channel,
   Dart, Rust: any slow frame delayed sound. Kotlin now calls Rust directly.
6. **Pausing played out the queue**, and the silence after it looked like a fault. Pause
   is now a message, sent as soon as Android reports that the player stopped.
7. **One lost handshake packet failed the pairing**, and a hub that restarted left the
   phone "streaming" to nobody. Messages are retried, and the uplink reconnects.
8. **AES-GCM nonces repeated** between the two directions and between message kinds under
   the same key. That breaks the cipher's guarantees. The nonce now includes both.
9. **The phone trusted any hub at an address.** Hubs are pinned by key, as phones already
   were on the hub.
10. **A recorded Hello could interrupt a live phone.** Replaying one replaced the
    phone's slot and address, and a replayed ping moved the hub's replies elsewhere. A
    reconnect now waits beside the live session until its PairConfirm proves it, and
    only packets newer than any before can change the address.
11. **Discovery depended on multicast alone**, which many routers drop. A broadcast probe
    runs beside it.

Measured in the container with the release build (`hub --record` and `source`, two
processes, 6 s of 440 Hz): 5.93 s active, 0 silent 10 ms windows inside, largest
sample-to-sample step 0.0242 where an unbroken sine at that level has 0.0236.

The Android hub path (`HostSink`, JNI, `AudioTrack`) is compiled and its exports are
checked; only the Rust half has been executed.
