// Renders the gallery and the preview screens to PNG. Normally skipped: it only
// runs when BMP_SHOT_DIR points at a folder to write into, which is how CI
// refreshes docs/screenshots and how a stale picture gets noticed.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:io';
import 'dart:ui' as ui;

import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

final String? _out = Platform.environment['BMP_SHOT_DIR'];

void main() {
  setUpAll(() async {
    if (_out != null) {
      final loaded = await loadBmpFonts();
      expect(loaded, hasLength(4), reason: 'screenshots must show real glyphs');
    }
  });

  testWidgets('gallery, both themes', (tester) async {
    await _shoot(tester, _gallery(Brightness.dark), 'gallery-dark.png', const Size(760, 2960));
    await _shoot(tester, _gallery(Brightness.light), 'gallery-light.png', const Size(760, 2960));
  }, skip: _out == null);

  // The overlays only appear on a tap, so a gallery capture never shows them.
  testWidgets('overlays, both themes', (tester) async {
    for (final b in Brightness.values) {
      final n = b == Brightness.dark ? 'dark' : 'light';
      await _shoot(
        tester,
        _stage(
          b,
          BmpDialog(
            title: 'Let this phone send audio?',
            body: 'BMP on Studio Desktop will hear whatever this phone plays, including calls.',
            primaryLabel: 'Allow',
            onPrimary: () {},
            secondaryLabel: 'Not now',
            onSecondary: () {},
            tone: BmpTone.good,
          ),
        ),
        'dialog-$n.png',
        const Size(560, 420),
      );
      await _shoot(
        tester,
        _stage(
          b,
          BmpSheet(
            title: 'Choose an output',
            children: const [
              BmpDeviceRow(name: 'Speakers', sub: 'Built in', icon: BmpGlyph.speaker, health: BmpHealth.good),
              BmpDeviceRow(name: 'Studio Display', sub: 'HDMI', icon: BmpGlyph.desktop, health: BmpHealth.great),
              BmpDeviceRow(name: 'Pixel Buds', sub: 'Bluetooth', icon: BmpGlyph.headphones, health: BmpHealth.weak),
            ],
          ),
        ),
        'sheet-$n.png',
        const Size(560, 620),
      );
      await _shoot(
        tester,
        _stage(
          b,
          const BmpToast(message: 'Paired with Pixel 9', tone: BmpTone.great, actionLabel: 'Undo'),
        ),
        'toast-$n.png',
        const Size(560, 220),
      );
    }
  }, skip: _out == null);
}

Widget _gallery(Brightness b) => MaterialApp(
      debugShowCheckedModeBanner: false,
      themeMode: b == Brightness.dark ? ThemeMode.dark : ThemeMode.light,
      darkTheme: BmpTheme.dark(),
      theme: BmpTheme.light(),
      home: const BmpGalleryScreen(motionScale: BmpMotion.off),
    );

Widget _stage(Brightness b, Widget child) => MaterialApp(
      debugShowCheckedModeBanner: false,
      themeMode: b == Brightness.dark ? ThemeMode.dark : ThemeMode.light,
      darkTheme: BmpTheme.dark(),
      theme: BmpTheme.light(),
      home: Scaffold(
        body: BmpMotion(
          scale: BmpMotion.off,
          child: Center(child: child),
        ),
      ),
    );

/// Pumps [app] at a fixed surface size and writes it out as a PNG. A page that
/// scrolls gets the surface grown to its full height, so a capture shows the
/// whole design rather than the first screenful of it.
Future<void> _shoot(WidgetTester tester, Widget app, String name, Size size) async {
  final dir = _out;
  if (dir == null) {
    return;
  }
  await tester.binding.setSurfaceSize(size);
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final key = GlobalKey();
  await tester.pumpWidget(RepaintBoundary(key: key, child: app));
  await tester.pumpAndSettle();
  final scroller = find.byType(Scrollable);
  if (scroller.evaluate().isNotEmpty) {
    final position = tester.state<ScrollableState>(scroller.first).position;
    final extent = position.maxScrollExtent + position.viewportDimension;
    if (extent > size.height) {
      await tester.binding.setSurfaceSize(Size(size.width, extent.ceilToDouble()));
      await tester.pumpAndSettle();
    }
  }
  await tester.runAsync(() async {
    final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(key));
    final image = await boundary.toImage(pixelRatio: 2);
    final data = await image.toByteData(format: ui.ImageByteFormat.png);
    File('$dir${Platform.pathSeparator}$name').writeAsBytesSync(
      data!.buffer.asUint8List(),
    );
    image.dispose();
  });
}
