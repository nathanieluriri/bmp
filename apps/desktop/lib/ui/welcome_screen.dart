// The first-run tour on a PC: what this does, which speakers it means, and the
// one Windows setting that stops a phone reaching it.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'parts.dart';
import 'view_models.dart';

/// The tour is three cards. It only comes up on a PC that has never paired a
/// phone, and every card has a way out, because nobody wants a wizard.
class BmpWelcomeScreen extends StatelessWidget {
  const BmpWelcomeScreen({super.key, required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  static const List<String> tourSteps = ['Start it', 'Pick an output', 'Let it through'];

  @override
  Widget build(BuildContext context) {
    final step = model.welcomeStep.clamp(0, tourSteps.length - 1);
    return BmpPcBody(
      children: [
        BmpStepper(
          steps: tourSteps,
          index: step,
          onTap: step == 0 ? null : (i) => actions.onWelcomeStep?.call(i),
        ),
        switch (step) {
          0 => _WhatItDoes(model: model, actions: actions),
          1 => _PickOutput(model: model, actions: actions),
          _ => _Firewall(model: model, actions: actions),
        },
      ],
    );
  }
}

class _WhatItDoes extends StatelessWidget {
  const _WhatItDoes({required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return BmpCard(
      title: 'This PC plays your phone',
      lead: BmpGlyphIcon(glyph: BmpGlyph.desktop, size: 24, color: p.line),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Start the hub here, then open BMP on a phone. The phone picks this '
            'PC from a list, you check a six digit code once, and what the phone '
            'plays comes out of these speakers about a tenth of a second late.',
            style: BmpType.body(p),
          ),
          const SizedBox(height: BmpTokens.gap),
          const _Facts(),
          const SizedBox(height: BmpTokens.gapLg),
          Wrap(
            spacing: BmpTokens.gapSm,
            runSpacing: BmpTokens.gapSm,
            children: [
              BmpButton(
                key: const Key('start-stop'),
                label: 'Start the hub',
                tone: BmpButtonTone.primary,
                icon: BmpGlyph.play,
                busy: model.busy,
                onTap: () {
                  actions.onStart?.call();
                  actions.onWelcomeStep?.call(1);
                },
              ),
              BmpButton(
                label: 'Not now',
                icon: BmpGlyph.back,
                onTap: actions.onFinishWelcome,
              ),
            ],
          ),
        ],
      ),
    );
  }
}

/// Three sentences that stop the questions people ask after pairing, not before.
class _Facts extends StatelessWidget {
  const _Facts();

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    const rows = [
      (BmpGlyph.lock, 'Nothing leaves this network', 'A phone talks to this PC directly, over the Wi-Fi.'),
      (BmpGlyph.sound, 'Up to four phones at once', 'Each one gets its own volume and its own mute.'),
      (BmpGlyph.mic, 'It is not your microphone', 'BMP takes what the phone plays, not the room around it.'),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final row in rows) ...[
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              BmpGlyphIcon(glyph: row.$1, size: 20, color: p.muted),
              const SizedBox(width: BmpTokens.gapSm),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(row.$2, style: BmpType.title(p).copyWith(fontSize: 14)),
                    Text(row.$3, style: BmpType.meta(p).copyWith(color: p.muted)),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: BmpTokens.gapSm),
        ],
      ],
    );
  }
}

