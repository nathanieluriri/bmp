// Two pages, not one. The everyday page is three toggles and a quality picker;
// the advanced page is where the numbers that can break a session live.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'parts.dart';
import 'view_models.dart';

class BmpSettingsScreen extends StatefulWidget {
  const BmpSettingsScreen({super.key, required this.model, required this.actions});

  final BmpPhoneModel model;
  final BmpPhoneActions actions;

  @override
  State<BmpSettingsScreen> createState() => _BmpSettingsScreenState();
}

class _BmpSettingsScreenState extends State<BmpSettingsScreen> {
  late final TextEditingController _device = TextEditingController(text: widget.model.settings.identity);
  late final TextEditingController _hub = TextEditingController(text: widget.model.settings.hubAddress);

  BmpPhoneModel get _m => widget.model;
  BmpPhoneSettings get _s => _m.settings;
  bool get _advanced => _m.pane == BmpPane.advanced;

  @override
  void dispose() {
    _device.dispose();
    _hub.dispose();
    super.dispose();
  }

  void _change(BmpPhoneSettings next) => widget.actions.onSettingsChanged?.call(next);

  @override
  Widget build(BuildContext context) {
    return BmpPhoneBody(
      key: Key(_advanced ? 'advanced' : 'settings'),
      children: [
        BmpLead(
          key: const Key('hint'),
          title: _advanced ? 'Advanced' : 'Settings',
          body: _advanced
              ? 'Only change these if a PC works badly rather than not at all.'
              : 'These stay on this phone. Nothing here touches the PC.',
        ),
        if (_advanced)
          BmpBanner(
            title: 'Wrong values mean silence',
            body: 'A buffer that is too small drops audio on a busy network. The '
                'defaults are the ones that work on most Wi-Fi.',
            tone: BmpTone.weak,
          ),
        if (_advanced) ..._advancedSections() else ..._everydaySections(),
        if (_m.features.pairedList) _paired(),
        BmpSection(
          label: 'This phone',
          children: [
            BmpCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  BmpStat(label: 'Name the PC sees', value: _s.identity),
                  const SizedBox(height: BmpTokens.gapSm),
                  const BmpStat(label: 'Version', value: '0.1.0'),
                  if (_m.features.pairedList) ...[
                    const SizedBox(height: BmpTokens.gapSm),
                    BmpStat(
                      label: 'Paired with',
                      value: _m.lastPc == null ? 'Nobody yet' : _m.lastPc!.name,
                      tone: _m.lastPc == null ? BmpTone.neutral : BmpTone.good,
                    ),
                  ],
                ],
              ),
            ),
            if (_advanced)
              BmpCard(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text('Session counters', style: BmpType.title(_p)),
                    const SizedBox(height: BmpTokens.gapSm),
                    Wrap(
                      spacing: BmpTokens.gapLg,
                      runSpacing: BmpTokens.gapSm,
                      children: [
                        BmpStat(label: 'Packets', value: '${_m.packets}'),
                        BmpStat(label: 'Sent', value: _m.bytesLabel),
                        BmpStat(label: 'Dropped', value: '${_m.drops}'),
                        BmpStat(label: 'Backlog', value: '${_m.backlogMs} ms'),
                      ],
                    ),
                  ],
                ),
              ),
          ],
        ),
        if (!_advanced)
          BmpButton(
            key: const Key('advanced'),
            label: 'Advanced settings',
            icon: BmpGlyph.forward,
            expand: true,
            onTap: widget.actions.onOpenAdvanced,
          )
        else if (_m.features.reset)
          BmpHoldButton(
            key: const Key('reset'),
            label: 'Hold to reset everything',
            expand: true,
            onConfirm: _confirmReset,
          ),
      ],
    );
  }

  BmpPalette get _p => bmpPalette(context);

  List<Widget> _everydaySections() {
    return [
      BmpSection(
        label: 'Sound',
        children: [
          BmpCard(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                BmpPicker(
                  key: const Key('quality'),
                  label: 'Quality',
                  options: BmpPhoneSettings.qualityOptions,
                  index: _s.quality,
                  descriptions: const [
                    'Least data. Fine on a crowded network.',
                    'The default. Sounds like the phone.',
                    'More data, better highs.',
                    'Uses the most bandwidth.',
                  ],
                  onChanged: (i) => _change(_s.copyWith(quality: i)),
                ),
                const SizedBox(height: BmpTokens.gap),
                Text(
                  'Higher quality needs a better Wi-Fi. If audio breaks up, go '
                  'down one notch.',
                  style: BmpType.meta(_p).copyWith(color: _p.muted),
                ),
              ],
            ),
          ),
          if (_m.features.keepAwake || _m.features.autoReconnect)
            BmpCard(
              child: Column(
                children: [
                  if (_m.features.keepAwake) ...[
                    BmpToggle(
                      key: const Key('keep-awake'),
                      label: 'Keep this phone awake',
                      description: 'Otherwise Android sleeps the Wi-Fi and the audio '
                          'stops after a minute.',
                      value: _s.keepAwake,
                      onChanged: (v) => _change(_s.copyWith(keepAwake: v)),
                    ),
                    if (_m.features.autoReconnect)
                      const SizedBox(height: BmpTokens.gap),
                  ],
                  if (_m.features.autoReconnect)
                    BmpToggle(
                      key: const Key('auto-reconnect'),
                      label: 'Reconnect by itself',
                      description: 'If the PC comes back, this phone starts sending '
                          'again without a tap.',
                      value: _s.autoStart,
                      onChanged: (v) => _change(_s.copyWith(autoStart: v)),
                    ),
                ],
              ),
            ),
        ],
      ),
      BmpSection(
        label: 'Permissions',
        children: [
          BmpCard(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _PermissionLine(
                  granted: _m.captureGranted,
                  title: 'Capture this phone\'s audio',
                  body: _m.captureGranted
                      ? 'Allowed. BMP reads what is playing, never the microphone.'
                      : 'Not allowed yet. Android asks the first time you start.',
                ),
                if (_m.features.battery) ...[
                  const SizedBox(height: BmpTokens.gap),
                  _PermissionLine(
                    granted: _s.keepAwake,
                    title: 'Ignore battery optimisation',
                    body: _s.keepAwake
                        ? 'Asked for on this Android version.'
                        : 'Turn on "Keep this phone awake" to ask.',
                  ),
                ],
              ],
            ),
          ),
        ],
      ),
      // A switch that writes nowhere is the thing this pane was pruned for, so it
      // only shows once the log file actually exists.
      if (_m.features.debugLog && _m.logPath.isNotEmpty)
        BmpSection(
          label: 'Logging',
          children: [
            BmpCard(
              child: BmpToggle(
                key: const Key('debug-log'),
                label: 'Write a debug log',
                description: 'A text file you can send with a bug report. It never '
                    'contains the audio.',
                value: _s.debugLog,
                onChanged: (v) => _change(_s.copyWith(debugLog: v)),
              ),
            ),
          ],
        ),
    ];
  }

  List<Widget> _advancedSections() {
    return [
      BmpSection(
        label: 'Encoder',
        children: [
          BmpCard(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                BmpPicker(
                  key: const Key('codec'),
                  label: 'Codec',
                  options: BmpPhoneSettings.codecOptions,
                  index: _s.codec,
                  onChanged: (i) => _change(_s.copyWith(codec: i)),
                ),
                const SizedBox(height: BmpTokens.gap),
                BmpSlider(
                  key: const Key('bitrate'),
                  label: 'Bitrate',
                  value: _s.bitrate.toDouble(),
                  min: 32,
                  max: 320,
                  divisions: 9,
                  suffixText: '${_s.bitrate} kbit/s',
                  onChanged: (v) => _change(_s.copyWith(bitrate: v.round())),
                ),
                if (_m.features.buffer) ...[
                  const SizedBox(height: BmpTokens.gapSm),
                  BmpSlider(
                    key: const Key('buffer'),
                    label: 'Buffer',
                    value: _s.bufferMs.toDouble(),
                    min: 40,
                    max: 500,
                    suffixText: '${_s.bufferMs} ms',
                    onChanged: (v) => _change(_s.copyWith(bufferMs: v.round())),
                  ),
                  const SizedBox(height: BmpTokens.gapSm),
                  Text(
                    'A bigger buffer hides a bad network but adds delay. Under '
                    '80 ms you will hear the difference on video.',
                    style: BmpType.meta(_p).copyWith(color: _p.muted),
                  ),
                ],
              ],
            ),
          ),
        ],
      ),
      BmpSection(
        label: 'Network',
        children: [
          BmpCard(
            title: 'Remembered hub',
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (_m.features.hubAddress) ...[
                  BmpTextField(
                    key: const Key('hub-address'),
                    label: 'Hub address',
                    controller: _hub,
                    hint: '192.168.1.10:9413',
                    helper: 'Used when discovery finds nothing.',
                    keyboardType: TextInputType.url,
                    onSubmitted: (v) => _change(_s.copyWith(hubAddress: v)),
                  ),
                  const SizedBox(height: BmpTokens.gapSm),
                ],
                BmpTextField(
                  key: const Key('device-name'),
                  label: 'Name the PC sees',
                  controller: _device,
                  helper: 'Only letters, numbers and dashes.',
                  onSubmitted: (v) => _change(_s.copyWith(identity: v)),
                ),
              ],
            ),
          ),
        ],
      ),
      if (_m.logPath.isNotEmpty)
        BmpSection(
          label: 'Log file',
          children: [
            BmpCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    _m.logPath,
                    style: BmpType.meta(_p).copyWith(color: _p.muted),
                  ),
                  const SizedBox(height: BmpTokens.gapSm),
                  Text(
                    'Send this file with a bug report. It holds state changes and '
                    'counters, never the audio, a key or a code.',
                    style: BmpType.meta(_p).copyWith(color: _p.muted),
                  ),
                  if (_m.logNote.isNotEmpty) ...[
                    const SizedBox(height: BmpTokens.gapSm),
                    Text(_m.logNote, style: BmpType.body(_p)),
                  ],
                  const SizedBox(height: BmpTokens.gapSm),
                  Wrap(
                    spacing: BmpTokens.gapSm,
                    runSpacing: BmpTokens.gapSm,
                    children: [
                      BmpButton(
                        key: const Key('copy-log-path'),
                        label: 'Copy the path',
                        icon: BmpGlyph.copy,
                        size: BmpButtonSize.compact,
                        onTap: widget.actions.onCopyLogPath,
                      ),
                      BmpButton(
                        key: const Key('copy-log-text'),
                        label: 'Copy the text',
                        icon: BmpGlyph.copy,
                        size: BmpButtonSize.compact,
                        onTap: widget.actions.onCopyLogText,
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ],
        ),
    ];
  }

  /// The phones and PCs this phone has shaken hands with, with a way to undo it.
  Widget _paired() {
    final known = <BmpFoundPc>[
      if (_m.lastPc != null) _m.lastPc!,
      for (final pc in _m.pcs)
        if (_m.lastPc?.address != pc.address) pc,
    ];
    if (known.isEmpty) {
      return const SizedBox.shrink();
    }
    return BmpSection(
      label: 'Paired PCs',
      children: [
        for (final pc in known)
          BmpCard(
            key: Key('hub-${pc.address}:${pc.port}'),
            padding: EdgeInsets.zero,
            child: BmpDeviceRow(
              name: pc.name,
              // One line of truth per row: when it was last heard, or that the
              // version is old. A status pill beside a button does not fit.
              sub: pc.compatible
                  ? (pc.lastSeen == null ? pc.detail : 'Last heard ${pc.lastSeen}')
                  : 'Paired on an older version',
              icon: BmpGlyph.desktop,
              health: pc.compatible ? BmpHealth.good : BmpHealth.offline,
              trailing: BmpIconButton(
                icon: BmpGlyph.trash,
                tooltip: 'Forget ${pc.name}',
                size: 40,
                onTap: () => widget.actions.onForgetPc?.call(pc),
              ),
            ),
          ),
      ],
    );
  }

  void _confirmReset() {
    bmpShowDialog(
      context,
      dialog: BmpDialog(
        title: 'Forget every PC?',
        body: 'This phone drops its keys and its settings. Each PC has to allow '
            'it again with a code.',
        tone: BmpTone.danger,
        primaryLabel: 'Forget everything',
        onPrimary: () => widget.actions.onSettingsChanged?.call(const BmpPhoneSettings()),
        dismissLabel: 'Keep them',
      ),
    );
  }
}

/// A permission as a line: a mark, the name, and whether it is held. Never a
/// colour alone, because the words have to survive a screen reader.
class _PermissionLine extends StatelessWidget {
  const _PermissionLine({
    required this.granted,
    required this.title,
    required this.body,
  });

  final bool granted;
  final String title;
  final String body;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _Bead(granted: granted),
        const SizedBox(width: BmpTokens.gapSm),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(title, style: BmpType.title(p)),
              const SizedBox(height: 2),
              Text(body, style: BmpType.body(p).copyWith(color: p.muted)),
            ],
          ),
        ),
      ],
    );
  }
}

/// The tick or the dash, drawn rather than typed.
class _Bead extends StatelessWidget {
  const _Bead({required this.granted});

  final bool granted;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return SizedBox(
      width: 24,
      height: 24,
      child: BmpGlyphIcon(
        glyph: granted ? BmpGlyph.check : BmpGlyph.close,
        size: 24,
        color: granted ? p.great : p.muted,
        weight: 2.4,
      ),
    );
  }
}
