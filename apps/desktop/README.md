# bmp_desktop — the Windows hub

Receives phone audio over the LAN and plays it through the Windows output device
the user picked, usually Bluetooth headphones. UI in Dart, everything that touches
samples in Rust.

- Product/technical spec: see the repository root [`README.md`](../../README.md).
- What is verified and what still needs hardware: [`docs/TESTING.md`](../../docs/TESTING.md).
- UI: `lib/hub_page.dart` (device picker, consent list, per-phone gain/mute, stats).
- Native surface: `package:bmp_bridge` → `rust/bmp-bridge/src/api.rs`.

## Build and run

```sh
flutter pub get
flutter run -d windows --release   # cargo runs as part of the CMake build
flutter test                       # 16 widget tests, no native library needed
```

Use `--release` (or `--profile`) for anything audible: the CMake hook mirrors the
Flutter build mode into cargo, and a debug-optimised bridge is measurably slower —
`bmp-cli selftest --ms 1000` moved 780/620 datagrams debug versus 850/890 release,
so treat a debug build as functional-only. First run needs the Visual Studio
"Desktop development with C++" workload and Rust on `PATH`; the bridge DLL is built
and copied next to `bmp_desktop.exe` by `windows/CMakeLists.txt`.
