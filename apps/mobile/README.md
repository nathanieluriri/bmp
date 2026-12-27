# bmp_mobile: the Android app

Sends this phone's media audio to another device, or turns the phone into the hub that
plays what others send.

- Product/technical spec: see the repository root [`README.md`](../../README.md).
- What is verified and what still needs hardware: [`docs/TESTING.md`](../../docs/TESTING.md).
- UI: `packages/bmp_ui`.
- Dart to native: `lib/android.dart` over the one channel `bmp.local.bmp/device`.
- Kotlin: `android/app/src/main/kotlin/local/bmp/bmp_mobile/`
  - `MainActivity.kt`: permissions, `MediaProjection` consent, control channel.
  - `CaptureService.kt`: captures and hands blocks to Rust.
  - `HubService.kt`: plays what Rust mixes, with the app closed and the screen off.
  - `Native.kt`: the JNI calls, implemented in `rust/bmp-bridge/src/native.rs`.

## How capture works, and how it ends

Android 10+ only exposes other apps' audio through `AudioPlaybackCapture`, which rides
on a screen-capture session (`MediaProjection`). Android 14+ requires that to run in a
foreground service of type `mediaProjection`. Tapping a hub asks for consent, starts
`CaptureService`, and its thread hands 10 ms blocks to Rust.

The session ends when `MediaProjection.stop()` is called, and only then does Android
stop saying the screen is being recorded. The service's lifetime is the session's
lifetime: Stop in the app, Stop in the notification, the system's own Stop, swiping the
app away, and the hub going away for good all end in `onDestroy`, which stops the
projection, restores the volume and removes the notification.

Pausing keeps the session, so resuming is instant and needs no new consent. When a
player pauses, `AudioPlaybackCallback` tells the hub at once.

Any app that opts out of playback capture (some DRM'd streams, telephony, alarm
audio) simply produces silence — that is an Android policy, not a bug here.

## Build and run

```sh
flutter pub get
flutter test          # the platform channel; the UI's tests are in packages/bmp_ui
flutter build apk --release
```

`minSdk = 29`. `android/app/build.gradle.kts` has a `buildBmpBridge` task hooked to
`preBuild` that cross-compiles `bmp-bridge` and drops `libbmp_bridge.so` into
`app/src/main/jniLibs/arm64-v8a/` — the library `packages/bmp_bridge` loads by stem.
It uses plain `cargo build --target <abi>` (not `cargo-ndk`) so it works on a stock
toolchain; `BMP_CARGO_NDK=0` skips it outright, and a missing SDK/NDK makes the task
warn and continue rather than fail the build — the app then shows its startup error.

## Verified cross-build (release APK)

The Gradle block and both Kotlin files were compiled and linked on a Linux dev
container; `app-release.apk` is 49.7 MB and contains `lib/arm64-v8a/libbmp_bridge.so`
(aarch64, 14 `frb_*` exports). Recipe, in order:

1. Install SDK pieces Flutter wants: `platform-tools`, `platforms;android-36`,
   `build-tools;36.0.0`, `ndk;28.2.13676358`, `cmake;3.22.1`, plus a JDK 17+ (`temurin-21`).
2. `rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android`
   — if the mirror 404s on the component, fetch
   `rust-std-1.<x>-aarch64-linux-android.tar.xz` from `static.rust-lang.org/dist/…`
   and run its `install.sh --prefix $RUSTUP_HOME/toolchains/stable-x86_64-unknown-linux-gnu`.
3. Point cargo at the NDK toolchain and linker:
   `CC_aarch64_linux_android` / `CXX_aarch64_linux_android` =
   `<ndk>/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android29-clang[++]`,
   `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER` = the same, `CMAKE_TOOLCHAIN_FILE` =
   `<ndk>/build/cmake/android.toolchain.cmake`, `ANDROID_ABI=arm64-v8a`, `ANDROID_PLATFORM=android-29`.
4. Prebuild libopus for the target once — `audiopus_sys`'s bundled CMake build silently
   produces host x86-64 objects and the link fails with "… is incompatible with aarch64linux":
   `cmake -S <audiopus_sys>/opus -DCMAKE_TOOLCHAIN_FILE=$NDK/build/cmake/android.toolchain.cmake
   -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-29 -DBUILD_SHARED_LIBS=OFF
   -DCMAKE_INSTALL_PREFIX=<prefix>` then install, and build the bridge with
   `OPUS_NO_PKG=1 OPUS_STATIC=1 LIBOPUS_LIB_DIR=<prefix> cargo build --release --no-default-features -p bmp-bridge --target aarch64-linux-android`
   (`--no-default-features` is not optional: the default `device` feature pulls cpal's Android
   backend, oboe, which is C++ against the `c++_shared` STL. The APK ships no C++ runtime, so
   the resulting `libbmp_bridge.so` installs and then dies at startup with
   `dlopen failed: cannot locate symbol "__cxa_pure_virtual"`.)
   (`LIBOPUS_LIB_DIR` is the install **prefix**: `audiopus_sys` appends `/lib` to it itself, so
   passing `<prefix>/lib` makes the linker search `<prefix>/lib/lib` and fail with
   `could not find native static library 'opus'`).
   (pkg-config must be bypassed or it finds the host libopus).

Two real defects came out of this build and are fixed: `MainActivity.kt` was missing
`import io.flutter.plugin.common.MethodCall`, and `CaptureService.kt:147` called the
1-arg `registerCallback` that only exists on API 34+ (now the 2-arg form with
`MainActivity.main`).

**Not verified:** the APK has never been installed on a phone. `aapt2 dump badging` and
`apksigner verify` pass (debug signing certificate), but playback capture, the mDNS
scan, pairing and the live stream need real Android 10+ hardware on the user's LAN.
