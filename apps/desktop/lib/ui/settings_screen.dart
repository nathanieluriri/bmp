// Settings and the advanced pane. Anything that needs the hub restarted says so
// on the row that needs it, rather than in a toast after the fact.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'parts.dart';
import 'view_models.dart';

class BmpSettingsScreen extends StatefulWidget {
  const BmpSettingsScreen({super.key, required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  State<BmpSettingsScreen> createState() => _BmpSettingsScreenState();
}

class _BmpSettingsScreenState extends State<BmpSettingsScreen> {
  late final TextEditingController _name;
  late final TextEditingController _port;
  late final TextEditingController _record;

  @override
  void initState() {
    super.initState();
    _name = TextEditingController(text: widget.model.settings.hubName);
    _port = TextEditingController(text: '${widget.model.settings.port}');
    _record = TextEditingController(text: widget.model.settings.recordPath);
  }

  @override
  void dispose() {
    _name.dispose();
    _port.dispose();
    _record.dispose();
    super.dispose();
  }

  BmpPcSettings get _s => widget.model.settings;
  BmpPcActions get actions => widget.actions;

  void _write(BmpPcSettings next) => actions.onSettingsChanged?.call(next);

  @override
  Widget build(BuildContext context) {
    final advanced = widget.model.pane == BmpPane.advanced;
    return BmpPcBody(
      children: [
        if (advanced) _Advanced(model: widget.model, actions: actions, name: _name, record: _record, port: _port) else ...[
          BmpPcLead(
            title: 'Settings',
            body: 'These are kept on this PC. Nothing here is a secret a phone needs '
                'to know about.',
            mark: BmpGlyph.settings,
            trailing: BmpButton(
              key: const Key('open-advanced'),
              label: 'Advanced',
              icon: BmpGlyph.forward,
              size: BmpButtonSize.compact,
              onTap: actions.onOpenAdvanced,
            ),
          ),
          _outputSection(),
          _linkSection(),
          _phonesSection(),
        ],
      ],
    );
  }

  Widget _outputSection() {
    return BmpSection(
      label: 'Output',
      children: [
        BmpCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              BmpPicker(
                key: const Key('device-dropdown'),
                label: 'Plays through',
                options: [for (final d in widget.model.outputs) _option(d)],
                index: _outputIndex,
                descriptions: [for (final d in widget.model.outputs) d.detail],
                onChanged: (i) => actions.onPickOutput?.call(widget.model.outputs[i]),
              ),
              const SizedBox(height: BmpTokens.gapSm),
              BmpOneLine(
                label: 'After a change',
                value: widget.model.running
                    ? 'Restart the hub to open the new output.'
                    : 'Takes effect the next time the hub starts.',
              ),
              Wrap(
                spacing: BmpTokens.gapSm,
                runSpacing: BmpTokens.gapSm,
                children: [
                  BmpButton(
                    key: const Key('refresh-devices'),
                    label: 'Re-scan devices',
                    icon: BmpGlyph.refresh,
                    size: BmpButtonSize.compact,
                    onTap: actions.onRefreshDevices,
                  ),
                  if (widget.model.features.testTone)
                    BmpButton(
                      key: const Key('test-tone'),
                      label: widget.model.tonePlaying ? 'Stop the tone' : 'Play a test sound',
                      icon: widget.model.tonePlaying ? BmpGlyph.stop : BmpGlyph.play,
                      size: BmpButtonSize.compact,
                      onTap: widget.model.tonePlaying ? actions.onStopTest : actions.onPlayTest,
                    ),
                  if (widget.model.running)
                    BmpButton(
                      key: const Key('restart'),
                      label: 'Restart the hub',
                      icon: BmpGlyph.refresh,
                      tone: BmpButtonTone.danger,
                      size: BmpButtonSize.compact,
                      onTap: actions.onRestart,
                    ),
                ],
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _linkSection() {
    return BmpSection(
      label: 'Link',
      children: [
        BmpCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              BmpToggle(
                key: const Key('low-latency'),
                label: 'Low-latency mode',
                value: _s.lowLatency,
                description: _s.lowLatency
                    ? '40 ms buffer. Least delay, and the first thing to turn off if '
                        'audio breaks up.'
                    : '80 ms buffer, which rides out a normal Wi-Fi hiccup.',
                onChanged: (on) => _write(_s.copyWith(lowLatency: on, bufferMs: on ? 40 : 80)),
              ),
              const SizedBox(height: BmpTokens.gapSm),
              BmpPicker(
                key: const Key('buffer'),
                label: 'Jitter buffer',
                options: BmpPcSettings.bufferOptions,
                index: _s.bufferIndex,
                onChanged: (i) => _write(
                  _s.copyWith(bufferMs: BmpPcSettings.bufferValues[i], lowLatency: i == 0),
                ),
              ),
              const SizedBox(height: BmpTokens.gapSm),
              BmpToggle(
                label: 'Advertise on the network',
                value: _s.announce,
                description: _s.announce
                    ? 'Phones find ${widget.model.hubName} by themselves.'
                    : 'Phones must type this PC address: ${widget.model.address.isEmpty ? 'not found yet' : widget.model.address}.',
                onChanged: (on) => _write(_s.copyWith(announce: on)),
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _phonesSection() {
    return BmpSection(
      label: 'Phones',
      children: [
        BmpCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              BmpToggle(
                key: const Key('require-pairing'),
                label: 'Ask before a phone can stream',
                value: _s.requirePairing,
                description: _s.requirePairing
                    ? 'Every new phone shows a code for you to check. Once allowed, '
                        'it reconnects on its own.'
                    : 'Any phone on this network that knows the fingerprint can play '
                        'without asking. Only turn this off on a network you own.',
                onChanged: (on) => _write(_s.copyWith(requirePairing: on)),
              ),
              if (!_s.requirePairing) ...[
                const SizedBox(height: BmpTokens.gap),
                BmpBanner(
                  key: const Key('open-hub-warning'),
                  title: 'This PC is open',
                  body: 'BMP will play whatever a matching phone sends, with no '
                      'confirmation. Turn the ask back on when you are done testing.',
                  tone: BmpTone.danger,
                  actionLabel: 'Turn it back on',
                  onAction: () => _write(_s.copyWith(requirePairing: true)),
                ),
              ],
              const SizedBox(height: BmpTokens.gapSm),
              BmpPicker(
                key: const Key('max-phones'),
                label: 'Most phones at once',
                options: const ['1', '2', '3', '4'],
                index: (_s.maxPhones - 1).clamp(0, 3),
                descriptions: const [
                  'One stream, the least work for the output.',
                  'Two phones, side by side.',
                  'Three phones.',
                  'Four, which is the most a hub slot holds.',
                ],
                onChanged: (i) => _write(_s.copyWith(maxPhones: i + 1)),
              ),
              const SizedBox(height: BmpTokens.gapSm),
              BmpButton(
                label: 'Phones this PC remembers',
                icon: BmpGlyph.phone,
                expand: true,
                onTap: actions.onOpenDevices,
              ),
            ],
          ),
        ),
      ],
    );
  }

  int get _outputIndex {
    final wanted = widget.model.output;
    if (wanted == null) {
      return 0;
    }
    final at = widget.model.outputs.indexWhere((d) => d.id == wanted.id);
    return at < 0 ? 0 : at;
  }

  /// The name only. The rate and the host are the description, and an endpoint
  /// that cannot be used says so there rather than twice.
  String _option(BmpOutputDevice d) => d.name;
}

/// The numbers a person goes looking for only when something is wrong.
class _Advanced extends StatelessWidget {
  const _Advanced({
    required this.model,
    required this.actions,
    required this.name,
    required this.record,
    required this.port,
  });

  final BmpPcModel model;
  final BmpPcActions actions;
  final TextEditingController name;
  final TextEditingController record;
  final TextEditingController port;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final s = model.settings;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        BmpPcLead(
          title: 'Advanced',
          body: 'None of this needs changing to get sound. It is here so a bad '
              'network can be argued with.',
          mark: BmpGlyph.settings,
          trailing: BmpButton(
            label: 'Back',
            icon: BmpGlyph.back,
            size: BmpButtonSize.compact,
            onTap: actions.onBack,
          ),
        ),
        BmpSection(
          label: 'Hub identity',
          children: [
            BmpCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  BmpTextField(
                    key: const Key('hub-name'),
                    label: 'Name phones see',
                    controller: name,
                    helper: 'Change it and every phone lists the new name at its '
                        'next look.',
                    onChanged: (v) => actions.onSettingsChanged?.call(s.copyWith(hubName: v)),
                  ),
                  const SizedBox(height: BmpTokens.gap),
                  BmpTextField(
                    key: const Key('hub-port'),
                    label: 'Port',
                    controller: port,
                    keyboardType: TextInputType.number,
                    helper: 'Default 48090. A phone must type the same port.',
                    onChanged: (v) {
                      final value = int.tryParse(v);
                      final ok = value != null && value > 0 && value < 65536;
                      actions.onSettingsChanged?.call(s.copyWith(port: ok ? value : s.port));
                    },
                  ),
                  const SizedBox(height: BmpTokens.gapSm),
                  BmpOneLine(label: 'Fingerprint', value: model.fingerprint.isEmpty ? 'not started' : model.fingerprint),
                  BmpOneLine(label: 'Store file', value: 'bmp-peers.json, in the BMP folder'),
                ],
              ),
            ),
          ],
        ),
        BmpSection(
          label: 'Diagnostics',
          children: [
            BmpCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  BmpToggle(
                    key: const Key('record'),
                    label: 'Record the mix to a file',
                    value: s.diagnostic,
                    description: s.diagnostic
                        ? 'Playing to a file instead of the speakers, so a bug report '
                            'can carry what this PC actually mixed.'
                        : 'Off means sound goes to the output as normal.',
                    onChanged: (on) => actions.onSettingsChanged?.call(s.copyWith(diagnostic: on)),
                  ),
                  if (s.diagnostic) ...[
                    const SizedBox(height: BmpTokens.gap),
                    BmpTextField(
                      label: 'Write to',
                      controller: record,
                      hint: r'%USERPROFILE%\Documents\bmp-mix.wav',
                      onChanged: (v) => actions.onSettingsChanged?.call(s.copyWith(recordPath: v)),
                    ),
                  ],
                  // Only with a file behind it. A switch that writes nowhere is the exact
                  // thing this pane was pruned for.
                  if (model.features.debugLog && model.logPath.isNotEmpty) ...[
                    const SizedBox(height: BmpTokens.gapSm),
                    BmpToggle(
                      key: const Key('debug-log'),
                      label: 'Log every pairing attempt',
                      value: s.debugLog,
                      description: 'Writes refusals and key changes to the log, which '
                          'is the only way to see a phone being turned away.',
                      onChanged: (on) => actions.onSettingsChanged?.call(s.copyWith(debugLog: on)),
                    ),
                  ],
                  if (model.logPath.isNotEmpty) ...[
                    const SizedBox(height: BmpTokens.gapSm),
                    BmpOneLine(label: 'Log file', value: model.logPath),
                    if (model.logNote.isNotEmpty)
                      BmpOneLine(label: 'Last copy', value: model.logNote),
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
                          onTap: actions.onCopyLogPath,
                        ),
                        BmpButton(
                          key: const Key('export-log'),
                          label: 'Copy it next to the store file',
                          icon: BmpGlyph.forward,
                          size: BmpButtonSize.compact,
                          onTap: actions.onExportLog,
                        ),
                      ],
                    ),
                  ],
                  const SizedBox(height: BmpTokens.gap),
                  BmpStatGrid(items: {
                    'Packets': '${model.packets}',
                    'Bytes': model.bytesLabel,
                    'Refused': '${model.rejected}',
                    'Bad keys': '${model.authFailures}',
                    'Underruns': '${model.underruns}',
                    'Clipped': '${model.clipped}',
                    'Engine peak': '${(model.enginePeak * 100).round()} %',
                    'Output': model.output?.name ?? 'System default',
                  }),
                ],
              ),
            ),
          ],
        ),
        if (model.features.wipeKeys)
          BmpSection(
            label: 'Starting over',
            children: [
              BmpCard(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text(
                      'Wiping the keys makes every paired phone start again from a '
                      'code. Nothing else is touched, and the hub has to restart.',
                      style: BmpType.body(p).copyWith(color: p.muted),
                    ),
                    const SizedBox(height: BmpTokens.gap),
                    BmpHoldButton(
                      key: const Key('wipe-keys'),
                      label: 'Hold to forget every phone',
                      onConfirm: actions.onWipeKeys,
                    ),
                  ],
                ),
              ),
            ],
          ),
      ],
    );
  }
}
