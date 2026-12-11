# BMP design system

BMP's look is a port of the feel of [Sakuga VFX](https://github.com/finktheartist/sakuga-vfx)
by Justin Finkelman, MIT licensed, to Flutter. BMP is a tool you set up once and then
ignore while it plays audio, so the screen has to be calm and readable first. The sakuga
language earns its place on the moments where something actually happens: a button that
took a press, a pairing code that got accepted, a phone that landed on the hub.

The reference lives outside this repository, cloned alongside it. Nothing from it is
vendored as a file. What was ported is the motion math and the drawing rules, restated in
`CustomPainter` and `SpringSimulation`. The katakana lettering was not ported: BMP draws
its own geometric sound-effect words, described in section 6.

## Contents

1. Reading the reference
2. Tokens
3. The drawing rules
4. Motion
5. Component map
6. Effects layer
7. Screens and states
8. Accessibility
9. Name and icon
10. Known gaps

## 1. Reading the reference

Sakuga VFX ships 30 custom elements plus a shared `core.js`. Everything interesting for a
port is in the core: a `Spring` integrator, a cel-shading helper, twelve v1 effects, and a
palette. The per-component files then compose those into a reaction.

| Reference file | What was taken from it | Where it lands |
|---|---|---|
| `core.js`, `class Spring` | Semi-implicit Euler step, sub-stepped at 8 ms, `k=300, d=20` defaults | `motion/spring.dart`, `BmpSpring` |
| `core.js`, `out / inn / back` | `1-(1-t)^3`, `t^3`, and the overshoot cubic with `2.70158 / 1.70158` | `motion/spring.dart`, `BmpEasing` |
| `core.js`, `squashy()` | Press spring `k=520, d=15` to `0.82`, volume kept by widening `0.55`, pop `k=300, d=12`, tilt `k=260, d=10` | `motion/squash.dart`, `BmpSquash` |
| `core.js`, `blob()` / `shape()` | Outline at `2 * lw` in the line colour, clip, flat shadow tone, then the light tone offset up and left | `paint/cel.dart`, `paintCel()` |
| `core.js`, `P` and `VARS` | Two flat tones plus a line, `--sk-r: 15px`, `--sk-bw: 3.2px`, `--sk-sh: 6px 7px 0` | `design/palette.dart`, `design/tokens.dart` |
| `core.js`, `add()` / `calm` | One shared clock, effects list dropped whole when `prefers-reduced-motion`, springs kept | `effects/effects_layer.dart` |
| `core.js`, effects | `puff, burst, shards, ring, splash, slash, lines, ticks, donut, wob, kira` | `effects/*.dart` |
| `making-of/`, `skills/sakuga-vfx/SKILL.md` | The beat structure and the rules in section 3 | this document |

The reference's own palette is paper white with lavender shadows. BMP keeps the structure
and swaps every value, because BMP runs dark on a Windows desktop and a phone at night.

## 2. Tokens

Colour tokens. Both columns are finished designs, not a dark theme with a light inversion.

| Token | Dark | Light | Used for |
|---|---|---|---|
| `bg` | `#121021` | `#FBFAFF` | screen behind everything |
| `surface` | `#1C1932` | `#FFFFFF` | cards, plates, sheets |
| `raised` | `#262243` | `#F1EEFD` | the light tone of a cel-shaded fill, pressed plates, track fill |
| `text` | `#F4F1FF` | `#1B1733` | body and titles |
| `muted` | `#B4ADD6` | `#575078` | secondary lines, labels, helper text |
| `line` | `#8E82D9` | `#6B5BC4` | every ink outline, every rule |
| `primary` | `#A996FF` | `#5B45D6` | the main action fill, focus ring |
| `onPrimary` | `#16112E` | `#FFFFFF` | text on `primary` |
| `accent` | `#FF7AB6` | `#C4246F` | wedges, needles, the check mark, the impact word |
| `onAccent` | `#2A0A1A` | `#FFFFFF` | text on `accent` |
| `great` | `#5BE3A8` | `#0F7A52` | health great |
| `good` | `#8FD3FF` | `#1668A8` | health good |
| `weak` | `#FFC861` | `#8A5A00` | health weak |
| `danger` | `#FF7A7A` | `#BF2B2B` | refusals, errors, destructive actions |

