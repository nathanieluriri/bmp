# Wiring the screens to the app

The look and the screens exist and are tested against fake data. This document is
the map from that fake data to the real thing: every field a screen reads, every
callback a screen fires, and where each one comes from in `packages/bmp_bridge`.

It is written for whoever does the integration, and it is honest about the parts
the backend cannot answer yet. Those are collected in section 8. Nothing there is
a blocker for the current app: the adapter can ship with the guesses marked in
sections 4, 5 and 6 and drop each one as its ask lands.

## 1. Where everything lives

| Path | What it is |
|---|---|
| `packages/bmp_ui/` | The design system: palette, tokens, type, theme, motion, effects, 21 components, gallery |
| `apps/desktop/lib/ui/` | PC screens, view models, fake states |
| `apps/desktop/lib/main_preview.dart` | Preview harness with a state switcher. Not shipped |
| `apps/mobile/lib/ui/` | Phone screens, view models, fake states |
| `apps/mobile/lib/main_preview.dart` | Same, for the phone |
| `docs/DESIGN.md` | The design language and why it looks like this |
| `docs/screenshots/` | Every screen in both themes, rendered by tests |
| `apps/*/test/` | State coverage, contract checks, the capture tests |

The shipped entry points are untouched. `apps/desktop/lib/main.dart` still builds
`HubPage` and `apps/mobile/lib/main.dart` still builds `SourcePage`. Switching is
one widget name in each, and section 7 lists the keys so the existing page tests
can be pointed at the new shell rather than rewritten.

## 2. The one rule

Nothing under `apps/*/lib/ui` imports `bmp_bridge`, and it stays that way. The
screens take a view model and a bag of callbacks, which is what makes every state
screenshotable without a native library.

The adapter is the only file that sees both worlds. Put it beside `main.dart`,
which is not part of the design system:

- `apps/desktop/lib/hub_view.dart` builds a `BmpPcModel` from a `HubController`
  and a `BmpPcActions` that calls it.
- `apps/mobile/lib/source_view.dart` builds a `BmpPhoneModel` from a
  `SourceController` plus an `AudioCapture`, and a `BmpPhoneActions` that calls
  them.

Both are `ChangeNotifier` consumers: `HubController` and `SourceController`
already notify on every poll, so the adapter can be a `ChangeNotifier` that
rebuilds its model and the screen does the rest.

Two types are worth knowing before the tables. `HubStateDto` and friends come
over flutter_rust_bridge with camelCase fields, and every Rust `u64` arrives as a
`BigInt`. Comparing or formatting one needs `.toInt()` or
`.toString()` deliberately, which is why the bridge has its own getters in
`packages/bmp_bridge/lib/src/models.dart`, such as `recordedDurationMs`.

## 3. PC: every field of `BmpPcModel`

`hub` below means `HubController`, and `st` means `hub.state`, a `HubStateDto?`.
A null `st` is the not-started shape, so `running` is false and the counts are
zero.

