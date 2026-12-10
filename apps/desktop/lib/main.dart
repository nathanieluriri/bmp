// See the note in hub_page.dart — the in-SDK Material library is deliberate.
// ignore_for_file: deprecated_member_use

import 'dart:io';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';
import 'package:path_provider/path_provider.dart';

import 'hub_page.dart';

/// The LAN IPv4 the phone should dial. The hub binds 0.0.0.0, so its own socket
/// address (`0.0.0.0:48090`) is useless to type on the phone; this picks the
/// site-local interface instead. Empty when none is found, and the UI then tells
/// the user to enter the address manually.
Future<String> primaryLanIPv4() async {
  try {
    final ifaces = await NetworkInterface.list(
      type: InternetAddressType.IPv4,
      includeLoopback: false,
    );
    for (final i in ifaces) {
      for (final a in i.addresses) {
        if (_isSiteLocal(a.address)) return a.address;
      }
    }
    for (final i in ifaces) {
      for (final a in i.addresses) {
        if (!a.isLoopback) return a.address;
      }
    }
  } catch (_) {
    // NetworkInterface.list can throw in a sandbox; the UI degrades gracefully.
  }
  return '';
}

bool _isSiteLocal(String ip) {
  final p = ip.split('.');
  if (p.length != 4) return false;
  final o = int.tryParse(p[0]) ?? 0;
  final s = int.tryParse(p[1]) ?? 0;
  if (o == 10) return true;
  if (o == 192 && s == 168) return true;
  if (o == 172 && s >= 16 && s <= 31) return true;
  return false;
}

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
  final localIp = await primaryLanIPv4();
  // Windows accepts forward slashes here, and Rust's PathBuf normalises the rest.
  runApp(BmpDesktop(
    backend: const FrbBmpBackend(),
    storePath: '${docs.path}/bmp-peers.json',
    startupError: startupError,
    localIp: localIp,
  ));
}

class BmpDesktop extends StatefulWidget {
  const BmpDesktop({
    super.key,
    required this.backend,
    required this.storePath,
    this.startupError,
    this.localIp = '',
  });

  final BmpBackend backend;
  final String storePath;
  final String? startupError;
  final String localIp;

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
      home: HubPage(
        hub: hub,
        startupError: widget.startupError,
        localIp: widget.localIp,
      ),
    );
  }
}
