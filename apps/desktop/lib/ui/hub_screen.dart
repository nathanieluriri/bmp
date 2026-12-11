// The main PC screen: the hub, the phones it is hearing, and the numbers that
// say whether sound is actually moving.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'parts.dart';
import 'view_models.dart';

class BmpHubScreen extends StatelessWidget {
  const BmpHubScreen({super.key, required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    return BmpPcBody(
      children: [
        BmpStepper(steps: bmpPcSteps, index: bmpPcStep(model)),
        _TransportCard(model: model, actions: actions),
        if (model.outputLost)
          BmpBanner(
            key: const Key('output-lost'),
            title: 'The output went away',
            body: model.notice ??
                'BMP is running but has no speakers to play through. Connect the '
                    'device again, or pick a different output.',
            tone: BmpTone.danger,
            actionLabel: 'Pick an output',
            onAction: actions.onOpenSettings,
            onDismiss: actions.onRefreshDevices,
          ),
        if (model.full && model.requests.isNotEmpty)
          BmpBanner(
            key: const Key('no-room'),
            title: 'No room for another phone',
            body: 'This hub plays ${model.settings.maxPhones} phones at once. '
                'Disconnect one before allowing this.',
            tone: BmpTone.weak,
          ),
        for (final request in model.requests)
          _ApprovalCard(key: Key('pending-${request.deviceId}'), model: model, request: request, actions: actions),
        if (model.phones.length > 1) _MixBar(model: model, actions: actions),
        for (final peer in model.phones)
          _PhoneCard(
            key: Key('peer-${peer.deviceId}'),
            peer: peer,
            counters: model.features.counters,
            actions: actions,
          ),
        if (model.phones.isEmpty && model.requests.isEmpty)
          _QuietCard(key: const Key('empty'), model: model, actions: actions),
        if (model.running && model.features.counters) _StatsCard(model: model),
      ],
    );
  }
}

/// Start or stop, where to point a phone, and the one instruction that matters.
class _TransportCard extends StatelessWidget {
  const _TransportCard({required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final running = model.running;
    return BmpCard(
      title: running ? 'Listening' : 'Not running',
      lead: BmpGlyphIcon(
        glyph: running ? BmpGlyph.wifi : BmpGlyph.stop,
        size: 24,
        color: running ? p.toneOf(BmpTone.great) : p.muted,
      ),
      trailing: BmpButton(
        key: const Key('start-stop'),
        label: running ? 'Stop' : 'Start',
        tone: running ? BmpButtonTone.danger : BmpButtonTone.primary,
        icon: running ? BmpGlyph.stop : BmpGlyph.play,
        busy: model.busy,
        size: BmpButtonSize.compact,
        onTap: running ? actions.onStop : actions.onStart,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            running
                ? 'Open BMP on a phone and pick "${model.hubName}". It should find '
                    'this PC by itself.'
                : 'Nothing is listening yet, so a phone will find no BMP hubs.',
            key: const Key('hint'),
            style: BmpType.body(p).copyWith(color: p.muted),
          ),
          if (running) ...[
            const SizedBox(height: BmpTokens.gap),
            _AddressLine(model: model, actions: actions),
          ],
          const SizedBox(height: BmpTokens.gapSm),
          BmpToggle(
            key: const Key('low-latency'),
            label: 'Low-latency mode',
            value: model.settings.lowLatency,
            description: model.settings.lowLatency
                ? 'Tight 40 ms buffer: least delay, but it can stutter on a lossy '
                    'Wi-Fi link.'
                : 'Balanced 80 ms buffer. Switch on to shave delay on a clean link.',
            onChanged: (on) => actions.onSettingsChanged?.call(model.settings.copyWith(lowLatency: on)),
          ),
        ],
      ),
    );
  }
}

/// The address, big enough to read across a desk, with the button that puts it on
/// the clipboard.
class _AddressLine extends StatelessWidget {
  const _AddressLine({required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Row(
      children: [
        Expanded(
          child: SelectableText(
            model.address.isEmpty ? 'address not found' : model.address,
            key: const Key('listen-address'),
            style: BmpType.mono(p).copyWith(fontSize: 18, color: p.primary),
          ),
        ),
        const SizedBox(width: BmpTokens.gapSm),
        BmpIconButton(
          icon: BmpGlyph.copy,
          tooltip: 'Copy this address',
          size: 40,
          onTap: actions.onCopyAddress,
        ),
      ],
    );
  }
}

/// Everything the mixer can do to all phones at once.
class _MixBar extends StatelessWidget {
  const _MixBar({required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return BmpCard(
      title: 'Mix',
      lead: BmpGlyphIcon(glyph: BmpGlyph.sound, size: 22, color: p.line),
      trailing: BmpStatusPill(
        label: '${model.streamingCount} of ${model.phones.length} playing',
        tone: model.streamingCount > 0 ? BmpTone.great : BmpTone.neutral,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          BmpSlider(
            key: const Key('master-gain'),
            label: 'Everything',
            value: model.masterGain,
            min: 0,
            max: 2,
            divisions: 20,
            suffixText: '${(model.masterGain * 100).round()} %',
            onChanged: (v) => actions.onSetMasterGain?.call(v),
          ),
          const SizedBox(height: BmpTokens.gapSm),
          BmpToggle(
            key: const Key('mute-all'),
            label: 'Mute every phone',
            value: model.allMuted,
            description: 'Windows keeps its own volume, which this does not touch.',
            onChanged: (v) => actions.onSetAllMuted?.call(v),
          ),
        ],
      ),
    );
  }
}

/// A pairing that needs a human: the code, and the two buttons that end it.
class _ApprovalCard extends StatelessWidget {
  const _ApprovalCard({
    super.key,
    required this.model,
    required this.request,
    required this.actions,
  });