Three derived roles are computed, not hand picked, so they cannot drift:

- `shadow` is `raised` in dark and `#E4DEF8` in light. It is the flat hard offset under a
  plate. It is never a blur.
- `dim` is `muted`.
- `inkOnFill` is the token a filled shape draws its outline in: `line` in both themes.

Geometry and timing tokens, in `design/tokens.dart`:

| Token | Value | Source |
|---|---|---|
| `radius` | 14 dp | reference `--sk-r: 15px`, nudged to a whole dp |
| `radiusSm` | 9 dp | inner plates, pills |
| `border` | 2.4 dp | reference `--sk-bw: 3.2px`, scaled to a 1x-density phone |
| `borderHeavy` | 3.2 dp | pairing card, hero plates |
| `shadowOffset` | `Offset(5, 6)` | reference `6px 7px 0` |
| `shadowOffsetSm` | `Offset(3, 4)` | small controls |
| `shadowOffsetPressed` | `Offset(2, 2)` | the plate sinks onto its shadow |
| `gap` / `gapSm` / `gapLg` | 12 / 8 / 20 dp | |
| `tapTarget` | 48 dp | floor for every interactive bound |
| `press` | 90 ms | anticipation |
| `hit` | 130 ms | the frame where the change is true |
| `settle` | 320 ms | follow through to rest |
| `enter` | 260 ms | a thing arriving |
| `leave` | 180 ms | a thing leaving |

Type scale. One family, four weights, no italics. Uppercase is a deliberate tool, not
decoration: it is reserved for status words, the pairing code, and section labels.

| Role | Size / weight | Tracking | Case |
|---|---|---|---|
| `display` | 44 / 900 | 2.0 | as written, for the 6-digit code |
| `hero` | 26 / 800 | -0.2 | sentence |
| `title` | 18 / 700 | 0 | sentence |
| `label` | 12 / 800 | 1.4 | uppercase |
| `body` | 15 / 400 | 0 | sentence, 1.45 height |
| `meta` | 13 / 500 | 0 | sentence, `muted` |
| `mono` | 13 / 400 | 0.2 | the address and the fingerprint, `fontFeatures` tabular |

## 3. The drawing rules

These are the rules from the reference that decide whether something reads as this
language or as a Material widget with rounded corners. They are enforced in code, so a new
widget inherits them rather than re-deciding them.

1. **Two tones and a line.** Every drawn shape is one flat light tone, one flat shadow
   tone, and an outline. No gradient. No blur. `paintCel()` is the only way a plate is
   filled, and it cannot take a shader.
2. **Hard offset shadows.** Depth is a solid shape offset down and right. A plate at rest
   sits `shadowOffset` above its shadow; pressed, it sits `shadowOffsetPressed`, which is
   what makes a press feel like contact rather than a colour change.
3. **Things leave by shrinking or thinning.** An effect's opacity never animates. Width,
   radius and length do. This is why the meter drains and the toast narrows instead of
   fading.
4. **Squash keeps volume.** Squashing to `y` tall widens by `(1 - y) * 0.55`. Stretching
   thins. Nothing squashes on one axis alone.
5. **Springs, not curves,** for anything the hand moves: thumb, knob, pill, toggle. The
   smear and overshoot come from the spring's own velocity, so a fast drag smears and a
   slow one does not.
6. **Plain at rest.** No idle animation. Nothing is drawn around a control until it is
   used. The one exception is the link beads on a streaming screen, which are the readout,
   not decoration.
7. **Accent is sparse.** Wedges, needles, the confirm check and the impact word. Fills and
   outlines stay ink and paper. If a screen has two accent shapes it has one too many.
8. **Effects decorate, they never carry information.** Every state, value and code is
   readable with the effects layer switched off.
9. **Marks are drawn, not fonted.** There is no icon font in BMP. Every glyph in the set
   lives in `paint/glyph.dart` on a 24 unit grid, with the same round caps and one stroke
   weight as every plate outline, so a golden shows the real picture and a mark can take
   the ink of whatever sits behind it.
