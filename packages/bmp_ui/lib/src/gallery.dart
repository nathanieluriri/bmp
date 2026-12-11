// The gallery: every component in this package, on one scrolling page, in the
// ambient theme. It is the reference image the CI goldens are taken of, and the
// left hand of the preview app. Nothing here is a screen; screens live in
// apps/*/lib/ui.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:flutter/material.dart';

import 'design/palette.dart';
import 'design/tokens.dart';
import 'design/typography.dart';
import 'effects/fx.dart';
import 'motion/spring.dart';
import 'paint/glyph.dart';
import 'widgets/button.dart';
import 'widgets/card.dart';
import 'widgets/field.dart';
import 'widgets/overlay.dart';
import 'widgets/status.dart';

/// The section names, in the order they are drawn. A test walks this list to
/// make sure no component was dropped from the page.
const List<String> bmpGallerySections = [
  'Buttons',
  'Text buttons and icons',
  'Inputs',
  'Text fields',
  'Cards and rows',
  'Status and health',
  'Meters',
  'Pairing code',
  'Steps and empties',
  'Overlays',
  'Effects',
];

/// All the components at once. [motionScale] pins the motion setting so a golden
/// is the same picture on every runner; leave it null to follow the platform.
class BmpGalleryScreen extends StatefulWidget {
  const BmpGalleryScreen({super.key, this.motionScale, this.onBack});

  final double? motionScale;
  final VoidCallback? onBack;

  @override
  State<BmpGalleryScreen> createState() => _BmpGalleryScreenState();
}

class _BmpGalleryScreenState extends State<BmpGalleryScreen> {
  final TextEditingController _addr = TextEditingController(text: '192.168.1.64');
  final TextEditingController _bad = TextEditingController(text: '10.0.0.999');
  final TextEditingController _locked = TextEditingController(text: 'BMP-2F4C');

  bool _keepAwake = true;
  bool _autoStart = false;
  bool _debugLog = false;
  double _gain = 0.72;
  double _quality = 2;
  int _codec = 1;
  int _step = 2;