| Field | Source | Notes |
|---|---|---|
| `pane` | Navigation | `BmpPane.hub`, `.welcome`, `.devices`, `.settings`, `.advanced`, `.gallery` |
| `welcomeStep` | App storage | A saved "finished the tour" flag, not a backend value |
| `running` | `hub.running` | |
| `busy` | `hub.busy` | A start or stop is in flight |
| `firstRun` | `st.trusted.isEmpty`, or a stored flag while the hub is stopped | Show the tour again only if nobody has ever paired |
| `hubName` | `st.name` | |
| `address` | `st.addr` plus `st.port` | Type `host:port` on a phone that cannot see this PC |
| `fingerprint` | `st.fingerprint` | Short form, shown as fine print |
| `bridgeError` | `startupError`, which `apps/desktop/lib/main.dart:85` already catches | The shipped page shows it under the same `startup-error` key |
| `output` | `hub.preferredDevice` matched against `DeviceDto.id` | Null means the Windows default |
| `outputs` | `hub.devices` | Put a row with an empty id first for "no particular device" |
| `hasBackend` | `st.hasBackend` | False means no endpoint could be opened at all |
| `notice` | `st.notice` | Empty string means no notice, so pass null |
| `tonePlaying` | Your own flag | There is no tone to play yet, ask 6 |
| `requests` | `st.pending` | One `BmpPairRequest` per `PendingDto` |
| `phones` | `st.peers` | One `BmpPeer` per `PeerDto`, section 4 |
| `paired` | `st.trusted` | Ids only today, ask 3 |
| `masterGain` | `st.engine.masterGain` | |
| `allMuted` | All peers muted | Derived, not a backend field |
| `packets` | `st.packets` | `BigInt` to int |
| `bytesLabel` | `st.bytes` | Format it, see section 5 |
| `authFailures` | `st.authFailures` | |
| `rejected` | `st.rejected` | |
| `uptimeLabel` | `st.engine.uptimeSeconds` | Words, not seconds |
| `sampleRate` | `st.engine.sampleRate` | |
| `channels` | `st.engine.channels` | |
| `enginePeak` | `st.engine.peak` | |
| `underruns` | `st.engine.underruns` | |
| `clipped` | `st.engine.clippedBlocks` | |
| `recording` | `st.recording` | Diagnostic mode |
| `recordedLabel` | `st.recordedMs` | Words, e.g. "1 min 40 s" |
| `settings` | `hub` fields plus `hub.preferredDevice` | Section 4 for the restart rules |

## 4. PC: every peer, and every callback

`BmpPeer` from `PeerDto`, which is the richest row in the app:

| Field | Source |
|---|---|
| `deviceId`, `name`, `platform`, `addr` | Same names on `PeerDto` |
| `phase` | `streaming` for `streaming`, `connected` for `accepted && !streaming`, `reconnecting` for `stale`, `awaitingApproval` for a `PendingDto`, `ended` for a peer that vanished this poll |
| `codecLabel` | `codec` plus the bitrate you started with: `opus` becomes `Opus 96k` |
| `level`, `peak` | `PeerDto.level`; hold the peak yourself, section 5 |
| `gain`, `muted` | `PeerDto.gain`, `PeerDto.muted` |
| `bytesLabel` | `PeerDto.bytes` |
| `latencyMs` | `PeerDto.meanLatencyMs` |
| `depthMs` | `PeerDto.depthMs` |
| `underruns` | `PeerDto.underruns` |
| `drops` | `PeerDto.authFailures` standing in, ask 5 for the real count |
| `health` | Derived today, ask 4 for the hub's own grade |
| `lastSeen` | `PeerDto.lastRxMs` in words |
| `endedNote` | Nothing to read it from, ask 2 |

`BmpPairRequest` from `PendingDto`: `deviceId`, `name`, `platform`, `sas` map
straight across. `waitedSeconds` does not exist in the backend, so the adapter
stamps the arrival time itself and counts from it.

`BmpPairedPhone` from `HubStateDto.trusted`: that list is 16 hex characters per
entry and nothing else, so name, platform, last seen and `versionOk` all have to
come from the app's own record of who paired when. Ask 3 makes this list real.

`BmpOutputDevice` from `DeviceDto`: `id`, `name`, `channels`, `sampleRates`,
`backend`, `usable`, `isDefault` map straight across. `kind` is a UI-side guess at
what the endpoint is, because `backend` only says who enumerated it. Classify
from the name: `Bluetooth` or `Buds` or `Galaxy` becomes `bluetooth`, `HDMI` or
`TV` or `Monitor` becomes `hdmi`, `Speakers` or `Realtek` becomes `speaker`.

