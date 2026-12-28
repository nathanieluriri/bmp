// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

import 'dart:io';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:path_provider/path_provider.dart';

import 'windows.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // A missing native library must leave a window that says so, not a blank one.
  String? startupError;
  try {
    await initBmpBridge();
  } catch (e) {
    startupError = '$e';
  }
  final documents = await getApplicationDocumentsDirectory();
  const backend = FrbBmpBackend();
  runApp(BmpApp(
    backend: backend,
    platform: WindowsPlatform(backend),
    deviceName: Platform.localHostname,
    directory: documents.path,
    findAddress: primaryLanIPv4,
    startupError: startupError,
  ));
}
