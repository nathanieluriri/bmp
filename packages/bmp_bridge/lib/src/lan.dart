/// Which of this machine's addresses to show people.
library;

import 'dart:io';

/// The LAN IPv4 another device should dial. The hub binds 0.0.0.0, so its own
/// socket address (`0.0.0.0:48090`) is useless to type anywhere; this picks a real,
/// non-virtual site-local adapter. Empty when none is found, and the UI then
/// tells the user to enter the address manually.
Future<String> primaryLanIPv4() async {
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

/// Adapter names that are almost never the phone-reachable LAN: hypervisors,
/// tunnels and radios, which also hand out 192.168.x addresses and used to win
/// the old "first site-local interface" scan.
const List<String> _virtualAdapterHints = [
  'vmware', 'vmnet', 'virtualbox', 'vbox', 'vethernet', 'hyper-v', 'hyperv',
  'docker', 'wsl', 'tap', 'tun', 'loopback', 'loop', 'vpn', 'tailscale',
  'hmon', 'hnet', 'bluetooth',
  // Mobile data and its helpers on Android. They hand out 10.x addresses that no
  // device on the Wi-Fi can reach.
  'rmnet', 'ccmni', 'pdp', 'clat', 'dummy', 'p2p',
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