| Callback | Call | Then |
|---|---|---|
| `onStart` | `hub.start()` | It notifies when the state arrives |
| `onStop` | `hub.stop()` | |
| `onRestart` | `hub.stop()` then `hub.start()` | Needed for `preferredDevice` and every final ctor field |
| `onRefreshDevices` | `hub.refreshDevices()` | Also the only thing that re-checks `hasBackend` |
| `onPickOutput` | `hub.preferredDevice = device.id`, then restart | The screen says "Restart required" for exactly this |
| `onPlayTest` | Nothing exists | Ask 6 |
| `onStopTest` | Nothing exists | Ask 6 |
| `onWelcomeNext`, `onWelcomeStep`, `onFinishWelcome` | App storage | |
| `onShowFirewall` | Open the tour's firewall card | Nothing in the app or the CLI changes a Windows rule, so the screen gives the two instructions that work |
| `onApprove` | `hub.approve(request.deviceId)` | |
| `onDeny` | `hub.deny(request.deviceId)` | |
| `onSetGain` | `hub.setGain(peer.deviceId, gain)` | |
| `onSetMuted` | `hub.setMuted(peer.deviceId, muted)` | |
| `onSetAllMuted` | `hub.setAllMuted(muted)` | |
| `onSetMasterGain` | `hub.setMasterGain(gain)` | |
| `onKick` | `hub.kick(peer.deviceId)` | |
| `onForget` | `hub.forget(phone.deviceId)` | |
| `onWipeKeys` | `hub.forget` for every trusted id | Ask 7 for one call that also clears the file |
| `onOpenDevices`, `onOpenSettings`, `onOpenAdvanced`, `onOpenGallery`, `onBack` | Navigation | |
| `onSettingsChanged` | Set the mutable field, or restart | Only `bufferMs` is live, via `hub.setLowLatency` |
| `onCopyAddress` | Clipboard | |
| `onToggleRecording` | Restart with `recordPath` set or empty | Ask 8 for a call that does not need a restart |

## 5. Words and numbers the UI owns

These are not in any DTO. The adapter computes them, and the preview data shows
the shape each one should take.

- **Bytes.** `bytesLabel` is "3.1 MB", never a raw count. One decimal below a
  gigabyte, none above.
- **Uptime.** `uptimeLabel` is "2 h 14 m" for a hub, "3 min" for a session. A
  person reading it is asking "did it restart", not "what is the clock".
- **Last seen.** `lastSeen` is "just now", "40 s ago", "5 min ago", "2 h ago".
  Past a day, say the date.
- **Peak.** `level` is a moment and `peak` is a memory. Hold the peak for a few
  seconds of your own accord. Nothing in the backend does it for you, and a
  meter that only shows the present looks broken in a quiet stretch.
- **Health.** The rule to use until ask 4 lands: `offline` when not running or
  `stale`, `weak` when drops or underruns are non-zero or latency is over 250 ms,
  `good` when running with a low level, `great` when audio is moving cleanly. Ask
  4 replaces most of that arithmetic with one field.
- **Buffer.** `BmpPcSettings.bufferOptions` is Tight 40, Balanced 80, Safe 160,
  which is what `hub.setLowLatency` and `HubStartDto.buffer_ms` actually accept.
- **Quality and codec on the phone.** `BmpPhoneSettings.codecOptions` is PCM,
  Opus 96k, Opus 128k because those are the three things a person can choose:
  `prefer_opus` and `bitrate` on `SourceStartDto`. `CodecId::as_str` returns
  `pcm-f32`, `pcm-s16`, `opus`, so the label is yours to write.

## 6. Phone: every field of `BmpPhoneModel`

`source` below means `SourceController` and `st` means `source.state`, a
`SourceStateDto?`.

