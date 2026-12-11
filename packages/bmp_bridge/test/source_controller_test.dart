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
    expect(src.hint, contains('Allow on the PC'));
  });

  test('the SAS code is available as soon as pairing produces it', () async {
    await src.connect('192.168.1.10');
    expect(src.sas, '483920');
  });

  test('a refused pairing is an error, not a silent idle', () async {
    backend.failOn = 'startSource';
    final ok = await src.connect('10.0.0.5');
    expect(ok, isFalse);
    expect(src.error, contains('could not pair with 10.0.0.5'));
    expect(src.started, isFalse);
  });

  test('audio only flows once connected', () {
    src.feed(List.filled(960, 0.1));
    expect(backend.calls.where((c) => c.startsWith('pushPcm')), isEmpty);
  });

  test('each capture block becomes one push and a queue depth', () async {
    await src.connect('192.168.1.10');
    src.feed(List.filled(960, 0.1));
    src.feed(List.filled(960, 0.1));
    expect(backend.calls, contains('pushPcm:960'));
    expect(src.buffering, 20);
    // The counters themselves come from the polled snapshot, not from feed().
    src.refresh();
    expect(src.state!.packetCount, 2);
  });

  test('an empty block is not worth a crossing of the boundary', () async {
    await src.connect('192.168.1.10');
    src.feed(const []);
    expect(backend.calls.where((c) => c.startsWith('pushPcm')), isEmpty);
  });

  test('disconnect says goodbye and stops accepting audio', () async {
    await src.connect('192.168.1.10');
    await src.disconnect();
    expect(backend.calls, contains('stopSource'));
    expect(src.started, isFalse);
    expect(src.buffering, 0);
    src.feed(List.filled(960, 0.1));
    expect(backend.calls.where((c) => c.startsWith('pushPcm')), isEmpty);
  });

  test('polling tracks the hub becoming live', () async {
    src = SourceController(
      backend,
      identity: 'pixel-8',
      pollInterval: const Duration(milliseconds: 10),
    );
    await src.connect('192.168.1.10');
    src.startPolling();
    backend.sourceStateValue = fakeSourceState(state: 'streaming');
    await Future<void>.delayed(const Duration(milliseconds: 60));
    src.stopPolling();
    expect(src.live, isTrue);
    expect(src.hint, 'Streaming.');
  });

  test('a quiet pairing is not live, but still sends audio', () async {
    // Item 7's trap: "streaming" needs the PC to confirm audio, and nothing can be confirmed
    // until the phone is capturing. The word must therefore not gate the audio path.
    await src.connect('192.168.1.10');
    backend.sourceStateValue =
        fakeSourceState(running: true, state: 'connected');
    src.refresh();
    expect(src.started, isTrue);
    expect(src.live, isFalse);
    expect(src.hint, contains('has not said it can hear you'));
    src.feed(List.filled(960, 0.1));
    expect(backend.calls, contains('pushPcm:960'));
  });

  test('a refused pairing carries the reason, not only the word', () async {
    await src.connect('192.168.1.10');
    backend.sourceStateValue = fakeSourceState(
      running: false,
      state: 'refused',
      error: 'the PC refused the pairing: not paired',
    );
    src.refresh();
    expect(src.live, isFalse);
    expect(src.reason, 'the PC refused the pairing: not paired');
    expect(src.hint, 'the PC refused the pairing: not paired');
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
