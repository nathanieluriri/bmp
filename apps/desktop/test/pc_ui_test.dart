// State coverage for the PC. Every stage in preview_data is painted in both
// themes, at a wide and a narrow window, the keys hub_page.dart already tests for
// still exist, and a tap does the thing it names.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_desktop/ui/pc_app.dart';
import 'package:bmp_desktop/ui/preview_data.dart';
import 'package:bmp_desktop/ui/view_models.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';

void _matchView(WidgetTester tester, Size size) {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

Future<void> pumpShell(
  WidgetTester tester,
  BmpPcModel model, {
  BmpPcActions actions = const BmpPcActions(),
  Brightness brightness = Brightness.dark,
  Size size = const Size(1280, 800),
}) async {
  _matchView(tester, size);
  await tester.pumpWidget(MaterialApp(
    theme: BmpTheme.build(brightness),
    home: BmpMotion.pinned(scale: BmpMotion.off, child: BmpPcShell(model: model, actions: actions)),
  ));
  await tester.pumpAndSettle();
}

/// A model that repaints when an action writes it, which is what the real app
/// does and what a test needs in order to check the result of a tap.
class Harness {
  Harness(this.model);

  BmpPcModel model;
  void Function() repaint = () {};

  BmpPcActions get actions => bmpPreviewPcActions(() => model, (next) {
        model = next;
        repaint();
      });
}

class _Host extends StatefulWidget {
  const _Host({required this.harness, required this.brightness});

  final Harness harness;
  final Brightness brightness;

  @override
  State<_Host> createState() => _HostState();
}

class _HostState extends State<_Host> {
  @override
  void initState() {
    super.initState();
    _wire();
  }

  @override
  void didUpdateWidget(_Host old) {
    super.didUpdateWidget(old);
    if (old.harness != widget.harness) _wire();
  }

  void _wire() => widget.harness.repaint = () => setState(() {});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      theme: BmpTheme.build(widget.brightness),
      home: BmpMotion.pinned(
        scale: BmpMotion.off,
        child: BmpPcShell(model: widget.harness.model, actions: widget.harness.actions),
      ),
    );
  }
}

Future<void> pumpLive(
  WidgetTester tester,
  Harness harness, {
  Brightness brightness = Brightness.dark,
  Size size = const Size(1280, 800),
}) async {
  _matchView(tester, size);
  await tester.pumpWidget(_Host(harness: harness, brightness: brightness));
  await tester.pumpAndSettle();
}

Harness harnessFor(String name) => Harness(stageNamed(name));

BmpPcModel stageNamed(String name) => bmpPcStages.firstWhere((s) => s.name == name).model;

