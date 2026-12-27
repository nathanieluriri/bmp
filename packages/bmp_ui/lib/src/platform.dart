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
}
