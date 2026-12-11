/// Widget tests for the sender screen, with Android mocked at the channel level.
///
/// Discovery, pairing, the consent flow and the "is audio actually moving"
/// readout are all exercised here: `setMockMethodCallHandler` stands in for
/// `MainActivity.kt` and `setMockStreamHandler` for the PCM stream, so the whole
/// phone-side control path (criteria 2, 3 and 7) is testable without a device.
library;

// See lib/source_view.dart for why the in-SDK Material library is deliberate.
// ignore_for_file: deprecated_member_use

import 'dart:typed_data';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:bmp_bridge/testing.dart';
import 'package:bmp_mobile/capture.dart';
import 'package:bmp_mobile/main.dart';
import 'package:bmp_mobile/source_view.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const _captureChannel = MethodChannel('bmp.test/capture');
const _audioChannel = EventChannel('bmp.test/audio');
const _netChannel = MethodChannel('bmp.test/net');

/// What the Dart side asked Kotlin to do, in order.
class CaptureLog {
  final List<String> methods = [];
  MockStreamHandlerEventSink? events;

  /// Refusing consent is the user's right and must be a visible outcome.
  bool deny = false;

  void install(TestWidgetsFlutterBinding binding) {
    binding.defaultBinaryMessenger.setMockMethodCallHandler(
      _captureChannel,
      (call) async {
        methods.add(call.method);
        switch (call.method) {
          case 'available':
            return true;
          case 'identity':
            return 'device-42';
          case 'name':
            return 'Pixel 8';
          case 'grant':
            if (deny) {
              throw PlatformException(code: 'denied', message: 'user refused');
            }
            return null;
          default:
            return null;
        }
      },
    );
    binding.defaultBinaryMessenger.setMockStreamHandler(
      _audioChannel,
      MockStreamHandler.inline(
        onListen: (args, sink) {
          events = sink;
        },
      ),
    );
    binding.defaultBinaryMessenger.setMockMethodCallHandler(
      _netChannel,
      (call) async {
        methods.add('${call.method}:${call.arguments?['on']}');
        return null;
      },
    );
  }
}

class Harness {
  Harness(this.backend, this.source);

  final FakeBmpBackend backend;
  final SourceController source;
}

Future<Harness> mountSource(
  WidgetTester tester, {
  SourceStateDto? state,
  AudioCapture? capture,
}) async {
  final backend = FakeBmpBackend(source: state);
  final source = SourceController(backend,
      identity: 'device-42',
      deviceName: 'Pixel 8',
      pollInterval: const Duration(minutes: 5))
    ..startPolling();
  addTearDown(source.dispose);
  // A phone-sized stage, which is the size these screens were drawn for. The old
  // page was a single column that tolerated a 1000-wide canvas; the shell centres
  // and constrains, so a tap has to land where a hand would reach.
  await tester.binding.setSurfaceSize(const Size(400, 880));
  addTearDown(() => tester.binding.setSurfaceSize(null));
  await tester.pumpWidget(MaterialApp(
    home: BmpMotion.pinned(
      scale: BmpMotion.off,
      child: SourceView(
        source: source,
        capture: capture ??
            AudioCapture(
                control: _captureChannel,
                audio: _audioChannel,
                net: _netChannel),
      ),
    ),
  ));
  await settle(tester);
  return Harness(backend, source);
}

/// Flushes the awaited channel round-trips. `pumpAndSettle` is unusable while the
/// controller's poll timer is alive.
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 10));
  }
}

Uint8List block(int samples, int value) {
  final out = ByteData(samples * 2);
  for (var i = 0; i < samples; i++) {
    out.setInt16(i * 2, value, Endian.little);
  }
  return out.buffer.asUint8List();
}

