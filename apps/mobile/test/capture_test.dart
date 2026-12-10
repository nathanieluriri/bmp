/// Unit tests for the capture plumbing that does not need Android.
///
/// The PCM decode is the one place the phone's byte order, scale factor and
/// sample layout are all decided, and getting it wrong means the hub plays noise
/// or silence. Everything else here is what happens when the platform channel has
/// nobody listening — which is every non-Android run, including these tests.
library;

import 'dart:typed_data';

import 'package:bmp_mobile/capture.dart';
import 'package:bmp_mobile/source_page.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

ByteData pcm(List<int> samples) {
  final out = ByteData(samples.length * 2);
  for (var i = 0; i < samples.length; i++) {
    out.setInt16(i * 2, samples[i], Endian.little);
  }
  return out;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('decodePcm16 reads little-endian s16 and scales to [-1, 1)', () {
    final out = decodePcm16(pcm([0, 16384, 32767, -32768, -1]));
    expect(out, hasLength(5));
    expect(out[0], 0.0);
    expect(out[1], 0.5);
    expect(out[2], closeTo(1.0, 1e-4));
    expect(out[3], -1.0);
    expect(out[4], closeTo(-1 / 32768, 1e-9));
    expect(out, isA<Float32List>());
  });

  test('decodePcm16 of an empty block is empty, not an error', () {
    expect(decodePcm16(ByteData(0)), isEmpty);
  });

  test('a full 10 ms block decodes to 960 interleaved samples', () {
    final block = pcm(List.filled(960, 1000));
    final out = decodePcm16(block);
    expect(out, hasLength(960));
    expect(out.every((s) => (s - 1000 / 32768).abs() < 1e-9), isTrue);
    // 48 kHz stereo: 960 samples is 10 ms of audio, i.e. one BMP packet.
    expect(out.length / captureChannels * 1000 / captureSampleRate, 10);
  });

  test('peakOf reports the loudest excursion, either sign', () {
    expect(peakOf(Float32List.fromList([0.1, -0.7, 0.3])), closeTo(0.7, 1e-6));
    expect(peakOf(Float32List(0)), 0.0);
  });

  group('splitHub', () {
    test('bare address uses the default port', () {
      expect(splitHub('192.168.1.10'), (host: '192.168.1.10', port: 0));
    });

    test('explicit port is kept', () {
      expect(splitHub('192.168.1.10:48099'),
          (host: '192.168.1.10', port: 48099));
    });

    test('surrounding spaces are ignored', () {
      expect(splitHub('  10.0.0.5:48090 '), (host: '10.0.0.5', port: 48090));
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

  group('without an Android side', () {
    final capture = AudioCapture(
      control: const MethodChannel('bmp.test/absent'),
      audio: const EventChannel('bmp.test/absent'),
      net: const MethodChannel('bmp.test/absent'),
    );

    test('capture is unavailable', () async {
      expect(await capture.available(), isFalse);
    });

    test('identity refuses a constant where the name still falls back',
        () async {
      // The name is only what the hub displays, so a constant is harmless. The
      // identity is the phone's secret, and one public constant would be shared
      // by every phone that lost its preferences, so it must throw instead.
      await expectLater(
          capture.identity(), throwsA(isA<CaptureIdentityUnavailable>()));
      expect(await capture.deviceName(), 'Android phone');
    });

    test('an empty stored identity is not usable as a pairing label', () async {
      // The hub derives the device id from this string, so an empty answer must
      // not quietly become some default that two phones then share.
      final binding = TestWidgetsFlutterBinding.ensureInitialized();
      const channel = MethodChannel('bmp.test/empty-identity');
      binding.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async => '');
      final c = AudioCapture(
        control: channel,
        audio: const EventChannel('bmp.test/absent'),
        net: const MethodChannel('bmp.test/absent'),
      );
      await expectLater(
          c.identity(), throwsA(isA<CaptureIdentityUnavailable>()));
    });

    test('a stored identity is handed back unchanged', () async {
      final binding = TestWidgetsFlutterBinding.ensureInitialized();
      const channel = MethodChannel('bmp.test/stored-identity');
      binding.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async => 'aabbccddeeff');
      final c = AudioCapture(
        control: channel,
        audio: const EventChannel('bmp.test/absent'),
        net: const MethodChannel('bmp.test/absent'),
      );
      expect(await c.identity(), 'aabbccddeeff');
    });
  });
}
