// The names on the PC screen against the names the hub actually reports. Reads
// the Rust source and the shipped hub page, so a rename there fails here instead
// of quietly turning a pill into a lie.
import 'dart:io';

import 'package:bmp_desktop/ui/preview_data.dart';
import 'package:bmp_desktop/ui/view_models.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter_test/flutter_test.dart';

/// Walks up from the package directory, because `flutter test` runs inside it.
String repoFile(String relative) {
  var dir = Directory.current;
  for (var i = 0; i < 4; i++) {
    final candidate = '${dir.path}${Platform.pathSeparator}$relative';
    if (FileSystemEntity.typeSync(candidate) != FileSystemEntityType.notFound) {
      return candidate;
    }
    dir = dir.parent;
  }
  throw StateError('cannot find $relative from ${Directory.current.path}');
}

String read(String relative) => File(repoFile(relative)).readAsStringSync();

String braced(String source, int open) {
  var depth = 0;
  for (var i = open; i < source.length; i++) {
    if (source[i] == '{') {
      depth++;
    } else if (source[i] == '}') {
      depth--;
      if (depth == 0) {
        return source.substring(open + 1, i);
      }
    }
  }
  throw StateError('unbalanced braces at $open');
}

/// The field names a Rust struct declares, in snake_case order.
List<String> rustFields(String source, String name) {
  final at = source.indexOf('pub struct $name');
  expect(at, greaterThan(-1), reason: 'no `pub struct $name` to check against');
  return [
    for (final line in braced(source, source.indexOf('{', at)).split('\n'))
      if (RegExp(r'^\s*pub (\w+)\s*:').hasMatch(line))
        RegExp(r'^\s*pub (\w+)\s*:').firstMatch(line)!.group(1)!,
  ];
}

/// `pub enum X { A => "a", ... }` out of an `as_str`, as variant to wire name.
Map<String, String> wireNames(String source, String name) {
  final impl = source.indexOf('impl $name');
  final asStr = source.indexOf('fn as_str', impl);
  expect(asStr, greaterThan(-1), reason: '$name has no as_str');
  final body = braced(source, source.indexOf('{', source.indexOf('match self', asStr)));
  final flat = body.replaceAll(RegExp(r'\s+'), ' ');
  final pattern = RegExp('$name::(\\w+)(?:\\([^)]*\\))?\\s=>\\s*\\{?\\s*"([^"]+)"');
  return {for (final m in pattern.allMatches(flat)) m.group(1)!: m.group(2)!};
}

/// `sample_rates` is `sampleRates` in Dart.
String camel(String snake) => snake.replaceAllMapped(
      RegExp(r'_(\w)'),
      (m) => m.group(1)!.toUpperCase(),
    );

/// The fields a Dart class in the view model declares, including getters.
List<String> dartFields(String relative, String className) {
  final source = read(relative);
  final at = source.indexOf('class $className');
  expect(at, greaterThan(-1), reason: 'no `class $className` to check against');
  final finalOf = RegExp(r'^\s*final [\w<>, ?]+\s+(\w+);');
  final getOf = RegExp(r'^\s*\w[\w<>, ?]* get (\w+)');
  final names = <String>[];
  for (final line in braced(source, source.indexOf('{', at)).split('\n')) {
    if (finalOf.hasMatch(line)) {
      names.add(finalOf.firstMatch(line)!.group(1)!);
    } else if (getOf.hasMatch(line)) {
      names.add(getOf.firstMatch(line)!.group(1)!);
    }
  }
  return names;
}

const viewModel = 'apps/desktop/lib/ui/view_models.dart';
const shippedPage = 'apps/desktop/lib/hub_page.dart';
const controller = 'packages/bmp_bridge/lib/src/hub_controller.dart';