void main() {
  testWidgets('every PC state paints in both themes', (tester) async {
    for (final brightness in Brightness.values) {
      for (final stage in bmpPcStages) {
        await pumpShell(tester, stage.model, brightness: brightness);
        expect(tester.takeException(), isNull, reason: '${stage.name} / ${brightness.name}');
        expect(find.byType(BmpPcShell), findsOneWidget);
      }
    }
  });

  testWidgets('a narrow window and a small one both hold together', (tester) async {
    for (final size in const [Size(1920, 1080), Size(900, 700), Size(720, 620)]) {
      for (final stage in bmpPcStages) {
        await pumpShell(tester, stage.model, size: size);
        expect(tester.takeException(), isNull, reason: '${stage.name} @ $size');
      }
    }
  });

  testWidgets('the keys the shipped hub page uses are still there', (tester) async {
    await pumpShell(tester, stageNamed('Hub stopped'));
    expect(find.byKey(const Key('start-stop')), findsOneWidget);
    expect(find.byKey(const Key('hint')), findsOneWidget);
    expect(find.byKey(const Key('empty')), findsOneWidget);

    await pumpShell(tester, stageNamed('Pick an output'));
    expect(find.byKey(const Key('device-dropdown')), findsOneWidget);
    expect(find.byKey(const Key('refresh-devices')), findsOneWidget);

    await pumpShell(tester, stageNamed('Waiting for a phone'));
    expect(find.byKey(const Key('listen-address')), findsOneWidget);
    expect(find.byKey(const Key('stats')), findsOneWidget);
    expect(find.byKey(const Key('low-latency')), findsOneWidget);

    await pumpShell(tester, stageNamed('No audio engine'));
    expect(find.byKey(const Key('startup-error')), findsOneWidget);

    await pumpShell(tester, stageNamed('Output lost mid-set'));
    expect(find.byKey(const Key('output-lost')), findsOneWidget);
  });

  testWidgets('a pairing carries the phone key on every control', (tester) async {
    final id = firstRequest.deviceId;
    await pumpShell(tester, stageNamed('Approve a code'));
    for (final key in ['pending-$id', 'sas-$id', 'allow-$id', 'deny-$id']) {
      expect(find.byKey(Key(key)), findsOneWidget, reason: key);
    }
    expect(find.text('483921'), findsNothing, reason: 'the code is plates, not one string');
    expect(find.textContaining('Pixel 9 wants to play here'), findsOneWidget);
  });

  testWidgets('a phone row has its keys and words its health', (tester) async {
    await pumpShell(tester, stageNamed('Weak link'));
    final id = pixel.deviceId;
    for (final key in ['peer-$id', 'gain-$id', 'mute-$id', 'menu-$id']) {
      expect(find.byKey(Key(key)), findsOneWidget, reason: key);
    }
    expect(find.text('WEAK'), findsWidgets, reason: 'a word, not only an amber bar');

    await pumpShell(tester, stageNamed('Phone ended'));
    expect(find.text('ENDED'), findsOneWidget);
    expect(find.text('NO LINK'), findsWidgets);
    expect(find.textContaining('left the network'), findsOneWidget);
  });

  testWidgets('a silent phone is called out and a muted one is not', (tester) async {
    await pumpShell(tester, stageNamed('Connected, nothing arriving'));
    expect(find.byKey(Key('quiet-${pixel.deviceId}')), findsOneWidget);

    await pumpShell(tester, stageNamed('One phone muted'));
    expect(find.byKey(Key('quiet-${pixel.deviceId}')), findsNothing);

    await pumpShell(tester, stageNamed('One phone playing'));
    expect(find.byKey(Key('quiet-${pixel.deviceId}')), findsNothing);
  });

  testWidgets('a phone that is joining is not yet called playing', (tester) async {
    await pumpShell(tester, stageNamed('A phone is joining'));
    expect(find.text('CONNECTING'), findsOneWidget);
    expect(find.text('STREAMING'), findsNothing);
    expect(find.byKey(const Key('mute-all')), findsNothing, reason: 'one phone needs no mix bar');
  });

  testWidgets('Allow moves a phone from the ask to the mix', (tester) async {
    final h = harnessFor('Approve a code');
    await pumpLive(tester, h);
    await tester.tap(find.byKey(Key('allow-${firstRequest.deviceId}')));
    await tester.pumpAndSettle();
    expect(h.model.requests, isEmpty);
    expect(h.model.phones.any((p) => p.deviceId == firstRequest.deviceId), isTrue);
    expect(h.model.paired.any((p) => p.deviceId == firstRequest.deviceId), isTrue);
    expect(find.byKey(Key('peer-${firstRequest.deviceId}')), findsOneWidget);
  });

  testWidgets('Deny counts a refusal and leaves the hub running', (tester) async {
    final h = harnessFor('Approve a code');
    await pumpLive(tester, h);
    await tester.tap(find.byKey(Key('deny-${firstRequest.deviceId}')));
    await tester.pumpAndSettle();
    expect(h.model.requests, isEmpty);
    expect(h.model.rejected, 1);
    expect(h.model.running, isTrue);
  });

  testWidgets('a full room will not take another phone', (tester) async {
    await pumpShell(tester, stageNamed('Room for one more'));
    final allow = find.byKey(Key('allow-${thirdRequest.deviceId}'));
    expect(allow, findsOneWidget);
    expect(tester.widget<BmpButton>(allow).enabled, isFalse);
    expect(find.byKey(const Key('no-room')), findsOneWidget);
    expect(find.textContaining('This hub plays 4 phones at once'), findsOneWidget);
    expect(find.textContaining('Allow is off because 4 phones are already'), findsOneWidget);
  });

  testWidgets('Mute and unmute a single phone', (tester) async {
    final h = harnessFor('Four phones playing');
    await pumpLive(tester, h);
    final key = Key('mute-${s24.deviceId}');
    await tester.ensureVisible(find.byKey(key));
    await tester.tap(find.byKey(key));
    await tester.pumpAndSettle();
    final row = h.model.phones.firstWhere((p) => p.deviceId == s24.deviceId);
    expect(row.muted, isTrue);
    expect(row.level, 0);
    expect(h.model.streamingCount, 3);
  });

  testWidgets('the mix bar carries the master fader', (tester) async {
    final h = harnessFor('Four phones playing');
    await pumpLive(tester, h);
    expect(find.byKey(const Key('master-gain')), findsOneWidget);
    expect(find.byKey(const Key('mute-all')), findsOneWidget);
    await tester.tap(find.byKey(const Key('mute-all')));
    await tester.pumpAndSettle();
    expect(h.model.allMuted, isTrue);
    expect(h.model.phones.every((p) => p.muted), isTrue);
    expect(h.model.streamingCount, 0);
  });

  testWidgets('Forget drops one phone from the list and nothing else', (tester) async {
    final h = harnessFor('Phones this PC knows');
    await pumpLive(tester, h);
    final button = find.byTooltip('Forget ${pairedS24.name}');
    expect(button, findsOneWidget);
    await tester.ensureVisible(button);
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(h.model.paired.map((p) => p.deviceId), isNot(contains(pairedS24.deviceId)));
    expect(h.model.paired, hasLength(3));
    expect(h.model.running, isTrue);
  });

  testWidgets('Start and Stop say so in the same breath', (tester) async {
    final h = harnessFor('Hub stopped');
    await pumpLive(tester, h);
    await tester.tap(find.byKey(const Key('start-stop')));
    await tester.pumpAndSettle();
    expect(h.model.running, isTrue);
    expect(find.text('Listening'), findsOneWidget);

    final stopped = harnessFor('Waiting for a phone');
    await pumpLive(tester, stopped);
    await tester.tap(find.byKey(const Key('start-stop')));
    await tester.pumpAndSettle();
    expect(stopped.model.running, isFalse);
    expect(stopped.model.phones, isEmpty);
    expect(find.text('Not running'), findsOneWidget);
  });

  testWidgets('low latency rewrites its own explanation', (tester) async {
    final h = harnessFor('Settings');
    await pumpLive(tester, h);
    final toggle = find.byKey(const Key('low-latency'));
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(h.model.settings.lowLatency, isTrue);
    expect(h.model.settings.bufferMs, 40);
    expect(find.textContaining('40 ms buffer'), findsWidgets);
  });

  testWidgets('turning the pairing ask off warns on the same card', (tester) async {
    final h = harnessFor('Pairing ask is off');
    await pumpLive(tester, h);
    expect(find.byKey(const Key('open-hub-warning')), findsOneWidget);
    await tester.ensureVisible(find.byKey(const Key('require-pairing')));
    await tester.tap(find.byKey(const Key('require-pairing')));
    await tester.pumpAndSettle();
    expect(h.model.settings.requirePairing, isTrue);
    expect(find.byKey(const Key('open-hub-warning')), findsNothing);
  });

  testWidgets('the destructive thing needs a hold', (tester) async {
    var wiped = false;
    final model = stageNamed('Advanced');
    await pumpShell(
      tester,
      model,
      actions: BmpPcActions(onWipeKeys: () => wiped = true),
    );
    final hold = find.byKey(const Key('wipe-keys'));
    expect(hold, findsOneWidget);
    await tester.ensureVisible(hold);
    final gesture = await tester.startGesture(tester.getCenter(hold));
    await tester.pump(const Duration(milliseconds: 300));
    expect(wiped, isFalse, reason: 'a tap must not wipe every key');
    await tester.pump(const Duration(milliseconds: 1000));
    expect(wiped, isTrue);
    await gesture.up();
  });

  testWidgets('the whole tour walks forward', (tester) async {
    final h = harnessFor('Welcome');
    await pumpLive(tester, h);
    expect(find.text('This PC plays your phone'), findsOneWidget);
    await tester.tap(find.byKey(const Key('start-stop')));
    await tester.pumpAndSettle();
    expect(h.model.welcomeStep, 1);
    expect(h.model.running, isTrue, reason: 'one tap starts the hub and moves on');
    await tester.tap(find.text('Play a test sound'));
    await tester.pumpAndSettle();
    expect(h.model.tonePlaying, isTrue);
    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(h.model.welcomeStep, 2);
    await tester.tap(find.byKey(const Key('finish-welcome')));
    await tester.pumpAndSettle();
    expect(h.model.pane, BmpPane.hub);
    expect(h.model.firstRun, isFalse);
    expect(find.byKey(const Key('stats')), findsOneWidget);
  });

  testWidgets('the rail opens every pane and badges an ask', (tester) async {
    final h = harnessFor('Approve a code');
    await pumpLive(tester, h);
    expect(find.byKey(const Key('nav-devices')), findsOneWidget);
    expect(find.byKey(const Key('badge-hub')), findsOneWidget);
    expect(find.text('1 waiting'), findsNothing, reason: 'the rail badges with a number');
    await tester.tap(find.byKey(const Key('nav-settings')));
    await tester.pumpAndSettle();
    expect(h.model.pane, BmpPane.settings);

    final narrow = harnessFor('Approve a code');
    await pumpLive(tester, narrow, size: const Size(720, 620));
    expect(find.text('1 waiting'), findsNothing, reason: 'the strip badges, it does not spell out');
    await tester.tap(find.byTooltip('Phones'));
    await tester.pumpAndSettle();
    expect(narrow.model.pane, BmpPane.devices);
  });

  testWidgets('a keyboard can reach the hub from a cold start', (tester) async {
    await pumpShell(tester, stageNamed('Waiting for a phone'));
    final before = FocusManager.instance.primaryFocus;
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pumpAndSettle();
    final after = FocusManager.instance.primaryFocus;
    expect(after, isNotNull, reason: 'Windows users tab instead of clicking');
    expect(after, isNot(same(before)));
  });
}