10. **Disabled means washed, not translucent.** A plate that lets light through also lets
    its own shadow through, which reads as a smudge rather than an inactive control. A
    disabled fill is mixed towards the surface colour instead of given an alpha.
11. **Ink is measured.** `bmpOn()` returns the text colour for a fill. Where neither named
    on-colour works, which is every surface, it takes whichever end of the text ramp has
    the better contrast against the fill. A label is never left to guess.

## 4. Motion

`BmpSpring` is the reference integrator ported directly: acceleration
`-k * (x - to) - d * v`, integrated in fixed 8 ms sub-steps so the result does not depend
on frame rate. That determinism is what makes the golden screenshots stable.

Named springs, with the reference values beside them:

| Name | `k` | `d` | Reference | Used by |
|---|---|---|---|---|
| `press` | 520 | 15 | `squashy` default | button squash |
| `pop` | 300 | 12 | `squashy` `pop` | release overshoot, check mark |
| `tilt` | 260 | 10 | `squashy` `tilt` | lean on a fast release |
| `glide` | 300 | 20 | `Spring` default | picker pill, sheet, toast |
| `snap` | 520 | 17 | `toggle.js` | knob travel, stepper digit |
| `needle` | 260 | 10 | `dial.js` | meter needle, level bar |

Press beats, in the order a key animator would cut them. Every button in BMP follows this,
and a screen that shows a button mid-reaction should be caught at the hit frame.

1. **Anticipation**, 90 ms: squash to 0.82 tall, widen to 1.10, shadow collapses from
   `Offset(5, 6)` to `Offset(2, 2)`.
2. **Hit**, the frame the action is true: invert to the secondary tone for one frame, fire
   one `burst` behind the plate, spawn `ticks` at the pointer.
3. **Follow through**: `puff` off two corners, the impact word leaves up and to the right,
   thinning as it goes.
4. **Settle**: the pop spring crosses 1.0 once and comes to rest.

Reduced motion (`BmpMotion.scale == 0`) changes all of this to: the state updates on
pointer up, no spring, no effects, no squash. Toggles, sliders and pickers still move, but
by discrete steps rather than travel.

## 5. Component map

BMP owns the components below in `packages/bmp_ui`. The middle column is the reference control
this one borrows its reaction from; the right column is what BMP adds or drops, because a
pairing screen is not a marketing page.

