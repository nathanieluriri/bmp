# Screenshots

Every picture here is rendered by a test, not taken by hand. They are the
review surface for the look: a change to a screen is approved by looking at its
picture, and `gates.yml` fails if this folder and what the screens render stop
matching.

86 files, named `<where>-<stage>-<theme>.png`:

- `gallery-*`, `dialog-*`, `sheet-*`, `toast-*` from `packages/bmp_ui`
- `pc-*` for the 18 main PC stages from `apps/desktop`
- `phone-*` for the 21 phone stages plus the refusal and ending variants from
  `apps/mobile`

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
