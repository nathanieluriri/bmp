// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// What is set once, and the numbers for when something sounds wrong.
library;

import 'dart:async';
import 'dart:math' as math;

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'art.dart';
import 'controls.dart';
import 'effects.dart';
import 'motion.dart';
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
  bool _details = false;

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
            leading: RoundButton(
              key: const Key('settings-back'),
              icon: Art.back,
              label: 'Back',
              color: Look.card,
              fx: (fx, box) => fx.back(box),
              onTap: () => Navigator.of(context).maybePop(),
            ),
            children: [
              const SizedBox(height: 12),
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
              _title('While this ${phone ? 'phone' : 'PC'} plays elsewhere'),
              Panel(
                child: SwitchRow(
                  key: const Key('quiet-setting'),
                  title: phone ? 'Mute this phone' : 'Mute this PC',
                  subtitle: 'Only the other device makes sound.',
                  value: settings.quiet,
                  onChanged: _setQuiet,
                ),
              ),
              if (!phone) ...[
                _title('Speakers or headphones'),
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
                          onChanged: hub.busy
                              ? null
                              : (name) {
                                  FxLayer.of(context).snap(MediaQuery.sizeOf(context)
                                      .center(Offset.zero));
                                  _setDevice(name ?? '');
                                },
                        ),
                      ),
                      RoundButton(
                        key: const Key('refresh-devices'),
                        icon: Art.refresh,
                        label: 'Look for outputs again',
                        size: 44,
                        fx: (fx, box) => fx.looked(box),
                        onTap: hub.refreshDevices,
                      ),
                    ],
                  ),
                ),
              ],
              if (trusted.isNotEmpty) ...[
                _title('Can play here without asking again'),
                Panel(
                  padding: const EdgeInsets.fromLTRB(14, 4, 8, 4),
                  child: Column(children: [for (final t in trusted) _allowed(t)]),
                ),
              ],
              if (settings.hubs.isNotEmpty) ...[
                _title('Played on before'),
                Panel(
                  padding: const EdgeInsets.fromLTRB(14, 4, 8, 4),
                  child: Column(children: [
                for (final h in settings.hubs)
                  DeviceRow(
                    key: Key('used-${h.address}'),
                    name: h.name,
                    detail: 'Will not need the numbers again',
                    isPhone: !phone,
                    trailing: _forget(
                        h.name, () => setState(() => settings.forget(h))),
                  ),
                ])),
              ],
              const SizedBox(height: 10),
              Pressable(
                key: const Key('details'),
                give: 0.05,
                semanticLabel: _details ? 'Hide the numbers' : 'Show the numbers',
                fx: (fx, box) => fx
                  ..puff(box.bottomLeft + const Offset(20, 0), size: 8)
                  ..tap(Rect.fromCenter(
                      center: box.centerRight - const Offset(14, 0),
                      width: 30,
                      height: 30)),
                onTap: () => setState(() => _details = !_details),
                child: Padding(
                  padding: const EdgeInsets.symmetric(vertical: 12),
                  child: Row(
                    children: [
                      Expanded(child: Text('Numbers for experts', style: Look.heading)),
                      SpringValue(
                        target: _details ? 0.5 : 0,
                        stiffness: 420,
                        damping: 16,
                        builder: (context, turns, child) =>
                            Transform.rotate(angle: turns * 2 * math.pi, child: child),
                        child: const ArtImage(Art.expand, size: 28),
                      ),
                    ],
                  ),
                ),
              ),
              if (_details) Arrive(
                from: const Offset(0, -20),
                fx: (fx, box) => fx.landed(box),
                child: Panel(
                child: Column(
                  key: const Key('stats'),
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (final (name, value) in _numbers())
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
              )),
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
      give: 0.05,
      fx: (fx, box) => fx.chosen(box),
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
            SpringValue(
              target: chosen ? 1 : 0,
              stiffness: 480,
              damping: 14,
              builder: (context, x, child) => Transform.scale(
                  scale: x.clamp(0, 1.4), child: child),
              child: const ArtImage(Art.check, size: 36),
            ),
          ],
        ),
      ),
    );
  }

  Widget _forget(String name, VoidCallback onTap) => RoundButton(
        key: Key('forget-$name'),
        icon: Art.close,
        label: 'Forget $name',
        size: 44,
        fx: (fx, box) => fx.gone(box),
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
      isPhone: true,
      plays: true,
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

  List<(String, String)> _numbers() {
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