| BMP component | Sakuga VFX source | Reaction BMP ports | BMP specific |
|---|---|---|---|
| `BmpButton` | `button` | Squash on press, one-frame invert on hit, burst behind, puffs off the corners, `DON` word | `danger` tone takes `danger` not `accent`; a disabled plate has no shadow at all |
| `BmpIconButton` | `button`, secondary variant | Small squash, three wedges, no word | 48 dp bound on a 32 dp plate |
| `BmpHoldButton` | `hold-button` | Inward speed lines and levitating debris while held, stress cracks near the end, shatter burst and `ZUZA` on confirm | used once: "Hold to stop the hub" |
| `BmpToggle` | `toggle` | Knob smears across on the `snap` spring, slams the far wall and throws a `splash`, track floods behind it | 43 painted frames became one spring plus a smear; no frame sheet is ported |
| `BmpSlider` | `slider` | Thumb stretches into a teardrop along its own velocity, lags the pointer on a spring, cumulus `puff` trail while dragging fast, `slash` flies ahead on release | gain stops at a detent at 1.0 and clicks `KACH` |
| `BmpStepper` | `stepper` | Digit launches upward on flat afterimage echoes with vertical motion lines, `KACH` | holds repeat; used for buffer and bitrate in advanced |
| `BmpCard` | the plate CSS (`--sk-card`, `--sk-bw`, `--sk-sh`) | Nothing animated; this is the ink outline, the two-tone fill and the hard shadow that everything else sits on | `BmpCard` is the only widget allowed to draw a shadow, so every plate agrees |
| `BmpDeviceRow` | `radio` | Dot springs in on selection, fan of wedges, one `puff` and a hollow `PON` | carries a `Health` pill and a level meter, so the row is taller than a radio |
| `BmpPicker` | `select` | Katana `slash` slices the seam open, options fan on smear frames, `donut` on snap shut | a desktop `BmpPicker` opens a menu; a phone one opens a `BmpSheet` |
| `BmpTextField` | `input` | A `puff` kicks up at the caret on every keystroke | one field only, the manual PC address; dust is off on the address keypad |
| `BmpDialog` | `dialog` | Sky-drops on a vertical smear into a `splash` crater, dismisses upward through a `slash` zip | modal barrier is `bg` at 78 percent, never a blur |
| `BmpSheet` | `popover` | Seam `puff` then an unfurl, roll-up into a hollow smoke ring | the phone surface for every choice the desktop shows inline |
| `BmpToast` | `toast`, `notify-stack` | Streaks in as a smear, lands in dust with `ZUZA`, leaves by shrinking | stacked, newest at the thumb side, swipe to dismiss |
| `BmpBanner` | `progress`, static parts | Flat two-tone plate with an ink outline and a leading shape; no idle motion | four tones: info, weak, danger, great |
| `BmpPairingCode` | `otp` | Escalating stamp hits as digits confirm, then a full-row combo finisher and a `burst` | six digits, not four; the digit boxes are the SAS read, and both apps draw the same component |
| `BmpStatusPill` | `agent-status` | State word plus a drawn shape; a change fires one `puff` and a wedge fan | the shape differs per state rather than only the colour, see section 7 |
| `BmpLinkMeter` | `notify-stack` contrails, `slider` cumulus trail | Beads travel the phone-to-PC path at packet rate; they thin out when the queue drains and stall when it does | this is BMP's readout, not an effect: quiet link means few beads, weak link means beads that bunch up |
| `BmpAudioLevel` | `dial` | Needle shake grows with level, live sparks past the ceiling, redline arc fills as it climbs | drawn as a bar with a peak-hold cap rather than a tachometer |
| `BmpEmptyState` | the gallery's caption blocks | Nothing animates; a drawn glyph, one line of plain words, one action | |
| `BmpSpinner` | `progress` storm cloud | A plate outline orbits on its own ink line, no cloud | only while a call is in flight, never as decoration |
| `BmpFxLayer` | the fixed `canvas.sakuga-fx`, `add()`, `tick()` | One overlay above the tree, pointer-transparent, one shared clock, whole list dropped for reduced motion | |

Deliberately not ported: `dropzone`, `command`, `composer`, `swipe-deck`, `sortable`,
`star-rating`, `rating`, `tabs`, `accordion`, `copy`, `pull-refresh`. BMP has no such
control. `tabs` and `accordion` were the closest calls; the settings and advanced screens
use `BmpCard` sections instead, because a tab bar would hide the one number a person is
looking for.

## 6. Effects layer

Twelve effects, ported to `CustomPainter`. Each is a plain immutable record plus a draw
function taking a `Canvas` and normalised progress `k` in `0..1` and elapsed `t`. All are
drawn in page coordinates on a single overlay, and all obey rule 3: they shrink, they do
not fade.

| Effect | Reference defaults | Port |
|---|---|---|
| `puff` | `n=5, size=13, vy=-18, life=0.8` | lobe cluster through `blob()`, `back()` grow in, cubic shrink out, arcs above 6.5 dp |
| `burst` | `r=44, spikes=13, life=0.34` | spiky star in the shadow tone plus a larger hollow star plus 8 accent pins, exactly as `burst()` layers them |
| `shards` | `n=7, speed=190, grav=420` | cube, frustum and pyramid meshes with the reference's normal-ranked three-tone face fill |
| `slash` | `len=110, ang=-0.5, thick=15` | crescent sweep between two arcs, accent outside, light core inside, ink edge |
| `ticks` | `n=3, r=16, len=9, fan=0.42` | three accent wedges pushed outward and thinned |
| `ring` | `rx=40, ry=12, w=5` | ellipse, stroke thins to nothing |
| `donut` | `r=20, tilt=-0.25` | smoke ring with a hole that widens with `k`, even-odd fill |
| `splash` | `w=34, h=26` | seven plumes plus droplets stretched along their own velocity |
| `lines` | `n=7, dir=pi, len=46` | speed lines, each with its own delay, thinning as they run |
| `wob` | `dir=1, r=16` | two arcs either side, line width decays |
| `kira` | `r=9` | four point glint, rotates on a sine |
| `word` | `sfx(name, size=68, rot=-0.12)` | BMP lettering, below |

