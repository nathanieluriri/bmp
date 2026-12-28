/// The shell: one app that can be either side, never both.
library;

import 'dart:io';
import 'dart:ui' show AppExitResponse;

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
  bool intro = false,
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
    intro: intro,
  ));
  await settle(tester);
}

/// Unmounts, so the shell cancels its poll timers.
Future<void> close(WidgetTester tester) => tester.pumpWidget(const SizedBox());

/// Long enough for one page to replace another.
Future<void> change(WidgetTester tester) async {
  await settle(tester);
  await tester.pump(const Duration(milliseconds: 300));
  await settle(tester);
}

/// Taps something whose effect hits before it acts.
Future<void> press(WidgetTester tester, String key) async {
  await tester.tap(find.byKey(Key(key)));
  await tester.pump(const Duration(milliseconds: 270));
}

void main() {
  testWidgets('a phone can play: one tap and it is ready', (tester) async {
    final backend = FakeBmpBackend();
    final phone = FakePhone();
    await mountApp(tester, backend, phone);
    expect(find.text('Hear another device on this phone'), findsOneWidget);
    await press(tester, 'go-play');
    await change(tester);

    expect(backend.lastHub!.name, 'Pixel 8');
    expect(phone.calls, contains('hubStarted:192.168.1.30'));
    expect(find.textContaining('192.168.1.30:48090'), findsOneWidget);
    expect(find.text('Ready to listen'), findsOneWidget);

    await press(tester, 'start-stop');
    await change(tester);
    expect(phone.calls, contains('hubStopped'));
    expect(find.byKey(const Key('go-play')), findsOneWidget);
    await close(tester);
  });

  testWidgets('the notification hears who plays and who asks, once each',
      (tester) async {
    final backend = FakeBmpBackend();
    final phone = FakePhone();
    await mountApp(tester, backend, phone);
    await press(tester, 'go-play');
    await change(tester);
    expect(phone.calls.where((c) => c.startsWith('hub:')), isEmpty);

    backend.hubStateValue = fakeHubState(
      peers: [fakePeer(name: 'Office PC', platform: 'windows')],
      pending: [fakePending(name: 'Galaxy A54', sas: '112233')],
    );
    await tester.pump(const Duration(milliseconds: 900));
    await settle(tester);
    expect(phone.calls.where((c) => c == 'hub:Office PC:false:Galaxy A54:112233'),
        hasLength(1));
    phone.onAnswer!('aabbccddeeff0011', true);
    expect(backend.calls, contains('approve:aabbccddeeff0011'));
    phone.onAnswer!('somebody-else', false);
    expect(backend.calls, isNot(contains('deny:somebody-else')));

    backend.hubStateValue = fakeHubState(
        peers: [fakePeer(name: 'Office PC', platform: 'windows', held: true)]);
    await tester.pump(const Duration(milliseconds: 900));
    await settle(tester);
    expect(phone.calls.last, 'hub::true::');
    await close(tester);
  });

  testWidgets('sending tells the notification where the sound goes',
      (tester) async {
    final backend = FakeBmpBackend();
    final phone = FakePhone();
    await mountApp(tester, backend, phone);
    await press(tester, 'go-send');
    await change(tester);
    await tester.tap(find.byKey(const Key('hub-192.168.1.10:48090')));
    await change(tester);
    backend.sourceStateValue = fakeSourceState();
    await tester.pump(const Duration(milliseconds: 600));
    await settle(tester);
    expect(phone.calls.where((c) => c.startsWith('sendingTo:')), hasLength(1));
    await close(tester);
  });

  testWidgets('a PC can send its own sound', (tester) async {
    final backend = FakeBmpBackend();
    await mountApp(tester, backend, BmpPlatform());
    expect(find.text('Send this PC\'s sound to another device'), findsOneWidget);
    await press(tester, 'go-send');
    await change(tester);
    await tester.tap(find.byKey(const Key('hub-192.168.1.10:48090')));
    await change(tester);

    expect(backend.lastSource!.loopback, isTrue);
    expect(backend.lastSource!.platform, 'windows');
    await close(tester);
  });

  testWidgets('closing the window ends the sending, so the PC is not left mute',
      (tester) async {
    final backend = FakeBmpBackend(source: fakeSourceState(silentHere: true));
    await mountApp(tester, backend, BmpPlatform());
    final exit = tester.binding.handleRequestAppExit();
    await settle(tester);
    expect(await exit, AppExitResponse.exit);
    expect(backend.calls, contains('stopSource'));
    await close(tester);
  });

  testWidgets('the last device is one tap away', (tester) async {
    final dir = Directory.systemTemp.createTempSync('bmp-ui');
    addTearDown(() => dir.deleteSync(recursive: true));
    BmpSettings('${dir.path}/bmp-settings.json').remember(
        (name: 'Office PC', address: '10.0.0.7:48090', fingerprint: 'F00D'));
    final backend = FakeBmpBackend();
    await mountApp(tester, backend, FakePhone(), directory: dir.path);
    await tester.tap(find.byKey(const Key('last')));
    await change(tester);
    expect(backend.calls, contains('startSource:10.0.0.7:48090'));
    expect(backend.lastSource!.expectFingerprint, 'F00D');
    await close(tester);
  });

  testWidgets('back goes to the question, but leaves the app while sound moves',
      (tester) async {
    bool canPop() => tester
        .widgetList<PopScope<Object?>>(find.bySubtype<PopScope<Object?>>())
        .last
        .canPop;
    final backend = FakeBmpBackend();
    await mountApp(tester, backend, FakePhone());
    expect(canPop(), isTrue);
    await press(tester, 'go-send');
    await change(tester);
    expect(canPop(), isFalse);
    await tester.binding.handlePopRoute();
    await change(tester);
    expect(find.byKey(const Key('go-send')), findsOneWidget);

    await press(tester, 'go-play');
    await change(tester);
    expect(canPop(), isTrue);
    await close(tester);
  });

  testWidgets('becoming the hub stops sending first', (tester) async {
    final backend = FakeBmpBackend()..failOn = 'startHub';
    final phone = FakePhone();
    await mountApp(tester, backend, phone);
    await press(tester, 'go-play');
    await change(tester);
    expect(find.byKey(const Key('hub-error')), findsOneWidget);

    backend
      ..failOn = null
      ..sourceStateValue = fakeSourceState();
    await tester.pump(const Duration(milliseconds: 300));
    await press(tester, 'start-stop');
    await settle(tester);
    expect(backend.calls,
        containsAllInOrder(['stopSource', 'startHub:48090:true']));
    expect(phone.calls, contains('stopCapture'));
    await close(tester);
  });

  testWidgets('sending stops the hub first', (tester) async {
    final backend = FakeBmpBackend();
    final phone = FakePhone();
    await mountApp(tester, backend, phone);
    await press(tester, 'go-send');
    await change(tester);
    backend.hubStateValue = fakeHubState();
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.byKey(const Key('hub-192.168.1.10:48090')));
    await settle(tester);
    expect(backend.calls,
        containsAllInOrder(['stopHub', 'startSource:192.168.1.10:48090']));
    expect(phone.calls, contains('hubStopped'));
    await close(tester);
  });

  testWidgets('a hub that outlived the window is what opens, without the intro',
      (tester) async {
    await mountApp(tester, FakeBmpBackend(hub: fakeHubState()), FakePhone(),
        intro: true);
    expect(find.text('Ready to listen'), findsOneWidget);
    expect(find.byKey(const Key('intro')), findsNothing);
    await close(tester);
  });

  testWidgets('a hub that starts after going back is still shown', (tester) async {
    final backend = FakeBmpBackend();
    await mountApp(tester, backend, FakePhone());
    backend.hubStateValue = fakeHubState();
    await tester.pump(const Duration(milliseconds: 500));
    await change(tester);
    expect(find.text('Ready to listen'), findsOneWidget);
    await close(tester);
  });

  testWidgets('the intro plays once and gives way to the app', (tester) async {
    await mountApp(tester, FakeBmpBackend(), FakePhone(), intro: true);
    expect(find.byKey(const Key('intro')), findsOneWidget);
    for (var i = 0; i < 60; i++) {
      await tester.pump(const Duration(milliseconds: 40));
    }
    expect(find.byKey(const Key('intro')), findsNothing);
    await press(tester, 'go-send');
    await change(tester);
    expect(find.byKey(const Key('browse')), findsOneWidget);
    await close(tester);
  });

  testWidgets('a tap cuts the intro short', (tester) async {
    await mountApp(tester, FakeBmpBackend(), FakePhone(), intro: true);
    await tester.tap(find.byKey(const Key('intro')));
    for (var i = 0; i < 15; i++) {
      await tester.pump(const Duration(milliseconds: 40));
    }
    expect(find.byKey(const Key('intro')), findsNothing);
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
    await tester.tap(find.byKey(const Key('settings')));
    await change(tester);
    await tester.tap(find.byKey(const Key('buffer-250')));
    await settle(tester);
    await close(tester);

    final backend = FakeBmpBackend();
    await mountApp(tester, backend, BmpPlatform(), directory: dir.path);
    await press(tester, 'go-play');
    await settle(tester);
    expect(backend.lastBufferMs, 250);
    await close(tester);

    File('${dir.path}/bmp-settings.json').writeAsStringSync('{broken');
    await mountApp(tester, FakeBmpBackend(), BmpPlatform(), directory: dir.path);
    expect(find.byKey(const Key('go-play')), findsOneWidget);
    await close(tester);
  });

  testWidgets('a missing native library still renders, with a banner',
      (tester) async {
    final backend = FakeBmpBackend();
    await mountApp(tester, backend, BmpPlatform(),
        startupError: 'Failed to load dynamic library "bmp_bridge.dll"');
    expect(find.byKey(const Key('startup-error')), findsOneWidget);
    expect(find.textContaining('bmp_bridge.dll'), findsOneWidget);
    expect(find.byKey(const Key('go-play')), findsOneWidget);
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

  testWidgets('an effect hits before its button acts, and a second tap waits',
      (tester) async {
    var acted = 0;
    late FxController fx;
    await tester.pumpWidget(Directionality(
      textDirection: TextDirection.ltr,
      child: FxLayer(child: Builder(builder: (context) {
        fx = FxLayer.of(context);
        return Center(
          child: Pressable(
            beat: true,
            onTap: () => acted++,
            child: const ColoredBox(
                key: Key('it'),
                color: Color(0xFFFFFFFF),
                child: SizedBox.square(dimension: 80)),
          ),
        );
      })),
    ));
    await tester.tap(find.byKey(const Key('it')));
    await tester.pump(const Duration(milliseconds: 100));
    expect((fx.active, acted), (true, 0));
    await tester.tap(find.byKey(const Key('it')));
    await tester.pump(const Duration(milliseconds: 200));
    expect(acted, 1);
    await tester.pumpAndSettle();
    expect(acted, 1);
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
      ..puff(const Offset(300, 200));
    const box = Rect.fromLTWH(100, 100, 200, 80);
    for (final effect in <void Function(Rect)>[
      fx.tap, fx.play, fx.listen, fx.resume, fx.pause, fx.stop, fx.chosen, fx.copied,
      fx.looked, fx.back, fx.open, fx.refused, fx.gone, fx.picked, fx.landed, fx.joined,
      fx.ask, fx.linked,
      (box) => fx.skip(box, forward: true),
      (box) => fx.skip(box, forward: false),
      (box) => fx.switched(box.center, on: true),
      (box) => fx.switched(box.center, on: false),
    ]) {
      effect(box);
      await tester.pump(const Duration(milliseconds: 40));
    }
    expect(fx.active, isTrue);
    await tester.pumpAndSettle(const Duration(milliseconds: 40));
    expect(fx.active, isFalse);
  });
}
