// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The receiving side: this device plays what others send.
///
/// Every value comes from one [HubStateDto] snapshot and every control is a single
/// call into the bridge, so the screen shows what the engine is doing rather than
/// what the UI last assumed.
library;

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'controls.dart';
import 'effects.dart';
import 'theme.dart';

/// Buffer sizes worth offering, with what each one costs.
const bufferPresets = [
  (40, 'Instant', Icons.bolt_rounded, 'For video and games on good Wi-Fi.'),
  (80, 'Balanced', Icons.balance_rounded, 'For most homes.'),
  (250, 'Rock solid', Icons.shield_rounded, 'For music on crowded Wi-Fi.'),
];

class HubPage extends StatelessWidget {
  const HubPage({
    super.key,
    required this.hub,
    this.localIp = '',
    this.isPhone = false,
    this.onStart,
    this.onChanged,
  });

  final HubController hub;
  final String localIp;
  final bool isPhone;

  /// Starting goes through the shell, which stops sending first.
  final Future<void> Function()? onStart;

  /// A setting on the controller changed and should be remembered.
  final VoidCallback? onChanged;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: hub,
      builder: (context, _) {
        final state = hub.state;
        final running = hub.running;
        final controls = [
          _HubCard(page: this, state: state),
          _SettingsCard(page: this, state: state),
        ];
        final devices = [
          for (final p in hub.pending)
            _PendingCard(key: ValueKey('ask-${p.deviceId}'), hub: hub, peer: p),
          for (final p in hub.peers)
            if (p.accepted)
              _PeerCard(key: ValueKey('row-${p.deviceId}'), hub: hub, peer: p)
            else if (!hub.pending.any((q) => q.deviceId == p.deviceId))
              _WaitingCard(peer: p),
          if (hub.peers.isEmpty && hub.pending.isEmpty && running)
            const _HowTo(key: Key('empty')),
          if (running) _StatsCard(state: state!),
        ];
        return LayoutBuilder(builder: (context, box) {
          if (box.maxWidth < 900) {
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              // A waiting pairing belongs above everything else.
              children: hub.pending.isEmpty
                  ? [...controls, ...devices]
                  : [...devices, ...controls],
            );
          }
          return Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: controls,
                ),
              ),
              const SizedBox(width: 18),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: devices,
                ),
              ),
            ],
          );
        });
      },
    );
  }
}

class _HubCard extends StatelessWidget {
  const _HubCard({required this.page, required this.state});

  final HubPage page;
  final HubStateDto? state;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    final hub = page.hub;
    final running = hub.running;
    final here = page.isPhone ? 'this phone' : 'this PC';
    return SkCard(
      tone: running ? SkCardTone.tinted : SkCardTone.plain,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(running ? 'Ready to play' : 'Play here', style: sk.title),
          const SizedBox(height: 4),
          Text(hub.hint, key: const Key('hint'), style: sk.body),
          const SizedBox(height: 16),
          if (running) ...[
            Text('Pick $here on the other device, or type:', style: sk.small),
            const SizedBox(height: 6),
            page.localIp.isEmpty
                ? Text('Not on a network yet. Connect to Wi-Fi.',
                    key: const Key('listen-address'), style: sk.heading)
                : CopyPill('${page.localIp}:${state!.port}',
                    key: const Key('listen-address')),
            const SizedBox(height: 16),
          ],
          Builder(
            builder: (context) => SkButton(
              key: const Key('start-stop'),
              label: running ? 'Stop' : 'Start listening',
              icon: running ? Icons.stop_rounded : Icons.speaker_rounded,
              kind: running ? SkButtonKind.plain : SkButtonKind.primary,
              big: true,
              busy: hub.busy,
              onTap: () async {
                final fx = FxLayer.of(context);
                final at = context.anchor();
                if (running) {
                  fx.puff(at);
                  await hub.stop();
                } else {
                  await (page.onStart ?? hub.start)();
                  if (hub.running) fx.pop(at);
                }
              },
            ),
          ),
          if (running && !state!.hasBackend) ...[
            const SizedBox(height: 12),
            Text('No usable audio endpoint. Connect headphones and look again.',
                style: sk.body.copyWith(color: sk.accent)),
          ],
          if (running && state!.outdated > BigInt.zero) ...[
            const SizedBox(height: 12),
            Text('A device with an older BMP tried to connect. Update it to use it.',
                style: sk.body.copyWith(color: sk.accent)),
          ],
        ],
      ),
    );
  }
}

class _SettingsCard extends StatelessWidget {
  const _SettingsCard({required this.page, required this.state});