| Field | Source | Notes |
|---|---|---|
| `pane` | Navigation | `home`, `welcome`, `settings`, `advanced`, `gallery` |
| `welcomeStep` | App storage | |
| `phase` | `st.state` | It is `UiState::as_str()`, so it matches `BmpPhase.wire` word for word |
| `pcs` | `await source.browse(const Duration(seconds: 2))` | One `BmpFoundPc` per `FoundHubDto`. Two seconds is what the shipped page uses |
| `searched` | Your own flag | Set it when a browse returns |
| `lastPc` | The stored hub address and name | |
| `address` | The stored or typed address | |
| `addressError` | Your own parse check | The bridge takes any string |
| `sas` | `source.sas` | Six digits. Rust clears it outside `comparing code` and `waiting for approval`, so the screen never shows a code with nobody waiting on it |
| `hubName` | `st.hub` | |
| `fingerprint` | `st.fingerprint` | |
| `refusal` | `st.state == 'refused'` plus `source.reason` | Only the reason code is missing, ask 2 |
| `ended` | `st.state == 'ended'` plus `source.reason` | Ask 2 again |
| `bridgeError` | `main.dart`'s `startupError` | Already caught there, already a string |
| `captureAvailable` | `await capture.available()` | False on a phone that cannot do this |
| `captureGranted` | Your own flag after `grant()` succeeds | There is no getter |
| `captureError` | `CaptureIdentityUnavailable.message`, or the denial | |
| `level`, `peak` | The PCM blocks from `capture.listen` | RMS of the block, then hold the peak |
| `backlogMs` | `source.buffering` | `SourceStateDto.queueMs` |
| `health` | Derived today | `SourceView.health` is graded in Rust and still does not cross the bridge, ask 1 |
| `packets` | `st.packets` | |
| `bytesLabel` | `st.bytes` | |
| `codecLabel` | `st.codec` plus the bitrate you asked for | |
| `datagram` | `st.datagramBytes` | |
| `drops` | `st.droppedFrames` | Queue drops only, ask 5 for the network's |
| `settings` | Your own store | `identity` comes from `capture.identity()` |

`BmpFoundPc` from `FoundHubDto`: `name`, `host` into `address`, `port`,
`version`. `compatible` is yours to decide from `version`, and `lastSeen` comes
from the app's memory of a paired PC that is not answering.

`st.state` needs no table. Its nine words are `BmpPhase.wire`, and the tenth
variant, `searching`, is the one the UI owns because discovery has no sender state
of its own. `SourceController.live` is now `state == 'streaming'`, which is
`UiState::Streaming`: the hub's heartbeat has said it heard audio in the last tick.
So the phone cannot print Streaming while the PC hears nothing; it prints
`connected`, and the screen for that says the PC has not said it can hear you yet.

What is left of ask 1 is the grade, not the word. `SourceView.health` is now
`graded()` in `rust/bmp-networking/src/source.rs`, which forces `Offline` for
`idle`, `refused` and `ended` so a phone that has no session does not report a poor
one, and that value still stops at the bridge.

| Callback | Call |
|---|---|
| `onSearch` | `await source.browse(scanTime)`, then `hubAddress` from the pick |
| `onWelcomeNext`, `onFinishWelcome` | App storage |
| `onPickPc` | `source.connect(pc.address, port: pc.port)` |
| `onConnectAddress` | `source.connect(value)` |
| `onCancel` | `source.disconnect()` |
| `onDisconnect` | `source.disconnect()` |
| `onAllowCapture` | `capture.grant()`, `capture.start()`, `capture.listen(feed)` |
| `onStopCapture` | `capture.stop()`, and cancel the listener |
| `onCopyCode` | Clipboard |
| `onOpenSettings`, `onOpenAdvanced`, `onOpenGallery`, `onBack` | Navigation |
| `onSettingsChanged` | Store it; most of it is read at `startSource` time |
| `onForgetPc` | Clear the stored hub and the identity for it |

`source.connect` takes a hub string and an optional port, and `SourceController`
builds the `SourceStartDto` from its own ctor fields: `identity`, `deviceName`,
`platform`, `preferOpus`, `bitrate`, `approvalTimeout`. A change to any of those
means a new controller or a restart of the source, so treat them as start
parameters rather than settings.

## 7. Keys, so the old tests still find things

Every key the shipped pages use is reproduced by the new screens, with the same
rendered string, so `hub_page_test.dart` and `source_page_test.dart` can be
pointed at the new shell instead of rewritten. `pc_ui_test.dart` and
`phone_ui_test.dart` already assert most of them.

