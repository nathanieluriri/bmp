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

import 'art.dart';
import 'controls.dart';
import 'effects.dart';
import 'glass.dart';
import 'theme.dart';

class HubPage extends StatelessWidget {
  const HubPage({
    super.key,
    required this.hub,
    this.localIp = '',
    this.isPhone = false,
    this.onStart,
    this.onBack,
    this.onSettings,
  });

  final HubController hub;
  final String localIp;
  final bool isPhone;

  /// Starting goes through the shell, which stops sending first.
  final Future<void> Function()? onStart;
  final VoidCallback? onBack;
  final VoidCallback? onSettings;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: hub,
        builder: (context, _) => Stack(
          children: [
            Positioned.fill(
              child: ExcludeFocus(
                excluding: hub.pending.isNotEmpty,
                child: hub.running ? _running() : _stopped(),
              ),
            ),
            if (hub.pending.isNotEmpty)
              Positioned.fill(
                child: _Ask(
                  key: ValueKey(hub.pending.first.deviceId),
                  hub: hub,
                  peer: hub.pending.first,
                ),
              ),
          ],
        ),
      );

  String get _here => isPhone ? 'this phone' : 'this PC';

  Widget _settingsButton() => GlassButton(
        key: const Key('settings'),
        icon: Icons.settings_rounded,
        label: 'Settings',
        onTap: onSettings,
      );

  Widget _stopped() => Stage(
        color: Look.ember,
        align: MainAxisAlignment.center,
        leading: onBack == null
            ? null
            : GlassButton(
                key: const Key('back'),
                icon: Icons.arrow_back_rounded,
                label: 'Back',
                onTap: onBack,
              ),
        actions: [_settingsButton()],
        children: [
          Center(
            child: Floating(
                moving: hub.busy, child: ArtImage(Art.device(isPhone), size: 280)),
          ),
          Text('Play on $_here', textAlign: TextAlign.center, style: Look.display),
          const SizedBox(height: 10),
          if (hub.error case final error?)
            Note(error, key: const Key('hub-error'))
          else
            Text('Other devices on your Wi-Fi can then send their sound here.',
                textAlign: TextAlign.center,
                style: Look.body.copyWith(color: Look.dim)),
          const SizedBox(height: 24),
          Center(
            child: PillButton(
              key: const Key('start-stop'),
              label: 'Start',
              primary: true,
              busy: hub.busy,
              onTap: () => (onStart ?? hub.start)(),
            ),
          ),
        ],
      );

  Widget _running() {
    final state = hub.state!;
    final playing = hub.peers.where(_sounding).toList();
    final joined = hub.peers.where((p) => p.accepted).toList();
    return Stage(
      color: joined.isEmpty
          ? Look.ember
          : Look.of((playing.isEmpty ? joined : playing).first.name),
      width: joined.length > 1 ? 920 : 620,
      align: hub.peers.isEmpty ? MainAxisAlignment.center : null,
      actions: [_settingsButton()],
      dock: Row(
        children: [
          DeviceTile('', art: Art.device(isPhone), size: 48),
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                Text('${_here[0].toUpperCase()}${_here.substring(1)}',
                    style: Look.heading),
                const SizedBox(height: 2),
                localIp.isEmpty
                    ? Text('Not on Wi-Fi yet',
                        key: const Key('listen-address'),
                        style: Look.small.copyWith(color: Look.warn))
                    : CopyText('$localIp:${state.port}',
                        key: const Key('listen-address')),
              ],
            ),
          ),
          const SizedBox(width: 10),
          FromHere(
            builder: (context, fx, at) => PillButton(
              key: const Key('start-stop'),
              label: 'Stop',
              busy: hub.busy,
              onTap: () async {
                fx.puff(at());
                await hub.stop();
                if (!hub.running) onBack?.call();
              },
            ),
          ),
        ],
      ),
      children: [
        if (!state.hasBackend)
          Note(isPhone
              ? 'Nothing to play through. Turn the volume up or connect headphones.'
              : 'Nothing to play through. Connect speakers or headphones, then pick '
                  'them in Settings.',
              key: const Key('no-output')),
        if (hub.error case final error?) Note(error, key: const Key('hub-error')),
        if (state.outdated > BigInt.zero)
          const Note('A device with an older BMP tried to connect. Update it to use it.'),
        if (hub.peers.isEmpty)
          _Waiting(isPhone: isPhone, here: hub.name)
        else ...[
          const SizedBox(height: 16),
          Text(playing.isEmpty ? 'Connected' : 'Playing now', style: Look.display),
          const SizedBox(height: 6),
          Text(
            playing.isEmpty
                ? 'Play something on the other device.'
                : 'Through ${state.engine.device}',
            key: const Key('hint'),
            style: Look.body.copyWith(color: Look.dim),
          ),
          const SizedBox(height: 20),
          LayoutBuilder(builder: (context, box) {
            final two = box.maxWidth >= 720 && hub.peers.length > 1;
            return Wrap(
              spacing: 16,
              children: [
                for (final p in hub.peers)
                  if (!hub.pending.any((q) => q.deviceId == p.deviceId))
                    SizedBox(
                      key: ValueKey('row-${p.deviceId}'),
                      width: two ? (box.maxWidth - 16) / 2 : box.maxWidth,
                      child: _PeerCard(hub: hub, peer: p),
                    ),
              ],
            );
          }),
        ],
      ],
    );
  }
}

