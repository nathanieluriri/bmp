// See the note in apps/desktop/lib/hub_page.dart — the in-SDK Material library is
// deliberate.
// ignore_for_file: deprecated_member_use

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'capture.dart';
import 'source_page.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  String? startupError;
  try {
    await initBmpBridge();
  } catch (e) {
    // A missing cdylib must still leave the user a screen to read, not a crash.
    startupError = '$e';
  }
  // Both of these answer with a constant off-device, so the UI never blocks on
  // Android being there.
  final capture = AudioCapture();
  final identity = await capture.identity();
  final deviceName = await capture.deviceName();
  runApp(BmpMobile(
    backend: const FrbBmpBackend(),
    capture: capture,
    identity: identity,
    deviceName: deviceName,
    startupError: startupError,
  ));
}

class BmpMobile extends StatefulWidget {
  const BmpMobile({
    super.key,
    required this.backend,
    required this.identity,
    required this.deviceName,
    this.capture,
    this.startupError,
  });

  final BmpBackend backend;

  /// Per-install stable: it is what the hub remembers this phone by.
  final String identity;

  /// Shown on the hub's peer row, so pairing can be confirmed by eye.
  final String deviceName;
  final AudioCapture? capture;
  final String? startupError;

  @override
  State<BmpMobile> createState() => _BmpMobileState();
}

class _BmpMobileState extends State<BmpMobile> {
  late final SourceController source;

  @override
  void initState() {
    super.initState();
    source = SourceController(
      widget.backend,
      identity: widget.identity,
      deviceName: widget.deviceName,
    )..startPolling();
  }

  @override
  void dispose() {
    source.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'BMP',
      debugShowCheckedModeBanner: false,
      theme: ThemeData(
        colorScheme: ColorScheme.fromSeed(seedColor: const Color(0xFF2E7D66)),
        useMaterial3: true,
      ),
      home: SourcePage(
        source: source,
        capture: widget.capture,
        startupError: widget.startupError,
      ),
    );
  }
}
