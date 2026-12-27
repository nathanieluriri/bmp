/// The shell: one app that can be either side, never both.
library;

import 'dart:io';

import 'package:bmp_bridge/testing.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'source_page_test.dart' show FakePhone, settle;

Future<void> mountApp(
  WidgetTester tester,
  FakeBmpBackend backend,
  BmpPlatform platform, {
  String directory = '',
  String? startupError,
}) async {
  await tester.binding.setSurfaceSize(const Size(500, 2000));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(BmpApp(
    key: UniqueKey(),
    backend: backend,
    platform: platform,
    deviceName: 'Pixel 8',
    directory: directory,
    findAddress: () async => '192.168.1.30',
    startupError: startupError,
  ));
  await settle(tester);
}

/// Unmounts, so the shell cancels its poll timers.
Future<void> close(WidgetTester tester) => tester.pumpWidget(const SizedBox());

void main() {
  testWidgets('a phone opens on Send and can become the hub', (tester) async {
    final backend = FakeBmpBackend();
    final phone = FakePhone();
    await mountApp(tester, backend, phone);
    expect(find.byKey(const Key('browse')), findsOneWidget);

    await tester.tap(find.byKey(const Key('send-false')));
    await settle(tester);
    // Android picks the output, so there is nothing to choose.
    expect(find.byKey(const Key('device-dropdown')), findsNothing);
    await tester.tap(find.byKey(const Key('start-stop')));
    await settle(tester);

    expect(backend.lastHub!.name, 'Pixel 8');
    expect(phone.calls, contains('hubStarted:192.168.1.30'));
    expect(find.text('192.168.1.30:48090'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a PC opens on Receive and can send its own sound', (tester) async {
    final backend = FakeBmpBackend();
    await mountApp(tester, backend, BmpPlatform());
    expect(find.byKey(const Key('device-dropdown')), findsOneWidget);

    await tester.tap(find.byKey(const Key('send-true')));
    await settle(tester);
    expect(find.byKey(const Key('quiet')), findsNothing);
    await tester.tap(find.byKey(const Key('hub-192.168.1.10:48090')));
    await settle(tester);

    expect(backend.lastSource!.loopback, isTrue);
    expect(backend.lastSource!.platform, 'windows');
    await close(tester);
  });

  testWidgets('becoming the hub stops sending first', (tester) async {
    final backend = FakeBmpBackend(source: fakeSourceState());
    final phone = FakePhone();
    await mountApp(tester, backend, phone);
    await tester.tap(find.byKey(const Key('send-false')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('start-stop')));
    await settle(tester);
    expect(backend.calls,
        containsAllInOrder(['stopSource', 'startHub:48090:true']));
    expect(phone.calls, contains('stopCapture'));
    await close(tester);
  });

  testWidgets('sending stops the hub first', (tester) async {
    final backend = FakeBmpBackend(hub: fakeHubState());
    final phone = FakePhone();
    await mountApp(tester, backend, phone);
    // A hub that outlived the window is what opens.
    expect(find.text('Ready to play'), findsOneWidget);
    await tester.tap(find.byKey(const Key('send-true')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('hub-192.168.1.10:48090')));
    await settle(tester);
    expect(backend.calls,
        containsAllInOrder(['stopHub', 'startSource:192.168.1.10:48090']));
    expect(phone.calls, contains('hubStopped'));
    await close(tester);
  });

  testWidgets('when the other side ends it, the capture ends too', (tester) async {
    final backend = FakeBmpBackend(source: fakeSourceState());
    final phone = FakePhone();
    await mountApp(tester, backend, phone);
    backend.sourceStateValue = fakeSourceState(
        running: false,
        state: 'rejected',
        error: 'the hub disconnected this device');
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    expect(phone.calls, contains('stopCapture'));
    expect(find.text('the hub disconnected this device'), findsOneWidget);
    await close(tester);
  });

  testWidgets('settings survive a restart, and a damaged file does no harm',
      (tester) async {
    final dir = Directory.systemTemp.createTempSync('bmp-ui');
    addTearDown(() => dir.deleteSync(recursive: true));
    await mountApp(tester, FakeBmpBackend(), BmpPlatform(), directory: dir.path);
    await tester.tap(find.byKey(const Key('buffer-250')));
    await settle(tester);
    await close(tester);

    final backend = FakeBmpBackend();
    await mountApp(tester, backend, BmpPlatform(), directory: dir.path);
    await tester.tap(find.byKey(const Key('start-stop')));
    await settle(tester);
    expect(backend.lastBufferMs, 250);
    await close(tester);

    File('${dir.path}/bmp-settings.json').writeAsStringSync('{broken');
    await mountApp(tester, FakeBmpBackend(), BmpPlatform(), directory: dir.path);
    expect(find.byKey(const Key('start-stop')), findsOneWidget);
    await close(tester);
  });

  testWidgets('a missing native library still renders, with a banner',
      (tester) async {
    final backend = FakeBmpBackend();
    await mountApp(tester, backend, BmpPlatform(),
        startupError: 'Failed to load dynamic library "bmp_bridge.dll"');
    expect(find.byKey(const Key('startup-error')), findsOneWidget);
    expect(find.textContaining('bmp_bridge.dll'), findsOneWidget);
    expect(find.byKey(const Key('start-stop')), findsOneWidget);
    expect(backend.calls, isEmpty);
    await close(tester);
  });

  testWidgets('reduced motion plays no effects', (tester) async {
    late FxController fx;
    await tester.pumpWidget(MediaQuery(
      data: const MediaQueryData(disableAnimations: true),
      child: Directionality(
        textDirection: TextDirection.ltr,
        child: FxLayer(child: Builder(builder: (context) {
          fx = FxLayer.of(context);
          return const SizedBox();
        })),
      ),
    ));
    fx.snap(Offset.zero);
    expect(fx.active, isFalse);
  });

  testWidgets('every effect draws and then ends', (tester) async {
    late FxController fx;
    await tester.pumpWidget(Directionality(
      textDirection: TextDirection.ltr,
      child: FxLayer(child: Builder(builder: (context) {
        fx = FxLayer.of(context);
        return const SizedBox();
      })),
    ));
    fx
      ..snap(const Offset(200, 200))
      ..pop(const Offset(100, 200))
      ..puff(const Offset(300, 200))
      ..ticks(const Offset(300, 300));
    expect(fx.active, isTrue);
    await tester.pumpAndSettle(const Duration(milliseconds: 40));
    expect(fx.active, isFalse);
  });
}
