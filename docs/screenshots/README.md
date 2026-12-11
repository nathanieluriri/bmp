# Screenshots

Every picture here is rendered by a test, not taken by hand. They are the
review surface for the look: a change to a screen is approved by looking at its
picture, and `gates.yml` fails if this folder and what the screens render stop
matching.

90 files, named `<where>-<stage>-<theme>.png`:

- `gallery-*`, `dialog-*`, `sheet-*`, `toast-*` from `packages/bmp_ui`, 8
- `pc-*` for the 19 PC stages from `apps/desktop`, 38
- `phone-*` for the 22 phone stages from `apps/mobile`, 44

Each is captured in both themes with the real fonts loaded, so a missing
font file fails the capture rather than producing a picture of boxes.

## Regenerating

Point `BMP_SHOT_DIR` at this folder and run the three capture tests. The tests
are skipped when the variable is unset, which is why `flutter test` on its own
does not touch these files.

```sh
(cd packages/bmp_ui && BMP_SHOT_DIR=../../docs/screenshots flutter test test/screenshots_test.dart)
(cd apps/desktop    && BMP_SHOT_DIR=../../docs/screenshots flutter test test/screenshots_test.dart)
(cd apps/mobile     && BMP_SHOT_DIR=../../docs/screenshots flutter test test/screenshots_test.dart)
```

Look at what came out before committing it. Bytes are not reproducible between
machines, so the gate compares names and a human compares pictures.