`shards` and `splash` were cut down rather than dropped: the reference draws 3D meshes
with per-face lighting, which is right for a hero control and too loud inside a device
row. In BMP they fire only on full-screen confirmations.

### Lettering

The reference traces 38 painted katakana words into vector paths. BMP does not reuse that
art. It draws its own words from a stroke alphabet in `effects/lettering.dart`: eleven
letters and an exclamation mark, each a list of polylines on a 6 by 8 grid, rendered in
three passes, an ink stroke at `2.4` times the body width, then the accent tone at body
width, then a light highlight offset up and left. It is the same two-tone-plus-a-line
recipe as everything else, and it is deterministic, which the traced sprites are only
because they were baked once offline.

Six words, one per reaction, matching the reference's six sounds.

| Word | Reference | BMP fires it on |
|---|---|---|
| `DON` | ドン, impact | an action that changed something real: Allow, Deny, Start, Stop |
| `KACH` | カチッ, click | a detent: toggle wall, gain detent, stepper step |
| `PON` | ポン, pop | an item added: a phone found, a device selected |
| `SHU` | シュッ, swish | an item leaving: Forget, dismiss, sheet rolled up |
| `ZUZA` | ズザッ, skid | an arrival with weight: a toast landing, a screen entering |
| `GO` | ゴゴゴゴ, rumble | a link under load: weak health, backlog growing |

A word never repeats within one reaction, never fires on a state the user did not cause,
and is always the accent tone on an ink outline at `rot = -0.12` rad.

## 7. Screens and states

State names come from `rust/bmp-networking/src/sender.rs`, which is the contract, checked
by `apps/mobile/test/contract_test.dart`.

`UiState`: `idle`, `connecting`, `comparing code`, `waiting for approval`, `connected`,
`streaming`, `reconnecting`, `refused`, `ended`. Each `BmpPhase` variant is named after the
Rust one, so `comparingCode`, and carries its wire string beside it. The UI side adds
`searching`, which discovery needs and the sender has no opinion about. "Connected but
quiet" is not a tenth state: it is `connected` with a level near zero, so a silent sender
never looks like a broken link. `UiState::shows_pairing_code()` is reproduced exactly: the
code is on screen only in `comparingCode` and `waitingForApproval`.

`Health`: `great`, `good`, `weak`, `offline`, in the reference's ordering sense, and drawn
as a word plus a distinct shape so a colour-blind person and a screen reader both get the
state. `Health::as_str()` in `rust/bmp-common/src/health.rs` fixes the spelling; the
screenshot goldens depend on it.

Refusal copy, one screen per reason, from `RejectReason`:

| `RejectReason` | Headline | What the person does |
|---|---|---|
| `NotPaired` | This PC does not know this phone | Find the PC again and have it press Allow |
| `KeyChanged` | This phone has a new key | Forget the PC and pair from both sides |
| `Busy` | The PC is already busy | Pick another PC or wait for a slot |
| `VersionMismatch` | The two apps disagree | Update both apps |
| `RateLimited` | Too many tries | Wait a minute, then one retry |
| `UpdateRequired` | One app is too old | Update both apps |

End copy, from `EndReason`: `Denied`, `Kicked`, `Timeout`, `Expired`, `HubStopping`,
`Replaced`, `Unknown`. Each names which side ended it and whether a retry would work.

Phone screens: welcome, open BMP on your PC, searching, one PC found, several found, none
found with manual address, connecting, compare code, waiting for approval, capture
explainer, capture denied, connected but quiet, streaming, silent audio warning, weak
health, reconnecting, a screen per refusal, ended, returning user, settings, advanced.
Plus a banner over any of them when the native engine will not load, because a shell
that starts without it has to say so rather than show dead buttons.

