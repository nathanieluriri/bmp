/// What the screens need from the operating system.
library;

import 'package:flutter/foundation.dart';

/// The defaults fit a computer, where Rust opens the audio devices itself. The
/// phone overrides them, because Android wants services and consent.
class BmpPlatform extends ChangeNotifier {
  bool get isPhone => false;

  /// Why the capture is not running, if that needs explaining.
  String? get captureError => null;

  void clearCaptureError() {}

  /// Ask for whatever consent the system wants and start capturing. False when it
  /// was refused.
  Future<bool> startCapture() async => true;

  /// End the capture session completely.
  Future<void> stopCapture() async {}

  Future<void> capturePaused(bool on) async {}

  /// Silence this device's own speaker while it sends.
  Future<void> setQuiet(bool on) async {}

  /// Wraps a network scan, for systems that filter the replies otherwise.
  Future<void> scanning(bool on) async {}

  /// Completes when the system's splash screen is gone.
  Future<void> splashDone() async {}

  Future<void> hubStarted(String address) async {}

  Future<void> hubStopped() async {}

  /// Where the sound is going, for the system's own notification.
  Future<void> sendingTo(String name) async {}

  /// What this hub is doing, for the system's own notification: who is playing,
  /// and who is waiting to be allowed, with the code to compare.
  Future<void> hubChanged(HubNews news) async {}

  /// Set by the app: the system's own notification answered a device's request.
  void Function(String deviceId, bool allow)? onAnswer;
}

/// What the hub's notification should say.
@immutable
class HubNews {
  const HubNews({
    this.playing = const [],
    this.held = false,
    this.asking = '',
    this.code = '',
    this.askingId = '',
  });

  /// Devices whose sound is coming out here now.
  final List<String> playing;

  /// Every device is paused from this side.
  final bool held;

  /// A device waiting to be allowed, and its code.
  final String asking;
  final String code;
  final String askingId;

  @override
  bool operator ==(Object other) =>
      other is HubNews &&
      listEquals(other.playing, playing) &&
      other.held == held &&
      other.asking == asking &&
      other.code == code &&
      other.askingId == askingId;

  @override
  int get hashCode => Object.hash(Object.hashAll(playing), held, asking, code, askingId);
}