/// Brings a control into view and taps it, which is what a hand does. The live
/// screen is taller than a phone, so its button has to be scrolled to, and both
/// the scroll and a button's spring are animated: the pointer has to land where
/// the control ended up, not where it started.
Future<void> tapKey(WidgetTester tester, String key) async {
  final finder = find.byKey(Key(key));
  await tester.ensureVisible(finder);
  for (var i = 0; i < 20; i++) {
    await tester.pump(const Duration(milliseconds: 50));
  }
  await tester.ensureVisible(finder);
  await settle(tester);
  await tester.tap(finder);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('idle screen offers discovery and a typed address', (tester) async {
    await mountSource(tester, state: fakeSourceState(running: false, state: 'idle'));

    expect(find.text('NOT CONNECTED'), findsOneWidget);
    expect(find.text('Find the PC'), findsOneWidget); // the lead
    expect(find.textContaining('BMP has to be open on the PC'), findsOneWidget);
    expect(find.byKey(const Key('browse')), findsOneWidget);
    expect(find.byKey(const Key('address')), findsOneWidget);
    expect(find.byKey(const Key('connect-typed')), findsOneWidget);
  });

  testWidgets('Find PCs queries mDNS behind a multicast lock', (tester) async {
    final log = CaptureLog()..install(tester.binding);
    await mountSource(tester, state: fakeSourceState(running: false, state: 'idle'));

    await tapKey(tester, 'browse');
    await settle(tester);

    expect(log.methods, contains('multicast:true'));
    expect(log.methods, contains('multicast:false'));
    expect(find.byKey(const Key('hub-192.168.1.10:48090')), findsOneWidget);
    expect(find.textContaining('Living Room PC'), findsOneWidget);
  });

  testWidgets('tapping a discovered hub pairs on its address and port',
      (tester) async {
    CaptureLog().install(tester.binding);
    final h = await mountSource(
        tester, state: fakeSourceState(running: false, state: 'idle'));

    await tapKey(tester, 'browse');
    await settle(tester);
    await tapKey(tester, 'hub-192.168.1.10:48090');
    await settle(tester);

    expect(h.backend.calls, contains('startSource:192.168.1.10:48090'));
    expect(
        find.textContaining('Someone has to press Allow on the PC'),
        findsOneWidget);
    // The code the user has to read across to the PC, one painted plate per digit.
    expect(find.byKey(const Key('sas')), findsOneWidget);
    expect(
      find.descendant(
        of: find.byKey(const Key('sas')),
        matching: find.byType(CustomPaint),
      ),
      findsNWidgets(6),
    );
    expect(find.textContaining('PC key DB94-0E0F-38ED-9B88'), findsOneWidget);
  });

  testWidgets('a typed host:port is parsed before connecting', (tester) async {
    CaptureLog().install(tester.binding);
    final h = await mountSource(
        tester, state: fakeSourceState(running: false, state: 'idle'));

    await tapKey(tester, 'address');
    await tester.enterText(find.byKey(const Key('address')), '10.0.0.5:48091');
    await tapKey(tester, 'connect-typed');
    await settle(tester);

    expect(h.backend.calls, contains('startSource:10.0.0.5:48091'));
  });

  testWidgets('an empty address asks for one instead of calling Rust',
      (tester) async {
    CaptureLog().install(tester.binding);
    final h = await mountSource(
        tester, state: fakeSourceState(running: false, state: 'idle'));

    await tapKey(tester, 'connect-typed');
    await settle(tester);

    expect(find.text('Type an address, or find the PC first.'), findsOneWidget);
    expect(h.backend.calls, isNot(contains(startsWith('startSource'))));
  });

  testWidgets('refused consent is reported, not swallowed', (tester) async {
    final log = CaptureLog()
      ..deny = true
      ..install(tester.binding);
    await mountSource(tester, state: fakeSourceState(state: 'connected'));

    await tapKey(tester, 'grant');
    await settle(tester);

    expect(log.methods, contains('grant'));
    expect(find.byKey(const Key('capture-error')), findsOneWidget);
    expect(find.textContaining('Capture not granted'), findsOneWidget);
    expect(find.text('off'), findsOneWidget);
  });

  testWidgets('granted capture pushes decoded PCM into the sender',
      (tester) async {
    final log = CaptureLog()..install(tester.binding);
    final h = await mountSource(
        tester, state: fakeSourceState(state: 'connected'));

    expect(log.methods, contains('available'));
    expect(find.text('Allow capture'), findsOneWidget);

    await tapKey(tester, 'grant');
    await settle(tester);

    expect(log.methods, contains('grant'));
    expect(find.text('capturing'), findsOneWidget);
    expect(log.events, isNotNull);

    log.events!.success(block(960, 4000));
    await settle(tester);

    expect(h.backend.calls, contains('pushPcm:960'));
    final meter = tester.widget<BmpAudioLevel>(find.byType(BmpAudioLevel));
    expect(meter.level, closeTo(0.12, 0.01));
    expect(meter.peak, closeTo(0.12, 0.01));
  });

  testWidgets('disconnect stops capture and tells Rust', (tester) async {
    final log = CaptureLog()..install(tester.binding);
    final h = await mountSource(
        tester, state: fakeSourceState(state: 'connected'));

    await tapKey(tester, 'grant');
    await settle(tester);
    await tapKey(tester, 'disconnect');
    await settle(tester);

    expect(log.methods, contains('stop'));
    expect(h.backend.calls, contains('stopSource'));
    expect(find.text('NOT CONNECTED'), findsOneWidget);
  });

  testWidgets('stats show what was sent, and drops when there are any',
      (tester) async {
    CaptureLog().install(tester.binding);
    await mountSource(
      tester,
      state: fakeSourceState(
          state: 'streaming', packets: 412, bytes: 77456, droppedFrames: 960),
    );

    expect(find.byKey(const Key('stats')), findsOneWidget);
    expect(find.text('412'), findsOneWidget);
    expect(find.text('76 KB'), findsOneWidget);
    expect(find.text('Opus 96k'), findsOneWidget);
    expect(find.textContaining('188 byte packets'), findsOneWidget);
    expect(find.byKey(const Key('weak')), findsOneWidget);
    expect(find.textContaining('960 frames dropped'), findsOneWidget);
  });

  testWidgets('the app shell wires identity and device name from Android',
      (tester) async {
    final log = CaptureLog()..install(tester.binding);
    await tester.binding.setSurfaceSize(const Size(1000, 2200));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final backend = FakeBmpBackend(
        source: fakeSourceState(running: false, state: 'idle'));
    await tester.pumpWidget(BmpMobile(
      backend: backend,
      identity: 'device-42',
      deviceName: 'Pixel 8',
      capture: AudioCapture(
          control: _captureChannel, audio: _audioChannel, net: _netChannel),
    ));
    await settle(tester);

    expect(log.methods, contains('available'));
    expect(find.byKey(const Key('browse')), findsOneWidget);
    expect(find.byKey(const Key('startup-error')), findsNothing);
    // Unmount, so the shell's own controller cancels its poll timer.
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('a missing native library still renders the sender screen',
      (tester) async {
    CaptureLog().install(tester.binding);
    await tester.binding.setSurfaceSize(const Size(1000, 2200));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(BmpMobile(
      backend:
          FakeBmpBackend(source: fakeSourceState(state: 'streaming')),
      identity: 'device-42',
      deviceName: 'Pixel 8',
      startupError: 'bmp_bridge.dll is not present',
    ));
    await settle(tester);

    expect(find.byKey(const Key('startup-error')), findsOneWidget);
    expect(find.textContaining('bmp_bridge.dll'), findsOneWidget);
    // capture == null is the no-Android case, and it says so plainly.
    expect(find.textContaining('No audio capture on this platform'),
        findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });
}
