/// Widget tests for the hub screen.
///
/// These drive the real `HubPage` and `HubController` against `FakeBmpBackend`,
/// so the pairing flow (criterion 2), the per-source mixer (criterion 6) and the
/// device chooser (criteria 1 and 4) are covered on any machine, with no Rust
/// library, no Windows and no phone. The native side is covered by the Rust test
/// suite; what is under test here is that the UI asks for the right thing.
library;

// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:bmp_bridge/testing.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const peerId = '0011223344556677';
const pendingId = 'aabbccddeeff0011';

/// Long enough that the periodic poll cannot fire mid-assertion, and something
/// real for `dispose` to cancel.
final quietPoll = const Duration(minutes: 5);

/// Flushes an awaited command chain. `pumpAndSettle` cannot be used anywhere in
/// this file: the controller keeps a periodic timer alive.
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 4; i++) {
    await tester.pump(const Duration(milliseconds: 10));
  }
}

/// Lets an overlay route (dropdown menu, popup menu) finish its animation.
Future<void> open(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 500));
}

class Harness {
  Harness(this.backend, this.hub);

  final FakeBmpBackend backend;
  final HubController hub;
}

/// Tall surface, so the lazily-built `ListView` actually lays out the stats card.
Future<Harness> mountHub(
  WidgetTester tester, {
  HubStateDto? state,
  List<DeviceDto> devices = const [],
}) async {
  await tester.binding.setSurfaceSize(const Size(1000, 2200));
  addTearDown(() => tester.binding.setSurfaceSize(null));

  final backend = FakeBmpBackend(hub: state);
  if (devices.isNotEmpty) {
    backend.deviceList = devices;
  }
  final hub = HubController(backend,
      storePath: '/tmp/bmp-peers.json', pollInterval: quietPoll)
    ..startPolling()
    // Mirrors what BmpDesktop does on launch: the endpoint list is a separate
    // scan, not part of the hub snapshot.
    ..refreshDevices();
  addTearDown(hub.dispose);
  await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: HubPage(hub: hub)))));
  return Harness(backend, hub);
}

