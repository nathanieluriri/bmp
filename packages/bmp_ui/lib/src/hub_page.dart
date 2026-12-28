// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// Listen: this device plays what others send.
///
/// Every value comes from one [HubStateDto] snapshot and every control is a single
/// call into the bridge, so the screen shows what the engine is doing rather than
/// what the UI last assumed.
library;

import 'dart:math' as math;

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'art.dart';
import 'controls.dart';
import 'effects.dart';
import 'motion.dart';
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
                child: Swap(
                  child: !hub.running
                      ? KeyedSubtree(key: const ValueKey('stopped'), child: _stopped())
                      : KeyedSubtree(
                          key: ValueKey(hub.peers.isEmpty ? 'waiting' : 'playing'),
                          child: _running()),
                ),
              ),
            ),
            Positioned.fill(
              child: AnimatedSwitcher(
                duration: Duration.zero,
                reverseDuration: Duration(
                    milliseconds: MediaQuery.maybeDisableAnimationsOf(context) ?? false
                        ? 0
                        : 280),
                // It takes the hit of its button and flies at the viewer.
                transitionBuilder: (child, a) => AnimatedBuilder(
                  animation: a,
                  child: child,
                  builder: (context, child) => IgnorePointer(
                    ignoring: a.status == AnimationStatus.reverse,
                    child: Opacity(
                      opacity: a.value,
                      child: Transform.scale(scale: 1 + easeOut(1 - a.value) * 0.22, child: child),
                    ),
                  ),
                ),
                child: hub.pending.isEmpty
                    ? const SizedBox.expand()
                    : _Ask(
                        key: ValueKey(hub.pending.first.deviceId),
                        hub: hub,
                        peer: hub.pending.first,
                      ),
              ),
            ),
          ],
        ),
      );

  String get _here => isPhone ? 'this phone' : 'this PC';

  Widget _settingsButton() => RoundButton(
        key: const Key('settings'),
        icon: Art.gear,
        label: 'Settings',
        color: Look.card,
        beat: true, turn: 1.6, fx: (fx, box) => fx.open(box),
        onTap: onSettings,
      );

  Widget _picture(SoundPathMode mode) =>
      SoundPath(toPhone: isPhone, mode: mode);

  Widget _stopped() => Stage(
        align: MainAxisAlignment.center,
        leading: onBack == null
            ? null
            : RoundButton(
                key: const Key('back'),
                icon: Art.back,
                label: 'Back',
                color: Look.card,
                fx: (fx, box) => fx.back(box),
                onTap: onBack,
              ),
        actions: [_settingsButton()],
        children: [
          _picture(SoundPathMode.calling),
          const SizedBox(height: 16),
          Text('Listen on $_here', textAlign: TextAlign.center, style: Look.display),
          const SizedBox(height: 10),
          if (hub.error case final error?)
            Note(error, key: const Key('hub-error'))
          else
            Text(hub.busy ? 'Getting ready' : 'Your other device\'s sound comes out here.',
                textAlign: TextAlign.center,
                style: Look.body.copyWith(color: Look.dim)),
          const SizedBox(height: 24),
          Center(
            child: PillButton(
              key: const Key('start-stop'),
              label: hub.error == null ? 'Listen' : 'Try again',
              color: Look.listen,
              busy: hub.busy,
              beat: true,
              fx: (fx, box) => fx.listen(box),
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
      width: joined.length > 1 ? 920 : 560,
      align: hub.peers.isEmpty ? MainAxisAlignment.center : null,
      actions: [_settingsButton()],
      dockSurface: false,
      dock: SizedBox(
        width: double.infinity,
        child: PillButton(
          key: const Key('start-stop'),
          label: 'Stop listening',
          icon: Art.stop,
          busy: hub.busy,
          beat: true,
          fx: (fx, box) => fx.stop(box),
          onTap: () async {
            await hub.stop();
            if (!hub.running) onBack?.call();
          },
        ),
      ),
      children: [
        if (!state.hasBackend)
          Note(isPhone
              ? 'No way to make sound. Turn the volume up or connect headphones.'
              : 'No speakers found. Connect speakers or headphones, then pick '
                  'them in Settings.',
              key: const Key('no-output')),
        if (hub.error case final error?) Note(error, key: const Key('hub-error')),
        if (state.outdated > BigInt.zero)
          const Note('A device with an older BMP tried to connect. Update it to use it.'),
        if (hub.peers.isEmpty)
          _Waiting(
            here: hub.name,
            address: localIp.isEmpty ? '' : '$localIp:${state.port}',
            picture: _picture(SoundPathMode.calling),
          )
        else ...[
          const SizedBox(height: 12),
          Text(playing.isEmpty ? 'Connected' : 'Playing now', style: Look.display),
          const SizedBox(height: 8),
          Text(
            playing.isEmpty
                ? 'Now play a song on the other device.'
                : 'Coming out of ${state.engine.device}',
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
                      child: Arrive(
                        fx: (fx, box) => fx.joined(box),
                        child: _PeerCard(hub: hub, peer: p),
                      ),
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
  const _Waiting({required this.here, required this.address, required this.picture});

  final String here;
  final String address;
  final Widget picture;

  @override
  Widget build(BuildContext context) => Column(
        key: const Key('empty'),
        children: [
          picture,
          const SizedBox(height: 8),
          Text('Ready to listen', textAlign: TextAlign.center, style: Look.display),
          const SizedBox(height: 24),
          Steps(
            [
              'Open BMP on your other device',
              'Tap Play',
              'Tap "$here"',
            ],
            key: const Key('hint'),
          ),
          const SizedBox(height: 6),
          if (address.isEmpty)
            Text('Connect to Wi-Fi first.',
                key: const Key('listen-address'),
                style: Look.small.copyWith(color: Look.warn))
          else
            CopyText(address, label: 'Not showing up? Type', key: const Key('listen-address')),
        ],
      );
}

/// A device that wants in, over everything else until someone decides.
class _Ask extends StatelessWidget {
  const _Ask({super.key, required this.hub, required this.peer});

  final HubController hub;
  final PendingDto peer;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder(
        tween: ColorTween(begin: const Color(0x00000000), end: const Color(0xCC000000)),
        duration: const Duration(milliseconds: 170),
        builder: (context, color, child) => ColoredBox(color: color!, child: child),
        child: SafeArea(
          child: Center(
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(18),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 440),
                child: Arrive(
                  from: const Offset(0, 90),
                  fx: (fx, box) => fx.ask(box),
                  child: Material(
                    key: Key('pending-${peer.deviceId}'),
                    color: Look.raised,
                    borderRadius: BorderRadius.circular(32),
                    child: Padding(
                      padding: const EdgeInsets.fromLTRB(22, 30, 22, 22),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          ArtImage(
                              Art.device(isPhone: peer.platform != 'windows', plays: true),
                              size: 132),
                          const SizedBox(height: 16),
                          Text('${peer.name} wants to play here',
                              textAlign: TextAlign.center, style: Look.title),
                          const SizedBox(height: 8),
                          Text('Does it show the same numbers?',
                              textAlign: TextAlign.center,
                              style: Look.body.copyWith(color: Look.dim)),
                          const SizedBox(height: 20),
                          SasDigits(peer.sas, key: Key('sas-${peer.deviceId}')),
                          const SizedBox(height: 24),
                          Row(
                            children: [
                              Expanded(
                                child: PillButton(
                                  key: Key('deny-${peer.deviceId}'),
                                  label: 'No',
                                  beat: true,
                                  fx: (fx, box) => fx.refused(box),
                                  onTap: () => hub.deny(peer.deviceId),
                                ),
                              ),
                              const SizedBox(width: 12),
                              Expanded(
                                child: PillButton(
                                  key: Key('allow-${peer.deviceId}'),
                                  label: 'Allow',
                                  color: Look.listen,
                                  beat: true,
                                  fx: (fx, box) => fx.snap(box.center),
                                  onTap: () => hub.approve(peer.deviceId),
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
        ArtImage(Art.device(isPhone: peer.platform != 'windows', plays: true), size: 68),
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
            icon: const ArtImage(Art.more, size: 26),
            onOpened: () => FxLayer.of(context).ticks(
                context.box.topRight + const Offset(-34, 44),
                count: 5, radius: 14, direction: math.pi * 0.75),
            onSelected: (v) {
              FxLayer.of(context).gone(context.box);
              v == 'kick' ? hub.kick(id) : hub.forget(id);
            },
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
            child: Waveform(level: sounding ? peer.level : 0, height: 40, color: Look.listen),
          ),
          const SizedBox(height: 8),
          Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              RoundButton(
                key: Key('previous-$id'),
                icon: Art.previous,
                label: 'Previous track on ${peer.name}',
                size: 60,
                lunge: -14,
                fx: (fx, box) => fx.skip(box, forward: false),
                onTap: () => hub.skip(id, forward: false),
              ),
              const SizedBox(width: 16),
              RoundButton.coin(
                key: Key('hold-$id'),
                plays: peer.held,
                label: peer.held ? 'Resume ${peer.name}' : 'Pause ${peer.name}',
                color: Look.listen,
                size: 84,
                fx: (fx, box) => peer.held ? fx.resume(box) : fx.pause(box),
                onTap: () => hub.setHeld(id, !peer.held),
              ),
              const SizedBox(width: 16),
              RoundButton(
                key: Key('next-$id'),
                icon: Art.next,
                label: 'Next track on ${peer.name}',
                size: 60,
                lunge: 14,
                fx: (fx, box) => fx.skip(box, forward: true),
                onTap: () => hub.skip(id, forward: true),
              ),
            ],
          ),
          const SizedBox(height: 10),
          Row(
            children: [
              RoundButton(
                key: Key('mute-$id'),
                icon: peer.muted ? Art.muted : Art.speaker,
                label: peer.muted ? 'Unmute ${peer.name}' : 'Mute ${peer.name}',
                active: peer.muted,
                size: 44,
                fx: (fx, box) => peer.muted ? fx.resume(box) : fx.pause(box),
                onTap: () => hub.setMuted(id, !peer.muted),
              ),
              Expanded(
                child: VolumeSlider(
                  key: Key('gain-$id'),
                  value: clampGain(peer.gain),
                  max: 2,
                  color: Look.listen,
                  onChanged: (v) => hub.setGain(id, v),
                ),
              ),
              const SizedBox(width: 4),
            ],
          ),
        ],
      ),
    );
  }
}