/// The endpoint, a re-scan, and a tone to prove the right one was picked.
class _PickOutput extends StatelessWidget {
  const _PickOutput({required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return BmpCard(
      title: 'Where the sound comes out',
      lead: BmpGlyphIcon(glyph: BmpGlyph.speaker, size: 24, color: p.line),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Pick the output BMP should open. Windows keeps its own volume, and '
            'this does not touch it.',
            style: BmpType.body(p).copyWith(color: p.muted),
          ),
          const SizedBox(height: BmpTokens.gap),
          Row(
            children: [
              Expanded(
                child: BmpPicker(
                  key: const Key('device-dropdown'),
                  label: 'Output device',
                  options: [for (final d in model.outputs) _option(d)],
                  index: _chosen,
                  descriptions: [for (final d in model.outputs) d.detail],
                  onChanged: (i) => actions.onPickOutput?.call(model.outputs[i]),
                ),
              ),
              const SizedBox(width: BmpTokens.gapSm),
              BmpIconButton(
                key: const Key('refresh-devices'),
                icon: BmpGlyph.refresh,
                tooltip: 'Re-scan output devices',
                onTap: actions.onRefreshDevices,
              ),
            ],
          ),
          const SizedBox(height: BmpTokens.gap),
          Wrap(
            spacing: BmpTokens.gapSm,
            runSpacing: BmpTokens.gapSm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              BmpButton(
                key: const Key('test-tone'),
                label: model.tonePlaying ? 'Stop the tone' : 'Play a test sound',
                icon: model.tonePlaying ? BmpGlyph.stop : BmpGlyph.play,
                tone: model.tonePlaying ? BmpButtonTone.danger : BmpButtonTone.secondary,
                onTap: model.tonePlaying ? actions.onStopTest : actions.onPlayTest,
              ),
              if (model.tonePlaying)
                const BmpAudioLevel(level: 0.75, label: 'test tone', blocks: 10, height: 12),
            ],
          ),
          if (!model.hasBackend) ...[
            const SizedBox(height: BmpTokens.gap),
            BmpBanner(
              key: const Key('no-backend'),
              title: 'No output found',
              body: 'Nothing is plugged in, or every endpoint is mono. Connect '
                  'headphones and re-scan, or the hub starts with nowhere to play.',
              tone: BmpTone.danger,
              actionLabel: 'Re-scan',
              onAction: actions.onRefreshDevices,
            ),
          ],
          const SizedBox(height: BmpTokens.gapLg),
          Row(
            children: [
              BmpButton(
                label: 'Back',
                icon: BmpGlyph.back,
                onTap: () => actions.onWelcomeStep?.call(0),
              ),
              const SizedBox(width: BmpTokens.gapSm),
              BmpButton(
                label: 'Next',
                tone: BmpButtonTone.primary,
                icon: BmpGlyph.forward,
                onTap: () => actions.onWelcomeStep?.call(2),
              ),
            ],
          ),
        ],
      ),
    );
  }

  /// The default is an entry like any other, so the picker always has something
  /// for the hub to be holding.
  int get _chosen {
    final wanted = model.output;
    if (wanted == null) {
      return 0;
    }
    final at = model.outputs.indexWhere((d) => d.id == wanted.id);
    return at < 0 ? 0 : at;
  }

  /// The name only, so the description under it can carry the rate and the host.
  String _option(BmpOutputDevice d) => d.name;
}

/// The firewall, said once, with the two things that actually help.
class _Firewall extends StatelessWidget {
  const _Firewall({required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return BmpCard(
      title: 'If a phone cannot see this PC',
      lead: BmpGlyphIcon(glyph: BmpGlyph.lock, size: 24, color: p.line),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Windows asks once whether BMP may talk on a private network. If that '
            'box was dismissed, phones stop finding this PC and nothing else is '
            'wrong. Two things fix it:',
            style: BmpType.body(p),
          ),
          const SizedBox(height: BmpTokens.gap),
          BmpOneLine(
            label: 'Usual fix',
            value: 'Allow BMP on Private networks in Windows Security, then '
                'restart the hub.',
          ),
          BmpOneLine(
            label: 'If that is not it',
            value: 'Set the network to Private, or type this address on the '
                'phone: ${model.address.isEmpty ? 'not found yet' : model.address}.',
          ),
          const SizedBox(height: BmpTokens.gap),
          BmpBanner(
            title: 'Still nothing',
            body: 'Some VPNs and guest Wi-Fi stop a phone reaching a PC. The '
                'address field on the phone works when discovery does not.',
            tone: BmpTone.weak,
            actionLabel: 'Copy address',
            onAction: actions.onCopyAddress,
          ),
          const SizedBox(height: BmpTokens.gapLg),
          Row(
            children: [
              BmpButton(
                label: 'Back',
                icon: BmpGlyph.back,
                onTap: () => actions.onWelcomeStep?.call(1),
              ),
              const SizedBox(width: BmpTokens.gapSm),
              BmpButton(
                key: const Key('finish-welcome'),
                label: 'Done',
                tone: BmpButtonTone.primary,
                icon: BmpGlyph.check,
                onTap: actions.onFinishWelcome,
              ),
            ],
          ),
        ],
      ),
    );
  }
}