  @override
  void dispose() {
    _addr.dispose();
    _bad.dispose();
    _locked.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final body = SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(BmpTokens.inset, BmpTokens.gap, BmpTokens.inset, 40),
      child: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: BmpTokens.maxColumn),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _buttons(p),
              _iconButtons(p),
              _inputs(p),
              _fields(p),
              _cards(p),
              _status(p),
              _meters(p),
              _code(p),
              _steps(p),
              _overlays(p),
              _effects(p),
            ],
          ),
        ),
      ),
    );
    return Scaffold(
      appBar: AppBar(
        backgroundColor: p.bg,
        surfaceTintColor: Colors.transparent,
        elevation: 0,
        scrolledUnderElevation: 0,
        leading: widget.onBack == null ? null : BmpIconButton(
          icon: BmpGlyph.back,
          tooltip: 'Back',
          onTap: widget.onBack,
        ),
        title: Text('Components', style: BmpType.title(p)),
      ),
      // Every animated thing in the package reads this ancestor, so one wrap
      // freezes the whole page for a screenshot.
      body: widget.motionScale == null
          ? body
          : BmpMotion(scale: widget.motionScale!, child: body),
    );
  }

  Widget _head(BmpPalette p, String title, String note) => Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const SizedBox(height: BmpTokens.gapLg),
          Text(title.toUpperCase(), style: BmpType.label(p).copyWith(color: p.text, fontSize: 12)),
          const SizedBox(height: 2),
          Text(note, style: BmpType.meta(p)),
          const SizedBox(height: BmpTokens.gap),
        ],
      );

  Widget _row(List<Widget> kids, {double gap = BmpTokens.gapSm}) => Wrap(
        spacing: gap,
        runSpacing: BmpTokens.gapSm,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: kids,
      );

  Widget _buttons(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Buttons', 'One primary action per screen. The rest recede.'),
          _row([
            BmpButton(label: 'Allow', tone: BmpButtonTone.primary, fx: BmpFxKind.kach, onTap: () {}),
            const BmpButton(label: 'Not now'),
            BmpButton(label: 'Forget', tone: BmpButtonTone.danger, onTap: () {}),
            BmpButton(label: 'Details', tone: BmpButtonTone.quiet, onTap: () {}),
          ]),
          const SizedBox(height: BmpTokens.gapSm),
          _row([
            BmpButton(label: 'Large', size: BmpButtonSize.large, tone: BmpButtonTone.primary, onTap: () {}),
            BmpButton(label: 'Regular', onTap: () {}),
            BmpButton(label: 'Compact', size: BmpButtonSize.compact, onTap: () {}),
            BmpButton(label: 'With icon', icon: BmpGlyph.play, onTap: () {}),
          ]),
          const SizedBox(height: BmpTokens.gapSm),
          _row([
            BmpButton(label: 'Connecting', busy: true),
            const BmpButton(label: 'Unavailable', enabled: false),
            BmpButton(label: 'Dead', tone: BmpButtonTone.danger, enabled: false),
          ]),
          const SizedBox(height: BmpTokens.gapSm),
          _row([
            BmpHoldButton(label: 'Hold to stop', onConfirm: () {}),
            BmpHoldButton(label: 'Hold disabled', enabled: false, onConfirm: () {}),
          ]),
        ],
      );

  Widget _iconButtons(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Text buttons and icons', 'A link inside a sentence, and the square controls.'),
          _row([
            BmpIconButton(icon: BmpGlyph.settings, tooltip: 'Settings', onTap: () {}),
            BmpIconButton(icon: BmpGlyph.refresh, tooltip: 'Search again', onTap: () {}),
            BmpIconButton(icon: BmpGlyph.close, tooltip: 'Close', selected: true, onTap: () {}),
            const BmpIconButton(icon: BmpGlyph.lock, tooltip: 'Locked', enabled: false),
            BmpIconButton(icon: BmpGlyph.copy, tooltip: 'Copy', size: 36, onTap: () {}),
          ]),
          const SizedBox(height: BmpTokens.gapSm),
          _row([
            BmpTextButton(label: 'Enter an address instead', onTap: () {}),
            const BmpTextButton(label: 'Muted link', tone: BmpTextButtonTone.muted, onTap: null),
            BmpTextButton(label: 'Gone', enabled: false, onTap: () {}),
          ], gap: BmpTokens.gap),
          const SizedBox(height: BmpTokens.gap),
          // Every drawn mark in the set.
          Wrap(
            spacing: BmpTokens.gap,
            runSpacing: BmpTokens.gapSm,
            children: [
              for (final glyph in BmpGlyph.values)
                BmpGlyphIcon(glyph: glyph, size: 22, color: p.text),
            ],
          ),
        ],
      );

  Widget _inputs(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Inputs', 'Switches, faders, and small fixed choices.'),
          BmpToggle(
            label: 'Keep the screen awake',
            description: 'Android will not dim while audio is flowing.',
            value: _keepAwake,
            onChanged: (v) => setState(() => _keepAwake = v),
          ),
          const SizedBox(height: BmpTokens.gapSm),
          BmpToggle(
            label: 'Start on this computer',
            description: 'Connect as soon as the phone is paired.',
            value: _autoStart,
            onChanged: (v) => setState(() => _autoStart = v),
          ),
          const SizedBox(height: BmpTokens.gapSm),
          BmpToggle(
            label: 'Write a debug log',
            description: 'A plain text file next to the app, for when a stream breaks.',
            value: _debugLog,
            onChanged: (v) => setState(() => _debugLog = v),
          ),
          const SizedBox(height: BmpTokens.gapSm),
          const BmpToggle(label: 'Off and locked', value: false, onChanged: null, enabled: false),
          const SizedBox(height: BmpTokens.gap),
          BmpSlider(
            label: 'Output gain',
            value: _gain,
            suffixText: '${(_gain * 100).round()}%',
            onChanged: (v) => setState(() => _gain = v),
          ),
          const SizedBox(height: BmpTokens.gapSm),
          BmpSlider(
            label: 'Quality',
            value: _quality,
            max: 4,
            divisions: 4,
            suffixText: '${_quality.round()} of 4',
            onChanged: (v) => setState(() => _quality = v),
          ),
          const SizedBox(height: BmpTokens.gapSm),
          const BmpSlider(label: 'Locked fader', value: 0.4, onChanged: null, enabled: false),
          const SizedBox(height: BmpTokens.gap),
          BmpPicker(
            label: 'Codec',
            options: constList,
            index: _codec,
            onChanged: (i) => setState(() => _codec = i),
            descriptions: const ['Lowest bandwidth', 'Balanced', 'Highest detail'],
          ),
        ],
      );

  static const List<String> constList = ['Opus', 'PCM', 'AAC'];

  Widget _fields(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Text fields', 'Only one on a screen usually, and it is an address.'),
          BmpTextField(
            label: 'Computer address',
            controller: _addr,
            hint: '192.168.1.20',
            helper: 'Shown on the computer under Settings.',
            keyboardType: TextInputType.url,
            onChanged: (_) => setState(() {}),
            suffix: BmpTextButton(label: 'Paste', onTap: () {}),
          ),
          const SizedBox(height: BmpTokens.gap),
          BmpTextField(
            label: 'That address does not work',
            controller: _bad,
            error: 'Last octet must be 1 to 254.',
            onChanged: (_) => setState(() {}),
          ),
          const SizedBox(height: BmpTokens.gap),
          BmpTextField(
            label: 'Locked field',
            controller: _locked,
            enabled: false,
          ),
        ],
      );

  Widget _cards(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Cards and rows', 'The pairing card is the only heavy outline outside a dialog.'),
          BmpCard(
            emphasis: true,
            title: 'Studio Desktop',
            lead: const BmpGlyphIcon(glyph: BmpGlyph.desktop, size: 22),
            trailing: const BmpStatusPill(label: 'Ready', tone: BmpTone.great, shape: BmpPillShape.wedge),
            child: Text(
              'This computer is listening on 192.168.1.20. Open BMP on your phone and enter the code below.',
              style: BmpType.body(p).copyWith(color: p.muted),
            ),
          ),
          const SizedBox(height: BmpTokens.gap),
          BmpSection(
            label: 'Found on this network',
            trailing: BmpTextButton(label: 'Search again', onTap: () {}),
            children: [
              BmpDeviceRow(
                name: 'Pixel 9',
                sub: '192.168.1.31',
                health: BmpHealth.great,
                status: 'Streaming',
                statusTone: BmpTone.great,
                level: _gain,
                onTap: () {},
              ),
              BmpDeviceRow(
                name: 'Galaxy S24',
                sub: 'Last seen 4 minutes ago',
                selected: true,
                status: 'Paired',
                statusTone: BmpTone.good,
                health: BmpHealth.weak,
                trailing: BmpIconButton(icon: BmpGlyph.trash, tooltip: 'Forget', size: 36, onTap: () {}),
                onTap: () {},
              ),
              const BmpDeviceRow(name: 'Headphones', sub: 'No link', health: BmpHealth.offline, status: 'Offline'),
            ],
          ),
          const SizedBox(height: BmpTokens.gap),
          BmpCard(
            title: 'Plain card',
            child: Text('A settings group uses this. No band of light, thinner ink.', style: BmpType.body(p)),
          ),
          const SizedBox(height: BmpTokens.gap),
          Row(
            children: [
              const Expanded(child: BmpStat(label: 'Packet loss', value: '0.4%', tone: BmpTone.great, hint: 'Strong link')),
              const Expanded(child: BmpStat(label: 'Round trip', value: '11 ms')),
              Expanded(
                child: BmpStat(
                  label: 'Buffer',
                  value: '82 ms',
                  tone: BmpTone.weak,
                  hint: 'Weak link',
                ),
              ),
            ],
          ),
        ],
      );

  Widget _status(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Status and health', 'Each state carries a word and a shape, never colour alone.'),
          _row([
            for (final t in BmpTone.values)
              BmpStatusPill(label: t.name, tone: t),
          ]),
          const SizedBox(height: BmpTokens.gapSm),
          _row([
            const BmpStatusPill(label: 'Connecting', shape: BmpPillShape.ring, tone: BmpTone.good),
            const BmpStatusPill(label: 'Refused', tone: BmpTone.danger, shape: BmpPillShape.cross),
            const BmpStatusPill(label: 'Quiet', shape: BmpPillShape.dash),
            const BmpStatusPill(label: 'Streaming', tone: BmpTone.great, shape: BmpPillShape.wedge),
            BmpStatusPill(label: 'Tap me', onTap: () {}, tone: BmpTone.weak),
          ]),
          const SizedBox(height: BmpTokens.gap),
          _row([
            for (final h in BmpHealth.values) BmpHealthGlyph(health: h, showWord: true, size: 26),
          ], gap: BmpTokens.gapLg),
          const SizedBox(height: BmpTokens.gap),
          _row([
            const BmpSpinner(),
            const BmpSpinner(size: 30),
            BmpSpinner(color: p.accent),
          ], gap: BmpTokens.gap),
        ],
      );

  Widget _meters(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Meters', 'Levels and the shape of the link between the two devices.'),
          BmpAudioLevel(label: 'Pixel 9', level: _gain, peak: 0.94),
          const SizedBox(height: BmpTokens.gapSm),
          const BmpAudioLevel(label: 'Muted', level: 0.5, muted: true, blocks: 24),
          const SizedBox(height: BmpTokens.gapSm),
          const BmpAudioLevel(level: 0.06, height: 8, blocks: 10),
          const SizedBox(height: BmpTokens.gapLg),
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: const [
              Expanded(child: BmpLinkMeter(state: 'streaming', health: BmpHealth.great, level: 0.6, height: 104)),
              SizedBox(width: BmpTokens.gap),
              Expanded(child: BmpLinkMeter(state: 'connecting', health: BmpHealth.good, height: 104)),
              SizedBox(width: BmpTokens.gap),
              Expanded(child: BmpLinkMeter(state: 'reconnecting', health: BmpHealth.weak, height: 104)),
              SizedBox(width: BmpTokens.gap),
              Expanded(child: BmpLinkMeter(state: 'refused', height: 104)),
            ],
          ),
        ],
      );

  Widget _code(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Pairing code', 'Three digits then four. Read out loud, so the split matters.'),
          const BmpPairingCode(code: '482 913', tone: BmpTone.great, note: 'Check these match the computer, then tap Allow.'),
          const SizedBox(height: BmpTokens.gap),
          _row([
            const BmpPairingCode(code: '104 872', digit: 34),
            const BmpPairingCode(code: '993 001', tone: BmpTone.danger, digit: 34),
          ], gap: BmpTokens.gapLg),
        ],
      );

  Widget _steps(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Steps and empties', 'How far along a setup is, and what a screen with nothing in it says.'),
          _row([
            BmpStepper(
              steps: constSteps,
              index: _step,
              onTap: (i) => setState(() => _step = i),
            ),
            const BmpStepper(steps: constSteps, index: 1, compact: true),
          ], gap: BmpTokens.gapLg),
          const SizedBox(height: BmpTokens.gapLg),
          for (final mark in BmpEmptyMark.values)
            Padding(
              padding: const EdgeInsets.only(bottom: BmpTokens.gap),
              child: BmpCard(
                child: BmpEmptyState(
                  mark: mark,
                  title: switch (mark) {
                    BmpEmptyMark.search => 'Nothing found yet',
                    BmpEmptyMark.devices => 'No devices paired',
                    BmpEmptyMark.audio => 'No audio coming through',
                    BmpEmptyMark.silence => 'Staying quiet',
                  },
                  body: switch (mark) {
                    BmpEmptyMark.search => 'Make sure the phone and this computer are on the same Wi-Fi.',
                    BmpEmptyMark.devices => 'Open BMP on a phone and enter the code on this screen.',
                    BmpEmptyMark.audio => 'The phone is connected but sending nothing. Check its volume.',
                    BmpEmptyMark.silence => 'Nothing is playing on this computer right now.',
                  },
                  action: mark == BmpEmptyMark.search
                      ? BmpButton(label: 'Search again', icon: BmpGlyph.refresh, onTap: () {})
                      : null,
                ),
              ),
            ),
        ],
      );

  static const List<String> constSteps = ['Find', 'Pair', 'Sound'];

  Widget _overlays(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Overlays', 'A question stops you, a sheet does not, a note leaves on its own.'),
          _row([
            BmpButton(
              label: 'Ask a question',
              onTap: () => bmpShowDialog(
                context,
                dialog: BmpDialog(
                  title: 'Let this phone send audio?',
                  body: 'BMP on Studio Desktop will see whatever this phone plays, including calls.',
                  primaryLabel: 'Allow',
                  onPrimary: () => Navigator.of(context).maybePop(),
                  secondaryLabel: 'Not now',
                  onSecondary: () => Navigator.of(context).maybePop(),
                  tone: BmpTone.good,
                ),
              ),
            ),
            BmpButton(
              label: 'Open a sheet',
              tone: BmpButtonTone.quiet,
              onTap: () => bmpShowSheet(
                context,
                sheet: BmpSheet(
                  title: 'Choose an output',
                  children: [
                    for (final output in constOutputs)
                      BmpDeviceRow(name: output.$1, sub: output.$2, icon: output.$3, health: BmpHealth.good),
                  ],
                ),
              ),
            ),
            BmpButton(
              label: 'Show a note',
              tone: BmpButtonTone.quiet,
              onTap: () => bmpShowToast(context, message: 'Paired with Pixel 9', tone: BmpTone.great, actionLabel: 'Undo'),
            ),
          ]),
          const SizedBox(height: BmpTokens.gap),
          BmpBanner(
            title: 'Windows is blocking the port',
            body: 'BMP needs permission to talk on your network. Open the firewall prompt and select Private networks.',
            actionLabel: 'Open firewall settings',
            onAction: () {},
            onDismiss: () {},
          ),
          const SizedBox(height: BmpTokens.gapSm),
          const BmpBanner(
            title: 'Audio is dropping',
            body: 'The link is weak. Moving closer to the router usually fixes this.',
          ),
          const SizedBox(height: BmpTokens.gapSm),
          const BmpBanner(
            title: 'Connected',
            body: 'Pixel 9 is sending audio to Speakers.',
            tone: BmpTone.great,
          ),
          const SizedBox(height: BmpTokens.gapSm),
          const BmpBanner(
            title: 'Just words',
            body: 'A neutral banner, for a note that is not a problem.',
            tone: BmpTone.neutral,
          ),
        ],
      );

  static const List<(String, String, BmpGlyph)> constOutputs = [
    ('Speakers', 'Built in', BmpGlyph.speaker),
    ('Headphones', '3.5 mm', BmpGlyph.headphones),
    ('Studio Display', 'HDMI', BmpGlyph.desktop),
    ('Pixel Buds', 'Bluetooth', BmpGlyph.headphones),
  ];

  Widget _effects(BmpPalette p) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _head(p, 'Effects', 'Marks thrown once by something that happened. Tap a plate to throw one.'),
          Wrap(
            spacing: BmpTokens.gapSm,
            runSpacing: BmpTokens.gapSm,
            children: [
              for (final kind in BmpFxKind.values)
                SizedBox(width: 104, height: 74, child: _FxTile(kind: kind)),
            ],
          ),
        ],
      );
}

/// One plate that throws [kind] when tapped, for the effects section of the
/// gallery. Marks never repeat on their own, so each one needs a reason.
class _FxTile extends StatefulWidget {
  const _FxTile({required this.kind});

  final BmpFxKind kind;

  @override
  State<_FxTile> createState() => _FxTileState();
}

class _FxTileState extends State<_FxTile> {
  final GlobalKey<BmpFxLayerState> _layer = GlobalKey<BmpFxLayerState>();

  @override
  Widget build(BuildContext context) {
    return BmpFxLayer(
      key: _layer,
      child: BmpButton(
        label: widget.kind.name,
        size: BmpButtonSize.compact,
        onTap: () => _layer.currentState?.fire(widget.kind),
        semanticLabel: 'Throw the ${widget.kind.name} mark',
      ),
    );
  }
}
