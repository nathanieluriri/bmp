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
  // The device name is only a label, so a constant is fine off-device. The
  // identity is not: see CaptureIdentityUnavailable.
  final capture = AudioCapture();
  final deviceName = await capture.deviceName();
  String identity;
  try {
    identity = await capture.identity();
  } on CaptureIdentityUnavailable catch (e) {
    // No secret means no stable identity, and pairing without one would make this
    // phone indistinguishable from any other that failed the same way. Show the
    // reason instead of starting a source that cannot be trusted.
    runApp(IdentityFailure(message: '$e'));
    return;
  }
  runApp(BmpMobile(
    backend: const FrbBmpBackend(),
    capture: capture,
    identity: identity,
    deviceName: deviceName,
    startupError: startupError,
  ));
}

/// Shown when Android will not hand over the per-install secret, so the user gets
/// a reason rather than a pairing that cannot work.
class IdentityFailure extends StatelessWidget {
  const IdentityFailure({super.key, required this.message});

  final String message;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'BMP',
      debugShowCheckedModeBanner: false,
      home: Scaffold(
        body: Center(
          child: Padding(
            padding: const EdgeInsets.all(24),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                const Text(
                  'BMP cannot start',
                  style: TextStyle(fontSize: 24, fontWeight: FontWeight.w700),
                  textAlign: TextAlign.center,
                ),
                const SizedBox(height: 12),
                Text(
                  'This phone has no private identity, so it cannot be paired. '
                  '$message',
                  textAlign: TextAlign.center,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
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
