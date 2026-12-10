// Flutter >=3.47 deprecates `package:flutter/material.dart` in favour of the
// extracted `material_ui` package. BMP imports the in-SDK library so the same UI
// source builds on both sides of that split; the shim still exports all of it.
// ignore_for_file: deprecated_member_use

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

/// The whole desktop screen: one hub, its output endpoint, its phones.
///
/// Every value on it comes from a single [`HubStateDto`] snapshot, and every
/// control is a one-line call into the bridge, so what is on screen is always
/// what the engine is doing rather than what the UI last assumed.
class HubPage extends StatelessWidget {
  const HubPage({
    super.key,
    required this.hub,
    this.startupError,
    this.localIp = '',
  });

  final HubController hub;
  final String? startupError;
  final String localIp;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: hub,
      builder: (context, _) {
        final state = hub.state;
        return Scaffold(
          appBar: AppBar(
            title: const Text('BMP hub'),
            actions: [
              if (state != null && state.running)
                Padding(
                  padding: const EdgeInsets.only(right: 16.0),
                  child: Center(
                    child: Text(
                      state.fingerprint,
                      style: Theme.of(context).textTheme.labelLarge,
                    ),
                  ),
                ),
            ],
          ),
          body: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 760),
              child: ListView(
                padding: const EdgeInsets.all(16),
                children: [
                  if (startupError != null)
                    _Banner(
                      key: const Key('startup-error'),
                      tone: BannerTone.error,
                      text: 'native bridge: $startupError',
                    ),
                  _ControlsCard(hub: hub, state: state, localIp: localIp),
                  const SizedBox(height: 12),
                  for (final p in hub.pending) _PendingCard(hub: hub, peer: p),
                  for (final peer in hub.peers)
                    _PeerCard(hub: hub, peer: peer, state: state),
                  if (hub.peers.isEmpty && hub.pending.isEmpty && state != null)
                    Card(
                      child: Padding(
                        padding: const EdgeInsets.all(20),
                        child: Text(
                          state.running
                              ? 'No phones connected yet. On the phone, pick '
                                  '"${state.name}" — or type this PC\'s address.'
                              : 'Nothing is listening. Start the hub above.',
                          key: const Key('empty'),
                        ),
                      ),
                    ),
                  const SizedBox(height: 12),
                  _StatsCard(state: state),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

/// Start / stop, output endpoint, and the one instruction that matters now.
class _ControlsCard extends StatelessWidget {
  const _ControlsCard({
    required this.hub,
    required this.state,
    required this.localIp,
  });

  final HubController hub;
  final HubStateDto? state;
  final String localIp;

  @override
  Widget build(BuildContext context) {
    final running = hub.running;
    final devices = hub.devices;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    running
                        ? 'Listening on ${localIp.isEmpty ? state!.addr : '$localIp:${state!.port}'}'
                        : 'Not running',
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                ),
                if (hub.busy)
                  const SizedBox(
                    width: 18,
                    height: 18,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  )
                else
                  FilledButton.icon(
                    key: const Key('start-stop'),
                    onPressed: () => running ? hub.stop() : hub.start(),
                    icon: Icon(running ? Icons.stop : Icons.play_arrow),
                    label: Text(running ? 'Stop' : 'Start'),
                  ),
              ],
            ),
            const SizedBox(height: 8),
            if (running) _AddressBanner(localIp: localIp, port: state!.port),
            Text(hub.hint, key: const Key('hint')),
            const SizedBox(height: 12),
            Row(
              children: [
                Expanded(
                  child: DropdownButton<String>(
                    key: const Key('device-dropdown'),
                    isExpanded: true,
                    value: hub.preferredDevice,
                    hint: const Text('System default output'),
                    items: _items(devices),
                    onChanged: (name) {
                      hub.preferredDevice = name ?? '';
                      // Windows owns the Bluetooth pairing; BMP can only choose
                      // the endpoint it renders to, and changing that means
                      // reopening the stream.
                      if (running) {
                        ScaffoldMessenger.of(context).showSnackBar(SnackBar(
                          content: Text(
                            'Restart the hub to play through '
                            '${name == null || name.isEmpty ? 'the system default' : name}.',
                          ),
                        ));
                      } else {
                        hub.start();
                      }
                    },
                  ),
                ),
                const SizedBox(width: 8),
                IconButton(
                  key: const Key('refresh-devices'),
                  tooltip: 'Re-scan output devices',
                  onPressed: hub.refreshDevices,
                  icon: const Icon(Icons.refresh),
                ),
              ],
            ),
            SwitchListTile(
              key: const Key('low-latency'),
              contentPadding: EdgeInsets.zero,
              value: hub.lowLatency,
              title: const Text('Low-latency mode'),
              subtitle: Text(
                hub.lowLatency
                    ? 'Tight buffers: lowest delay, but may stutter on a lossy Wi-Fi link.'
                    : 'Balanced 80 ms buffer. Turn on to shave delay on a clean link.',
              ),
              onChanged: hub.busy ? null : hub.setLowLatency,
            ),
            if (state != null && !state!.hasBackend && running)
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Text(
                  'No usable audio endpoint. Connect headphones and re-scan.',
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ),
          ],
        ),
      ),
    );
  }

  /// The dropdown must contain an item for whatever it shows, including an
  /// endpoint remembered from a previous run whose device is switched off right
  /// now — otherwise Flutter asserts on a value with no matching item.
  List<DropdownMenuItem<String>> _items(List<DeviceDto> devices) {
    final wanted = hub.preferredDevice;
    return [
      const DropdownMenuItem<String>(
        value: '',
        child: Text('System default output'),
      ),
      for (final d in devices)
        DropdownMenuItem<String>(value: d.name, child: Text(deviceLabel(d))),
      if (wanted.isNotEmpty && !devices.any((d) => d.name == wanted))
        DropdownMenuItem<String>(
            value: wanted, child: Text('$wanted (not present now)')),
    ];
  }
}

