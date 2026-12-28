/// Widget tests for the sending screen, against a fake bridge and a fake phone.
library;

// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:bmp_bridge/testing.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

/// What the UI asked the operating system to do, in order.
class FakePhone extends BmpPlatform {
  final List<String> calls = [];
  bool refuse = false;
  String? _error;

  @override
  bool get isPhone => true;

  @override
  String? get captureError => _error;

  @override
  void clearCaptureError() {
    _error = null;
    notifyListeners();
  }

  @override
  Future<bool> startCapture() async {
    calls.add('startCapture');
    if (refuse) {
      _error = 'Nothing is being sent: refused.';
      notifyListeners();
    }
    return !refuse;
  }

  @override
  Future<void> stopCapture() async => calls.add('stopCapture');

  @override
  Future<void> capturePaused(bool on) async => calls.add('paused:$on');

  @override
  Future<void> setQuiet(bool on) async => calls.add('quiet:$on');

  @override
  Future<void> scanning(bool on) async => calls.add('scanning:$on');

  @override
  Future<void> hubStarted(String address) async => calls.add('hubStarted:$address');

  @override
  Future<void> hubStopped() async => calls.add('hubStopped');

  @override
  Future<void> sendingTo(String name) async => calls.add('sendingTo:$name');

  @override
  Future<void> hubChanged(HubNews news) async => calls.add(
      'hub:${news.playing.join('+')}:${news.held}:${news.asking}:${news.code}');
}

class FakePc extends FakePhone {
  @override
  bool get isPhone => false;
}

class Harness {
  Harness(this.phone);

  final FakePhone phone;
  final settings = BmpSettings('');
  late final FakeBmpBackend backend;
  late final SourceController source;
}

/// `pumpAndSettle` is unusable while a poll timer is alive.
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 10));
  }
}

Future<Harness> mount(
  WidgetTester tester, {
  SourceStateDto? state,
  FakePhone? platform,
  void Function(Harness)? before,
}) async {
  await tester.binding.setSurfaceSize(const Size(500, 1600));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final h = Harness(platform ?? FakePhone());
  h.backend = FakeBmpBackend(source: state);
  h.source = SourceController(h.backend,
      identity: 'device-42',
      deviceName: 'Pixel 8',
      pollInterval: const Duration(minutes: 5))
    ..startPolling();
  addTearDown(h.source.dispose);
  before?.call(h);
  await tester.pumpWidget(MaterialApp(
    home: SourcePage(source: h.source, platform: h.phone, settings: h.settings),
  ));
  await settle(tester);
  return h;
}

