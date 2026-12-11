// The names on screen against the names on the wire. This reads the Rust source
// the sender's state machine is written in, so a rename there fails here rather
// than turning a status pill into a lie.
import 'dart:io';

import 'package:bmp_mobile/ui/preview_data.dart';
import 'package:bmp_mobile/ui/view_models.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter_test/flutter_test.dart';

/// Walks up from the package directory, because `flutter test` runs inside it.
String repoFile(String relative) {
  var dir = Directory.current;
  for (var i = 0; i < 4; i++) {
    final candidate = File('${dir.path}${Platform.pathSeparator}$relative');
    if (candidate.existsSync()) {
      return candidate.path;
    }
    dir = dir.parent;
  }
  throw StateError('cannot find $relative from ${Directory.current.path}');
}

String read(String relative) => File(repoFile(relative)).readAsStringSync();

/// The text between `{` at [open] and its mate.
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

/// The variants an enum declares, in source order.
List<String> declared(String source, String name) {
  final at = source.indexOf('pub enum $name');
  expect(at, greaterThan(-1), reason: 'no `pub enum $name` to check against');
  final body = braced(source, source.indexOf('{', at));
  return [
    for (final line in body.split('\n'))
      if (RegExp(r'^\s*([A-Z]\w*)\s*(=|,|\()').hasMatch(line))
        RegExp(r'^\s*([A-Z]\w*)').firstMatch(line)!.group(1)!,
  ];
}

/// `Variant => "wire name"` out of an `as_str`, in the order they appear.
Map<String, String> wireNames(String source, String name) {
  final impl = source.indexOf('impl $name');
  final asStr = source.indexOf('fn as_str', impl);
  expect(asStr, greaterThan(-1), reason: '$name has no as_str');
  final body = braced(source, source.indexOf('{', source.indexOf('match self', asStr)));
  final flat = body.replaceAll(RegExp(r'\s+'), ' ');
  final pattern = RegExp('$name::(\\w+)(?:\\([^)]*\\))?\\s=>\\s*\\{?\\s*"([^"]+)"');
  return {for (final m in pattern.allMatches(flat)) m.group(1)!: m.group(2)!};
}

/// `ConnectedQuiet` is `connectedQuiet` in Dart.
String camel(String variant) => variant[0].toLowerCase() + variant.substring(1);

void main() {
  const sender = 'rust/bmp-networking/src/sender.rs';
  const protocol = 'rust/bmp-common/src/protocol.rs';

  test('BmpPhase covers every UiState string and adds only searching', () {
    final names = wireNames(read(sender), 'UiState');
    expect(names.values, containsAll(<String>[
      'idle',
      'connecting',
      'comparing code',
      'waiting for approval',
      'connected',
      'streaming',
      'reconnecting',
      'refused',
      'ended',
    ]));
    final ours = BmpPhase.values.map((p) => p.wire).toSet();
    expect(ours, containsAll(names.values), reason: 'a reachable state must have a phase');
    expect(ours.difference(names.values.toSet()), {'searching'},
        reason: 'only the UI-side name may be extra');
    expect(BmpPhase.values.length, names.length + 1);
  });

  test('ConnectedQuiet is still labelled connected on screen', () {
    expect(BmpPhase.connected.wire, 'connected');
    expect(BmpPhase.connected.label, 'Connected');
    expect(BmpPhase.refused.tone, BmpTone.danger);
    expect(BmpPhase.reconnecting.tone, BmpTone.weak, reason: 'not yet a failure');
  });

  test('refusals mirror RejectReason one for one', () {
    final source = read(protocol);
    expect(declared(source, 'RejectReason').map(camel).toSet(),
        BmpRefusal.values.map((r) => r.name).toSet());
    expect(wireNames(source, 'RejectReason').keys.length, BmpRefusal.values.length);
  });

  test('endings mirror EndReason one for one', () {
    final source = read(protocol);
    expect(declared(source, 'EndReason').map(camel).toSet(),
        BmpEnded.values.map((e) => e.name).toSet());
    expect(wireNames(source, 'EndReason').keys.length, BmpEnded.values.length);
  });

  test('no refusal or ending is shown without a way forward', () {
    for (final r in BmpRefusal.values) {
      expect(r.action, isNotEmpty, reason: r.name);
      expect(r.body.length, greaterThan(40), reason: '${r.name} needs a sentence');
    }
    for (final e in BmpEnded.values) {
      expect(e.action, isNotEmpty, reason: e.name);
      expect(e.body.length, greaterThan(20), reason: '${e.name} needs a sentence');
    }
  });

  test('the preview holds a state for every phase, refusal and ending', () {
    final models = [for (final stage in bmpPhoneStages) stage.model];
    expect(models.map((m) => m.phase).toSet(), BmpPhase.values.toSet());
    expect(models.map((m) => m.refusal).whereType<BmpRefusal>().toSet(), BmpRefusal.values.toSet());
    expect(models.map((m) => m.ended).whereType<BmpEnded>().toSet(), BmpEnded.values.toSet());
    expect(models.any((m) => m.pane == BmpPane.welcome), isTrue);
    expect(models.any((m) => m.pane == BmpPane.settings), isTrue);
    expect(models.any((m) => m.pane == BmpPane.advanced), isTrue);
    expect(models.any((m) => m.addressError != null), isTrue);
    expect(models.any((m) => m.lastPc != null && m.lastPc!.lastSeen != null), isTrue);
  });

  test('a pill reads as a word, not as a state name', () {
    for (final phase in BmpPhase.values) {
      expect(phase.label.contains('_'), isFalse, reason: phase.wire);
      final first = phase.label[0];
      expect(first.toUpperCase(), first, reason: '${phase.wire} labels a person');
      expect(phase.label.length, lessThan(24), reason: '${phase.wire} has to fit a row');
    }
  });
}