  final HubPage page;
  final HubStateDto? state;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    final hub = page.hub;
    final preset = bufferPresets.firstWhere((p) => p.$1 == hub.bufferMs,
        orElse: () => bufferPresets[1]);
    return SkCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('Delay', style: sk.heading),
          const SizedBox(height: 8),
          SkSegmented<int>(
            keyPrefix: 'buffer',
            options: [for (final p in bufferPresets) (p.$1, p.$2, p.$3)],
            value: preset.$1,
            onChanged: hub.busy
                ? null
                : (ms) {
                    hub.setBufferMs(ms);
                    page.onChanged?.call();
                  },
          ),
          const SizedBox(height: 8),
          Text(
            '${preset.$4} About ${preset.$1} ms, more when the Wi-Fi needs it.',
            style: sk.small,
          ),
          if (!page.isPhone) ...[
            const SizedBox(height: 18),
            Text('Play through', style: sk.heading),
            const SizedBox(height: 8),
            Row(
              children: [
                Expanded(
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 14),
                    decoration: BoxDecoration(
                      color: sk.page,
                      borderRadius: BorderRadius.circular(Sk.radius),
                      border: Border.all(color: sk.line, width: Sk.border),
                    ),
                    child: DropdownButton<String>(
                      key: const Key('device-dropdown'),
                      isExpanded: true,
                      underline: const SizedBox(),
                      dropdownColor: sk.fill,
                      style: Theme.of(context).textTheme.bodyMedium!.merge(sk.body),
                      value: hub.preferredDevice,
                      items: _items(hub),
                      onChanged: hub.busy
                          ? null
                          : (name) {
                              hub.setDevice(name ?? '');
                              page.onChanged?.call();
                            },
                    ),
                  ),
                ),
                const SizedBox(width: 10),
                SkIconButton(
                  key: const Key('refresh-devices'),
                  icon: Icons.refresh_rounded,
                  label: 'Look for outputs again',
                  onTap: hub.refreshDevices,
                ),
              ],
            ),
          ],
        ],
      ),
    );
  }

  /// The dropdown must contain an item for whatever it shows, including an output
  /// remembered from last time that is switched off right now.
  List<DropdownMenuItem<String>> _items(HubController hub) {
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
}

/// A pairing waiting for a human, with the code to compare.
class _PendingCard extends StatelessWidget {
  const _PendingCard({super.key, required this.hub, required this.peer});