void main() {
  testWidgets('opening the screen looks for hubs behind a multicast lock',
      (tester) async {
    final h = await mount(tester);
    expect(h.phone.calls, ['scanning:true', 'scanning:false']);
    expect(find.byKey(const Key('hub-192.168.1.10:48090')), findsOneWidget);
    expect(find.text('Living Room PC'), findsOneWidget);
    expect(find.byKey(const Key('address')), findsNothing);
    expect(find.byKey(const Key('type-address')), findsOneWidget);
  });

  testWidgets('the list keeps looking by itself while it is open', (tester) async {
    final h = await mount(tester);
    await tester.pump(const Duration(seconds: 7));
    await settle(tester);
    expect(h.phone.calls.where((c) => c == 'scanning:true'), hasLength(2));
  });

  testWidgets('finding nothing says what to do on the other device',
      (tester) async {
    await mount(tester, before: (h) => h.backend.hubs = []);
    expect(find.byKey(const Key('nothing-found')), findsOneWidget);
    expect(find.text('Tap Listen'), findsOneWidget);
    expect(find.byKey(const Key('type-address')), findsOneWidget);
  });

  testWidgets('one tap asks for consent, connects, and shows the code',
      (tester) async {
    final h = await mount(tester);
    await tester.tap(find.byKey(const Key('hub-192.168.1.10:48090')));
    await settle(tester);

    expect(h.phone.calls, contains('startCapture'));
    expect(h.backend.calls, contains('startSource:192.168.1.10:48090'));
    expect(h.backend.lastSource!.expectFingerprint, 'DB94-0E0F-38ED-9B88');
    expect(find.textContaining('press Allow'), findsOneWidget);
    expect(tester.widget<SasDigits>(find.byKey(const Key('sas'))).code, '483920');
  });

  testWidgets('refused consent never bothers the other device', (tester) async {
    final h = await mount(tester, before: (h) => h.phone.refuse = true);
    await tester.tap(find.byKey(const Key('hub-192.168.1.10:48090')));
    await settle(tester);

    expect(find.byKey(const Key('capture-error')), findsOneWidget);
    expect(h.backend.calls, isNot(contains(startsWith('startSource'))));
  });

  testWidgets('a connection that cannot start ends the capture again',
      (tester) async {
    final h = await mount(tester, before: (h) => h.backend.failOn = 'startSource');
    await tester.tap(find.byKey(const Key('hub-192.168.1.10:48090')));
    await settle(tester);

    expect(h.phone.calls, containsAllInOrder(['startCapture', 'stopCapture']));
    expect(find.textContaining('could not connect'), findsOneWidget);
  });

  testWidgets('a typed host:port is parsed before connecting', (tester) async {
    final h = await mount(tester);
    await tester.tap(find.byKey(const Key('type-address')));
    await settle(tester);
    await tester.enterText(find.byKey(const Key('address')), '10.0.0.5:48091');
    await tester.tap(find.byKey(const Key('connect')));
    await settle(tester);
    expect(h.backend.calls, contains('startSource:10.0.0.5:48091'));
  });

  testWidgets('an empty address asks for one instead of calling Rust',
      (tester) async {
    final h = await mount(tester);
    await tester.tap(find.byKey(const Key('type-address')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('connect')));
    await settle(tester);
    expect(find.byKey(const Key('notice')), findsOneWidget);
    expect(h.backend.calls, isNot(contains(startsWith('startSource'))));
  });

  testWidgets('a hub on another version is shown but cannot be picked',
      (tester) async {
    final h = await mount(tester, before: (h) {
      h.backend.hubs = const [
        FoundHubDto(
          name: 'Old PC',
          host: '192.168.1.9',
          port: 48090,
          fingerprint: 'AAAA',
          version: '0.0.9',
          compatible: false,
        ),
      ];
    });
    await tester.tap(find.text('Old PC'));
    await settle(tester);
    expect(find.textContaining('Update both devices'), findsOneWidget);
    expect(h.backend.calls, isNot(contains(startsWith('startSource'))));
  });

  testWidgets('pause is one tap and reaches the notification too', (tester) async {
    final h = await mount(tester, state: fakeSourceState());
    await tester.tap(find.byKey(const Key('pause')));
    await settle(tester);
    expect(h.backend.calls, contains('pauseSource:true'));
    expect(h.phone.calls, contains('paused:true'));
    expect(find.byTooltip('Resume'), findsOneWidget);
    expect(find.text('Paused'), findsOneWidget);
  });

  testWidgets('the sending controls say what they do, and the Wi-Fi is rated',
      (tester) async {
    await mount(tester, state: fakeSourceState());
    for (final word in ['Stop', 'Pause', 'Mute here']) {
      expect(find.text(word), findsOneWidget, reason: word);
    }
    expect(find.text('Good Wi-Fi'), findsOneWidget);
  });

  testWidgets('stop ends the sending and the screen capture', (tester) async {
    final h = await mount(tester, state: fakeSourceState());
    await tester.tap(find.byKey(const Key('disconnect')));
    await settle(tester);
    expect(h.backend.calls, contains('stopSource'));
    expect(h.phone.calls, contains('stopCapture'));
    expect(find.byKey(const Key('browse')), findsOneWidget);
  });

  testWidgets('silencing the phone applies at once and is remembered',
      (tester) async {
    final h = await mount(tester, state: fakeSourceState());
    await tester.tap(find.byKey(const Key('quiet')));
    await settle(tester);
    expect(h.phone.calls, contains('quiet:true'));
    expect(h.settings.quiet, isTrue);
  });

  testWidgets('a PC can be silenced, and says so only once it is', (tester) async {
    final h = await mount(tester,
        platform: FakePc(), state: fakeSourceState(silentHere: false));
    expect(find.byTooltip('Mute this PC'), findsOneWidget);
    await tester.tap(find.byKey(const Key('quiet')));
    await settle(tester);
    expect(h.phone.calls, contains('quiet:true'));
    expect(find.byKey(const Key('silent-here')), findsNothing);

    h.backend.sourceStateValue = fakeSourceState(silentHere: true);
    h.source.refresh();
    await settle(tester);
    expect(find.textContaining('This PC is muted'), findsOneWidget);
  });

  testWidgets('a PC that cannot be silenced says why, and can be asked again',
      (tester) async {
    final h = await mount(tester,
        platform: FakePc(),
        state: fakeSourceState(quietRefused: true),
        before: (h) => h.settings.quiet = true);
    expect(find.byKey(const Key('quiet-refused')), findsOneWidget);
    expect(find.text('Mute here'), findsOneWidget);
    await tester.tap(find.byKey(const Key('quiet')));
    await settle(tester);
    expect(h.phone.calls, ['quiet:true']);
    expect(h.settings.quiet, isTrue);
  });

  testWidgets('going live remembers the hub for next time', (tester) async {
    final h = await mount(tester);
    h.backend.sourceStateValue = fakeSourceState();
    h.source.refresh();
    await settle(tester);
    expect(h.settings.hubs.single.name, 'Living Room PC');
    expect(h.settings.hubs.single.fingerprint, 'DB94-0E0F-38ED-9B88');
  });

  testWidgets('sound that the network lost is said out loud', (tester) async {
    await mount(tester, state: fakeSourceState());
    expect(find.byKey(const Key('dropped')), findsNothing);
    await mount(tester, state: fakeSourceState(droppedFrames: 9));
    expect(find.textContaining('could not keep up for 90 ms'), findsOneWidget);
  });

  testWidgets('a device used before is one tap away when it is not found',
      (tester) async {
    final h = await mount(tester, before: (h) {
      h.backend.hubs = [];
      h.settings.remember(
          (name: 'Office PC', address: '10.0.0.7:48090', fingerprint: 'F00D'));
    });
    await tester.tap(find.byKey(const Key('known-10.0.0.7:48090')));
    await settle(tester);
    expect(h.backend.calls, contains('startSource:10.0.0.7:48090'));
    expect(h.backend.lastSource!.expectFingerprint, 'F00D');
  });

  group('splitHub', () {
    test('bare address uses the default port', () {
      expect(splitHub('192.168.1.10'), (host: '192.168.1.10', port: 0));
    });

    test('explicit port is kept, spaces are not', () {
      expect(splitHub('  10.0.0.5:48099 '), (host: '10.0.0.5', port: 48099));
    });

    test('a non-numeric port is treated as part of the host', () {
      expect(splitHub('pc.example'), (host: 'pc.example', port: 0));
      expect(splitHub('pc.example:http').port, 0);
    });

    test('out-of-range ports fall back to the default', () {
      expect(splitHub('10.0.0.5:0').port, 0);
      expect(splitHub('10.0.0.5:70000').port, 0);
    });
  });
}
