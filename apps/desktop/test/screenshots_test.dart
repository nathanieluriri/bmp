// The proof for the PC side: the main screens, painted to PNG in both themes.
//
// Runs only when BMP_SHOT_DIR names a folder, which is how CI refreshes
// docs/screenshots. Without it every test here skips, so a normal gate run costs
// nothing and writes nothing.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:io';
import 'dart:ui' as ui;

import 'package:bmp_desktop/ui/pc_app.dart';
import 'package:bmp_desktop/ui/preview_data.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

final String? _out = Platform.environment['BMP_SHOT_DIR'];

/// Screens a reviewer has to see to judge this: the tour, the live hub in the
/// states that cost the most to get wrong, and one picture per pane.
const List<String> _picked = [
  'Welcome',
  'Pick an output',
  'Test sound playing',
  'No output found',
  'No audio engine',
  'Firewall help',
  'Waiting for a phone',
  'Approve a code',
  'Room for one more',
  'Four phones playing',
  'Connected, nothing arriving',
  'Weak link',
  'Reconnecting',
  'Phone ended',
  'Output lost mid-set',
  'Phones this PC knows',
  'Nothing remembered',
  'Settings',
  'Advanced',
];

const Size _window = Size(1280, 800);

void main() {
  setUpAll(() async {
    if (_out != null) {
      final loaded = await loadBmpFonts();
      expect(loaded, hasLength(4), reason: 'screenshots must show real glyphs');
    }
  });

  testWidgets('the main PC screens, both themes', (tester) async {
    for (final name in _picked) {
      final stage = bmpPcStages.firstWhere(
        (s) => s.name == name,
        orElse: () => fail('no PC stage called "$name" to capture'),
      );
      for (final b in Brightness.values) {
        final theme = b == Brightness.dark ? 'dark' : 'light';
        await _shoot(
          tester,
          BmpPcShell(
            key: ValueKey('$name-$theme'),
            model: stage.model,
            // Wired to the preview's own actions, which throw the state away. A
            // button with no callback paints washed, and that is not the design.
            actions: bmpPreviewPcActions(() => stage.model, (_) {}),
          ),
          'pc-${_slug(name)}-$theme.png',
          b,
        );
      }
    }
  }, skip: _out == null);
}

Future<void> _shoot(
  WidgetTester tester,
  Widget shell,
  String name,
  Brightness brightness,
) async {
  final dir = _out;
  if (dir == null) {
    return;
  }
  var size = _window;
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final key = GlobalKey();
  final app = MaterialApp(
    debugShowCheckedModeBanner: false,
    themeMode: brightness == Brightness.dark ? ThemeMode.dark : ThemeMode.light,
    darkTheme: BmpTheme.dark(),
    theme: BmpTheme.light(),
    home: BmpMotion.pinned(scale: BmpMotion.off, child: shell),
  );
  // A pane that scrolls is taller than a window. Growing the surface until it
  // stops growing is what makes the picture the whole screen rather than the
  // first screenful of it, cut through a card.
  for (var pass = 0; pass < 4; pass++) {
    await tester.binding.setSurfaceSize(size);
    await tester.pumpWidget(RepaintBoundary(key: key, child: app));
    await tester.pumpAndSettle();
    var wanted = size.height;
    final scrollables = find.byType(Scrollable);
    for (var i = 0; i < scrollables.evaluate().length; i++) {
      final position = tester.state<ScrollableState>(scrollables.at(i)).position;
      final extent = position.maxScrollExtent + position.viewportDimension;
      if (extent > wanted) {
        wanted = extent.ceilToDouble();
      }
    }
    if (wanted == size.height) {
      break;
    }
    size = Size(size.width, wanted);
  }
  // In case the content outgrew the last pass, settle at the final size.
  await tester.binding.setSurfaceSize(size);
  await tester.pumpAndSettle();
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

/// `Approve a code` to `approve-a-code`, so the file name says which stage it is.
String _slug(String name) => name
    .toLowerCase()
    .replaceAll(RegExp(r'[^a-z0-9]+'), '-')
    .replaceAll(RegExp(r'^-|-$'), '');
