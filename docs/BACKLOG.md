# Backlog

Everything the shipped app hides or leaves out because this build cannot honour it.
Each line is one deferred item from `docs/INTEGRATION.md`, with the flag that hides
it today so whoever picks it up knows where to switch the control back on.

## Bridge asks from INTEGRATION.md section 8

- Ask 3: `HubStateDto.trusted` should carry name, platform and last-heard as records, so `hub_view.dart` stops parsing `"Name (device id)"` strings.
- Ask 6: a `play_test_tone(device, ms)` call, which is the only thing standing between this build and the PC test sound.
- Ask 7: one call that forgets everything including the key file, because looping `forget` leaves the keys behind.
- Ask 8: a `set_recording(bool)` that works while the hub runs, so recording is a toggle on Advanced instead of a restart.
- Ask 2, hub half: an end reason per `PeerDto`, which is what `BmpPeer.endedNote` needs before the PC can say why a phone went quiet. The phone half landed.

## Controls hidden because nothing is behind them

- PC `features.gallery`: the Components menu is the design-system showcase, not a screen a person needs in a shipped app.
- PC `features.testTone`: no call plays a sound through the chosen endpoint (ask 6).
- PC `features.wipeKeys`: hold-to-confirm would promise a clean slate it cannot deliver (ask 7).
- Phone `features.keepAwake`: Android keeps the wake lock itself, and no setting reaches it.
- Phone `features.battery`: nothing asks the system to exempt BMP from battery optimisation.
- Phone `features.autoReconnect`: the sender reconnects on its own and no flag is read, so a switch would lie.
- Phone `features.buffer`: the source queue is fixed by the 48 kHz capture, so the slider has nothing to move.
- Phone `features.hubAddress`: a typed address in Settings has nowhere to persist; the address field on the pairing screen still works.
- Phone `features.pairedList`: the remembered PC and its paired list need app storage that this build does not have.
- Phone `features.reset`: a full reset needs the same storage plus a key-file wipe (ask 7).

## Figures the hub reports that no screen prints yet

- The phone's Advanced counters do not show the hub's `loss_bp` for this uplink; the phone cannot see its own downlink loss, so the figure would have to come back over the control channel.
- `audio_age_ms` and `jitter_ms` stay off the PC row. The row prints the grade the hub sealed from them (`health`); raw inputs belong on a diagnostics pane nobody has designed.

## What the log file does not do yet

- `bmp-cli` still logs through `env_logger` to its own stderr and writes no file; `init_logging` is only called by the two apps.
- The phone shares the log by copying its tail to the clipboard, because this build has no file picker or share sheet. An export button needs one.
- The PC copies the log next to the store file rather than asking for a folder; a directory picker is a window this app does not own.
- A line still in the writer's queue is not in an export. That is the price of a writer the audio path never waits for.

## Known gaps carried from INTEGRATION.md section 9

- `BmpOutputDevice.kind` chooses its icon by matching the device name, so an unusually named endpoint gets the generic speaker glyph.
- The firewall screen explains and links but cannot install a rule, because the packaged app is not elevated.
- The launcher icon has no adaptive variant, so a launcher that masks to a circle crops the plate. `docs/DESIGN.md` section 10 keeps the list.
