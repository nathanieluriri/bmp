// The proof for the phone side: the main screens, painted to PNG in both themes.
//
// Runs only when BMP_SHOT_DIR names a folder, which is how CI refreshes
// docs/screenshots. Without it every test here skips.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:io';
import 'dart:ui' as ui;

import 'package:bmp_mobile/ui/phone_app.dart';
import 'package:bmp_mobile/ui/preview_data.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

final String? _out = Platform.environment['BMP_SHOT_DIR'];

/// Finding a PC, deciding to trust it, and the six ways audio fails to arrive:
/// these are the screens the app is actually judged on.
const List<String> _picked = [
  'Welcome',
  'Open BMP on your PC',
  'First run',
  'Searching',
  'One PC found',
  'Several PCs found',
  'None found',
  'Bad address',
  'Compare the code',
  'Waiting for the PC',
  'Capture explainer',
  'Capture denied',
  'Streaming',
  'Silent audio',
  'Weak link',
  'Big backlog',
  'Reconnecting',
  'Refused: keyChanged',
  'Ended: kicked',
  'Bridge failed',
  'Paired with an old PC',
  'Settings',
];

const Size _screen = Size(400, 880);

void main() {
  setUpAll(() async {
    if (_out != null) {
      final loaded = await loadBmpFonts();
      expect(loaded, hasLength(4), reason: 'screenshots must show real glyphs');
    }
  });

  testWidgets('the main phone screens, both themes', (tester) async {
    for (final name in _picked) {
      final stage = bmpPhoneStages.firstWhere(
        (s) => s.name == name,
        orElse: () => fail('no phone stage called "$name" to capture'),
      );
      for (final b in Brightness.values) {
        final theme = b == Brightness.dark ? 'dark' : 'light';
        await _shoot(
          tester,
          BmpPhoneShell(
            key: ValueKey('$name-$theme'),
            model: stage.model,
            // A button with no callback paints washed, which is not the design.
            actions: bmpPreviewActions(stage.model, (_) {}),
          ),
          'phone-${_slug(name)}-$theme.png',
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
  var size = _screen;
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final key = GlobalKey();
  final app = MaterialApp(
    debugShowCheckedModeBanner: false,
    themeMode: brightness == Brightness.dark ? ThemeMode.dark : ThemeMode.light,
    darkTheme: BmpTheme.dark(),
    theme: BmpTheme.light(),
    home: BmpMotion.pinned(scale: BmpMotion.off, child: shell),
  );
  // Growing the surface until it stops growing shows a whole screen rather than
  // the top of one cut through a card.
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

/// `Waiting for the PC` to `waiting-for-the-pc`, so the file name says which
/// stage it came from.
String _slug(String name) => name
    .toLowerCase()
    .replaceAll(RegExp(r'[^a-z0-9]+'), '-')
    .replaceAll(RegExp(r'^-|-$'), '');