Desktop, the 17 from `hub_page.dart`:
`start-stop`, `hint`, `empty`, `listen-address`, `stats`, `low-latency`,
`startup-error`, `refresh-devices`, `device-dropdown`, `pending-<id>`,
`sas-<id>`, `allow-<id>`, `deny-<id>`, `peer-<id>`, `gain-<id>`, `mute-<id>`,
`menu-<id>`.

The new PC screens add: `hub-name`, `hub-port`, `output-lost`, `no-backend`,
`no-room`, `open-hub-warning`, `live-<id>`, `quiet-<id>`, `reconnecting-<id>`,
`paired-<id>`, `forget-<id>`, `kick-<id>`, `mute-all`, `master-gain`, `restart`,
`record`, `test-tone`, `wipe-keys`, `buffer`, `max-phones`, `require-pairing`,
`debug-log`, `open-advanced`, `finish-welcome`, `nav-<pane>`, `badge-<pane>`.

Phone, the 16 from `source_page.dart`:
`address`, `browse`, `connect`, `scanning`, `empty-hubs`, `hub-<host>:<port>`,
`sas`, `notice`, `startup-error`, `stats`, `buffering`, `capture-state`,
`capture-error`, `grant`, `disconnect`, `hint`.

The new phone screens add: `last-pc`, `link`, `silent`, `weak`, `sas-label`,
`device-name`, `keep-awake`, `auto-reconnect`, `quality`, `codec`, `bitrate`,
`buffer`, `debug-log`, `open-settings`, `advanced`, `reset`.

The `hub-<host>:<port>` key is the one to watch: the shipped page builds it from
`FoundHubDto.host` and the new one from `BmpFoundPc.address`. They render the same
string as long as the adapter puts `host` in `address` and does not append the
port there.

## 8. What the backend still lacks

In the order I would want them, with the smallest change that fixes each. None of
these are in my ownership, which is why they are here instead of in a patch. Asks
1, 4 and 5 are not my invention either: `rust/bmp-bridge/tests/hub_truth.rs` is on
the base branch and reads those fields by name, so `cargo test --workspace` fails
to compile there until they land.

1. **`SourceStateDto` should carry the phone's own grade.** The word half of this
   has landed: `state_dto` copies `view.ui.as_str()`, so `st.state` is a `UiState`
   and not a `SenderState`, and `sas` travels only while a code is worth comparing.
   `view.health` is still dropped on the way out. Add `health: String` from
   `view.health.as_str()`. It is `graded()` inside `rust/bmp-networking/src/source.rs`,
   so it already answers `Offline` for `idle`, `refused` and `ended`, which is the
   rule the phone screen wants and is currently recomputing in Dart. Until then the
   adapter guesses health from the queue and the counters, as section 5 says. The
   test already reads `first.health` off a `SourceStateDto`, plus four figures that
   row is missing beside it: `audio_age_ms`, `hub_jitter_ms`, `loss_bp`, `depth_ms`.

2. **A refusal and an end should arrive as reasons, not prose.**
   `SenderState::Rejected(RejectReason)` and `Disconnected(EndReason)` carry the
   enum, and `UiState::Refused` and `Ended` keep it, but the DTO flattens it into
   `error: String`, which `SourceController.reason` hands over as a sentence. Add
   `reason: Option<String>` from `RejectReason::as_str` or `EndReason::as_str`. The
   phone has six refusal screens and seven ending screens that are currently matched
   by reading English text. The hub side needs the same thing once per row: it knows
   which `EndReason` it fired when a peer went, and `PeerDto` has no place to say so,
   which is why `BmpPeer.endedNote` has no source.

3. **`HubStateDto.trusted` should be records, not ids.** The device store knows a
   name, a platform, and when a phone was last heard. `paired` on the PC screen
   wants exactly those three things, and today the app has to keep its own side
   store to say "Pixel 7, last heard 2 h ago".