  final HubController hub;
  final PendingDto peer;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return SkCard(
      key: Key('pending-${peer.deviceId}'),
      tone: SkCardTone.alert,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('${peer.name} wants to play here', style: sk.title),
          const SizedBox(height: 4),
          Text('Allow it only if its screen shows this code:', style: sk.body),
          const SizedBox(height: 14),
          SasDigits(peer.sas, key: Key('sas-${peer.deviceId}')),
          const SizedBox(height: 16),
          Row(
            children: [
              Builder(
                builder: (context) => SkButton(
                  key: Key('allow-${peer.deviceId}'),
                  label: 'Allow',
                  icon: Icons.check_rounded,
                  kind: SkButtonKind.primary,
                  onTap: () {
                    FxLayer.of(context).snap(context.anchor());
                    hub.approve(peer.deviceId);
                  },
                ),
              ),
              const SizedBox(width: 12),
              Builder(
                builder: (context) => SkButton(
                  key: Key('deny-${peer.deviceId}'),
                  label: 'Deny',
                  icon: Icons.close_rounded,
                  onTap: () {
                    FxLayer.of(context).puff(context.anchor());
                    hub.deny(peer.deviceId);
                  },
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _WaitingCard extends StatelessWidget {
  const _WaitingCard({required this.peer});

  final PeerDto peer;

  @override
  Widget build(BuildContext context) => SkCard(
        child: Row(
          children: [
            Expanded(child: Text(peer.name, style: Sk.of(context).heading)),
            SkChip(peerStatus(peer)),
          ],
        ),
      );
}

/// One device: what it is doing, and everything that can be done about it.
class _PeerCard extends StatelessWidget {
  const _PeerCard({super.key, required this.hub, required this.peer});

  final HubController hub;
  final PeerDto peer;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    final id = peer.deviceId;
    final sounding = peer.streaming && !peer.held && !peer.muted && !peer.paused;
    return SkCard(
      tone: sounding ? SkCardTone.tinted : SkCardTone.plain,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Icon(
                peer.platform == 'windows'
                    ? Icons.computer_rounded
                    : Icons.phone_android_rounded,
                color: sk.line,
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Text(peer.name,
                    key: Key('peer-$id'),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: sk.heading.copyWith(fontSize: 18)),
              ),
              SkChip(peerStatus(peer), lit: sounding),
              PopupMenuButton<String>(
                key: Key('menu-$id'),
                tooltip: 'More',
                icon: Icon(Icons.more_vert_rounded, color: sk.ink),
                onSelected: (v) => switch (v) {
                  'kick' => hub.kick(id),
                  _ => hub.forget(id),
                },
                itemBuilder: (context) => const [
                  PopupMenuItem(value: 'kick', child: Text('Disconnect')),
                  PopupMenuItem(value: 'forget', child: Text('Forget this device')),
                ],
              ),
            ],
          ),
          const SizedBox(height: 10),
          SkMeter(level: sounding ? peer.level : 0),
          const SizedBox(height: 12),
          Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              SkIconButton(
                key: Key('previous-$id'),
                icon: Icons.skip_previous_rounded,
                label: 'Previous track on ${peer.name}',
                onTap: () => hub.skip(id, forward: false),
              ),
              const SizedBox(width: 14),
              Builder(
                builder: (context) => SkIconButton(
                  key: Key('hold-$id'),
                  icon: peer.held ? Icons.play_arrow_rounded : Icons.pause_rounded,
                  label: peer.held ? 'Resume ${peer.name}' : 'Pause ${peer.name}',
                  primary: true,
                  size: 64,
                  onTap: () {
                    final fx = FxLayer.of(context);
                    peer.held
                        ? fx.shards(context.anchor(), count: 5)
                        : fx.puff(context.anchor());
                    hub.setHeld(id, !peer.held);
                  },
                ),
              ),
              const SizedBox(width: 14),
              SkIconButton(
                key: Key('next-$id'),
                icon: Icons.skip_next_rounded,
                label: 'Next track on ${peer.name}',
                onTap: () => hub.skip(id, forward: true),
              ),
            ],
          ),
          const SizedBox(height: 10),
          Row(
            children: [
              SkIconButton(
                key: Key('mute-$id'),
                icon: peer.muted
                    ? Icons.volume_off_rounded
                    : Icons.volume_up_rounded,
                label: peer.muted ? 'Unmute ${peer.name}' : 'Mute ${peer.name}',
                active: peer.muted,
                size: 40,
                onTap: () => hub.setMuted(id, !peer.muted),
              ),
              Expanded(
                child: SkSlider(
                  key: Key('gain-$id'),
                  value: clampGain(peer.gain),
                  max: 2,
                  label: '${(peer.gain * 100).round()}%',
                  onChanged: (v) => hub.setGain(id, v),
                ),
              ),
              SizedBox(
                width: 46,
                child: Text('${(peer.gain * 100).round()}%',
                    textAlign: TextAlign.end, style: sk.small),
              ),
            ],
          ),
          const SizedBox(height: 6),
          Text(
            '${linkQuality(peer)} · ${peer.bufferDepthMs} ms buffered · '
            '${formatStreamingBitrate(peer.byteCount, peer.frameCount)} ${peer.codec}',
            style: sk.small,
          ),
        ],
      ),
    );
  }
}

class _HowTo extends StatelessWidget {
  const _HowTo({super.key});

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return SkCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('Nobody here yet', style: sk.heading),
          const SizedBox(height: 6),
          Text(
            'Open BMP on another device on the same Wi-Fi, choose Send, and pick '
            'this one.',
            style: sk.body,
          ),
        ],
      ),
    );
  }
}

/// Numbers for when something sounds wrong.
class _StatsCard extends StatelessWidget {
  const _StatsCard({required this.state});

  final HubStateDto state;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    final e = state.engine;
    final lost = state.peers.fold(0, (n, p) => n + p.lostCount);
    final repaired = state.peers.fold(0, (n, p) => n + p.recoveredCount);
    final lines = [
      '${state.packetCount} packets · ${formatBytes(state.byteCount)}',
      '$repaired repaired · $lost lost · ${state.authFailureCount} rejected',
      '${e.device} · ${e.sampleRate} Hz · ${e.outputMs.toStringAsFixed(0)} ms output',
      '${e.underrunCount} dropouts · ${e.clippedBlockCount} clipped · '
          '${e.sourceCount} mixed source(s)',
      'This hub is ${state.fingerprint}',
      if (state.recording)
        'Recording to ${state.recordPath} (${formatMs(state.recordedDurationMs)})',
      if (state.trusted.isNotEmpty) 'Paired before: ${state.trusted.join(', ')}',
    ];
    return SkCard(
      child: Column(
        key: const Key('stats'),
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('Under the hood', style: sk.heading),
          const SizedBox(height: 6),
          for (final l in lines) Text(l, style: sk.small),
        ],
      ),
    );
  }
}
