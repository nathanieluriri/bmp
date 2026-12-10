/// The Android half of the sender: captured media audio, delivered to Dart.
///
/// Rust owns the protocol and the encoder, and Android owns the capture — the
/// two never meet directly. `MainActivity.kt` opens an `AudioRecord` fed by
/// `AudioPlaybackCaptureConfiguration` (which is the only way to get *other*
/// apps' audio on Android, and it needs a `MediaProjection` token) and pushes
/// little-endian PCM over an `EventChannel`. This file turns that into floats the
/// bridge can queue, and holds the multicast lock Android insists on before a
/// UDP socket may receive the mDNS replies the hub advertises with.
library;

import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/services.dart';

/// 48 kHz stereo, matching `bmp_common::STANDARD_SAMPLE_RATE` / `STANDARD_CHANNELS`.
/// The capture is opened at this rate so no resampler sits between the OS and the
/// encoder.
const int captureSampleRate = 48000;
const int captureChannels = 2;

/// The three platform channels `MainActivity.kt` registers.
const String captureChannelName = 'bmp.local.bmp/capture';
const String audioChannelName = 'bmp.local.bmp/audio';
const String netChannelName = 'bmp.local.bmp/net';

/// Little-endian s16le bytes from Kotlin → normalised floats.
///
/// Pure and allocation-light so it can be unit-tested without a device; `/32768`
/// keeps full scale inside [-1, 1), which is what the mixer and the Opus encoder
/// both expect.
Float32List decodePcm16(ByteData data) {
  final n = data.lengthInBytes ~/ 2;
  final out = Float32List(n);
  for (var i = 0; i < n; i++) {
    out[i] = data.getInt16(i * 2, Endian.little) / 32768.0;
  }
  return out;
}

/// Peak of one block, for the "is anything actually playing?" readout.
double peakOf(Float32List samples) {
  var peak = 0.0;
  for (final s in samples) {
    final v = s.abs();
    if (v > peak) {
      peak = v;
    }
  }
  return peak;
}

/// The per-install secret could not be read from the Android side.
///
/// The identity is a private key, not a display label: the hub derives the
/// device id from it. Substituting a public constant would make every phone that
/// hit the failure share one secret, so two devices would look like one and a
/// stolen pairing record could not be told from the real one. Better to stop and
/// say so than to pair on something guessable.
class CaptureIdentityUnavailable implements Exception {
  const CaptureIdentityUnavailable(this.message);

  final String message;

  @override
  String toString() => message;
}

class AudioCapture {
  /// The channels can be swapped out so `flutter test` can feed fake capture
  /// blocks without an Android device underneath.
  AudioCapture({
    MethodChannel? control,
    EventChannel? audio,
    MethodChannel? net,
  })  : _control = control ?? const MethodChannel(captureChannelName),
        _audio = audio ?? const EventChannel(audioChannelName),
        _net = net ?? const MethodChannel(netChannelName);

  final MethodChannel _control;
  final EventChannel _audio;
  final MethodChannel _net;

  StreamSubscription<Float32List>? _sub;

  /// Blocks of interleaved stereo samples, as the OS delivered them.
  Stream<Float32List> get frames => _audio
      .receiveBroadcastStream()
      .cast<Uint8List>()
      .map((bytes) => decodePcm16(ByteData.sublistView(bytes)));

  /// Whether this platform has a capture implementation at all. False on desktop
  /// and in `flutter test`, where the channel has no handler.
  Future<bool> available() async {
    try {
      return await _control.invokeMethod<bool>('available') ?? false;
    } on PlatformException {
      return false;
    } catch (_) {
      return false;
    }
  }

  /// Shows the system media-projection consent sheet. Returns when the user has
  /// answered: `granted`, or a PlatformException whose message is `denied`.
  ///
  /// Android 14+ only allows `getMediaProjection` while a `mediaProjection`
  /// foreground service is running, which is what `CaptureService.kt` is for.
  Future<void> grant() => _control.invokeMethod<void>('grant');

  /// A stable per-device secret. The hub keys its pairing record on the identity
  /// derived from this (`identity_for` in `rust/bmp-bridge/src/api.rs`), so it has to
  /// survive restarts and it must not be guessable: the Kotlin side generates 32
  /// random bytes on first launch and keeps them in private preferences.
  ///
  /// Throws [CaptureIdentityUnavailable] rather than falling back to a constant:
  /// a phone that cannot read its own secret must not pair as if it had one.
  Future<String> identity() async {
    final String? stored;
    try {
      stored = await _control.invokeMethod<String>('identity');
    } catch (e) {
      throw CaptureIdentityUnavailable(
          'Android did not answer the identity request: $e');
    }
    if (stored == null || stored.isEmpty) {
      throw CaptureIdentityUnavailable(
          'Android has no stored identity for this install');
    }
    return stored;
  }

  /// What to show on the hub's peer row, e.g. "Pixel 8".
  Future<String> deviceName({String fallback = 'Android phone'}) =>
      _text('name', fallback);

  Future<String> _text(String method, String fallback) async {
    try {
      return await _control.invokeMethod<String>(method) ?? fallback;
    } catch (_) {
      return fallback;
    }
  }

  Future<void> start() => _control.invokeMethod<void>('start');

  Future<void> stop() => _control.invokeMethod<void>('stop');

  /// Holds/releases `WifiManager.MulticastLock` so the Rust mDNS socket can hear
  /// the hub's replies. Released as soon as discovery is done: it keeps the Wi-Fi
  /// radio awake and costs battery.
  Future<void> multicast(bool on) =>
      _net.invokeMethod<void>('multicast', {'on': on});

  /// Subscribes [onBlock] to the capture stream. Idempotent.
  ///
  /// The subscription is opened *before* the OS is told to start, because the
  /// Kotlin side drops blocks until a listener exists — otherwise the first
  /// packets of every session are thrown away.
  Future<void> listen(void Function(Float32List) onBlock) async {
    if (_sub != null) {
      return;
    }
    _sub = frames.listen(onBlock, onError: (Object _) => unawaited(stop()));
    try {
      await start();
    } catch (e) {
      await cancel();
      rethrow;
    }
  }

  Future<void> cancel() async {
    final sub = _sub;
    _sub = null;
    // Tell the OS to stop first — that is the step with a consequence, since a
    // running capture holds a notification and the projection token.
    await stop();
    // Cancelling the EventChannel subscription is a platform round-trip; it must
    // not gate the Disconnect button, so it is left to finish on its own.
    if (sub != null) {
      unawaited(sub.cancel());
    }
  }
}
