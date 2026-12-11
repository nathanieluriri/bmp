// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:ui' as ui;

import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

/// Paints [fx] at [t] into a picture and counts the pixels it put down.
Future<int> inkAt(BmpFxPaint fx, double t, BmpPalette p, {Size size = const Size(180, 140)}) async {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  fx(canvas, Offset.zero & size, t, p);
  final image = await recorder.endRecording().toImage(size.width.round(), size.height.round());
  final data = await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba);
  image.dispose();
  var inked = 0;
  final bytes = data!.buffer.asUint8List();
  for (var i = 3; i < bytes.length; i += 4) {
    if (bytes[i] > 8) {
      inked++;
    }
  }
  return inked;
}

void main() {
  group('cel', () {
    test('a resting plate draws shadow, fill and outline', () async {
      for (final p in [BmpPalette.dark, BmpPalette.light]) {
        final recorder = ui.PictureRecorder();
        final canvas = Canvas(recorder);
        paintCel(canvas, const Rect.fromLTWH(12, 12, 120, 48), p: p);
        final image = await recorder.endRecording().toImage(150, 80);
        final data = await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba);
        final bytes = data!.buffer.asUint8List();
        int alphaAt(int x, int y) => bytes[(y * 150 + x) * 4 + 3];
        Color colorAt(int x, int y) {
          final o = (y * 150 + x) * 4;
          return Color.fromARGB(bytes[o + 3], bytes[o], bytes[o + 1], bytes[o + 2]);
        }

        expect(alphaAt(70, 36), 255, reason: 'the plate body is opaque');
        expect(alphaAt(70, 63), greaterThan(0), reason: 'the shadow lands below the plate');
        expect(alphaAt(135, 36), greaterThan(0), reason: 'the shadow lands right of the plate');
        expect(alphaAt(4, 4), 0, reason: 'nothing leaks up-left of the plate');
        expect(colorAt(12, 36).a, greaterThan(0.9));
        image.dispose();
      }
    });

    test('squashing shortens the plate, widens it, and keeps its footprint', () {
      final rest = celPath(const Rect.fromLTWH(0, 0, 100, 40), 14, 1).getBounds();
      final flat = celPath(const Rect.fromLTWH(0, 0, 100, 40), 14, 0.82).getBounds();
      expect(flat.height, lessThan(rest.height));
      expect(flat.width, greaterThan(rest.width));
      expect(flat.bottom, closeTo(rest.bottom, 0.01));
      expect(flat.width * flat.height, greaterThan(rest.width * rest.height * 0.8));
    });

    testWidgets('BmpPlate sizes itself around its child', (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: BmpTheme.dark(),
          home: Scaffold(
            body: Center(
              child: BmpPlate(child: const SizedBox(width: 120, height: 44, child: Text('Allow'))),
            ),
          ),
        ),
      );
      expect(find.text('Allow'), findsOneWidget);
      expect(tester.getSize(find.byType(BmpPlate)).width, greaterThan(120));
    });
  });

  group('effects', () {
    test('every mark puts ink down at its peak and none after it is spent', () async {
      final marks = <String, BmpFxPaint>{
        'puff': puffPaint(),
        'burst': burstPaint(),
        'shards': shardsPaint(),
        'ring': ringPaint(),
        'splash': splashPaint(),
        'slash': slashPaint(),
        'lines': linesPaint(),
        'lines-v': linesPaint(vertical: true),
        'ticks': ticksPaint(),
        'kira': kiraPaint(),
        'don': sfxPaint(BmpSfx.don),
        'kach': sfxPaint(BmpSfx.kach),
        'zuza': sfxPaint(BmpSfx.zuza),
        'go': sfxPaint(BmpSfx.go),
      };
      for (final entry in marks.entries) {
        for (final p in [BmpPalette.dark, BmpPalette.light]) {
          final name = '${entry.key}/${p.isDark ? 'dark' : 'light'}';
          final peak = await inkAt(entry.value, 0.4, p);
          expect(peak, greaterThan(30), reason: name);
          for (final t in [0.0, 0.15, 0.65, 0.9, 1.0]) {
            final ink = await inkAt(entry.value, t, p);
            expect(ink, greaterThanOrEqualTo(0), reason: '$name at $t');
          }
          expect(await inkAt(entry.value, 1.0, p), 0, reason: '$name must be gone at the end');
        }
      }
    });

    test('the donut is drawn at every progress', () async {
      final p = BmpPalette.dark;
      for (final t in [0.0, 0.3, 0.6, 0.95]) {
        final recorder = ui.PictureRecorder();
        paintDonut(Canvas(recorder), const Rect.fromLTWH(0, 0, 40, 40), t, p);
        final image = await recorder.endRecording().toImage(40, 40);
        final data = await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba);
        image.dispose();
        expect(data!.buffer.asUint8List().any((b) => b > 8), isTrue, reason: 'donut at $t');
      }
    });

    test('a wobble decays to nothing', () {
      expect(bmpWob(1).dx, 0);
      expect(bmpWob(1).angle, 0);
      expect(bmpWob(0).scale, closeTo(1.03, 0.001));
      expect(BmpWob.none.apply(const SizedBox()), isA<SizedBox>());
    });
  });

  group('lettering', () {
    test('all six words are spellable and have a width', () {
      for (final word in [BmpSfx.don, BmpSfx.kach, BmpSfx.pon, BmpSfx.shu, BmpSfx.zuza, BmpSfx.go]) {
        final l = BmpLettering(word, capHeight: 24);
        expect(l.isSpellable, isTrue, reason: word);
        expect(l.width, greaterThan(24), reason: word);
      }
      expect(const BmpLettering('XYZ 123').isSpellable, isFalse);
      expect(const BmpLettering('').width, 0);
    });

    test('a word it cannot spell draws nothing instead of guessing', () async {
      final l = BmpLettering('日本語');
      expect(l.isSpellable, isFalse);
      final recorder = ui.PictureRecorder();
      l.paint(Canvas(recorder), const Offset(40, 40), 0.4, BmpPalette.dark);
      final image = await recorder.endRecording().toImage(80, 80);
      final data = await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba);
      image.dispose();
      expect(data!.buffer.asUint8List().every((b) => b == 0), isTrue);
    });

    test('width grows with letters and with cap height', () {
      expect(const BmpLettering('KACH').width, greaterThan(const BmpLettering('GO').width));
      expect(
        const BmpLettering('GO', capHeight: 40).width,
        greaterThan(const BmpLettering('GO', capHeight: 20).width),
      );
    });

    test('the whole alphabet paints, letter by letter', () async {
      const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ!?';
      for (final letter in alphabet.split('')) {
        final l = BmpLettering(letter, capHeight: 20);
        expect(l.isSpellable, isTrue, reason: letter);
        final recorder = ui.PictureRecorder();
        l.paint(Canvas(recorder), const Offset(30, 30), 0.3, BmpPalette.dark);
        final image = await recorder.endRecording().toImage(60, 60);
        final data = await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba);
        image.dispose();
        expect(data!.buffer.asUint8List().any((b) => b > 8), isTrue, reason: '$letter drew nothing');
      }
    });
  });

  group('fx layer', () {
    testWidgets('reduced motion means no mark is ever queued', (tester) async {
      final key = GlobalKey<BmpFxLayerState>();
      await tester.pumpWidget(
        MaterialApp(
          theme: BmpTheme.dark(),
          home: Scaffold(
            body: BmpMotion.pinned(
              scale: 0,
              child: BmpFxLayer(key: key, child: const SizedBox(width: 120, height: 120)),
            ),
          ),
        ),
      );
      key.currentState!.fire(BmpFxKind.don);
      await tester.pump();
      expect(key.currentState!.debugLiveMarks, 0);
    });

    testWidgets('a fire runs once and cleans itself up', (tester) async {
      final key = GlobalKey<BmpFxLayerState>();
      await tester.pumpWidget(
        MaterialApp(
          theme: BmpTheme.dark(),
          home: Scaffold(
            body: BmpMotion.pinned(
              scale: 1,
              child: BmpFxLayer(key: key, child: const SizedBox(width: 120, height: 120)),
            ),
          ),
        ),
      );
      key.currentState!.fire(BmpFxKind.burst);
      await tester.pump(const Duration(milliseconds: 100));
      expect(key.currentState!.debugLiveMarks, 1);
      await tester.pumpAndSettle();
      expect(key.currentState!.debugLiveMarks, 0);
    });

    testWidgets('marks pile up but the layer stays bounded', (tester) async {
      final key = GlobalKey<BmpFxLayerState>();
      await tester.pumpWidget(
        MaterialApp(
          theme: BmpTheme.dark(),
          home: Scaffold(
            body: BmpMotion.pinned(
              scale: 1,
              child: BmpFxLayer(key: key, child: const SizedBox(width: 120, height: 120)),
            ),
          ),
        ),
      );
      for (var i = 0; i < 20; i++) {
        key.currentState!.fire(BmpFxKind.puff);
      }
      expect(key.currentState!.debugLiveMarks, lessThanOrEqualTo(6));
      await tester.pumpAndSettle();
    });

    testWidgets('BmpFx fires when its trigger moves', (tester) async {
      Widget build(int trigger) {
        return MaterialApp(
          theme: BmpTheme.dark(),
          home: Scaffold(
            body: BmpMotion.pinned(
              scale: 1,
              child: BmpFx(
                trigger: trigger,
                kind: BmpFxKind.pon,
                child: const SizedBox(width: 100, height: 60),
              ),
            ),
          ),
        );
      }

      await tester.pumpWidget(build(0));
      await tester.pumpAndSettle();
      final layer = tester.state<BmpFxLayerState>(find.byType(BmpFxLayer));
      expect(layer.debugLiveMarks, 0);
      await tester.pumpWidget(build(1));
      await tester.pump();
      expect(layer.debugLiveMarks, 1);
      await tester.pumpAndSettle();
      expect(layer.debugLiveMarks, 0);
      await tester.pumpWidget(build(1));
      await tester.pumpAndSettle();
      expect(layer.debugLiveMarks, 0, reason: 'a rebuild with the same trigger fires nothing');
    });

    test('every kind has a duration long enough to read', () {
      for (final kind in BmpFxKind.values) {
        expect(bmpFxDuration(kind).inMilliseconds, inInclusiveRange(250, 1200));
      }
    });
  });
}
