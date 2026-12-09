// See the note in hub_page.dart — the in-SDK Material library is deliberate.
// ignore_for_file: deprecated_member_use

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';
import 'package:path_provider/path_provider.dart';

import 'hub_page.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // Loads libbmp_bridge / bmp_bridge.dll next to the executable. If the native
  // library is missing the UI still starts and says so, because every bridge call
  // is guarded — a half-installed build should be diagnosable, not a blank window.
  String? startupError;
  try {
    await initBmpBridge();
  } catch (e) {
    startupError = '$e';
  }
  final docs = await getApplicationDocumentsDirectory();
  // Windows accepts forward slashes here, and Rust's PathBuf normalises the rest.
  runApp(BmpDesktop(
    backend: const FrbBmpBackend(),
    storePath: '${docs.path}/bmp-peers.json',
    startupError: startupError,
  ));
}

class BmpDesktop extends StatefulWidget {
  const BmpDesktop({
    super.key,
    required this.backend,
    required this.storePath,
    this.startupError,
  });

  final BmpBackend backend;
  final String storePath;
  final String? startupError;

  @override
  State<BmpDesktop> createState() => _BmpDesktopState();
}

class _BmpDesktopState extends State<BmpDesktop> {
  late final HubController hub;

  @override
  void initState() {
    super.initState();
    hub = HubController(widget.backend, storePath: widget.storePath)
      ..startPolling()
      ..refreshDevices();
  }

  @override
  void dispose() {
    hub.dispose();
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
        visualDensity: VisualDensity.comfortable,
      ),
      home: HubPage(hub: hub, startupError: widget.startupError),
    );
  }
}