PC screens: welcome, choose output with test sound, firewall help, waiting for a phone,
approve a pairing code, one through four phones, a phone muted, a phone paused, weak
health, reconnecting, output device lost, paired devices with last seen and Forget,
settings, advanced. The same engine banner sits above the hub pane.

Copy rules. Plain words, second person, one instruction visible at a time. Never "error",
"failed", "invalid" without a next step in the same breath. Numbers keep their units. A
count of phones is a count of phones, not "N peers".

## 8. Accessibility

- **Reduced motion.** `BmpMotion` reads `accessibilityKeepAlive` plus the platform
  `reduceMotion` setting; at zero the effects list is empty and every spring is replaced by
  an instant step. Same as the reference: `calm` drops the canvas, keeps the state change.
- **Contrast.** Checked in `theme_test.dart` against WCAG 2.1 AA, 4.5:1 for body and 3:1
  for the code and large text, in both themes. `muted` on `bg` is the tightest pair and
  clears it in both.
- **Touch targets.** 48 dp minimum on every interactive bound, asserted by a test that walks
  the gallery and hits `semantics` flags rather than eyeballing sizes.
- **Screen reader.** Every status pill, health shape, meter, code and refusal announces its
  words, not its colours. `BmpStatusPill` carries an explicit label; drawn shapes are
  `excludeSemantics` with the text beside them doing the work.
- **Keyboard, on Windows.** Tab reaches every control in reading order, arrow keys move a
  slider, a picker and a stepper, Enter and Space press a button, Escape closes a sheet and
  a dialog. Focus is a 2.5 dp `primary` ring at 3 dp offset, drawn outside the plate so it
  survives the shadow.
- **Text scaling.** Layouts are tested at 1.0 and 1.3 scale; plates grow with their
  content instead of clipping it.

## 9. Name and icon

The app is **BMP**, in caps, everywhere a person sees it: the launcher label,
the window title, the header on the welcome screen. Not `bmp_desktop`, not
Bluetooth Multipoint. The expansion belongs in the README, not on a button.

- Android: `android:label` in `apps/mobile/android/app/src/main/AndroidManifest.xml`.
- Windows: the caption in `apps/desktop/windows/runner/main.cpp`, and
  `ProductName` plus `FileDescription` in `Runner.rc`. The executable is still
  `bmp_desktop.exe`, because the build scripts and the release zip name it.
- The package names in the two pubspecs stay `bmp_desktop` and `bmp_mobile`.
  They are import paths, not branding.

The mark is a phone sending sound outward, which is the whole product, drawn
from the same tokens as the screens: dark plate, ink outline, one hard offset
shadow, three arcs with the outer one in the accent. It is generated, not
painted by hand, so it cannot drift from the palette without somebody choosing
to:

```sh
python packages/bmp_ui/tool/make_icons.py
```

That writes the five Android densities and `app_icon.ico` for the Windows
runner. The drawing is at 1024 and resampled, because an arc stroked at 48 px is
a staircase. Below about 32 px the arcs stop resolving and the phone silhouette
carries the icon, which is why the silhouette is thick and the outline is the
brightest thing on the plate.

The launch background is the palette background, in `res/values/colors.xml` and
`res/values-night/colors.xml`. Android paints the window before Flutter draws a
frame, so a white flash on a dark app is a flash the design system cannot take
back.

## 10. Known gaps

- The typeface is Roboto, bundled so CI renders real glyphs. A display face with a brush
  or marker cut would carry the language much further; that needs an asset decision, so it
  is recorded here rather than made silently. The lettering deliberately does not depend on
  it.
- The reference toggle is 43 hand-painted frames. BMP's toggle is a spring plus a smear,
  which is the same shape of motion but not the same weight of drawing. A painted frame
  sheet is the upgrade path if one is ever wanted.
- The 3D debris in `yutaponCubes`, `smokePlume`, `capeVortex` and the other v2 effects are
  not ported. They are loud enough to be a project of their own and BMP has no screen that
  needs a crater.
- The icon has no adaptive (foreground and background layer) variant, so a launcher that
  masks to a circle or a squircle crops the plate rather than the mark. The mark sits inside
  the middle 70% so nothing important is lost, but the rounded plate becomes a circle.