void main() {
  testWidgets('not running: says what to do and offers Start', (tester) async {
    await mountHub(tester, state: fakeHubState(running: false));
    await settle(tester);

    expect(find.text('Play here'), findsOneWidget);
    expect(find.byKey(const Key('start-stop')), findsOneWidget);
    expect(
      find.textContaining('Start the hub and any paired device can play'),
      findsOneWidget,
    );
  });

  testWidgets('Start calls startHub with the configured port', (tester) async {
    final h = await mountHub(tester, state: fakeHubState(running: false));
    await settle(tester);

    await tester.tap(find.byKey(const Key('start-stop')));
    await settle(tester);

    expect(h.backend.calls, contains('startHub:48090:true'));
    expect(find.text('Ready to play'), findsOneWidget);
    expect(find.textContaining('Waiting for a device'), findsOneWidget);
    expect(find.byKey(const Key('empty')), findsOneWidget);
    // Never the 0.0.0.0 it binds: nobody can dial that.
    expect(find.textContaining('0.0.0.0'), findsNothing);
  });

  testWidgets('the LAN address is shown for the phone to dial', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1000, 2200));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final backend = FakeBmpBackend(hub: fakeHubState(running: true));
    final hub = HubController(backend,
        storePath: '/tmp/bmp-peers.json', pollInterval: quietPoll)
      ..startPolling();
    addTearDown(hub.dispose);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: HubPage(hub: hub, localIp: '192.168.0.157')))));
    await settle(tester);

    // The usable LAN address (not the 0.0.0.0 bind address) is on screen.
    expect(find.byKey(const Key('listen-address')), findsOneWidget);
    expect(find.textContaining('192.168.0.157:48090'), findsWidgets);
  });

  testWidgets('Stop calls stopHub', (tester) async {
    final h = await mountHub(tester, state: fakeHubState(running: true));
    await settle(tester);

    await tester.tap(find.byKey(const Key('start-stop')));
    await settle(tester);

    expect(h.backend.calls, contains('stopHub'));
    expect(h.hub.running, isFalse);
  });

  testWidgets('a shorter delay reopens the hub with a tight buffer',
      (tester) async {
    final h = await mountHub(tester, state: fakeHubState(running: true));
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
    final h = await mountHub(tester, state: fakeHubState(running: false));
    await settle(tester);

    await tester.tap(find.byKey(const Key('buffer-40')));
    await settle(tester);

    // Do not open a hub behind the user's back.
    expect(h.backend.calls, isEmpty);
    expect(h.hub.bufferMs, 40);

    await tester.tap(find.byKey(const Key('start-stop')));
    await settle(tester);
    expect(h.backend.lastBufferMs, 40);
  });

  testWidgets('a pending pairing shows its SAS code and both buttons',
      (tester) async {
    final h = await mountHub(
      tester,
      state: fakeHubState(running: true, pending: [fakePending()]),
    );
    await settle(tester);

    expect(find.byKey(const Key('pending-$pendingId')), findsOneWidget);
    expect(find.textContaining('only if its screen shows this code'),
        findsOneWidget);
    expect(
      tester.widget<SasDigits>(find.byKey(const Key('sas-$pendingId'))).code,
      '483920',
    );
    expect(find.byKey(const Key('allow-$pendingId')), findsOneWidget);
    expect(find.byKey(const Key('deny-$pendingId')), findsOneWidget);
    // The instruction names the code the phone is showing.
    expect(find.textContaining('Check its code is 483920'), findsOneWidget);

    await tester.tap(find.byKey(const Key('allow-$pendingId')));
    await settle(tester);

    expect(h.backend.calls, contains('approve:$pendingId'));
    expect(find.byKey(const Key('pending-$pendingId')), findsNothing);
  });

  testWidgets('Deny refuses a pairing', (tester) async {
    final h = await mountHub(
      tester,
      state: fakeHubState(running: true, pending: [fakePending()]),
    );
    await settle(tester);

    await tester.tap(find.byKey(const Key('deny-$pendingId')));
    await settle(tester);

    expect(h.backend.calls, contains('deny:$pendingId'));
    expect(find.byKey(const Key('pending-$pendingId')), findsNothing);
  });

  testWidgets('peer row shows status, codec and buffer depth', (tester) async {
    await mountHub(
      tester,
      state: fakeHubState(running: true, peers: [fakePeer()]),
    );
    await settle(tester);

    expect(find.byKey(const Key('peer-$peerId')), findsOneWidget);
    expect(find.text('streaming'), findsOneWidget);
    expect(find.textContaining('opus'), findsOneWidget);
    expect(find.textContaining('82 ms buffered'), findsOneWidget);
    expect(
      find.textContaining('Playing 1 stream through WH-1000XM5'),
      findsOneWidget,
    );
  });

  testWidgets('an unapproved peer gets no mixer controls', (tester) async {
    await mountHub(
      tester,
      state: fakeHubState(
          running: true, peers: [fakePeer(accepted: false, streaming: false)]),
    );
    await settle(tester);

    expect(find.text('awaiting approval'), findsOneWidget);
    expect(find.byKey(const Key('gain-$peerId')), findsNothing);
  });

  testWidgets('level slider moves only that source', (tester) async {
    final h = await mountHub(
      tester,
      state: fakeHubState(running: true, peers: [fakePeer()]),
    );
    await settle(tester);

    final slider = find.byKey(const Key('gain-$peerId'));
    final width = tester.getRect(slider).width;
    // A drag starts at the thumb, which sits mid-track for gain 1.0 of 0..2.
    await tester.drag(slider, Offset(-width / 4, 0));
    await settle(tester);

    expect(h.backend.gains.keys, [peerId]);
    expect(h.backend.gains[peerId], inInclusiveRange(0.3, 0.7));
  });

  testWidgets('mute button mutes only that source', (tester) async {
    final h = await mountHub(
      tester,
      state: fakeHubState(running: true, peers: [fakePeer()]),
    );
    await settle(tester);

    await tester.tap(find.byKey(const Key('mute-$peerId')));
    await settle(tester);

    expect(h.backend.mutes, {peerId: true});
  });

  testWidgets('pause and skip act on that device', (tester) async {
    final h = await mountHub(
      tester,
      state: fakeHubState(running: true, peers: [fakePeer()]),
    );
    await settle(tester);

    await tester.tap(find.byKey(const Key('hold-$peerId')));
    await tester.tap(find.byKey(const Key('next-$peerId')));
    await settle(tester);

    expect(h.backend.calls,
        containsAllInOrder(['hold:$peerId:true', 'skip:$peerId:true']));
  });

  testWidgets('session menu can disconnect a phone', (tester) async {
    final h = await mountHub(
      tester,
      state: fakeHubState(running: true, peers: [fakePeer()]),
    );
    await settle(tester);

    await tester.tap(find.byKey(const Key('menu-$peerId')));
    await open(tester);
    await tester.tap(find.text('Disconnect'));
    await settle(tester);

    expect(h.backend.calls, contains('kick:$peerId'));
  });

  testWidgets('choosing an output device reopens a running hub on it',
      (tester) async {
    final h = await mountHub(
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
    await mountHub(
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
    await mountHub(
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

    expect(find.byKey(const Key('stats')), findsOneWidget);
    expect(find.textContaining('620 packets'), findsOneWidget);
    expect(find.textContaining('113 KB'), findsOneWidget);
    expect(find.textContaining('2 dropouts'), findsOneWidget);
    expect(find.textContaining('1 mixed source(s)'), findsOneWidget);
    expect(find.textContaining('Pixel 8 (0011223344556677)'), findsOneWidget);
  });

  testWidgets('no audio backend is said out loud', (tester) async {
    await mountHub(
      tester,
      state: fakeHubState(running: true, hasBackend: false),
    );
    await settle(tester);

    expect(find.textContaining('No audio output device found'), findsOneWidget);
    expect(find.textContaining('No usable audio endpoint'), findsOneWidget);
  });

  testWidgets('a failed start leaves the reason visible', (tester) async {
    final backend = FakeBmpBackend(hub: fakeHubState(running: false))
      ..failOn = 'startHub';
    final hub = HubController(backend,
        storePath: '/tmp/bmp-peers.json', pollInterval: quietPoll)
      ..startPolling();
    addTearDown(hub.dispose);
    await tester.binding.setSurfaceSize(const Size(1000, 2200));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: HubPage(hub: hub)))));
    await settle(tester);

    await tester.tap(find.byKey(const Key('start-stop')));
    await settle(tester);

    expect(hub.error, contains('could not start the hub'));
    expect(find.textContaining('could not start the hub'), findsOneWidget);
    // A later successful poll must not hide that failure.
    hub.refresh();
    expect(hub.error, contains('could not start the hub'));
  });
}
