/// The Dart half of the phone's platform channel, with Kotlin mocked.
library;

import 'package:bmp_mobile/android.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const _channel = MethodChannel('bmp.test/device');

void main() {
  final messenger =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  final calls = <String>[];
  Object? refusal;

  setUp(() {
    calls.clear();
    refusal = null;
    messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add([call.method, call.arguments].nonNulls.join(':'));
      if (call.method == 'startCapture' && refusal != null) {
        throw refusal!;
      }
      return switch (call.method) {
        'identity' => 'a-secret',
        'name' => 'Pixel 8',
        'directory' => '/data/no_backup',
        _ => null,
      };
    });
  });

  tearDown(() => messenger.setMockMethodCallHandler(_channel, null));

  test('what Kotlin knows about the phone comes through', () async {
    final a = AndroidPlatform(channel: _channel);
    expect(await a.identity(), 'a-secret');
    expect(await a.deviceName(), 'Pixel 8');
    expect(await a.directory(), '/data/no_backup');
  });

  test('every command reaches Kotlin with its argument', () async {
    final a = AndroidPlatform(channel: _channel);
    expect(await a.startCapture(), isTrue);
    await a.capturePaused(true);
    await a.setQuiet(false);
    await a.scanning(true);
    await a.hubStarted('192.168.1.30');
    await a.hubStopped();
    await a.splashDone();
    await a.stopCapture();
    await a.sendingTo('Office PC');
    await a.hubChanged(const HubNews(
        playing: ['Pixel 8'], asking: 'Galaxy A54', code: '112233', askingId: 'ab12'));
    expect(calls, [
      'startCapture', 'capturePaused:true', 'quiet:false', 'multicast:true',
      'startHub:192.168.1.30', 'stopHub', 'splash', 'stopCapture',
      'sendingTo:Office PC',
      'hubNews:{playing: [Pixel 8], held: false, asking: Galaxy A54, code: 112233, id: ab12}',
    ]);
  });

  test('a refusal is explained and can be dismissed', () async {
    refusal = PlatformException(code: 'denied', message: 'capture was not allowed');
    final a = AndroidPlatform(channel: _channel);
    expect(await a.startCapture(), isFalse);
    expect(a.captureError, contains('capture was not allowed'));
    a.clearCaptureError();
    expect(a.captureError, isNull);
  });

  test('a capture that fails later reports itself', () async {
    final a = AndroidPlatform(channel: _channel);
    var told = 0;
    a.addListener(() => told++);
    Future<void> tell(String? error) => messenger.handlePlatformMessage(
          _channel.name,
          const StandardMethodCodec().encodeMethodCall(
              MethodCall('capture', {'on': false, 'error': error})),
          (_) {},
        );
    await tell('Android ended the audio capture');
    expect(a.captureError, 'Android ended the audio capture');
    // An ordinary stop is not an error and must not hide one.
    await tell(null);
    expect(a.captureError, isNotNull);
    expect(told, 1);
  });

  test('Allow on the notification reaches the app', () async {
    final a = AndroidPlatform(channel: _channel);
    final answers = <String>[];
    a.onAnswer = (id, allow) => answers.add('$id:$allow');
    await messenger.handlePlatformMessage(
      _channel.name,
      const StandardMethodCodec()
          .encodeMethodCall(const MethodCall('answer', {'id': 'ab12', 'allow': true})),
      (_) {},
    );
    expect(answers, ['ab12:true']);
  });

  test('without Kotlin nothing throws', () async {
    const absent = MethodChannel('bmp.test/absent');
    final a = AndroidPlatform(channel: absent);
    expect(await a.identity(), '');
    expect(await a.deviceName(), 'Android phone');
    expect(await a.startCapture(), isFalse);
    expect(a.captureError, isNotNull);
    await a.splashDone();
  });
}
