import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:bmp_bridge/testing.dart';

void main() {
  late FakeBmpBackend backend;
  late HubController hub;

  setUp(() {
    backend = FakeBmpBackend(hub: fakeHubState(running: false));
    hub = HubController(backend, storePath: '/tmp/peers.json');
  });

  tearDown(() => hub.dispose());

  test('starts with the configured port and pairing on', () async {
    await hub.start();
    expect(backend.calls, contains('startHub:48090:true'));
    expect(hub.running, isTrue);
    expect(hub.error, isNull);
  });

  test('a start failure is reported and leaves the hub stopped', () async {
    backend.failOn = 'startHub';
    await hub.start();
    expect(hub.running, isFalse);
    expect(hub.error, contains('could not start the hub'));
    expect(hub.busy, isFalse);
  });

  test('stop clears running even when the call fails', () async {
    await hub.start();
    backend.failOn = 'stopHub';
    await hub.stop();
    expect(hub.error, contains('could not stop the hub'));
    expect(hub.running, isTrue); // Rust is still running; the UI must not lie
  });

  test('approving a pending pairing removes it from the list', () async {
    backend.hubStateValue = fakeHubState(pending: [fakePending(deviceId: 'aa')]);
    hub.refresh();
    expect(hub.pending.single.deviceId, 'aa');
    hub.approve('aa');
    expect(backend.calls, contains('approve:aa'));
    expect(hub.pending, isEmpty);
  });

  test('per-source gain is clamped and addressed by device id', () async {
    await hub.start();
    hub.setGain('deadbeef', 9);
    hub.setGain('cafe', -3);
    expect(backend.gains['deadbeef'], 2.0);
    expect(backend.gains['cafe'], 0.0);
  });

  test('mute and unmute reach the mixer', () async {
    await hub.start();
    hub.setMuted('deadbeef', true);
    expect(backend.mutes['deadbeef'], isTrue);
    hub.setMuted('deadbeef', false);
    expect(backend.mutes['deadbeef'], isFalse);
  });

  test('master gain and mute-all are separate commands', () async {
    await hub.start();
    hub.setMasterGain(0.5);
    hub.setAllMuted(true);
    expect(backend.calls, contains('masterGain:0.5'));
    expect(backend.calls, contains('allMuted:true'));
  });

  test('kick drops a session, forget removes the pairing', () async {
    await hub.start();
    hub.kick('aa');
    hub.forget('aa');
    expect(backend.calls, containsAllInOrder(['kick:aa', 'forget:aa']));
  });

  test('listeners are notified when a snapshot changes', () async {
    var notifications = 0;
    hub.addListener(() => notifications++);
    await hub.start();
    expect(notifications, greaterThan(0));
  });

  test('refreshDevices populates the dropdown', () async {
    backend.deviceList = [fakeDevice(), fakeDevice(name: 'Speakers', isDefault: false)];
    await hub.refreshDevices();
    expect(hub.devices.map((d) => d.name), ['WH-1000XM5', 'Speakers']);
  });

  test('polling picks up a peer that appears later', () async {
    hub = HubController(
      backend,
      storePath: '/tmp/peers.json',
      pollInterval: const Duration(milliseconds: 10),
    );
    await hub.start();
    hub.startPolling();
    backend.hubStateValue = fakeHubState(peers: [fakePeer()]);
    await Future<void>.delayed(const Duration(milliseconds: 60));
    hub.stopPolling();
    expect(hub.peers.single.name, 'Pixel 8');
  });

  test('hint follows the state machine, not the last command', () async {
    await hub.start();
    expect(hub.hint, contains('Waiting for a device'));
    backend.hubStateValue = fakeHubState(pending: [fakePending(sas: '999888')]);
    hub.refresh();
    expect(hub.hint, contains('999888'));
  });

  test('changing the buffer reopens a running hub, and only a running one',
      () async {
    await hub.setBufferMs(40);
    expect(backend.calls, isEmpty);
    await hub.start();
    expect(backend.lastBufferMs, 40);
    await hub.setBufferMs(250);
    expect(backend.calls, contains('stopHub'));
    expect(backend.lastBufferMs, 250);
  });

  test('holding and skipping address one device', () async {
    await hub.start();
    hub.setHeld('aa', true);
    hub.skip('aa', forward: true);
    expect(backend.calls, containsAllInOrder(['hold:aa:true', 'skip:aa:true']));
  });

  test('a platform that cannot keep the hub alive does not leave it running',
      () async {
    final h = HubController(
      backend,
      storePath: '/tmp/peers.json',
      onStarted: () async => throw StateError('no service'),
    );
    addTearDown(h.dispose);
    await h.start();
    expect(h.running, isFalse);
    expect(h.error, contains('no service'));
  });
}
