// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// What is set once, and the numbers for when something sounds wrong.
library;

import 'dart:async';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'art.dart';
import 'controls.dart';
import 'platform.dart';
import 'settings.dart';
import 'theme.dart';

/// Buffer sizes worth offering, with what each one costs.
const bufferPresets = [
  (40, 'Fastest', 'Best for video and games on good Wi-Fi.'),
  (80, 'Balanced', 'Right for most homes.'),
  (250, 'Smoothest', 'Best for music on busy Wi-Fi. Sound arrives a little later.'),
];

class SettingsPage extends StatefulWidget {
  const SettingsPage({
    super.key,
    required this.hub,
    required this.source,
    required this.platform,
    required this.settings,
  });

  final HubController hub;
  final SourceController source;
  final BmpPlatform platform;
  final BmpSettings settings;

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  HubController get hub => widget.hub;
  BmpSettings get settings => widget.settings;

  void _setBuffer(int ms) {
    hub.setBufferMs(ms);
    settings
      ..bufferMs = ms
      ..save();
  }

  void _setDevice(String name) {
    hub.setDevice(name);
    settings
      ..device = name
      ..save();
  }

  void _setQuiet(bool on) {
    setState(() => settings.quiet = on);
    settings.save();
    if (widget.source.started) {
      unawaited(widget.platform.setQuiet(on));
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: Listenable.merge([hub, widget.source]),
        builder: (context, _) {
          final phone = widget.platform.isPhone;
          final trusted = hub.state?.trusted ?? const [];
          return Stage(
            color: const Color(0xFF3A4143),
            leading: GlassButton(
              key: const Key('settings-back'),
              icon: Icons.arrow_back_rounded,
              label: 'Back',
              onTap: () => Navigator.of(context).maybePop(),
            ),
            children: [
              const SizedBox(height: 20),
              Text('Settings', style: Look.display),
              const SizedBox(height: 24),
              _title('If the sound stutters'),
              Panel(
                padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 6),
                child: Column(
                  children: [for (final (ms, name, detail) in bufferPresets)
                    _preset(ms, name, detail)],
                ),
              ),
              if (phone) ...[
                _title('While sending'),
                Panel(
                  child: SwitchRow(
                    key: const Key('quiet-setting'),
                    title: 'Silence this phone',
                    subtitle: 'The other device still plays everything.',
                    value: settings.quiet,
                    onChanged: _setQuiet,
                  ),
                ),
              ] else ...[
                _title('Play through'),
                Panel(
                  padding: const EdgeInsets.fromLTRB(18, 6, 8, 6),
                  child: Row(
                    children: [
                      Expanded(
                        child: DropdownButton<String>(
                          key: const Key('device-dropdown'),
                          isExpanded: true,
                          underline: const SizedBox(),
                          dropdownColor: Look.raised,
                          borderRadius: BorderRadius.circular(Look.radius),
                          style: Look.body,
                          value: hub.preferredDevice,
                          items: _outputs(),
                          onChanged: hub.busy ? null : (name) => _setDevice(name ?? ''),
                        ),
                      ),
                      RoundButton(
                        key: const Key('refresh-devices'),
                        icon: Icons.refresh_rounded,
                        label: 'Look for outputs again',
                        size: 44,
                        onTap: hub.refreshDevices,
                      ),
                    ],
                  ),
                ),
              ],
              if (trusted.isNotEmpty) ...[
                _title('Can play here without asking'),
                for (final t in trusted) _allowed(t),
                const SizedBox(height: 14),
              ],
              if (settings.hubs.isNotEmpty) ...[
                _title('You have played on'),
                for (final h in settings.hubs)
                  DeviceRow(
                    key: Key('used-${h.address}'),
                    name: h.name,
                    detail: h.address,
                    art: Art.device(!phone),
                    trailing: _forget(
                        h.name, () => setState(() => settings.forget(h))),
                  ),
                const SizedBox(height: 14),
              ],
              _title('Connection details'),
              Panel(
                child: Column(
                  key: const Key('stats'),
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (final (name, value) in _details())
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 4),
                        child: Row(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            SizedBox(width: 112, child: Text(name, style: Look.small)),
                            Expanded(
                              child: Text(value,
                                  style: Look.small.copyWith(color: Look.ink)),
                            ),
                          ],
                        ),
                      ),
                  ],
                ),
              ),
            ],
          );
        },
      );

  Widget _title(String text) => Padding(
        padding: const EdgeInsets.only(left: 2, bottom: 10, top: 10),
        child: Text(text, style: Look.heading),
      );

  Widget _preset(int ms, String name, String detail) {
    final chosen = hub.bufferMs == ms;
    return Pressable(
      key: Key('buffer-$ms'),
      give: 0.02,
      selected: chosen,
      onTap: hub.busy || chosen ? null : () => _setBuffer(ms),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 10),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(name,
                      style:
                          Look.heading.copyWith(color: chosen ? Look.accent : Look.ink)),
                  Text(detail, style: Look.small),
                ],
              ),
            ),
            if (chosen) const Icon(Icons.check_rounded, color: Look.accent),
          ],
        ),
      ),
    );
  }

  Widget _forget(String name, VoidCallback onTap) => RoundButton(
        key: Key('forget-$name'),
        icon: Icons.close_rounded,
        label: 'Forget $name',
        size: 44,
        onTap: onTap,
      );

  /// The bridge names a trusted device as `Pixel 8 (0011223344556677)`.
  Widget _allowed(String label) {
    final parts = RegExp(r'^(.*) \((\w+)\)$').firstMatch(label);
    final name = parts?[1] ?? label;
    return DeviceRow(
      key: Key('trusted-$label'),
      name: name,
      detail: 'Allowed',
      art: Art.phone,
      trailing: parts == null
          ? const SizedBox()
          : _forget(name, () => hub.forget(parts[2]!)),
    );
  }

  /// The dropdown must contain an item for whatever it shows, including an output
  /// remembered from last time that is switched off right now.
  List<DropdownMenuItem<String>> _outputs() {
    DropdownMenuItem<String> item(String value, String text) => DropdownMenuItem(
        value: value,
        child: Text(text, maxLines: 1, overflow: TextOverflow.ellipsis));
    final wanted = hub.preferredDevice;
    return [
      item('', 'Whatever Windows uses'),
      for (final d in hub.devices) item(d.name, deviceLabel(d)),
      if (wanted.isNotEmpty && !hub.devices.any((d) => d.name == wanted))
        item(wanted, '$wanted (not connected)'),
    ];
  }

  List<(String, String)> _details() {
    final s = widget.source.state;
    final h = hub.state;
    if (s != null && s.running) {
      return [
        ('Sending to', s.hub),
        ('Sent', '${s.packetCount} packets, ${formatBytes(s.byteCount)}, ${s.codec}'),
        ('Distance', s.rttMs < 0 ? 'measuring' : '${s.rttMs.toStringAsFixed(0)} ms'),
        ('Waiting', bufferingLabel(widget.source.buffering)),
        ('Dropped', '${s.dropCount * 10} ms'),
        ('Encoding', '${s.encodeMicros} µs per block'),
        ('Reconnects', '${s.reconnects}'),
      ];
    }
    if (h != null && h.running) {
      final e = h.engine;
      int sum(int Function(PeerDto) of) => h.peers.fold(0, (n, p) => n + of(p));
      return [
        ('Received', '${h.packetCount} packets, ${formatBytes(h.byteCount)}'),
        ('Repaired', '${sum((p) => p.recoveredCount)}'),
        ('Lost', '${sum((p) => p.lostCount)}'),
        ('Rejected', '${h.authFailureCount}'),
        ('Output', '${e.device}, ${e.sampleRate} Hz, '
            '${e.outputMs.toStringAsFixed(0)} ms'),
        ('Dropouts', '${e.underrunCount}'),
        ('Clipped', '${e.clippedBlockCount}'),
        for (final p in h.peers)
          if (p.accepted)
            (p.name, '${p.bufferDepthMs} ms buffered, '
                '${formatStreamingBitrate(p.byteCount, p.frameCount)} ${p.codec}'),
        ('This device', h.fingerprint),
        if (h.recording)
          ('Recording', '${h.recordPath} (${formatMs(h.recordedDurationMs)})'),
      ];
    }
    return [('Status', 'Not connected')];
  }
}
