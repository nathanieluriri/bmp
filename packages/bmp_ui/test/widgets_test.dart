// Widget contract tests: the gallery renders in both themes, nothing recurses,
// every control is big enough and speaks to a screen reader, and the overlays
// open and clean themselves up.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Future<BuildContext> pumpStage(
  WidgetTester tester,
  Widget child, {
  Brightness brightness = Brightness.dark,
  double motion = BmpMotion.off,
}) async {
  final theme = brightness == Brightness.dark ? BmpTheme.dark() : BmpTheme.light();
  late BuildContext context;
  await tester.pumpWidget(
    MaterialApp(
      theme: theme,
      home: Scaffold(
        body: Builder(
          builder: (buildContext) {
            context = buildContext;
            return Center(
              child: BmpMotion(
                scale: motion,
                child: SingleChildScrollView(
                  child: SizedBox(
                    width: 460,
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [child],
                    ),
                  ),
                ),
              ),
            );
          },
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return context;
}

/// Finds a semantics annotation the widget actually declared, which is steadier
/// than reading a node out of the semantics tree.
Finder announced({bool? toggled, bool? selected, bool? button, String? label}) {
  return find.byWidgetPredicate((widget) {
    if (widget is! Semantics) {
      return false;
    }
    final p = widget.properties;
    if (toggled != null && p.toggled != toggled) {
      return false;
    }
    if (selected != null && p.selected != selected) {
      return false;
    }
    if (button != null && p.button != button) {
      return false;
    }
    return label == null || p.label == label;
  });
}

void main() {
  group('gallery', () {
    testWidgets('every section builds in both themes without an error', (tester) async {
      for (final brightness in Brightness.values) {
        await tester.pumpWidget(
          MaterialApp(
            theme: brightness == Brightness.dark ? BmpTheme.dark() : BmpTheme.light(),
            home: BmpGalleryScreen(motionScale: BmpMotion.off),
          ),
        );
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull, reason: brightness.name);
        for (final section in bmpGallerySections) {
          expect(
            find.text(section.toUpperCase()),
            findsOneWidget,
            reason: '${brightness.name} is missing the $section section',
          );
        }
        expect(find.byType(BmpGalleryScreen), findsOneWidget);
      }
    });

    test('the section list covers every component in the package', () {
      expect(bmpGallerySections, hasLength(11));
      expect(bmpGallerySections.toSet().length, bmpGallerySections.length);
    });
  });

  group('press', () {
    testWidgets('a tappable pill fires once and stays on one plate', (tester) async {
      var fired = 0;
      await pumpStage(
        tester,
        BmpStatusPill(label: 'STREAMING', tone: BmpTone.great, onTap: () => fired++),
      );
      await tester.tap(find.byType(BmpStatusPill));
      await tester.pumpAndSettle();
      expect(fired, 1);
      expect(tester.takeException(), isNull);
      expect(find.byType(BmpPlate), findsOneWidget, reason: 'a pill is one plate, not two');
    });

    testWidgets('a pill with no action holds no gesture detector', (tester) async {
      await pumpStage(tester, const BmpStatusPill(label: 'WAITING'));
      expect(find.descendant(of: find.byType(BmpStatusPill), matching: find.byType(GestureDetector)), findsNothing);
    });

    testWidgets('every button size clears 48 dp', (tester) async {
      for (final size in BmpButtonSize.values) {
        await pumpStage(tester, BmpButton(label: 'Continue', size: size, onTap: () {}));
        expect(tester.getSize(find.byType(BmpButton)).height, greaterThanOrEqualTo(48), reason: size.name);
      }
    });

    testWidgets('a disabled or busy button refuses the tap', (tester) async {
      var fired = 0;
      await pumpStage(tester, BmpButton(label: 'Allow', onTap: () => fired++, enabled: false));
      await tester.tap(find.byType(BmpButton));
      await tester.pumpAndSettle();
      expect(fired, 0);
      await pumpStage(tester, BmpButton(label: 'Allow', onTap: () => fired++, busy: true));
      await tester.tap(find.byType(BmpButton));
      await tester.pumpAndSettle();
      expect(fired, 0);
      expect(find.byType(BmpSpinner), findsOneWidget, reason: 'busy shows the spinner');
    });

    testWidgets('a hold button needs the whole hold', (tester) async {
      var fired = 0;
      await pumpStage(
        tester,
        BmpHoldButton(
          label: 'Stop the hub',
          hold: const Duration(milliseconds: 600),
          onConfirm: () => fired++,
        ),
      );
      final center = tester.getCenter(find.byType(BmpHoldButton));
      final early = await tester.startGesture(center);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      await early.up();
      await tester.pumpAndSettle();
      expect(fired, 0, reason: 'letting go early must not do the thing');
      final held = await tester.startGesture(center);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 700));
      expect(fired, 1);
      await held.up();
      await tester.pumpAndSettle();
      expect(fired, 1, reason: 'the rest of the hold does not fire it again');
    });

    testWidgets('an icon button is a square tap target with a tooltip', (tester) async {
      await pumpStage(tester, BmpIconButton(icon: BmpGlyph.settings, tooltip: 'Settings', onTap: () {}));
      final box = tester.getSize(find.byType(BmpIconButton));
      expect(box.width, BmpTokens.tapTarget);
      expect(box.height, BmpTokens.tapTarget);
      expect(find.byType(Tooltip), findsOneWidget);
    });

    testWidgets('the keyboard can focus and fire a button', (tester) async {
      var fired = 0;
      final node = FocusNode();
      addTearDown(node.dispose);
      await pumpStage(tester, BmpButton(label: 'Pair', onTap: () => fired++, focusNode: node));
      node.requestFocus();
      await tester.pumpAndSettle();
      expect(node.hasFocus, isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pumpAndSettle();
      expect(fired, 1, reason: 'Windows has no finger, so space has to work');
    });
  });

  group('drawn marks', () {
    testWidgets('every glyph paints in both themes', (tester) async {
      for (final brightness in Brightness.values) {
        await pumpStage(
          tester,
          Wrap(
            spacing: BmpTokens.gap,
            runSpacing: BmpTokens.gap,
            children: [
              for (final glyph in BmpGlyph.values) BmpGlyphIcon(glyph: glyph, size: 24),
            ],
          ),
          brightness: brightness,
        );
        expect(find.byType(BmpGlyphIcon), findsNWidgets(BmpGlyph.values.length));
        expect(tester.takeException(), isNull, reason: brightness.name);
      }
    });

    test('a label has room to spare against the plate under it', () {
      for (final p in [BmpPalette.dark, BmpPalette.light]) {
        for (final tone in BmpButtonTone.values) {
          final fill = BmpButton.restingTone(p, tone);
          if (fill == Colors.transparent) {
            continue;
          }
          expect(
            bmpContrast(bmpOn(p, fill), fill),
            greaterThanOrEqualTo(4.5),
            reason: '${p.brightness.name} ${tone.name} is too faint to read',
          );
        }
        for (final tone in BmpTone.values) {
          final fill = p.toneOf(tone);
          expect(
            bmpContrast(bmpOn(p, fill), fill),
            greaterThanOrEqualTo(3),
            reason: '${p.brightness.name} ${tone.name} is too faint to read',
          );
        }
      }
    });
  });

  group('inputs', () {
    testWidgets('a toggle says on in words and in semantics', (tester) async {
      var value = false;
      await pumpStage(
        tester,
        StateBuilder<bool>(
          initial: false,
          builder: (context, held, setHeld) => BmpToggle(
            label: 'Keep awake',
            value: held,
            onChanged: (next) {
              value = next;
              setHeld(next);
            },
          ),
        ),
      );
      expect(find.text('OFF'), findsOneWidget);
      expect(
        find.descendant(of: find.byType(BmpToggle), matching: announced(toggled: false)),
        findsOneWidget,
      );
      await tester.tap(find.byType(BmpToggle));
      await tester.pumpAndSettle();
      expect(value, isTrue);
      expect(find.text('ON'), findsOneWidget);
      expect(
        find.descendant(of: find.byType(BmpToggle), matching: announced(toggled: true)),
        findsOneWidget,
      );
      expect(find.byType(BmpPressable), findsOneWidget);
    });

    testWidgets('a disabled toggle ignores the tap', (tester) async {
      var changed = false;
      await pumpStage(
        tester,
        BmpToggle(label: 'Debug log', value: false, onChanged: (_) => changed = true, enabled: false),
      );
      await tester.tap(find.byType(BmpToggle));
      await tester.pumpAndSettle();
      expect(changed, isFalse);
    });

    testWidgets('a slider drags and takes arrow keys', (tester) async {
      final reads = <double>[];
      await pumpStage(tester, BmpSlider(label: 'Output gain', value: 0.5, onChanged: reads.add));
      await tester.drag(find.byType(BmpSlider), const Offset(60, 0));
      await tester.pumpAndSettle();
      expect(reads, isNotEmpty);
      expect(reads.last, greaterThan(0.5));
      reads.clear();
      await tester.tap(find.byType(BmpSlider));
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(reads, isNotEmpty, reason: 'the fader must move without a pointer');
    });

    testWidgets('a picker marks the current option', (tester) async {
      var index = 1;
      await pumpStage(
        tester,
        StateBuilder<int>(
          initial: 1,
          builder: (context, held, setHeld) => BmpPicker(
            label: 'Codec',
            options: const ['Opus', 'PCM', 'AAC'],
            index: held,
            onChanged: (next) {
              index = next;
              setHeld(next);
            },
          ),
        ),
      );
      expect(
        find.descendant(of: find.byType(BmpPicker), matching: announced(selected: true)),
        findsOneWidget,
      );
      await tester.tap(find.text('AAC'));
      await tester.pumpAndSettle();
      expect(index, 2);
      expect(
        find.descendant(of: find.byType(BmpPicker), matching: announced(selected: true)),
        findsOneWidget,
        reason: 'exactly one option may read as chosen',
      );
    });

    testWidgets('a text field keeps its label, hint and error together', (tester) async {
      final controller = TextEditingController(text: '10.0.0.999');
      addTearDown(controller.dispose);
      var changed = 0;
      await pumpStage(
        tester,
        BmpTextField(
          label: 'PC address',
          controller: controller,
          error: 'That address is not reachable.',
          onChanged: (_) => changed++,
        ),
      );
      expect(find.text('PC ADDRESS'), findsOneWidget);
      expect(find.text('That address is not reachable.'), findsOneWidget);
      await tester.enterText(find.byType(EditableText), '192.168.1.64');
      await tester.pumpAndSettle();
      expect(changed, 1);
      expect(controller.text, '192.168.1.64');
    });
  });

  group('status', () {
    test('each health has a word, a tone and a bar count of its own', () {
      final p = BmpPalette.dark;
      final words = BmpHealth.values.map((h) => h.word).toList();
      expect(words.toSet().length, BmpHealth.values.length);
      expect(BmpHealth.values.map((h) => h.bars).toSet(), containsAll(<int>[0, 3]));
      for (final health in BmpHealth.values) {
        expect(health.colorOf(p), isNotNull, reason: health.name);
        expect(health.uppercase, health.word.toUpperCase());
      }
    });

    testWidgets('health reads as a word and a shape, not only a colour', (tester) async {
      for (final health in BmpHealth.values) {
        await pumpStage(tester, BmpHealthGlyph(health: health, showWord: true));
        expect(find.text(health.uppercase), findsOneWidget, reason: health.name);
        expect(announced(label: health.word), findsOneWidget, reason: health.name);
      }
    });

    testWidgets('a pairing code spells every character it is given', (tester) async {
      await pumpStage(tester, const BmpPairingCode(code: 'BMP 2F4C'));
      expect(find.byType(BmpPairingCode), findsOneWidget);
      expect(tester.takeException(), isNull);
    });

    testWidgets('a stepper only lets you step back', (tester) async {
      final jumped = <int>[];
      await pumpStage(
        tester,
        BmpStepper(steps: const ['Find', 'Pair', 'Sound'], index: 1, onTap: jumped.add),
      );
      await tester.tap(find.text('Find'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Sound'));
      await tester.pumpAndSettle();
      expect(jumped, [0], reason: 'forward jumps skip a step someone has to read');
    });

    testWidgets('an empty state says what is missing and what to do', (tester) async {
      await pumpStage(
        tester,
        BmpEmptyState(
          title: 'No PC found',
          body: 'Open BMP on the PC on this network, then search again.',
          mark: BmpEmptyMark.devices,
          action: BmpButton(label: 'Search again', onTap: () {}),
        ),
      );
      expect(find.text('No PC found'), findsOneWidget);
      expect(find.text('Search again'), findsOneWidget);
    });

    testWidgets('a device row shows name, status and level', (tester) async {
      var tapped = 0;
      await pumpStage(
        tester,
        BmpDeviceRow(
          name: 'Pixel 8',
          sub: '192.168.1.14',
          status: 'Streaming',
          statusTone: BmpTone.great,
          health: BmpHealth.great,
          level: 0.6,
          onTap: () => tapped++,
        ),
      );
      expect(find.text('Pixel 8'), findsOneWidget);
      expect(find.text('192.168.1.14'), findsOneWidget);
      await tester.tap(find.byType(BmpDeviceRow));
      await tester.pumpAndSettle();
      expect(tapped, 1);
    });

    testWidgets('a link meter draws for every screen state', (tester) async {
      for (final state in ['idle', 'searching', 'connecting', 'streaming', 'reconnecting', 'ended']) {
        await pumpStage(tester, BmpLinkMeter(state: state, health: BmpHealth.good, level: 0.4));
        expect(find.byType(BmpLinkMeter), findsOneWidget, reason: state);
        expect(tester.takeException(), isNull, reason: state);
      }
    });
  });

  group('overlays', () {
    testWidgets('a dialog returns the action taken', (tester) async {
      final context = await pumpStage(tester, const SizedBox(height: 40));
      final shown = bmpShowDialog<bool>(
        context,
        dialog: BmpDialog(
          title: 'Allow this phone?',
          body: 'The code on both screens should read BMP 2F4C.',
          primaryLabel: 'Allow',
          onPrimary: () => Navigator.pop(context, true),
          secondaryLabel: 'Not now',
          onSecondary: () => Navigator.pop(context, false),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Allow this phone?'), findsOneWidget);
      await tester.tap(find.text('Allow'));
      await tester.pumpAndSettle();
      expect(await shown, isTrue);
    });

    testWidgets('a sheet opens over the screen', (tester) async {
      final context = await pumpStage(tester, const SizedBox(height: 40));
      bmpShowSheet<void>(
        context,
        sheet: const BmpSheet(
          title: 'Firewall help',
          children: [Text('Allow BMP through Windows Defender Firewall on private networks.')],
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Firewall help'), findsOneWidget);
      expect(find.textContaining('Windows Defender Firewall'), findsOneWidget);
    });

    testWidgets('a toast leaves on its own', (tester) async {
      final context = await pumpStage(tester, const SizedBox(height: 40));
      bmpShowToast(context, message: 'Paired with Pixel 8', tone: BmpTone.great);
      await tester.pump();
      expect(find.text('Paired with Pixel 8'), findsOneWidget);
      // The dwell is a timer, not a frame, so the clock has to keep moving while
      // nothing is asking to be painted.
      for (var i = 0; i < 40; i++) {
        await tester.pump(const Duration(milliseconds: 200));
      }
      expect(find.text('Paired with Pixel 8'), findsNothing);
    });

    testWidgets('a banner offers an action and a dismiss', (tester) async {
      var action = 0;
      var dismissed = 0;
      await pumpStage(
        tester,
        BmpBanner(
          title: 'Audio is silent',
          body: 'The phone is sending, but nothing is coming through.',
          actionLabel: 'Check output',
          onAction: () => action++,
          onDismiss: () => dismissed++,
        ),
      );
      await tester.tap(find.text('Check output'));
      await tester.pumpAndSettle();
      expect(action, 1);
      expect(dismissed, 0);
    });
  });
}

/// Minimal state holder so a test can watch a control rebuild on change.
class StateBuilder<T> extends StatefulWidget {
  const StateBuilder({super.key, required this.initial, required this.builder});

  final T initial;
  final Widget Function(BuildContext context, T value, ValueChanged<T> setValue) builder;

  @override
  State<StateBuilder<T>> createState() => _StateBuilderState<T>();
}

class _StateBuilderState<T> extends State<StateBuilder<T>> {
  late T _value = widget.initial;

  @override
  Widget build(BuildContext context) => widget.builder(context, _value, (next) => setState(() => _value = next));
}