  final BmpPcModel model;
  final BmpPairRequest request;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return BmpCard(
      emphasis: true,
      title: '${request.name} wants to play here',
      lead: BmpGlyphIcon(glyph: BmpGlyph.key, size: 24, color: p.primary),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Read the number on the phone. Allow only if every digit matches, or '
            'someone else is about to hear what this phone plays.',
            style: BmpType.body(p).copyWith(color: p.muted),
          ),
          const SizedBox(height: BmpTokens.gap),
          Align(
            alignment: Alignment.centerLeft,
            child: BmpPairingCode(
              key: Key('sas-${request.deviceId}'),
              code: request.sas,
              tone: BmpTone.good,
              note: model.fingerprint.isEmpty ? null : 'hub ${model.fingerprint}',
            ),
          ),
          if (request.detail.isNotEmpty) ...[
            const SizedBox(height: BmpTokens.gapSm),
            Text(request.detail, style: BmpType.meta(p).copyWith(color: p.muted)),
          ],
          const SizedBox(height: BmpTokens.gap),
          Wrap(
            spacing: BmpTokens.gapSm,
            runSpacing: BmpTokens.gapSm,
            children: [
              BmpButton(
                key: Key('allow-${request.deviceId}'),
                label: 'Allow',
                tone: BmpButtonTone.primary,
                icon: BmpGlyph.check,
                enabled: !model.full,
                onTap: () => actions.onApprove?.call(request),
              ),
              BmpButton(
                key: Key('deny-${request.deviceId}'),
                label: 'Deny',
                icon: BmpGlyph.close,
                onTap: () => actions.onDeny?.call(request),
              ),
            ],
          ),
          if (model.full) ...[
            const SizedBox(height: BmpTokens.gapSm),
            Text(
              'Allow is off because ${model.settings.maxPhones} phones are already '
              'playing. Disconnect one.',
              style: BmpType.meta(p).copyWith(color: p.toneOf(BmpTone.weak)),
            ),
          ],
        ],
      ),
    );
  }
}

/// One phone: level, its own volume, its own mute, and the way out.
class _PhoneCard extends StatefulWidget {
  const _PhoneCard({
    super.key,
    required this.peer,
    required this.actions,
    this.counters = true,
  });

  final BmpPeer peer;
  final BmpPcActions actions;

  /// False when the app has no counters outside Advanced.
  final bool counters;

  @override
  State<_PhoneCard> createState() => _PhoneCardState();
}

