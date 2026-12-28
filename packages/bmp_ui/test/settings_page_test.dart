/// The settings: delay, output, who may play here, and the numbers.
library;

// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:bmp_bridge/testing.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'hub_page_test.dart' show open, peerId, quietPoll, settle;
import 'source_page_test.dart' show FakePhone;

class Harness {
  final settings = BmpSettings('');
  late final FakeBmpBackend backend;
  late final HubController hub;
}

Future<Harness> mountSettings(
  WidgetTester tester, {
  HubStateDto? state,
  SourceStateDto? source,
  List<DeviceDto> devices = const [],
  BmpPlatform? platform,
  void Function(Harness)? before,
}) async {
  await tester.binding.setSurfaceSize(const Size(700, 2200));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  final h = Harness()..backend = FakeBmpBackend(hub: state, source: source);
  if (devices.isNotEmpty) {
    h.backend.deviceList = devices;
  }
  h.hub = HubController(h.backend, storePath: '', pollInterval: quietPoll)
    ..startPolling()
    ..refreshDevices();
  final sender = SourceController(h.backend, identity: 'x', pollInterval: quietPoll)
    ..startPolling();
  addTearDown(h.hub.dispose);
  addTearDown(sender.dispose);
  before?.call(h);
  await tester.pumpWidget(MaterialApp(
    home: SettingsPage(
      hub: h.hub,
      source: sender,
      platform: platform ?? BmpPlatform(),
      settings: h.settings,
    ),
  ));
  await settle(tester);
  return h;
}

void main() {
  testWidgets('a shorter delay reopens the hub with a tight buffer',
      (tester) async {
    final h = await mountSettings(tester, state: fakeHubState(running: true));
    await settle(tester);

    await tester.tap(find.byKey(const Key('buffer-40')));
    await settle(tester);

    // It must shrink the buffer AND reopen the engine, because the output callback
    // period only changes when the sink is rebuilt.
    expect(h.hub.bufferMs, 40);
    expect(h.backend.lastBufferMs, 40);
    expect(h.backend.calls,
        containsAllInOrder(['stopHub', 'startHub:48090:true']));

    await tester.tap(find.byKey(const Key('buffer-80')));
    await settle(tester);
    expect(h.backend.lastBufferMs, 80);
  });

  testWidgets('changing the delay while stopped only stages it', (tester) async {
    final h = await mountSettings(tester, state: fakeHubState(running: false));
    await settle(tester);

    await tester.tap(find.byKey(const Key('buffer-40')));
    await settle(tester);

    // Do not open a hub behind the user's back.
    expect(h.backend.calls, isEmpty);
    expect(h.hub.bufferMs, 40);

    await h.hub.start();
    expect(h.backend.lastBufferMs, 40);
  });

  testWidgets('choosing an output device reopens a running hub on it',
      (tester) async {
    final h = await mountSettings(
      tester,
      state: fakeHubState(running: true),
      devices: [
        fakeDevice(name: 'WH-1000XM5'),
        fakeDevice(name: 'Speakers', isDefault: false),
      ],
    );
    await settle(tester);

    await tester.tap(find.byKey(const Key('device-dropdown')));
    await open(tester);
    await tester.tap(find.textContaining('Speakers (2 ch').last);
    await open(tester);

    expect(h.hub.preferredDevice, 'Speakers');
    expect(h.backend.lastHub!.device, 'Speakers');
    expect(h.backend.calls,
        containsAllInOrder(['stopHub', 'startHub:48090:true']));
  });

  testWidgets('a device the hub cannot use is labelled as such', (tester) async {
    await mountSettings(
      tester,
      state: fakeHubState(running: false),
      devices: [fakeDevice(name: 'HDMI', usable: false)],
    );
    await settle(tester);

    await tester.tap(find.byKey(const Key('device-dropdown')));
    await open(tester);
    expect(find.textContaining('not usable by BMP'), findsOneWidget);
  });

  testWidgets('stats panel reports the session counters', (tester) async {
    await mountSettings(
      tester,
      state: fakeHubState(
        running: true,
        peers: [fakePeer()],
        packets: 620,
        bytes: 116000,
        engineState:
            fakeEngine(underruns: 2, sources: [fakeSourceMeter()]),
      ),
    );
    await settle(tester);

    expect(find.byKey(const Key('stats')), findsNothing);
    await tester.tap(find.byKey(const Key('details')));
    await settle(tester);
    expect(find.byKey(const Key('stats')), findsOneWidget);
    expect(find.textContaining('620 packets'), findsOneWidget);
    expect(find.textContaining('113 KB'), findsOneWidget);
    expect(find.text('2'), findsOneWidget);
    expect(find.textContaining('82 ms buffered'), findsOneWidget);
  });

  testWidgets('while sending, the numbers are about the sending', (tester) async {
    await mountSettings(tester,
        source: fakeSourceState(packets: 412, bytes: 77456, droppedFrames: 9));
    await tester.tap(find.byKey(const Key('details')));
    await settle(tester);
    expect(find.textContaining('412 packets, 76 KB, opus'), findsOneWidget);
    expect(find.text('4 ms'), findsOneWidget);
    expect(find.text('90 ms'), findsOneWidget);
    expect(find.text('75 µs per block'), findsOneWidget);
  });

  testWidgets('a device that was allowed can be forgotten', (tester) async {
    final h = await mountSettings(tester, state: fakeHubState(running: true));
    await tester.tap(find.byKey(const Key('forget-Pixel 8')));
    await settle(tester);
    expect(h.backend.calls, contains('forget:$peerId'));
  });

  testWidgets('a place this device played on can be forgotten', (tester) async {
    final h = await mountSettings(tester,
        before: (h) => h.settings.remember(
            (name: 'Office PC', address: '10.0.0.7:48090', fingerprint: 'F00D')));
    await tester.tap(find.byKey(const Key('forget-Office PC')));
    await settle(tester);
    expect(h.settings.hubs, isEmpty);
    expect(find.text('Office PC'), findsNothing);
  });

  testWidgets('silencing the phone while it sends applies at once', (tester) async {
    final phone = FakePhone();
    final h = await mountSettings(tester, source: fakeSourceState(), platform: phone);
    await tester.tap(find.byKey(const Key('quiet-setting')));
    await settle(tester);
    expect(phone.calls, contains('quiet:true'));
    expect(h.settings.quiet, isTrue);
  });
}
