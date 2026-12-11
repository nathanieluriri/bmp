// The screen you live on once audio is moving: what the link is doing, whether the
// phone is actually capturing, and the one button that stops it.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'parts.dart';
import 'view_models.dart';

class BmpLiveScreen extends StatefulWidget {
  const BmpLiveScreen({super.key, required this.model, required this.actions});

  final BmpPhoneModel model;
  final BmpPhoneActions actions;

  @override
  State<BmpLiveScreen> createState() => _BmpLiveScreenState();
}

class _BmpLiveScreenState extends State<BmpLiveScreen> {
  BmpPhoneModel get _m => widget.model;
  BmpPalette get _p => bmpPalette(context);

  @override
  Widget build(BuildContext context) {
    final p = _p;
    return BmpPhoneBody(
      children: [
        BmpLead(
          key: const Key('hint'),
          title: _title(),
          body: _body(),
          mark: _m.captureGranted ? BmpGlyph.sound : BmpGlyph.mic,
        ),
        // Two words that both matter: on a narrow phone the health word moves
        // under the state rather than losing letters.
        Wrap(
          spacing: BmpTokens.gapSm,
          runSpacing: BmpTokens.gapSm,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            BmpPhasePill(phase: _m.phase),
            BmpHealthGlyph(health: _m.health, showWord: true),
          ],
        ),
        BmpCard(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              BmpLinkMeter(
                key: const Key('link'),
                state: _m.phase.wire,
                health: _m.health,
                level: _m.level,
                height: 92,
              ),
              const SizedBox(height: BmpTokens.gapSm),
              Text(_linkLine(p), style: BmpType.meta(p).copyWith(color: p.muted)),
            ],
          ),
        ),
        _capture(p),
        ..._warnings(p),
        if (_m.features.counters) _stats(p),
        BmpButton(
          key: const Key('disconnect'),
          label: 'Disconnect',
          icon: BmpGlyph.close,
          tone: BmpButtonTone.danger,
          expand: true,
          onTap: widget.actions.onDisconnect,
        ),
      ],
    );
  }

  String _title() {
    if (!_m.captureAvailable || _m.captureError != null) {
      return 'No audio to send';
    }
    if (!_m.captureGranted) {
      return 'Almost there';
    }
    if (_m.silent) {
      return 'Nothing is playing';
    }
    final to = _m.hubName ?? 'the PC';
    return switch (_m.phase) {
      BmpPhase.streaming => 'Sending to $to',
      BmpPhase.reconnecting => 'Finding $to again',
      _ => 'Connected to $to',
    };
  }

  String _body() {
    if (!_m.captureAvailable) {
      return 'This phone cannot hand its audio over, so BMP can only be a remote '
          'from here.';
    }
    if (_m.captureError != null) {
      return 'The link is open and nothing is coming through it.';
    }
    if (!_m.captureGranted) {
      return 'The link is open. Let BMP take the phone audio and it starts.';
    }
    return switch (_m.phase) {
      BmpPhase.streaming => 'Everything this phone plays goes to the PC.',
      BmpPhase.reconnecting => 'The PC stopped answering. It keeps its slot for a minute.',
      _ => 'The PC is ready, but it is not hearing anything yet.',
    };
  }

  String _linkLine(BmpPalette p) {
    final backlog = _m.backlogMs;
    final counters = _m.features.counters;
    if (_m.phase == BmpPhase.reconnecting) {
      return 'Waiting for the PC to answer.';
    }
    if (backlog <= 0) {
      return counters ? 'No backlog. ${_m.datagram} byte packets.' : 'No backlog.';
    }
    if (backlog < 250) {
      return counters
          ? '$backlog ms queued, ${_m.datagram} byte packets.'
          : '$backlog ms queued.';
    }
    return 'Backlog ${(backlog / 1000).toStringAsFixed(1)} s. The Wi-Fi is behind.';
  }

  /// Capture is the part Android guards, so it gets its own card and its own
  /// words: what it takes, and what it does not.
  Widget _capture(BmpPalette p) {
    if (!_m.captureAvailable || _m.captureError != null) {
      return BmpCard(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Expanded(child: Text('Captured audio', style: BmpType.title(p))),
                Text(
                  'off',
                  key: const Key('capture-state'),
                  style: BmpType.label(p).copyWith(color: p.danger),
                ),
              ],
            ),
            const SizedBox(height: BmpTokens.gapSm),
            Text(
              _m.captureError ??
                  'Android 10 or newer is needed to take the audio this phone '
                      'plays. This build cannot reach that service.',
              key: const Key('capture-error'),
              style: BmpType.body(p).copyWith(color: p.muted),
            ),
            const SizedBox(height: BmpTokens.gap),
            BmpButton(
              key: const Key('grant'),
              label: 'Try again',
              icon: BmpGlyph.refresh,
              onTap: widget.actions.onAllowCapture,
            ),
          ],
        ),
      );
    }
    if (!_m.captureGranted) {
      return BmpCard(
        emphasis: true,
        title: 'Let BMP take the phone audio',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              'Android will ask once. BMP records what this phone plays, including '
              'calls, and sends it to the PC. It does not use the microphone.',
              style: BmpType.body(p).copyWith(color: p.muted),
            ),
            const SizedBox(height: BmpTokens.gap),
            BmpButton(
              key: const Key('grant'),
              label: 'Allow capture',
              icon: BmpGlyph.mic,
              tone: BmpButtonTone.primary,
              size: BmpButtonSize.large,
              expand: true,
              fx: BmpFxKind.kach,
              onTap: widget.actions.onAllowCapture,
            ),
          ],
        ),
      );
    }
    return BmpCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(child: Text('Captured audio', style: BmpType.title(p))),
              Text(
                'capturing',
                key: const Key('capture-state'),
                style: BmpType.label(p).copyWith(color: p.great),
              ),
            ],
          ),
          const SizedBox(height: BmpTokens.gap),
          BmpAudioLevel(
            level: _m.level,
            peak: _m.peak,
            muted: _m.level <= 0.01,
            label: _m.hubName,
          ),
          const SizedBox(height: BmpTokens.gapSm),
          Text(
            _figures(),
            key: const Key('buffering'),
            style: BmpType.meta(p).copyWith(color: p.muted),
          ),
          const SizedBox(height: BmpTokens.gap),
          BmpButton(
            key: const Key('grant'),
            label: 'Stop capture',
            icon: BmpGlyph.stop,
            onTap: widget.actions.onStopCapture,
          ),
        ],
      ),
    );
  }

  /// The line under the meter. Figures stay on Advanced when the app behind the
  /// screen has nothing to show there.
  String _figures() {
    if (!_m.features.counters) {
      return _m.backlogMs > 0 ? '${_m.backlogMs} ms queued' : 'Keeping up';
    }
    if (_m.backlogMs > 0) {
      return '${_m.packets} packets · ${_m.bytesLabel} · ${_m.backlogMs} ms queued';
    }
    return '${_m.packets} packets · ${_m.bytesLabel}';
  }

  /// The three things that quietly ruin a session, said out loud instead of left
  /// to a colour.
  List<Widget> _warnings(BmpPalette p) {
    final out = <Widget>[];
    if (_m.phase == BmpPhase.reconnecting) {
      out.add(BmpBanner(
        key: const Key('notice'),
        title: 'Reconnecting',
        body: 'The PC is not answering. Audio resumes on its own if it comes back.',
        tone: BmpTone.weak,
        actionLabel: 'Disconnect anyway',
        onAction: widget.actions.onDisconnect,
      ));
    }
    if (_m.captureGranted && _m.silent) {
      out.add(BmpBanner(
        key: const Key('silent'),
        title: 'The phone is quiet',
        body: 'Nothing is playing on this phone, so there is nothing to send. Turn '
            'the media volume up.',
        tone: BmpTone.weak,
      ));
    }
    if (_m.health == BmpHealth.weak || _m.drops > 0) {
      out.add(BmpBanner(
        key: const Key('weak'),
        title: 'Audio is dropping',
        body: _m.drops > 0
            ? (_m.features.counters
                ? '${_m.drops} frames dropped. Moving closer to the router usually '
                    'fixes this.'
                : 'Frames are dropping. Moving closer to the router usually fixes '
                    'this.')
            : 'The link is weak. Moving closer to the router usually fixes this.',
        tone: BmpTone.weak,
      ));
    }
    return out;
  }

  Widget _stats(BmpPalette p) => BmpCard(
        key: const Key('stats'),
        title: 'This session',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            BmpStat(label: 'Packets', value: '${_m.packets}'),
            const SizedBox(height: BmpTokens.gapSm),
            BmpStat(label: 'Sent', value: _m.bytesLabel),
            const SizedBox(height: BmpTokens.gapSm),
            BmpStat(
              label: 'Codec',
              value: _m.codecLabel.isEmpty ? 'Not started' : _m.codecLabel,
              hint: _m.datagram == 0 ? null : '${_m.datagram} bytes per packet',
            ),
            const SizedBox(height: BmpTokens.gapSm),
            BmpStat(
              label: 'Dropped',
              value: _m.drops == 0 ? 'None' : '${_m.drops} frames',
              tone: _m.drops == 0 ? BmpTone.great : BmpTone.weak,
            ),
          ],
        ),
      );
}