/// A pairing waiting for a human, with the code to read out loud.
class _PendingCard extends StatelessWidget {
  const _PendingCard({required this.hub, required this.peer});

  final HubController hub;
  final PendingDto peer;

  @override
  Widget build(BuildContext context) {
    return Card(
      color: Theme.of(context).colorScheme.secondaryContainer,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              '${peer.name} wants to stream',
              key: Key('pending-${peer.deviceId}'),
              style: Theme.of(context).textTheme.titleMedium,
            ),
            const SizedBox(height: 4),
            Text('Confirm this code matches the phone:',
                style: Theme.of(context).textTheme.titleMedium),
            const SizedBox(height: 2),
            SelectableText(
              peer.sas,
              key: Key('sas-${peer.deviceId}'),
              style: Theme.of(context).textTheme.displaySmall?.copyWith(
                    fontFamily: 'monospace',
                    letterSpacing: 8,
                    fontWeight: FontWeight.bold,
                    color: Theme.of(context).colorScheme.primary,
                  ),
            ),
            if (peer.platform.isNotEmpty)
              Text('platform: ${peer.platform}'),
            const SizedBox(height: 8),
            Row(
              children: [
                FilledButton(
                  key: Key('allow-${peer.deviceId}'),
                  onPressed: () => hub.approve(peer.deviceId),
                  child: const Text('Allow'),
                ),
                const SizedBox(width: 8),
                OutlinedButton(
                  key: Key('deny-${peer.deviceId}'),
                  onPressed: () => hub.deny(peer.deviceId),
                  child: const Text('Deny'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// One phone: what it is doing, and the two controls acceptance criterion 6
/// requires (independent level, independent mute).
class _PeerCard extends StatelessWidget {
  const _PeerCard({required this.hub, required this.peer, required this.state});

  final HubController hub;
  final PeerDto peer;
  final HubStateDto? state;

  @override
  Widget build(BuildContext context) {
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(_icon(peer),
                    color: peer.streaming
                        ? Theme.of(context).colorScheme.primary
                        : null),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    peer.name,
                    key: Key('peer-${peer.deviceId}'),
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                ),
                Chip(
                  label: Text(peerStatus(peer)),
                  visualDensity: VisualDensity.compact,
                ),
              ],
            ),
            const SizedBox(height: 4),
            Text(
              '${peer.codec} · ${formatStreamingBitrate(peer.byteCount, peer.frameCount)} · '
              '${peer.meanLatencyMs.toStringAsFixed(0)} ms · '
              '${peer.bufferDepthMs} ms buffered · '
              'last packet ${formatMs(peer.lastSeenMs)} ago',
              style: Theme.of(context).textTheme.bodySmall,
            ),
            if (peer.accepted) ...[
              Row(
                children: [
                  const SizedBox(width: 96, child: Text('Level')),
                  Expanded(
                    child: Slider(
                      key: Key('gain-${peer.deviceId}'),
                      value: clampGain(peer.gain),
                      max: 2.0,
                      divisions: 20,
                      label: '${(peer.gain * 100).round()}%',
                      onChanged: (v) => hub.setGain(peer.deviceId, v),
                    ),
                  ),
                ],
              ),
              Row(
                children: [
                  const SizedBox(width: 96, child: Text('Mute')),
                  Switch(
                    key: Key('mute-${peer.deviceId}'),
                    value: peer.muted,
                    onChanged: (v) => hub.setMuted(peer.deviceId, v),
                  ),
                  const Spacer(),
                  PopupMenuButton<String>(
                    key: Key('menu-${peer.deviceId}'),
                    tooltip: 'Session',
                    onSelected: (v) => switch (v) {
                      'kick' => hub.kick(peer.deviceId),
                      'forget' => hub.forget(peer.deviceId),
                      _ => null,
                    },
                    itemBuilder: (context) => const [
                      PopupMenuItem(value: 'kick', child: Text('Disconnect')),
                      PopupMenuItem(
                          value: 'forget', child: Text('Forget this device')),
                    ],
                  ),
                ],
              ),
            ] else
              Text(
                'Waiting for you to allow this pairing.',
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
          ],
        ),
      ),
    );
  }

