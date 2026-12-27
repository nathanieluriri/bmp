// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'android.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // A missing native library must leave a screen that says so, not a crash.
  String? startupError;
  try {
    await initBmpBridge();
  } catch (e) {
    startupError = '$e';
  }
  final android = AndroidPlatform();
  runApp(BmpApp(
    backend: const FrbBmpBackend(),
    platform: android,
    deviceName: await android.deviceName(),
    directory: await android.directory(),
    identity: await android.identity(),
    findAddress: primaryLanIPv4,
    startupError: startupError,
  ));
}