bool _sounding(PeerDto p) =>
    p.accepted && !p.stale && p.streaming && !p.held && !p.muted && !p.paused;

String _status(PeerDto p) => switch (peerStatus(p)) {
      'awaiting approval' => 'Waiting to be allowed',
      'silent' => 'Not answering',
      'paused here' => 'Paused',
      'muted' => 'Muted',
      'nothing playing' => 'Nothing playing',
      'streaming' => 'Playing',
      _ => 'Connected',
    };

class _Waiting extends StatelessWidget {
  const _Waiting({required this.isPhone, required this.here});

  final bool isPhone;
  final String here;

  @override
  Widget build(BuildContext context) => Column(
        key: const Key('empty'),
        children: [
          Floating(child: ArtImage(Art.device(isPhone), size: 280)),
          Text('Ready to play', textAlign: TextAlign.center, style: Look.display),
          const SizedBox(height: 10),
          Text(
            'On the other device, open BMP, choose "On another device" and pick',
            key: const Key('hint'),
            textAlign: TextAlign.center,
            style: Look.body.copyWith(color: Look.dim),
          ),
          const SizedBox(height: 14),
          Center(
            child: Container(
              key: const Key('this-name'),
              padding: const EdgeInsets.fromLTRB(10, 8, 16, 8),
              decoration: BoxDecoration(
                color: const Color(0x14FFFFFF),
                borderRadius: BorderRadius.circular(22),
                border: Border.all(color: const Color(0x29FFFFFF)),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  DeviceTile('', art: Art.device(isPhone), size: 28),
                  const SizedBox(width: 10),
                  Flexible(
                    child: Text(here,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: Look.heading),
                  ),
                ],
              ),
            ),
          ),
        ],
      );
}

/// A device that wants in, over everything else until someone decides.
class _Ask extends StatelessWidget {
  const _Ask({super.key, required this.hub, required this.peer});

  final HubController hub;
  final PendingDto peer;

