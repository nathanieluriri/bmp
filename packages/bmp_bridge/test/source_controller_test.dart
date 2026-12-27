import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:bmp_bridge/testing.dart';

void main() {
  late FakeBmpBackend backend;
  late SourceController src;

  setUp(() {
    backend = FakeBmpBackend();
    src = SourceController(backend, identity: 'pixel-8');
  });

  tearDown(() => src.dispose());

  test('connect pairs and reports the state the hub left us in', () async {
    final ok = await src.connect('192.168.1.10');
    expect(ok, isTrue);
    expect(backend.calls, contains('startSource:192.168.1.10:0'));
    expect(src.started, isTrue);
    expect(src.live, isFalse);
    expect(src.hint, contains('press Allow'));
  });

  test('the SAS code is available as soon as pairing produces it', () async {
    await src.connect('192.168.1.10');
    expect(src.sas, '483920');
  });

  test('a refused pairing is an error, not a silent idle', () async {
    backend.failOn = 'startSource';
    final ok = await src.connect('10.0.0.5');
    expect(ok, isFalse);
    expect(src.error, contains('could not connect to 10.0.0.5'));
    expect(src.started, isFalse);
  });

  test('pausing reaches the sender at once and shows up in the hint', () async {
    await src.connect('192.168.1.10');
    backend.sourceStateValue = fakeSourceState(state: 'live');
    src.setPaused(true);
    expect(backend.calls, contains('pauseSource:true'));
    expect(src.paused, isTrue);
    expect(src.hint, 'Paused.');
    src.setPaused(false);
    expect(src.hint, 'Sending.');
  });

  test('a known hub is asked for by its identity, not just its address',
      () async {
    await src.connect('192.168.1.10', fingerprint: 'DB94');
    expect(backend.lastSource!.expectFingerprint, 'DB94');
    expect(backend.lastSource!.bitrate, 160000);
  });

  test('the reason Rust gives beats the generic state text', () {
    backend.sourceStateValue = fakeSourceState(
        running: false, state: 'rejected', error: 'the hub disconnected this device');
    src.refresh();
    expect(src.hint, 'the hub disconnected this device');
  });

  test('silence is explained, not shown as a fault', () {
    backend.sourceStateValue = fakeSourceState(state: 'live', idle: true);
    src.refresh();
    expect(src.hint, contains('Play something'));
  });

  test('a refused session does not block the next attempt', () async {
    await src.connect('192.168.1.10');
    backend.sourceStateValue = fakeSourceState(running: false, state: 'rejected');
    src.refresh();
    await src.connect('192.168.1.11');
    expect(
      backend.calls,
      containsAllInOrder(['stopSource', 'startSource:192.168.1.11:0']),
    );
  });

  test('disconnect says goodbye and goes idle', () async {
    await src.connect('192.168.1.10');
    await src.disconnect();
    expect(backend.calls, contains('stopSource'));
    expect(src.started, isFalse);
  });

  test('polling tracks the hub becoming live', () async {
    src = SourceController(
      backend,
      identity: 'pixel-8',
      pollInterval: const Duration(milliseconds: 10),
    );
    await src.connect('192.168.1.10');
    src.startPolling();
    backend.sourceStateValue = fakeSourceState(state: 'live');
    await Future<void>.delayed(const Duration(milliseconds: 60));
    src.stopPolling();
    expect(src.live, isTrue);
    expect(src.hint, 'Sending.');
  });

  test('browse returns the hub the bridge discovered', () async {
    final hubs = await src.browse(const Duration(milliseconds: 300));
    expect(hubs.single.name, 'Living Room PC');
    expect(hubs.single.port, 48090);
    expect(backend.calls, contains('scanHubs:300'));
  });

  test('uptime follows the packet counter', () async {
    backend.sourceStateValue = fakeSourceState(packets: 1200);
    src.refresh();
    expect(src.uptimeSeconds, 12);
  });
}