4. **`PeerDto` should carry the hub's own grade of each source.** The hub computes
   it per slot (`rust/bmp-networking/src/hub.rs:252`, `:345`) and sends it to the
   phone in `Status.health`, then drops it on the floor on the way to Dart.
   `HubPeer` should expose it and `peer_dto` should copy it. Without it the PC
   screen guesses health from `stale`, `underruns`, and latency, which is a
   different measurement than the one the sender is graded on. The test compares the
   two words side by side, which is the whole point of item 9: one link must not get
   two grades.

5. **Sequence holes should reach Dart.** The hub counts loss in basis points
   (`Status.loss_bp`) and the sender counts queue drops
   (`SourceView.dropped_frames`), but nothing reports packets that never arrived.
   `PeerDto` has no field for it, so the PC's "dropped" number is auth failures
   standing in for the real thing. The test wants `loss_bp` on both rows, on the
   assumption the two ends can be compared.

6. **A test sound.** The welcome tour wants to play something through the endpoint
   a person just picked, and the bridge has no call that produces a sound.
   `bmp-selftest-tone.wav` exists in the repo for the CLI's own check. Either
   expose a `play_test_tone(device: String, ms: u32)` in the bridge or say so in
   the docs and the tour will drop the button.

7. **One call that forgets everything.** `onWipeKeys` is a hold-to-confirm
   control on a screen that promises a clean slate. Looping `forget` clears the
   records but not the key file, and the file is the thing a person means.

8. **`set_recording`.** Recording is chosen at `start_hub` through
   `HubStartDto.record_path` and reported afterwards, so pausing it means
   restarting the hub. A `set_recording(bool)` that works while audio is moving
   would let the advanced screen offer it as a toggle instead of a restart.

Both apps already catch a bridge that will not load:
`apps/desktop/lib/main.dart:85` and `apps/mobile/lib/main.dart:13` keep the
message as `startupError`, which is what `bridgeError` reads.

## 9. Known UI gaps, so nobody finds them by surprise

- The engine banner sits inside the hub pane on the PC and above every pane on the
  phone. On the PC a person who moves to Settings with a missing library sees a form
  that cannot save anything, with nothing saying why. Moving it to `BmpPcShell` is the
  fix, and it touches one widget and no view model.
- The phone's `drops` and `health` are guesses today, and the PC's `health` is a
  guess too. Ask 1 fixes the phone's grade, ask 4 the PC's, and both screens then
  print the number the transport actually measured. The preview data is labelled to
  make the guessing visible.
- `BmpOutputDevice.kind` picks an icon from a name match. A device with an
  unusual name gets the generic speaker glyph, which is wrong but harmless.
- The firewall screen explains and links. It cannot install a rule, because the
  packaged app is not elevated.
- The icon has no adaptive variant, so a launcher that masks to a circle crops
  the plate. `docs/DESIGN.md` section 10 keeps the full list.
- `main_preview.dart` is a harness. It should not be shipped, and it is not
  reachable from `main.dart`.

## 10. Running the tests

`flutter test` in `packages/bmp_ui`, `apps/desktop`, and `apps/mobile` runs the
component, state, and contract checks. `flutter analyze` in the same three is
clean.

The capture tests are skipped unless `BMP_SHOT_DIR` points somewhere writable.
That is what the `screens` job in `.github/workflows/gates.yml` does, and what
`docs/screenshots/README.md` describes. If a screen is added, renamed, or
dropped, that job fails until the pictures are regenerated and reviewed.

`gates.yml` was assigned to the design work, so it is the one file outside the look
that this branch edits: the `screens` job is new, and `packages/bmp_ui` joined the
`dart` job's pub get, analyze and test lists. Whoever else owns that workflow should
expect to resolve it rather than overwrite it.

Two local notes for whoever runs this on a machine with an older Flutter. The
`hub_page_test` and `source_page_test` failures about a pending Timer are the
poll timer in `HubController.startPolling` and `SourceController`, and they do not
appear on the CI toolchain. And the contract test reads
`rust/bmp-networking/src/sender.rs` as text, so it fails loudly if a state string
changes without the view model changing with it.
