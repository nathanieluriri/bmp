/// What the app remembers between runs, as one small JSON file.
library;

import 'dart:convert';
import 'dart:io';

typedef KnownHub = ({String name, String address, String fingerprint});

class BmpSettings {
  /// An empty [path] remembers nothing, which is what tests want.
  BmpSettings(this.path) {
    if (path.isEmpty) {
      return;
    }
    try {
      final json = jsonDecode(File(path).readAsStringSync()) as Map<String, dynamic>;
      sending = json['sending'] as bool? ?? sending;
      bufferMs = json['bufferMs'] as int? ?? bufferMs;
      device = json['device'] as String? ?? device;
      quiet = json['quiet'] as bool? ?? quiet;
      hubs = [
        for (final h in json['hubs'] as List? ?? const [])
          (
            name: h['name'] as String,
            address: h['address'] as String,
            fingerprint: h['fingerprint'] as String,
          ),
      ];
    } catch (_) {
      // Missing on the first run. A damaged file only costs preferences.
    }
  }

  final String path;

  /// Which of the two screens was open.
  bool? sending;
  int bufferMs = 80;
  String device = '';
  bool quiet = false;

  /// Hubs this device has played through, most recent first.
  List<KnownHub> hubs = [];

  void remember(KnownHub hub) {
    if (hubs.isNotEmpty && hubs.first == hub) {
      return;
    }
    hubs = [
      hub,
      ...hubs.where((h) => h.fingerprint != hub.fingerprint).take(4),
    ];
    save();
  }

  void forget(KnownHub hub) {
    hubs = [...hubs.where((h) => h != hub)];
    save();
  }

  void save() {
    if (path.isEmpty) {
      return;
    }
    try {
      File(path).writeAsStringSync(jsonEncode({
        'sending': sending,
        'bufferMs': bufferMs,
        'device': device,
        'quiet': quiet,
        'hubs': [
          for (final h in hubs)
            {'name': h.name, 'address': h.address, 'fingerprint': h.fingerprint},
        ],
      }));
    } on FileSystemException {
      // Nothing here is worth interrupting the music for.
    }
  }
}
