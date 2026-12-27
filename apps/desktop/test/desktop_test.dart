/// The Windows app is the shared UI with the defaults of a computer. What needs
/// checking here is that this package can mount it.
library;

import 'package:bmp_bridge/testing.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('opens on the question, and the glass and the pictures are packed', (tester) async {
    await tester.pumpWidget(BmpApp(
      backend: FakeBmpBackend(),
      platform: BmpPlatform(),
      deviceName: 'Living Room PC',
      findAddress: () async => '192.168.1.10',
      intro: false,
    ));
    await tester.pump(const Duration(milliseconds: 50));
    expect(find.byKey(const Key('go-send')), findsOneWidget);
    expect(find.byKey(const Key('go-play')), findsOneWidget);
    await tester.runAsync(() async {
      for (final asset in [
        'shaders/liquid_glass.frag',
        'assets/art/turn.webp',
        'assets/art/turn_still.webp',
        for (final a in Art.values) a.asset,
      ]) {
        final data = await rootBundle.load('packages/bmp_ui/$asset');
        expect(data.lengthInBytes, greaterThan(0), reason: asset);
      }
    });
    await tester.pumpWidget(const SizedBox());
  });
}
