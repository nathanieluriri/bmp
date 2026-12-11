// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('palette', () {
    for (final p in [BmpPalette.dark, BmpPalette.light]) {
      final which = p.isDark ? 'dark' : 'light';

      test('$which body text clears AA on every plate it sits on', () {
        expect(bmpContrast(p.text, p.bg), greaterThanOrEqualTo(4.5));
        expect(bmpContrast(p.text, p.surface), greaterThanOrEqualTo(4.5));
        expect(bmpContrast(p.text, p.raised), greaterThanOrEqualTo(4.5));
      });

      test('$which muted text clears AA on every plate it sits on', () {
        expect(bmpContrast(p.muted, p.bg), greaterThanOrEqualTo(4.5));
        expect(bmpContrast(p.muted, p.surface), greaterThanOrEqualTo(4.5));
      });

      test('$which solid controls clear AA against their own label colour', () {
        expect(bmpContrast(p.onPrimary, p.primary), greaterThanOrEqualTo(4.5));
        expect(bmpContrast(p.onAccent, p.accent), greaterThanOrEqualTo(4.5));
      });

      test('$which status colours clear AA as text on the surface', () {
        expect(bmpContrast(p.great, p.surface), greaterThanOrEqualTo(4.5));
        expect(bmpContrast(p.good, p.surface), greaterThanOrEqualTo(4.5));
        expect(bmpContrast(p.weak, p.surface), greaterThanOrEqualTo(4.5));
        expect(bmpContrast(p.danger, p.surface), greaterThanOrEqualTo(4.5));
      });

      test('$which an ink outline is distinguishable from the plate it bounds', () {
        expect(bmpContrast(p.line, p.surface), greaterThanOrEqualTo(2.2));
      });
    }

    test('toneOf reaches a colour for every tone', () {
      for (final tone in BmpTone.values) {
        expect(BmpPalette.dark.toneOf(tone), isNot(BmpPalette.light.toneOf(tone)));
      }
      expect(BmpPalette.dark.toneOf(BmpTone.neutral), BmpPalette.dark.muted);
    });
  });

  group('theme', () {
    testWidgets('both themes build and carry the type scale', (tester) async {
      for (final brightness in Brightness.values) {
        late ThemeData theme;
        await tester.pumpWidget(
          Builder(
            builder: (context) {
              theme = BmpTheme.build(brightness);
              return const SizedBox();
            },
          ),
        );
        final p = BmpPalette.of(brightness);
        expect(theme.scaffoldBackgroundColor, p.bg);
        expect(theme.textTheme.displayLarge?.fontSize, BmpType.display(p).fontSize);
        expect(theme.textTheme.bodyMedium?.fontFamily, BmpType.family);
        expect(theme.splashFactory, NoSplash.splashFactory);
      }
    });

    testWidgets('bmpPalette follows the ambient theme', (tester) async {
      BmpPalette? seen;
      await tester.pumpWidget(
        MaterialApp(
          theme: BmpTheme.light(),
          darkTheme: BmpTheme.dark(),
          themeMode: ThemeMode.dark,
          home: Builder(builder: (context) {
            seen = bmpPalette(context);
            return const SizedBox();
          }),
        ),
      );
      expect(seen, BmpPalette.dark);
    });
  });

  group('fonts', () {
    testWidgets('the bundled faces register from the asset bundle', (tester) async {
      late List<String> loaded;
      // The asset read and the engine reply only complete in a real async zone.
      await tester.runAsync(() async {
        loaded = await loadBmpFonts();
      });
      expect(loaded, hasLength(4));
      // A font load makes the engine announce a system font change, which
      // schedules a frame. Run it here or the scheduler finds a callback that
      // outlived the tree.
      await tester.pumpAndSettle();
    });
  });

  group('tokens', () {
    test('a tap target beats the floor everywhere it is promised', () {
      expect(BmpTokens.tapTarget, greaterThanOrEqualTo(48));
      expect(BmpTokens.border, greaterThan(0));
      expect(BmpTokens.radius, greaterThan(BmpTokens.radiusSm));
    });

    test('the press beats get shorter in the order a reaction happens', () {
      expect(BmpTokens.press, lessThan(BmpTokens.hit));
      expect(BmpTokens.hit, lessThan(BmpTokens.settle));
      expect(BmpTokens.leave, lessThan(BmpTokens.enter));
    });
  });
}
