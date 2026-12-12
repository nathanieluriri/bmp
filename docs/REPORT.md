# Integration report: the new UI, and the log file

Two parts, on `work/integrate`. Part 1 put the screens from `work/ui` behind the real
bridge. Part 2 added the app's log file and wired it to Advanced on both apps.

## Part 1, what the shipped apps show

`apps/desktop/lib/hub_view.dart` and `apps/mobile/lib/source_view.dart` are the only
files that see both `bmp_bridge` and `bmp_ui`. Screens take a view model of
pre-formatted strings; no screen reads a DTO and nothing under `lib/ui` imports the
bridge.

Controls with no call behind them are switched off by `shippedPcFeatures` and
`shippedPhoneFeatures`, and each one has a line in `docs/BACKLOG.md` naming the flag
and the ask that would return it. The full set stays in the design, so the preview and
the UI tests still render all of it.

## Part 2, the log file

`rust/bmp-bridge/src/logfile.rs` installs a `log` facade whose only worker is one
background thread behind a bounded queue of 512 lines. A caller formats a line and
`try_send`s it; a full queue drops and counts the line, so no audio thread opens a
file or waits for a disk. Rotation keeps `bmp.log` plus two older ones at one
megabyte each.

Four endpoints sit on the seam: `init_logging`, `log_path`, `export_log`,
`set_debug_log`. Both apps call `init_logging` once at launch, in the adapter's
`initState`, and only when the native library actually loaded.

The counters the shipped apps no longer print on a screen go into the file instead:
the phone's owner task writes one line every 100 ticks and the hub one every 20, which
is every five seconds, beside the state changes and their reasons.

Nothing secret is written. The bridge registers each pairing code where a DTO shows
one, and the writer blanks those plus any run shaped like a key. A six-digit code is
far too short to catch by shape without also eating the counters, which is why a
registry is there rather than a pattern. What it does not cover is said at the top of
`logfile.rs`.

## Where the file is

| Side | Path | Reach |
| --- | --- | --- |
| PC | the temp folder, e.g. `C:\<user>\AppData\Local\Temp\bmp.log` | Advanced prints it, copies it, and copies the log next to the store file |
| Phone | `/data/user/0/local.bmp.bmp_mobile/cache/bmp.log` | Advanced prints it and copies either the path or the last 50k characters |

The phone's folder comes from its own package name, because Android gives an app
process no usable `TMPDIR`. The path is inside the app's private data, so the share is
the text rather than the file. A debuggable build can also be read straight out: `adb
exec-out run-as local.bmp.bmp_mobile cat cache/bmp.log`.

## Wired, hidden, backlogged

Wired: both log controls, both path rows, copy path, the PC's export and the phone's
text copy. `debugLog` is back on in both shipped feature sets because `set_debug_log`
moves the facade between Info and Debug, and the refusals, hellos and candidate keys
are already written at Debug.

Hidden: nothing new. The controls that had no call in Part 1 stay hidden.

Backlogged (`docs/BACKLOG.md`): `bmp-cli` still logs to its own stderr and writes no
file; neither app has a folder picker; a line still in the writer's queue is not in an
export.

## CI

| What | Run | On |
| --- | --- | --- |
| Part 1 gates | [48851584203](https://github.com/nathanieluriri/bmp/actions/runs/48851584203) | `b05ad25` |
| Part 1 Android arm64 APK | [48852053648](https://github.com/nathanieluriri/bmp/actions/runs/48852053648) | `b05ad25` |
| Part 1 Windows desktop and CLI | [48852063150](https://github.com/nathanieluriri/bmp/actions/runs/48852063150) | `b05ad25` |
| Bridge log file | [48854282984](https://github.com/nathanieluriri/bmp/actions/runs/48854282984) | `d24bef5` |
| Codegen, log endpoints | [48854236504](https://github.com/nathanieluriri/bmp/actions/runs/48854236504) | `d24bef5` |
| Codegen, doc carried | [48883705167](https://github.com/nathanieluriri/bmp/actions/runs/48883705167) | `a12d819` |
| Part 2 gates | [48927524647](https://github.com/nathanieluriri/bmp/actions/runs/48927524647) | `3f1a3a0` |
| Part 2 Android arm64 APK | [48927562879](https://github.com/nathanieluriri/bmp/actions/runs/48927562879) | `3f1a3a0` |
| Part 2 Windows desktop and CLI | [48927531045](https://github.com/nathanieluriri/bmp/actions/runs/48927531045) | `3f1a3a0` |

The first Part 2 Windows build, [48885012305](https://github.com/nathanieluriri/bmp/actions/runs/48885012305),
failed at the bridge: `log::set_boxed_logger` sits behind `log`'s `alloc` feature, which
the workspace-wide gates carry and `cargo build -p bmp-bridge` on its own does not.
`3f1a3a0` installs the logger through `set_logger`, which needs no feature. The desktop
job now builds the bridge in an open step, because MSBuild hides the output of the cargo
run that `flutter build windows` starts inside CMake.

The generated pair agrees on content hash `-1992565752`. That is not the
`1578518116` from `handoff/NEXT-AGENT.md`, because this branch added endpoints after
that note was written.

The Part 1 rows were built from `b05ad25`, every other row from `3f1a3a0`.

## NOT TESTED

Still untested: the `Copy it next to the store file` button, and a phone that pairs and
is then denied while the debug switch is on. CI compiles and analyzes, and its widget
tests build screens against a fake backend.

## Hardware run, 2026-12-12

A Redmi 25100RA69G and this PC, both on the LAN, using the APK from run 48933249721
(`765C6DD44F2A392F`) and the desktop bundle from the Windows run. mDNS listed the hub,
pairing completed, and the hub streamed the phone's audio: `1 peers, 1 streaming`, with
the file growing at `%TEMP%\bmp.log`. The phone's own copy opened at
`/data/user/0/local.bmp.bmp_mobile/cache/bmp.log` and the Advanced pane reported it.

The first attempt did not connect, and the log file is what found out why. Two
pre-existing faults, neither from this integration:

1. `SourceController` defaulted `approvalTimeout` to two seconds, so the phone said
   goodbye before a person could read six digits and press Allow. The hub log showed the
   gap exactly: proved key possession at `04:50:35.370`, source said goodbye at
   `04:50:37.371`. The CLI uses sixty seconds; the phone now matches it.
2. `start_source` refused whenever the source slot held anything, and a session that
   ended on its own never cleared it. The phone was then locked out of pairing with
   anything until the app restarted, reporting `already streaming`. It now frees a slot
   whose task has finished.

Both fixed in `3f1b764`, with gates, Android and Windows green on that commit.

## Five steps on a real PC and phone

1. Install the APK, start the hub on the PC, and note the LAN address on the PC's hub
   pane.
2. Pair: start the phone, tap the PC in the list, then compare the six digits on the two
   screens and press Allow on the PC. Nobody types the code.
3. On the PC, open Settings, Advanced, and read the path under `Log file`. Tap
   `Copy it next to the store file`, and check the copy lands beside
   `bmp-peers.json`.
4. Play something on the phone, start capture, and confirm sound from the chosen
   output. Wait ten seconds, then open the log: there should be one `bmp hub:` line
   and one `bmp source:` line every five seconds.
5. Turn on the debug switch on both sides, then pair a phone and deny it on the PC.
   The refusal should now be in the file, and no six-digit code, key or token should
   appear anywhere in it.
