/// The Windows app is the shared UI with the defaults of a computer. What needs
/// checking here is that this package can mount it.
library;

import 'package:bmp_bridge/testing.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('opens ready to receive, with an output to choose', (tester) async {
    await tester.pumpWidget(BmpApp(
      backend: FakeBmpBackend(),
      platform: BmpPlatform(),
      deviceName: 'Living Room PC',
      findAddress: () async => '192.168.1.10',
    ));
    await tester.pump(const Duration(milliseconds: 50));
    expect(find.byKey(const Key('start-stop')), findsOneWidget);
    expect(find.byKey(const Key('device-dropdown')), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });
}
