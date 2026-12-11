// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('spring', () {
    test('a released spring settles and lands exactly on its target', () {
      final s = BmpSpring.press();
      s.to = 0.82;
      for (var i = 0; i < 400; i++) {
        s.step(0.016);
      }
      expect(s.settled, isTrue);
      expect(s.x, closeTo(0.82, 0.001));
      s.land();
      expect(s.x, 0.82);
      expect(s.v, 0);
    });

    test('every spring overshoots, a damped one only a little', () {
      double peak(BmpSpring s) {
        var top = s.x;
        for (var i = 0; i < 300; i++) {
          s.step(0.008);
          if (s.x > top) {
            top = s.x;
          }
        }
        return top;
      }

      final damped = peak(BmpSpring.glide(0)..to = 1);
      final springy = peak(BmpSpring(0, k: 300, d: 12)..to = 1);
      expect(damped, greaterThan(1), reason: 'glide is underdamped, so it goes past');
      expect(springy - 1, greaterThan((damped - 1) * 1.5), reason: 'pop must read far springier');

      final stiff = BmpSpring.press()..to = 0;
      var passedTarget = false;
      for (var i = 0; i < 200; i++) {
        stiff.step(0.008);
        if (stiff.x < -0.02) {
          passedTarget = true;
        }
      }
      expect(passedTarget, isTrue, reason: 'a press must go past its low point');
    });

    test('the frame rate does not change where a spring ends up', () {
      final slow = BmpSpring.pop()..to = 1;
      final fast = BmpSpring.pop()..to = 1;
      for (var i = 0; i < 60; i++) {
        slow.step(1 / 30);
      }
      for (var i = 0; i < 120; i++) {
        fast.step(1 / 60);
      }
      expect(slow.x, closeTo(fast.x, 0.02));
    });

    test('a zero step is a no-op', () {
      final s = BmpSpring(0.4, k: 300, d: 20);
      expect(s.step(0), 0.4);
      expect(s.step(-1), 0.4);
    });
  });

  group('easing', () {
    test('all three curves start at 0 and end at 1', () {
      for (final f in [BmpEasing.out, BmpEasing.inn, BmpEasing.back]) {
        expect(f(0), closeTo(0, 1e-9));
        expect(f(1), closeTo(1, 1e-9));
      }
    });

    test('back crosses past the end and comes back, the others do not', () {
      expect(BmpEasing.back(0.7), greaterThan(1));
      expect(BmpEasing.out(0.7), lessThan(1));
      expect(BmpEasing.inn(0.7), lessThan(1));
    });
  });

  group('motion gate', () {
    testWidgets('a pinned ancestor wins over the platform', (tester) async {
      double? off;
      double? on;
      await tester.pumpWidget(
        BmpMotion.pinned(
          scale: 0,
          child: Builder(
            builder: (context) {
              off = BmpMotion.of(context);
              return BmpMotion.pinned(
                scale: 1,
                child: Builder(builder: (inner) {
                  on = BmpMotion.of(inner);
                  return const SizedBox();
                }),
              );
            },
          ),
        ),
      );
      expect(off, 0);
      expect(on, 1);
    });

    testWidgets('a pinned zero collapses every duration', (tester) async {
      await tester.pumpWidget(
        BmpMotion.pinned(
          scale: 0,
          child: Builder(
            builder: (context) {
              expect(bmpDuration(context, BmpTokens.settle), Duration.zero);
              expect(BmpMotion.enabled(context), isFalse);
              return const SizedBox();
            },
          ),
        ),
      );
    });

    testWidgets('the platform disableAnimations flag reaches a bare subtree', (tester) async {
      double? seen;
      await tester.pumpWidget(
        MediaQuery(
          data: const MediaQueryData(disableAnimations: true),
          child: Builder(builder: (context) {
            seen = BmpMotion.of(context);
            return const SizedBox();
          }),
        ),
      );
      expect(seen, 0);
    });
  });

  group('pressable', () {
    testWidgets('a tap reports down then up then the callback', (tester) async {
      var taps = 0;
      var sawPress = false;
      await tester.pumpWidget(
        MaterialApp(
          theme: BmpTheme.dark(),
          home: Scaffold(
            body: Center(
              child: BmpPressable(
                onTap: () => taps++,
                builder: (context, press) {
                  if (press.pressed && press.squash < 1) {
                    sawPress = true;
                  }
                  return const SizedBox(width: 100, height: 48);
                },
              ),
            ),
          ),
        ),
      );

      final hotspot = find.byType(SizedBox);
      final gesture = await tester.startGesture(tester.getCenter(hotspot));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
      expect(sawPress, isTrue);
      expect(taps, 0);

      await gesture.up();
      await tester.pumpAndSettle();
      expect(taps, 1);
    });

    testWidgets('a disabled pressable takes no tap and says so', (tester) async {
      var taps = 0;
      await tester.pumpWidget(
        MaterialApp(
          theme: BmpTheme.dark(),
          home: Scaffold(
            body: Center(
              child: BmpPressable(
                enabled: false,
                onTap: () => taps++,
                builder: (context, press) =>
                    SizedBox(key: const Key('off'), height: 48, width: 120, child: Text('${press.enabled}')),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.byKey(const Key('off')));
      await tester.pumpAndSettle();
      expect(taps, 0);
      expect(find.text('false'), findsOneWidget);
    });

    testWidgets('keyboard activation works and is announced as a button', (tester) async {
      final handle = tester.ensureSemantics();
      var taps = 0;
      final focus = FocusNode();
      await tester.pumpWidget(
        MaterialApp(
          theme: BmpTheme.dark(),
          home: Scaffold(
            body: Center(
              child: BmpPressable(
                focusNode: focus,
                onTap: () => taps++,
                semanticLabel: 'Allow',
                builder: (context, press) => SizedBox(
                  width: 120,
                  height: 48,
                  child: Text(press.focused ? 'focused' : 'plain'),
                ),
              ),
            ),
          ),
        ),
      );
      focus.requestFocus();
      await tester.pumpAndSettle();
      expect(find.text('focused'), findsOneWidget);

      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(taps, 1);

      final data = tester.getSemantics(find.byType(BmpPressable)).getSemanticsData();
      expect(data.label, contains('Allow'));
      expect(data.flagsCollection.isButton, isTrue);
      await tester.pumpWidget(const SizedBox());
      focus.dispose();
      handle.dispose();
    });

    testWidgets('reduced motion jumps to the pressed value without a tween', (tester) async {
      late BmpPress seen;
      await tester.pumpWidget(
        MaterialApp(
          theme: BmpTheme.dark(),
          home: BmpMotion.pinned(
            scale: 0,
            child: Scaffold(
              body: Center(
                child: BmpPressable(
                  builder: (context, press) {
                    seen = press;
                    return const SizedBox(width: 100, height: 48);
                  },
                ),
              ),
            ),
          ),
        ),
      );
      final gesture = await tester.startGesture(tester.getCenter(find.byType(SizedBox)));
      await tester.pump();
      expect(seen.pressed, isTrue);
      expect(seen.squash, BmpPress.low);
      await gesture.up();
      await tester.pump();
      expect(seen.squash, 1);
    });
  });
}
