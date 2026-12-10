// See the note in hub_page.dart — the in-SDK Material library is deliberate.
// ignore_for_file: deprecated_member_use

import 'dart:io';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';
import 'package:path_provider/path_provider.dart';

import 'hub_page.dart';

/// The LAN IPv4 the phone should dial. The hub binds 0.0.0.0, so its own socket
/// address (`0.0.0.0:48090`) is useless to type on the phone; this picks the
/// interface the OS would actually route out through, falling back to a real
/// (non-virtual) site-local adapter. Empty when none is found, and the UI then
/// tells the user to enter the address manually.
Future<String> primaryLanIPv4() async {
  // 1) Ask the OS which local address it would use to reach the internet. This
  //    follows the default route, so it lands on the real Wi-Fi/LAN adapter even
  //    when a hypervisor adapter also carries a 192.168.x address (the bug that
  //    made the hub advertise 192.168.205.1 instead of the phone-reachable IP).
  final viaRoute = await _defaultRouteIPv4();
  if (viaRoute.isNotEmpty) return viaRoute;

  // 2) No usable route: enumerate interfaces and skip the virtual ones.
  try {
    final ifaces = await NetworkInterface.list(
      type: InternetAddressType.IPv4,
      includeLoopback: false,
    );
    return selectLanIPv4([
      for (final i in ifaces)
        (name: i.name, ips: [for (final a in i.addresses) a.address]),
    ]);
  } catch (_) {
    // NetworkInterface.list can throw in a sandbox; the UI degrades gracefully.
    return '';
  }
}

/// The local address the OS would source outbound traffic from, without sending
/// anything: binding a UDP socket and "connecting" it only selects a route.
Future<String> _defaultRouteIPv4() async {
  RawDatagramSocket? sock;
  try {
    sock = await RawDatagramSocket.bind(InternetAddress.anyIPv4, 0);
    sock.connect(InternetAddress('8.8.8.8'), 53);
    final a = sock.address.address;
    return a == '0.0.0.0' ? '' : a;
  } catch (_) {
    return '';
  } finally {
    sock?.close();
  }
}

/// Adapter names that are almost never the phone-reachable LAN: hypervisors,
/// tunnels and radios, which also hand out 192.168.x addresses and used to win
/// the old "first site-local interface" scan.
const List<String> _virtualAdapterHints = [
  'vmware', 'vmnet', 'virtualbox', 'vbox', 'vethernet', 'hyper-v', 'hyperv',
  'docker', 'wsl', 'tap', 'tun', 'loopback', 'loop', 'vpn', 'tailscale',
  'hmon', 'hnet', 'bluetooth',
];

bool _looksVirtual(String name) {
  final n = name.toLowerCase();
  return _virtualAdapterHints.any(n.contains);
}

/// Pure chooser over (name, ips) pairs in interface order: prefer a real
/// (non-virtual) site-local address, then any real address, then a site-local
/// one from a virtual adapter as a last resort so the UI still shows something.
String selectLanIPv4(List<({String name, List<String> ips})> ifaces) {
  final real = ifaces.where((i) => !_looksVirtual(i.name)).toList();
  for (final i in real) {
    for (final ip in i.ips) {
      if (_isSiteLocal(ip)) return ip;
    }
  }
  for (final i in real) {
    for (final ip in i.ips) {
      if (ip.isNotEmpty && !ip.startsWith('127.')) return ip;
    }
  }
  for (final i in ifaces) {
    for (final ip in i.ips) {
      if (_isSiteLocal(ip)) return ip;
    }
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