  IconData _icon(PeerDto p) => switch (p.platform) {
        'android' => Icons.phone_android,
        'ios' => Icons.phone_iphone,
        _ => Icons.devices_other,
      };
}

/// Numbers for the diagnostics screen — and for the honest test that local
/// Windows audio is unaffected: BMP only ever reports on its own stream.
class _StatsCard extends StatelessWidget {
  const _StatsCard({required this.state});

  final HubStateDto? state;

  @override
  Widget build(BuildContext context) {
    final e = state?.engine;
    final style = Theme.of(context).textTheme.bodySmall;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          key: const Key('stats'),
          children: [
            Text('This session', style: Theme.of(context).textTheme.titleSmall),
            const SizedBox(height: 6),
            Text(
              state == null
                  ? 'No snapshot yet.'
                  : '${state!.packetCount} packets · ${formatBytes(state!.byteCount)}'
                      ' · ${state!.authFailureCount} rejected packets · ${state!.rejectedCount} refusals',
              style: style,
            ),
            Text(
              e == null
                  ? ''
                  : 'endpoint ${e.device} · ${e.sampleRate} Hz · ${e.channels} ch'
                      ' · ${e.uptimeSeconds.toStringAsFixed(0)} s rendered'
                      ' · peak ${e.peak.toStringAsFixed(2)}',
              style: style,
            ),
            // `underruns` is the audible dropout counter. Anything above zero
            // while Wi-Fi is healthy is a bug worth a bug report.
            Text(
              e == null
                  ? ''
                  : '${e.underrunCount} dropouts · ${e.clippedBlockCount} clipped'
                      ' · ${e.sourceCount} mixed source(s)',
              style: style,
            ),
            if (state != null && state!.recording)
              Text(
                'Diagnostic recording: ${state!.recordPath} '
                '(${formatMs(state!.recordedDurationMs)})',
                style: style,
              ),
            if (state != null && state!.trusted.isNotEmpty) ...[
              const SizedBox(height: 8),
              Text('Paired before', style: Theme.of(context).textTheme.titleSmall),
              for (final t in state!.trusted) Text(t, style: style),
            ],
          ],
        ),
      ),
    );
  }
}

/// The address to type into the phone's "PC address" field, large and selectable
/// so it can be read across the room or copied. Shown only while the hub listens.
/// The hub binds 0.0.0.0, so this carries the machine's LAN IPv4 rather than the
/// socket's own (unusable) address.
class _AddressBanner extends StatelessWidget {
  const _AddressBanner({required this.localIp, required this.port});

  final String localIp;
  final int port;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final addr = localIp.isEmpty ? "enter this PC's address" : '$localIp:$port';
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 6),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('On the phone, connect to:', style: theme.textTheme.labelMedium),
          const SizedBox(height: 2),
          SelectableText(
            addr,
            key: const Key('listen-address'),
            style: theme.textTheme.headlineSmall?.copyWith(
              fontFamily: 'monospace',
              color: theme.colorScheme.primary,
            ),
          ),
        ],
      ),
    );
  }
}

enum BannerTone { error, info }

class _Banner extends StatelessWidget {
  const _Banner({super.key, required this.tone, required this.text});

  final BannerTone tone;
  final String text;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Material(
        color: tone == BannerTone.error
            ? scheme.errorContainer
            : scheme.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(12),
        child: Padding(
          padding: const EdgeInsets.all(12),
          child: Text(text),
        ),
      ),
    );
  }
}
