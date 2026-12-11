// State coverage for the phone. Every stage in preview_data is painted in both
// themes, the keys the app already tests for still exist, and a tap walks the
// pairing chain. This is the test that says "no state was forgotten".
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_mobile/main_preview.dart' show BmpPhonePreview;
import 'package:bmp_mobile/ui/phone_app.dart';
import 'package:bmp_mobile/ui/preview_data.dart';
import 'package:bmp_mobile/ui/view_models.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> pumpShell(
  WidgetTester tester,
  BmpPhoneModel model, {
  BmpPhoneActions actions = const BmpPhoneActions(),
  Brightness brightness = Brightness.dark,
  Size size = const Size(400, 880),
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(MaterialApp(
    theme: BmpTheme.build(brightness),
    home: BmpMotion.pinned(scale: BmpMotion.off, child: BmpPhoneShell(model: model, actions: actions)),
  ));
  await tester.pumpAndSettle();
}

BmpPhoneModel stageModel(String name) =>
    bmpPhoneStages.firstWhere((s) => s.name == name).model;

void main() {
  testWidgets('every phone state paints in both themes', (tester) async {
    for (final brightness in Brightness.values) {
      for (final stage in bmpPhoneStages) {
        await pumpShell(tester, stage.model, brightness: brightness);
        expect(tester.takeException(), isNull, reason: '${stage.name} / ${brightness.name}');
        expect(find.byType(BmpPhoneShell), findsOneWidget);
      }
    }
  });

  testWidgets('a small phone does not overflow anywhere', (tester) async {
    for (final stage in bmpPhoneStages) {
      await pumpShell(tester, stage.model, size: const Size(320, 568));
      expect(tester.takeException(), isNull, reason: stage.name);
    }
  });

  testWidgets('the pairing keys the app already relies on are present', (tester) async {
    await pumpShell(tester, stageModel('First run'));
    expect(find.byKey(const Key('browse')), findsOneWidget);
    expect(find.byKey(const Key('address')), findsOneWidget);
    expect(find.byKey(const Key('hint')), findsOneWidget);

    await pumpShell(tester, stageModel('Searching'));
    expect(find.byKey(const Key('scanning')), findsOneWidget);

    await pumpShell(tester, stageModel('None found'));
    expect(find.byKey(const Key('empty-hubs')), findsOneWidget);

    await pumpShell(tester, stageModel('One PC found'));
    expect(find.byKey(const Key('hub-192.168.1.10:9413')), findsOneWidget);

    await pumpShell(tester, stageModel('Returning user'));
    expect(find.byKey(const Key('last-pc')), findsOneWidget);
    expect(find.byKey(const Key('connect')), findsOneWidget);

    await pumpShell(tester, stageModel('Compare the code'));
    expect(find.byKey(const Key('sas')), findsOneWidget);
    expect(find.text('483921'), findsNothing, reason: 'the code is drawn as plates, not one string');

    await pumpShell(tester, stageModel('Refused: keyChanged'));
    expect(find.byKey(const Key('notice')), findsOneWidget);
    expect(find.text('This phone has a new key'), findsOneWidget);

    await pumpShell(tester, stageModel('Ended: hubStopping'));
    expect(find.byKey(const Key('notice')), findsOneWidget);

    await pumpShell(tester, stageModel('Bridge failed'));
    expect(find.byKey(const Key('startup-error')), findsOneWidget);
  });

  testWidgets('the live keys are present and say their word', (tester) async {
    await pumpShell(tester, stageModel('Streaming'));
    expect(find.byKey(const Key('capture-state')), findsOneWidget);
    expect(find.byKey(const Key('buffering')), findsOneWidget);
    expect(find.byKey(const Key('stats')), findsOneWidget);
    expect(find.byKey(const Key('disconnect')), findsOneWidget);
    expect(find.text('capturing'), findsOneWidget);
    expect(find.text('STREAMING'), findsOneWidget, reason: 'the pill words the state');

    await pumpShell(tester, stageModel('Connected, quiet'));
    expect(find.text('CONNECTED'), findsOneWidget);
    expect(find.text('NO LINK'), findsNothing, reason: 'a quiet link is not a dead one');

    await pumpShell(tester, stageModel('Silent audio'));
    expect(find.byKey(const Key('silent')), findsOneWidget);
    expect(find.text('THE PHONE IS QUIET'), findsOneWidget);

    await pumpShell(tester, stageModel('Weak link'));
    expect(find.byKey(const Key('weak')), findsOneWidget);
    expect(find.text('WEAK'), findsWidgets, reason: 'health is a word, not only a colour');

    await pumpShell(tester, stageModel('Reconnecting'));
    expect(find.byKey(const Key('notice')), findsOneWidget);
    expect(find.text('NO LINK'), findsWidgets, reason: 'the word, not only the slashed glyph');
    expect(find.text('RECONNECTING'), findsWidgets);

    await pumpShell(tester, stageModel('Capture explainer'));
    expect(find.byKey(const Key('grant')), findsOneWidget);
    expect(find.textContaining('does not use the microphone'), findsOneWidget);

    await pumpShell(tester, stageModel('No capture here'));
    expect(find.byKey(const Key('capture-error')), findsOneWidget);
    expect(find.text('No audio to send'), findsOneWidget);
  });

  testWidgets('health always arrives with a shape', (tester) async {
    for (final name in ['Streaming', 'Weak link', 'Reconnecting', 'Connected, quiet']) {
      await pumpShell(tester, stageModel(name));
      final glyph = find.byType(BmpHealthGlyph);
      expect(glyph, findsOneWidget, reason: name);
      final widget = tester.widget<BmpHealthGlyph>(glyph);
      expect(widget.showWord, isTrue, reason: '$name must name the health out loud');
    }
  });

  testWidgets('a tap walks find, pick, pair, allow', (tester) async {
    BmpPhoneModel current = stageModel('First run');
    void set(BmpPhoneModel next) => current = next;
    BmpPhoneActions actions() => bmpPreviewActions(current, set);

    await pumpShell(tester, current, actions: actions());
    await tester.tap(find.byKey(const Key('browse')));
    await tester.pumpAndSettle();
    expect(current.phase, BmpPhase.searching);

    set(stageModel('One PC found'));
    await pumpShell(tester, current, actions: actions());
    await tester.tap(find.byKey(const Key('hub-192.168.1.10:9413')));
    await tester.pumpAndSettle();
    expect(current.phase, BmpPhase.connecting);
    expect(current.hubName, deskPc.name);

    set(stageModel('Compare the code'));
    await pumpShell(tester, current, actions: actions());
    expect(find.byType(BmpPairingCode), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(current.phase, BmpPhase.idle);

    set(stageModel('Capture explainer'));
    await pumpShell(tester, current, actions: actions());
    await tester.tap(find.byKey(const Key('grant')));
    await tester.pumpAndSettle();
    expect(current.captureGranted, isTrue);
    expect(current.phase, BmpPhase.streaming);
  });

  testWidgets('settings controls write back', (tester) async {
    var current = stageModel('Settings');
    var writes = 0;
    void set(BmpPhoneModel next) {
      current = next;
      writes++;
    }

    await pumpShell(tester, current, actions: bmpPreviewActions(current, set));
    expect(find.text('High'), findsOneWidget, reason: 'all four options are on screen at once');
    await tester.tap(find.text('Best'));
    await tester.pumpAndSettle();
    expect(writes, 1);
    expect(current.settings.quality, 3);

    await pumpShell(tester, current, actions: bmpPreviewActions(current, set));
    await tester.tap(find.byKey(const Key('keep-awake')));
    await tester.pumpAndSettle();
    expect(current.settings.keepAwake, isFalse);

    if (!tester.any(find.byKey(const Key('advanced')).hitTestable())) {
      await tester.scrollUntilVisible(find.byKey(const Key('advanced')), 300);
    }
    await tester.tap(find.byKey(const Key('advanced')));
    await tester.pumpAndSettle();
    expect(current.pane, BmpPane.advanced);

    await pumpShell(tester, current, actions: bmpPreviewActions(current, set));
    expect(find.byKey(const Key('codec')), findsOneWidget);
    expect(find.byType(BmpHoldButton), findsOneWidget);
  });

  testWidgets('forgetting a paired PC takes the last-time card with it', (tester) async {
    var current = stageModel('Settings');
    await pumpShell(
      tester,
      current,
      actions: bmpPreviewActions(current, (next) => current = next),
    );
    expect(find.text('PAIRED PCS'), findsOneWidget);
    await tester.scrollUntilVisible(find.byTooltip('Forget ${deskPc.name}'), 300);
    await tester.tap(find.byTooltip('Forget ${deskPc.name}'));
    await tester.pumpAndSettle();
    expect(current.lastPc, isNull);
  });

  testWidgets('the preview opens on a chosen state', (tester) async {
    await tester.pumpWidget(const BmpPhonePreview());
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.text('Get started'), findsOneWidget, reason: 'stage 0 is the tour');
  });
}