class _PhoneCardState extends State<_PhoneCard> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final peer = widget.peer;
    final actions = widget.actions;
    final detail = widget.counters ? peer.detail : peer.plainDetail;
    return BmpCard(
      title: peer.name,
      lead: BmpGlyphIcon(glyph: BmpGlyph.phone, size: 22, color: p.line),
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          BmpPeerPill(phase: peer.phase),
          const SizedBox(width: BmpTokens.gapSm),
          BmpIconButton(
            key: Key('menu-${peer.deviceId}'),
            icon: _open ? BmpGlyph.minus : BmpGlyph.plus,
            tooltip: _open ? 'Fewer controls for ${peer.name}' : 'More controls for ${peer.name}',
            size: 40,
            onTap: () => setState(() => _open = !_open),
          ),
        ],
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Wrap(
            spacing: BmpTokens.gapSm,
            runSpacing: 4,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              BmpHealthGlyph(health: peer.health, showWord: true),
              if (detail.isNotEmpty)
                Text(detail, style: BmpType.meta(p).copyWith(color: p.muted)),
            ],
          ),
          const SizedBox(height: BmpTokens.gapSm),
          BmpAudioLevel(
            level: peer.muted ? 0 : peer.level,
            peak: peer.peak,
            muted: peer.muted,
            label: peer.levelLabel,
            blocks: 20,
          ),
          const SizedBox(height: BmpTokens.gap),
          BmpSlider(
            key: Key('gain-${peer.deviceId}'),
            label: 'Volume',
            value: peer.gain,
            min: 0,
            max: 2,
            divisions: 20,
            suffixText: peer.muted ? 'muted' : '${(peer.gain * 100).round()} %',
            enabled: !peer.muted && peer.live,
            semanticLabel: 'Volume for ${peer.name}',
            onChanged: (v) => actions.onSetGain?.call(peer, v),
          ),
          const SizedBox(height: BmpTokens.gapSm),
          Wrap(
            spacing: BmpTokens.gapSm,
            runSpacing: BmpTokens.gapSm,
            children: [
              BmpButton(
                key: Key('mute-${peer.deviceId}'),
                label: peer.muted ? 'Unmute' : 'Mute',
                icon: peer.muted ? BmpGlyph.sound : BmpGlyph.mute,
                tone: peer.muted ? BmpButtonTone.primary : BmpButtonTone.secondary,
                size: BmpButtonSize.compact,
                onTap: () => actions.onSetMuted?.call(peer, !peer.muted),
              ),
              if (_open)
                BmpButton(
                  key: Key('kick-${peer.deviceId}'),
                  label: 'Disconnect',
                  icon: BmpGlyph.close,
                  tone: BmpButtonTone.danger,
                  size: BmpButtonSize.compact,
                  onTap: () => actions.onKick?.call(peer),
                ),
            ],
          ),
          if (_open && widget.counters) ...[
            const SizedBox(height: BmpTokens.gap),
            BmpOneLine(label: 'Sent to this PC', value: peer.bytesLabel),
            BmpOneLine(
              label: 'Delay',
              value: peer.latencyMs <= 0
                  ? 'nothing arriving'
                  : '${peer.latencyMs.round()} ms mean',
            ),
            BmpOneLine(
              label: 'Held back',
              value: peer.depthMs == 0 ? 'nothing buffered' : '${peer.depthMs} ms',
            ),
            BmpOneLine(
              label: 'Gaps',
              value: peer.underruns + peer.drops == 0
                  ? 'none'
                  : '${peer.drops} lost, ${peer.underruns} starved',
            ),
          ],
          if (peer.quiet) ...[
            const SizedBox(height: BmpTokens.gap),
            BmpBanner(
              key: Key('quiet-${peer.deviceId}'),
              title: 'Nothing arriving',
              body: 'This phone says it is streaming and this PC hears no audio. '
                  'Usually the phone is paused, or its media volume is down.',
              tone: BmpTone.weak,
            ),
          ],
          if (peer.phase == BmpPeerPhase.reconnecting) ...[
            const SizedBox(height: BmpTokens.gap),
            BmpBanner(
              key: Key('reconnecting-${peer.deviceId}'),
              title: 'Waiting for ${peer.name}',
              body: 'The pairing is still good, so nothing has to be approved '
                  'again. It comes back on its own.',
              tone: BmpTone.weak,
            ),
          ],
        ],
      ),
    );
  }
}

/// Running with nobody on it: what to do next, in one move.
class _QuietCard extends StatelessWidget {
  const _QuietCard({super.key, required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    if (!model.running) {
      return BmpCard(
        child: BmpEmptyState(
          title: 'The hub is stopped',
          body: 'Start it and a phone can find this PC a second later. Nothing you '
              'paired is forgotten while it is off.',
          mark: BmpEmptyMark.audio,
          action: BmpButton(
            label: 'Start the hub',
            tone: BmpButtonTone.primary,
            icon: BmpGlyph.play,
            busy: model.busy,
            onTap: actions.onStart,
          ),
        ),
      );
    }
    return BmpCard(
      child: BmpEmptyState(
        title: 'Waiting for a phone',
        body: model.paired.isNotEmpty
            ? 'A phone you have already allowed connects by itself. If none shows '
                'up, open BMP on it and pick ${model.hubName}.'
            : 'Open BMP on a phone and pick ${model.hubName}. Nothing to install '
                'and nothing to sign in to.',
        mark: BmpEmptyMark.devices,
        action: BmpButton(
          label: 'Show this address',
          icon: BmpGlyph.copy,
          onTap: actions.onCopyAddress,
        ),
      ),
    );
  }
}

/// The counters, under the controls, because nobody starts a hub to read them.
class _StatsCard extends StatelessWidget {
  const _StatsCard({required this.model});

  final BmpPcModel model;

  @override
  Widget build(BuildContext context) {
    return BmpCard(
      key: const Key('stats'),
      title: 'Since it started',
      lead: const BmpGlyphIcon(glyph: BmpGlyph.clock, size: 22),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          BmpStatGrid(items: {
            'Packets': '${model.packets}',
            'Received': model.bytesLabel,
            'Playing': '${model.streamingCount}',
            'Uptime': model.uptimeLabel.isEmpty ? 'not started' : model.uptimeLabel,
            'Output': model.output?.name ?? 'System default',
            'Format': '${model.sampleRate} Hz, ${model.channels == 1 ? 'mono' : 'stereo'}',
            'Lost phones': '${model.rejected}',
            'Bad keys': '${model.authFailures}',
          }),
          if (model.underruns > 0 || model.clipped > 0)
            BmpBanner(
              title: 'The output stumbled',
              body: '${model.underruns} times the speakers asked for audio that was '
                  'not there, ${model.clipped} blocks came in too loud. Low-latency '
                  'mode makes both more likely.',
              tone: BmpTone.weak,
            ),
          if (model.recording)
            BmpOneLine(label: 'Recording', value: '${model.recordedLabel} to a file, '
                'for a diagnosis'),
        ],
      ),
    );
  }
}