  @override
  Widget build(BuildContext context) => ColoredBox(
        color: const Color(0x8C000000),
        child: SafeArea(
          child: Center(
            child: Padding(
              padding: const EdgeInsets.all(18),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 440),
                child: LiquidGlass(
                  key: Key('pending-${peer.deviceId}'),
                  radius: 34,
                  frost: 15,
                  tint: const Color(0x99282E2F),
                  child: Material(
                    type: MaterialType.transparency,
                    child: Padding(
                      padding: const EdgeInsets.fromLTRB(22, 26, 22, 22),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          const ArtImage(Art.rings, size: 92),
                          const SizedBox(height: 10),
                          Text('Let ${peer.name} play here?',
                              textAlign: TextAlign.center, style: Look.title),
                          const SizedBox(height: 8),
                          Text('Allow it only if its screen shows the same numbers.',
                              textAlign: TextAlign.center,
                              style: Look.body
                                  .copyWith(color: const Color(0xD9FFFFFF))),
                          const SizedBox(height: 20),
                          SasDigits(peer.sas, key: Key('sas-${peer.deviceId}')),
                          const SizedBox(height: 24),
                          Row(
                            children: [
                              Expanded(
                                child: PillButton(
                                  key: Key('deny-${peer.deviceId}'),
                                  label: 'Don\'t allow',
                                  onTap: () => hub.deny(peer.deviceId),
                                ),
                              ),
                              const SizedBox(width: 12),
                              Expanded(
                                child: PillButton(
                                  key: Key('allow-${peer.deviceId}'),
                                  label: 'Allow',
                                  primary: true,
                                  onTap: () {
                                    final size = MediaQuery.sizeOf(context);
                                    FxLayer.of(context).snap(
                                        Offset(size.width / 2, size.height * 0.42));
                                    hub.approve(peer.deviceId);
                                  },
                                ),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
}

/// One device: what it is doing, and everything that can be done about it.
class _PeerCard extends StatelessWidget {
  const _PeerCard({required this.hub, required this.peer});

  final HubController hub;
  final PeerDto peer;

  @override
  Widget build(BuildContext context) {
    final id = peer.deviceId;
    final sounding = _sounding(peer);
    final link = linkQuality(peer);
    final header = Row(
      children: [
        DeviceTile(peer.name, art: Art.device(peer.platform != 'windows'), size: 56),
        const SizedBox(width: 14),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(peer.name,
                  key: Key('peer-$id'),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Look.heading.copyWith(fontSize: 18)),
              const SizedBox(height: 2),
              Text(
                sounding && link != 'measuring' ? '${_status(peer)} · $link' : _status(peer),
                key: Key('status-$id'),
                style: Look.small.copyWith(color: sounding ? Look.accent : Look.dim),
              ),
            ],
          ),
        ),
        if (peer.accepted)
          PopupMenuButton<String>(
            key: Key('menu-$id'),
            tooltip: 'More',
            icon: const Icon(Icons.more_vert_rounded, color: Look.dim),
            onSelected: (v) => v == 'kick' ? hub.kick(id) : hub.forget(id),
            itemBuilder: (context) => const [
              PopupMenuItem(value: 'kick', child: Text('Disconnect')),
              PopupMenuItem(value: 'forget', child: Text('Forget this device')),
            ],
          ),
      ],
    );
    if (!peer.accepted) {
      return Panel(child: header);
    }
    return Panel(
      padding: const EdgeInsets.fromLTRB(18, 16, 10, 14),
      child: Column(
        children: [
          header,
          const SizedBox(height: 12),
          Padding(
            padding: const EdgeInsets.only(right: 8),
            child: Waveform(level: sounding ? peer.level : 0, height: 36),
          ),
          const SizedBox(height: 8),
          Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              RoundButton(
                key: Key('previous-$id'),
                icon: Icons.skip_previous_rounded,
                label: 'Previous track on ${peer.name}',
                size: 56,
                onTap: () => hub.skip(id, forward: false),
              ),
              const SizedBox(width: 16),
              FromHere(
                builder: (context, fx, at) => RoundButton(
                  key: Key('hold-$id'),
                  icon: peer.held ? Icons.play_arrow_rounded : Icons.pause_rounded,
                  label: peer.held ? 'Resume ${peer.name}' : 'Pause ${peer.name}',
                  primary: true,
                  size: 60,
                  onTap: () {
                    peer.held ? fx.shards(at(), count: 5) : fx.puff(at());
                    hub.setHeld(id, !peer.held);
                  },
                ),
              ),
              const SizedBox(width: 16),
              RoundButton(
                key: Key('next-$id'),
                icon: Icons.skip_next_rounded,
                label: 'Next track on ${peer.name}',
                size: 56,
                onTap: () => hub.skip(id, forward: true),
              ),
            ],
          ),
          const SizedBox(height: 6),
          Row(
            children: [
              RoundButton(
                key: Key('mute-$id'),
                icon:
                    peer.muted ? Icons.volume_off_rounded : Icons.volume_up_rounded,
                label: peer.muted ? 'Unmute ${peer.name}' : 'Mute ${peer.name}',
                active: peer.muted,
                size: 42,
                onTap: () => hub.setMuted(id, !peer.muted),
              ),
              Expanded(
                child: VolumeSlider(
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
                    textAlign: TextAlign.end, style: Look.small),
              ),
              const SizedBox(width: 8),
            ],
          ),
        ],
      ),
    );
  }
}
