/// The phone's half of [BmpPlatform]: consent, services and locks, all of which
/// live in Kotlin. No audio comes through here.
library;

import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/services.dart';

const String deviceChannelName = 'bmp.local.bmp/device';

class AndroidPlatform extends BmpPlatform {
  AndroidPlatform({this._channel = const MethodChannel(deviceChannelName)}) {
    _channel.setMethodCallHandler(_onCall);
  }

  final MethodChannel _channel;
  String? _error;

  @override
  bool get isPhone => true;

  @override
  String? get captureError => _error;

  /// A per-install secret the hub's pairing record is derived from.
  Future<String> identity() => _text('identity');

  Future<String> deviceName() => _text('name', fallback: 'Android phone');

  /// Private storage that stays out of backups.
  Future<String> directory() => _text('directory');

  Future<String> _text(String method, {String fallback = ''}) async {
    try {
      return await _channel.invokeMethod<String>(method) ?? fallback;
    } on Exception {
      return fallback;
    }
  }

  /// The service ends itself when the user stops it from the notification, the
  /// system sheet or the lock screen, and says why when it was not the user.
  Future<void> _onCall(MethodCall call) async {
    if (call.method == 'answer') {
      final args = call.arguments as Map;
      onAnswer?.call(args['id'] as String, args['allow'] == true);
    }
    if (call.method == 'capture') {
      final error = (call.arguments as Map)['error'] as String?;
      if (error != null) {
        _show(error);
      }
    }
  }

  void _show(String? error) {
    if (_error != error) {
      _error = error;
      notifyListeners();
    }
  }

  @override
  void clearCaptureError() => _show(null);

  @override
  Future<bool> startCapture() async {
    try {
      await _channel.invokeMethod<void>('startCapture');
      return true;
    } on PlatformException catch (e) {
      _show('Nothing is being sent: ${e.message ?? e.code}.');
    } on MissingPluginException {
      _show('This device cannot capture audio.');
    }
    return false;
  }

  @override
  Future<void> stopCapture() => _channel.invokeMethod<void>('stopCapture');

  @override
  Future<void> capturePaused(bool on) =>
      _channel.invokeMethod<void>('capturePaused', on);

  @override
  Future<void> setQuiet(bool on) => _channel.invokeMethod<void>('quiet', on);

  @override
  Future<void> scanning(bool on) => _channel.invokeMethod<void>('multicast', on);

  @override
  Future<void> splashDone() async {
    try {
      await _channel.invokeMethod<void>('splash');
    } on MissingPluginException {
      // Nothing to wait for.
    }
  }

  @override
  Future<void> hubStarted(String address) =>
      _channel.invokeMethod<void>('startHub', address);

  @override
  Future<void> hubStopped() => _channel.invokeMethod<void>('stopHub');

  @override
  Future<void> sendingTo(String name) => _channel.invokeMethod<void>('sendingTo', name);

  @override
  Future<void> hubChanged(HubNews news) => _channel.invokeMethod<void>('hubNews', {
        'playing': news.playing,
        'held': news.held,
        'asking': news.asking,
        'code': news.code,
        'id': news.askingId,
      });
}
