/// Unit tests for the LAN-address chooser.
///
/// `primaryLanIPv4` itself touches real sockets and interfaces, so it is not
/// directly testable here; the decision it depends on lives in the pure
/// `selectLanIPv4`, which is what these cover. The regression they pin: a
/// hypervisor adapter that also carries a 192.168.x address (VMware's
/// 192.168.205.1) must never be advertised to the phone ahead of the real Wi-Fi.
library;

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a virtual adapter is skipped in favour of the real Wi-Fi LAN', () {
    final ip = selectLanIPv4(const [
      (name: 'VMware Virtual Ethernet Adapter (VMnet8)', ips: ['192.168.205.1']),
      (name: 'Wi-Fi', ips: ['192.168.0.157']),
    ]);
    expect(ip, '192.168.0.157');
  });

  test('a real site-local address wins over a real non-site-local one', () {
    final ip = selectLanIPv4(const [
      (name: 'T-Mobile Broadband', ips: ['100.64.0.5']),
      (name: 'WLAN', ips: ['10.0.0.42']),
    ]);
    expect(ip, '10.0.0.42');
  });

  test('falls back to a virtual adapter rather than showing nothing', () {
    final ip = selectLanIPv4(const [
      (name: 'vEthernet (Default Switch)', ips: ['172.16.0.1']),
    ]);
    expect(ip, '172.16.0.1');
  });

  test('nothing usable yields an empty string', () {
    final ip = selectLanIPv4(const [
      (name: 'Loopback Pseudo-Interface', ips: ['127.0.0.1']),
    ]);
    expect(ip, '');
  });

  test('a phone advertises its Wi-Fi, never its mobile data address', () {
    final ip = selectLanIPv4(const [
      (name: 'rmnet_data2', ips: ['10.123.4.5']),
      (name: 'wlan0', ips: ['192.168.1.30']),
    ]);
    expect(ip, '192.168.1.30');
  });
}
