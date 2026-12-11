// The two pages before anything happens: what BMP is, then the one thing the
// phone cannot do for you, which is start the other half.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'parts.dart';
import 'view_models.dart';

class BmpWelcomeScreen extends StatefulWidget {
  const BmpWelcomeScreen({super.key, required this.model, required this.actions});

  final BmpPhoneModel model;
  final BmpPhoneActions actions;

  @override
  State<BmpWelcomeScreen> createState() => _BmpWelcomeScreenState();
}

class _BmpWelcomeScreenState extends State<BmpWelcomeScreen> {
  late final TextEditingController _address =
      TextEditingController(text: widget.model.address);

  BmpPhoneModel get _m => widget.model;
  BmpPalette get _p => bmpPalette(context);

  bool get _onPcPage => _m.welcomeStep > 0;

  @override
  void dispose() {
    _address.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return BmpPhoneBody(
      children: [
        BmpStepper(steps: bmpPhoneSteps, index: 0),
        if (_onPcPage) ..._pcPage() else ..._tour(),
      ],
    );
  }

  /// Page one: the promise, and the three things it takes.
  List<Widget> _tour() {
    final p = _p;
    return [
      BmpLead(
        key: const Key('hint'),
        title: 'Your phone, out of your PC',
        body: 'BMP takes whatever this phone plays and sends it over the Wi-Fi to '
            'the speakers your PC is already using.',
      ),
      BmpCard(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: const [
            _HowLine(
              step: 1,
              glyph: BmpGlyph.desktop,
              text: 'Open BMP on the PC',
              note: 'It shows the PC name and address on its own screen.',
            ),
            _HowLine(
              step: 2,
              glyph: BmpGlyph.link,
              text: 'Pair the two once',
              note: 'You check a six digit code and press Allow on the PC.',
            ),
            _HowLine(
              step: 3,
              glyph: BmpGlyph.sound,
              text: 'Play something',
              note: 'Android asks the first time. After that it just works.',
              last: true,
            ),
          ],
        ),
      ),
      BmpBanner(
        title: 'On this network only',
        body: 'Nothing is uploaded. The audio and the keys stay between this '
            'phone and the PC, and you can disconnect at any time.',
        tone: BmpTone.neutral,
      ),
      BmpButton(
        key: const Key('connect'),
        label: 'Get started',
        icon: BmpGlyph.forward,
        tone: BmpButtonTone.primary,
        size: BmpButtonSize.large,
        expand: true,
        fx: BmpFxKind.kach,
        onTap: widget.actions.onWelcomeNext,
      ),
      BmpTextButton(
        label: 'I have done this before',
        onTap: widget.actions.onFinishWelcome,
        tone: BmpTextButtonTone.muted,
      ),
      SizedBox(height: BmpTokens.gap, width: double.infinity),
      Text(
        'BMP needs the media-audio capture that Android 10 added. On an older '
        'phone or a restricted build the screens still work, but there is no '
        'sound to send.',
        style: BmpType.meta(p).copyWith(color: p.muted),
      ),
    ];
  }

  /// Page two: the only step that happens somewhere else, so it is spelled out
  /// rather than assumed.
  List<Widget> _pcPage() {
    final p = _p;
    return [
      BmpLead(
        key: const Key('hint'),
        title: 'Open BMP on your PC',
        body: 'Start the computer half and leave that window open. This phone '
            'will find it on its own in a moment.',
        mark: BmpGlyph.desktop,
      ),
      BmpCard(
        emphasis: true,
        title: 'What the PC screen looks like',
        child: BmpDeviceRow(
          name: 'DESKTOP-A7Q2',
          sub: '192.168.1.10 · port 9413',
          icon: BmpGlyph.desktop,
          health: BmpHealth.good,
          status: 'Waiting',
          statusTone: BmpTone.good,
        ),
      ),
      BmpBanner(
        title: 'If the phone cannot see it',
        body: 'Check the PC and the phone are on the same Wi-Fi, not one on '
            'guest and one on the main network. If Windows asks, allow BMP on '
            'private networks.',
        tone: BmpTone.neutral,
      ),
      BmpCard(
        title: 'Or type the address',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              'Both are on the PC screen. Only use this if the search keeps '
              'finding nothing.',
              style: BmpType.body(p).copyWith(color: p.muted),
            ),
            const SizedBox(height: BmpTokens.gapSm),
            BmpTextField(
              key: const Key('address'),
              label: 'PC address',
              controller: _address,
              hint: '192.168.1.10',
              keyboardType: TextInputType.url,
              textInputAction: TextInputAction.done,
              onSubmitted: (value) => _go(value, viaAddress: true),
            ),
          ],
        ),
      ),
      BmpButton(
        key: const Key('browse'),
        label: 'It is open, search now',
        icon: BmpGlyph.search,
        tone: BmpButtonTone.primary,
        size: BmpButtonSize.large,
        expand: true,
        fx: BmpFxKind.don,
        onTap: () => _go(null, viaAddress: false),
      ),
      BmpTextButton(
        label: 'Skip this',
        onTap: widget.actions.onFinishWelcome,
        tone: BmpTextButtonTone.muted,
      ),
    ];
  }

  /// Leaves the tour, then either searches or dials what was typed.
  void _go(String? value, {required bool viaAddress}) {
    widget.actions.onFinishWelcome?.call();
    if (viaAddress) {
      widget.actions.onConnectAddress?.call(value ?? _address.text);
    } else {
      widget.actions.onSearch?.call();
    }
  }
}

/// One numbered line of the tour: a hard square bead, an ink mark, two lines of
/// words. Three of these is the entire product explanation.
class _HowLine extends StatelessWidget {
  const _HowLine({
    required this.step,
    required this.glyph,
    required this.text,
    required this.note,
    this.last = false,
  });

  final int step;
  final BmpGlyph glyph;
  final String text;
  final String note;
  final bool last;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Padding(
      padding: EdgeInsets.only(bottom: last ? 0 : BmpTokens.gap),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 30,
            height: 30,
            child: BmpPlate(
              fill: p.raised,
              radius: BmpTokens.radiusSm,
              padding: EdgeInsets.zero,
              shadowOffset: Offset.zero,
              child: Center(
                child: Text('$step', style: BmpType.mono(p).copyWith(fontSize: 15, height: 1)),
              ),
            ),
          ),
          const SizedBox(width: BmpTokens.gapSm),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(text, style: BmpType.title(p)),
                const SizedBox(height: 2),
                Text(note, style: BmpType.body(p).copyWith(color: p.muted)),
              ],
            ),
          ),
          const SizedBox(width: BmpTokens.gapSm),
          BmpGlyphIcon(glyph: glyph, size: 22, color: p.line),
        ],
      ),
    );
  }
}