void main() {
  test('a peer phase covers every UiState a hub can report', () {
    final reported = wireNames(read('rust/bmp-networking/src/sender.rs'), 'UiState');
    final names = reported.values.toSet();
    final ours = BmpPeerPhase.values.map((p) => p.wire).toSet();
    expect(ours.difference(names), isEmpty, reason: 'a pill may not invent a state');
    // A hub does not run these: idle is no peer at all, comparing code and
    // refused happen on a phone and reach this screen as a vanished ask.
    expect(names.difference(ours), {'idle', 'comparing code', 'refused'});
    expect(reported['ConnectedQuiet'], 'connected');
  });

  test('the four health words are the four the wire reports', () {
    final names = wireNames(read('rust/bmp-common/src/health.rs'), 'Health');
    expect(BmpHealth.values.map((h) => h.name).toSet(), names.values.toSet(),
        reason: 'the four links are the same four');
    for (final health in BmpHealth.values) {
      expect(health.word, isNot(health.name), reason: 'a word for people, not for logs');
      expect(health.word.length, greaterThan(3));
      expect(health.bars, greaterThanOrEqualTo(0));
    }
    expect(BmpHealth.offline.tone, BmpTone.danger);
    expect(BmpHealth.weak.tone, BmpTone.weak);
  });

  test('what a phone row shows is fed by a real PeerDto field', () {
    final api = read('rust/bmp-bridge/src/api.rs');
    final peers = rustFields(api, 'PeerDto');
    final ours = dartFields(viewModel, 'BmpPeer');
    const fed = {
      'deviceId': 'device_id',
      'name': 'name',
      'addr': 'addr',
      'platform': 'platform',
      'codecLabel': 'codec',
      'level': 'level',
      'gain': 'gain',
      'muted': 'muted',
      'bytesLabel': 'bytes',
      'depthMs': 'depth_ms',
      'underruns': 'underruns',
      'lossBp': 'loss_bp',
      'drops': 'auth_failures',
      'health': 'health',
      'latencyMs': 'mean_latency_ms',
      'lastSeen': 'last_rx_ms',
      'phase': 'streaming',
    };
    for (final entry in fed.entries) {
      expect(peers, contains(entry.value), reason: '${entry.key} comes from ${entry.value}');
      expect(ours, contains(entry.key), reason: '${entry.key} has nowhere to land');
    }
    // Reported by the hub, not on a PC screen yet. See docs/INTEGRATION.md.
    // `audio_age_ms` and `jitter_ms` are the raw arrivals behind `health`: the
    // row prints the grade the hub sealed from them, not the inputs.
    const notShown = {
      'source_id', 'sas', 'token_ok', 'accepted', 'resumed', 'stale', 'packets',
      'audio_packets', 'frames_in', 'max_latency_ms',
      'audio_age_ms', 'jitter_ms',
    };
    expect(peers.toSet().difference(fed.values.toSet()).difference(notShown), isEmpty,
        reason: 'a new PeerDto field needs a decision, not a silent drop');
  });

  test('an ask has no waiting clock on the wire, only a code', () {
    final api = read('rust/bmp-bridge/src/api.rs');
    final pending = rustFields(api, 'PendingDto').map(camel).toSet();
    expect(pending, {'deviceId', 'name', 'platform', 'sas'});
    final ours = dartFields(viewModel, 'BmpPairRequest');
    expect(ours, containsAll(pending));
    // The card says "waiting 25 s", which nothing reports yet: INTEGRATION.md.
    expect(ours, contains('waitedSeconds'));
  });

  test('an endpoint maps to DeviceDto by name', () {
    final api = read('rust/bmp-bridge/src/api.rs');
    final devices = rustFields(api, 'DeviceDto').map(camel).toSet();
    final ours = dartFields(viewModel, 'BmpOutputDevice').toSet();
    expect(devices.difference(ours), isEmpty, reason: 'a renamed DeviceDto field breaks the adapter');
    // `kind` is ours because the host name says who listed the device, not what it
    // is. The rest are read off the fields. `summary` shadows the wire string with
    // our own wording, which is why it is a getter and not a constructor argument.
    expect(ours.difference(devices), {'kind', 'sampleRate', 'detail', 'glyph'},
        reason: 'only derived names may be extra');
    expect(read(viewModel), contains('String get summary'),
        reason: 'the wire summary must stay a phrase we choose, not a field we forward');
  });

  test('the hub screen reads fields a poll actually returns', () {
    final api = read('rust/bmp-bridge/src/api.rs');
    final hub = rustFields(api, 'HubStateDto');
    final ours = dartFields(viewModel, 'BmpPcModel');
    const fed = {
      'running': 'running',
      'hubName': 'name',
      'address': 'addr',
      'fingerprint': 'fingerprint',
      'requests': 'pending',
      'phones': 'peers',
      'paired': 'trusted',
      'packets': 'packets',
      'bytesLabel': 'bytes',
      'authFailures': 'auth_failures',
      'rejected': 'rejected',
      'streamingCount': 'streaming',
      'outputs': 'devices',
      'hasBackend': 'has_backend',
      'recording': 'recording',
      'recordedLabel': 'recorded_ms',
      'notice': 'notice',
      'sampleRate': 'engine',
      'channels': 'engine',
      'enginePeak': 'engine',
      'underruns': 'engine',
      'clipped': 'engine',
      'uptimeLabel': 'engine',
      'settings': 'require_pairing',
      'outputLost': 'notice',
    };
    for (final entry in fed.entries) {
      expect(hub, contains(entry.value), reason: '${entry.key} comes from ${entry.value}');
      expect(ours, contains(entry.key), reason: '${entry.key} has nowhere to land');
    }
    expect(hub.toSet().difference(fed.values.toSet()), {'port', 'announced', 'record_path'},
        reason: 'these live on BmpPcSettings instead');
  });

  test('the buffer choices are the ones the controller offers', () {
    final source = read(controller);
    final defaults = RegExp(r'defaultBufferMs\s*=\s*(\d+)').firstMatch(source);
    final tight = RegExp(r'lowLatencyBufferMs\s*=\s*(\d+)').firstMatch(source);
    expect(defaults, isNotNull, reason: 'the controller no longer names its default');
    expect(tight, isNotNull);
    expect(BmpPcSettings.bufferValues, contains(int.parse(defaults!.group(1)!)));
    expect(BmpPcSettings.bufferValues, contains(int.parse(tight!.group(1)!)));
    expect(BmpPcSettings.bufferOptions, hasLength(BmpPcSettings.bufferValues.length));
  });

  test('the keys the shipped page uses are used here too', () {
    final shipped = RegExp(r"""Key\('([a-z-]+)'\)""")
        .allMatches(read(shippedPage))
        .map((m) => m.group(1)!)
        .toSet();
    final ours = <String>{};
    for (final file in Directory(repoFile('apps/desktop/lib/ui')).listSync()) {
      if (file is File) {
        ours.addAll(RegExp(r"""Key\('([a-z-]+)'\)""")
            .allMatches(file.readAsStringSync())
            .map((m) => m.group(1)!));
      }
    }
    expect(ours, containsAll(shipped), reason: 'a reviewer keeps the same keys');
  });

  test('every pane and phase has a stage to look at', () {
    final models = [for (final stage in bmpPcStages) stage.model];
    expect(models.map((m) => m.pane).toSet(), BmpPane.values.toSet());
    expect(
      models.expand((m) => m.phones).map((p) => p.phase).toSet(),
      containsAll(BmpPeerPhase.values),
      reason: 'each phase must be reachable in the preview',
    );
    expect(models.any((m) => m.bridgeError != null), isTrue);
    expect(models.any((m) => m.outputLost), isTrue);
    expect(models.any((m) => !m.hasBackend), isTrue);
    expect(models.any((m) => m.full && m.requests.isNotEmpty), isTrue);
    expect(models.any((m) => m.phones.length >= 4), isTrue);
    expect(models.any((m) => m.paired.any((p) => !p.versionOk)), isTrue);
    expect(models.any((m) => m.paired.any((p) => p.lastSeen == null)), isTrue);
    expect(bmpPcStages.every((s) => s.name.length < 32), isTrue, reason: 'the switcher is narrow');
  });

  test('a phase is a word a person would say', () {
    for (final phase in BmpPeerPhase.values) {
      expect(phase.label.contains('_'), isFalse, reason: phase.wire);
      expect(phase.label, isNot(phase.wire), reason: '${phase.wire} is for logs');
      expect(phase.label.length, lessThan(22), reason: '${phase.wire} has to fit a pill');
    }
  });
}
