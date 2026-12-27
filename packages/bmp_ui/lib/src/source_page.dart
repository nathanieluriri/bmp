// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The sending side: pick a hub, compare the code, and see that audio is moving.
library;

import 'dart:async';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'controls.dart';
import 'effects.dart';
import 'platform.dart';
import 'settings.dart';
import 'theme.dart';

/// `host:port` or a bare host, in which case the port is 0 and Rust picks the
/// default.
({String host, int port}) splitHub(String text) {
  final t = text.trim();
  final colon = t.lastIndexOf(':');
  if (colon <= 0) {
    return (host: t, port: 0);
  }
  final port = int.tryParse(t.substring(colon + 1));
  if (port == null) {
    return (host: t, port: 0);
  }
  return (
    host: t.substring(0, colon),
    port: port >= 1 && port <= 65535 ? port : 0,
  );
}

class SourcePage extends StatefulWidget {
  const SourcePage({
    super.key,
    required this.source,
    required this.platform,
    required this.settings,
    this.beforeStart,
    this.autoScan = true,
  });

  final SourceController source;
  final BmpPlatform platform;
  final BmpSettings settings;

  /// Lets the shell stop the hub first: a device is one or the other.
  final Future<void> Function()? beforeStart;
  final bool autoScan;

  @override
  State<SourcePage> createState() => _SourcePageState();
}

class _SourcePageState extends State<SourcePage> {
  final _address = TextEditingController();
  List<FoundHubDto> _found = const [];
  bool _scanning = false;
  bool _starting = false;
  bool _wasLive = false;
  String? _notice;

  SourceController get source => widget.source;

  @override
  void initState() {
    super.initState();
    _wasLive = source.live;
    source.addListener(_onSource);
    if (widget.autoScan) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _scan());
    }
  }

  @override
  void dispose() {
    source.removeListener(_onSource);
    _address.dispose();
    super.dispose();
  }

  void _onSource() {
    final live = source.live;
    if (live && !_wasLive) {
      final s = source.state!;
      if (s.fingerprint.isNotEmpty) {
        widget.settings.remember((
          name: s.hubName.isEmpty ? s.hub : s.hubName,
          address: s.hub,
          fingerprint: s.fingerprint,
        ));
      }
      if (mounted) {
        final size = MediaQuery.sizeOf(context);
        FxLayer.of(context).snap(Offset(size.width / 2, size.height * 0.36));
      }
    }
    _wasLive = live;
  }

  Future<void> _scan() async {
    if (_scanning || !mounted || source.started) {
      return;
    }
    setState(() => _scanning = true);
    await widget.platform.scanning(true).catchError((_) {});
    final found = await source.browse(const Duration(milliseconds: 1800));
    await widget.platform.scanning(false).catchError((_) {});
    if (mounted) {
      setState(() {
        _found = found;
        _scanning = false;
      });
    }
  }

  Future<void> _connect(String address, {String fingerprint = ''}) async {
    final hub = splitHub(address);
    if (hub.host.isEmpty) {
      setState(() => _notice = 'Type the address the other device shows.');
      return;
    }
    setState(() {
      _notice = null;
      _starting = true;
    });
    widget.platform.clearCaptureError();
    try {
      await widget.beforeStart?.call();
      // Consent first: refusing it should not leave a pairing request behind on
      // the other device.
      if (!await widget.platform.startCapture()) {
        return;
      }
      if (await source.connect(hub.host, port: hub.port, fingerprint: fingerprint)) {
        await widget.platform.setQuiet(widget.settings.quiet);
      } else {
        await widget.platform.stopCapture();
      }
    } finally {
      if (mounted) setState(() => _starting = false);
    }
  }

  Future<void> _disconnect() async {
    await source.disconnect();
    await widget.platform.stopCapture();
    unawaited(_scan());
  }

  void _pause(bool on) {
    source.setPaused(on);
    unawaited(widget.platform.capturePaused(on));
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: Listenable.merge([source, widget.platform]),
      builder: (context, _) {
        final captureError = widget.platform.captureError;
        return Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 620),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (captureError != null)
                  SkNote(captureError,
                      key: const Key('capture-error'),
                      onDismiss: widget.platform.clearCaptureError),
                if (_notice != null)
                  SkNote(_notice!,
                      key: const Key('notice'),
                      onDismiss: () => setState(() => _notice = null)),
                if (source.started)
                  source.live ? _live(context) : _connecting(context)
                else
                  ..._idle(context),
              ],
            ),
          ),
        );
      },
    );
  }

  List<Widget> _idle(BuildContext context) {
    final sk = Sk.of(context);
    final state = source.state;
    final ended = source.error != null || (state?.error.isNotEmpty ?? false);
    final known = [
      for (final h in widget.settings.hubs)
        if (!_found.any((f) => f.fingerprint == h.fingerprint)) h,
    ];
    return [
      if (ended) SkNote(source.hint, key: const Key('ended')),
      SkCard(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Expanded(child: Text('Play on', style: sk.title)),
                SkButton(
                  key: const Key('browse'),
                  label: _scanning ? 'Looking' : 'Look again',
                  icon: Icons.radar_rounded,
                  busy: _scanning,
                  onTap: _scan,
                ),
              ],
            ),
            const SizedBox(height: 12),
            for (final h in _found)
              _HubRow(
                key: Key('hub-${h.host}:${h.port}'),
                name: h.name,
                detail: h.compatible
                    ? '${h.host}:${h.port}'
                    : 'Runs another BMP version. Update both devices.',
                icon: Icons.speaker_rounded,
                onTap: _starting || !h.compatible
                    ? null
                    : () => _connect('${h.host}:${h.port}',
                        fingerprint: h.fingerprint),
              ),
            for (final h in known)
              _HubRow(
                key: Key('known-${h.address}'),
                name: h.name,
                detail: 'Used before · ${h.address}',
                icon: Icons.history_rounded,
                onTap: _starting
                    ? null
                    : () => _connect(h.address, fingerprint: h.fingerprint),
                onRemove: () => setState(() => widget.settings.forget(h)),
              ),
            if (_found.isEmpty && !_scanning)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 6),
                child: Text(
                  'Nothing found yet. On the other device open BMP, choose '
                  'Receive and press Start listening. Both must be on the same '
                  'Wi-Fi.',
                  key: const Key('nothing-found'),
                  style: sk.body,
                ),
              ),
            const SizedBox(height: 14),
            Row(
              children: [
                Expanded(
                  child: TextField(
                    key: const Key('address'),
                    controller: _address,
                    keyboardType: TextInputType.url,
                    autocorrect: false,
                    style: sk.body,
                    decoration: const InputDecoration(hintText: 'Or type an address'),
                    onSubmitted: _starting ? null : _connect,
                  ),
                ),
                const SizedBox(width: 10),
                SkIconButton(
                  key: const Key('connect'),
                  icon: Icons.arrow_forward_rounded,
                  label: 'Connect to this address',
                  primary: true,
                  onTap: _starting ? null : () => _connect(_address.text),
                ),
              ],
            ),
          ],
        ),
      ),
      SkCard(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (widget.platform.isPhone) ...[
              _quietToggle(),
              const SizedBox(height: 10),
              Text(
                'Android will ask to record the screen. That is its only way to '
                'share sound: BMP takes the audio and never looks at the picture. '
                'Calls are never captured.',
                style: sk.small,
              ),
            ] else
              Text(
                'Sends everything this PC plays. Your own speakers keep playing as '
                'they are.',
                style: sk.small,
              ),
          ],
        ),
      ),
    ];
  }

  Widget _quietToggle() => SkToggle(
        key: const Key('quiet'),
        title: 'Silence this phone while sending',
        subtitle: 'The other device still hears everything. Your volume comes back '
            'afterwards.',
        value: widget.settings.quiet,
        onChanged: (on) {
          setState(() => widget.settings.quiet = on);
          widget.settings.save();
          if (source.started) {
            unawaited(widget.platform.setQuiet(on));
          }
        },
      );

  Widget _connecting(BuildContext context) {
    final sk = Sk.of(context);
    final asking = source.sas.isNotEmpty;
    return SkCard(
      tone: SkCardTone.tinted,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(asking ? 'Same code over there?' : 'Connecting', style: sk.title),
          const SizedBox(height: 4),
          Text(source.hint, key: const Key('hint'), style: sk.body),
          const SizedBox(height: 16),
          if (asking)
            SasDigits(source.sas, key: const Key('sas'))
          else
            LinearProgressIndicator(
              minHeight: 8,
              color: sk.deep,
              backgroundColor: sk.track,
              borderRadius: BorderRadius.circular(4),
            ),
          const SizedBox(height: 18),
          SkButton(
            key: const Key('disconnect'),
            label: 'Cancel',
            icon: Icons.close_rounded,
            onTap: _disconnect,
          ),
        ],
      ),
    );
  }

  Widget _live(BuildContext context) {
    final sk = Sk.of(context);
    final s = source.state!;
    final rtt = s.rttMs < 0 ? 'measuring' : '${s.rttMs.toStringAsFixed(0)} ms away';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SkCard(
          tone: SkCardTone.tinted,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(s.hubName.isEmpty ? s.hub : s.hubName,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: sk.title),
                  ),
                  SkChip(
                    s.paused ? 'paused' : (s.idle ? 'waiting' : 'sending'),
                    key: const Key('capture-state'),
                    lit: !s.paused && !s.idle,
                  ),
                ],
              ),
              const SizedBox(height: 4),
              Text(source.hint, key: const Key('hint'), style: sk.body),
              const SizedBox(height: 16),
              SkMeter(level: s.paused || s.idle ? 0 : s.level, height: 26),
              const SizedBox(height: 18),
              Row(
                children: [
                  Expanded(
                    child: Builder(
                      builder: (context) => SkButton(
                        key: const Key('pause'),
                        label: s.paused ? 'Resume' : 'Pause',
                        icon: s.paused
                            ? Icons.play_arrow_rounded
                            : Icons.pause_rounded,
                        kind: SkButtonKind.primary,
                        big: true,
                        onTap: () {
                          final fx = FxLayer.of(context);
                          s.paused
                              ? fx.shards(context.anchor(), count: 5)
                              : fx.puff(context.anchor());
                          _pause(!s.paused);
                        },
                      ),
                    ),
                  ),
                  const SizedBox(width: 12),
                  SkButton(
                    key: const Key('disconnect'),
                    label: 'Stop',
                    icon: Icons.stop_rounded,
                    big: true,
                    onTap: _disconnect,
                  ),
                ],
              ),
              if (widget.platform.isPhone) ...[
                const SizedBox(height: 14),
                _quietToggle(),
              ],
            ],
          ),
        ),
        SkCard(
          child: Column(
            key: const Key('stats'),
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('Under the hood', style: sk.heading),
              const SizedBox(height: 6),
              Text(
                '${s.packetCount} packets · ${formatBytes(s.byteCount)} · ${s.codec}',
                style: sk.small,
              ),
              Text('$rtt · ${bufferingLabel(source.buffering)}',
                  key: const Key('buffering'), style: sk.small),
              Text('encode ${s.encodeMicros} µs/block · ${s.reconnects} reconnects',
                  style: sk.small),
              if (s.dropCount > 0)
                Text(
                  '${s.dropCount * 10} ms dropped because the network could not '
                  'keep up',
                  style: sk.small.copyWith(color: sk.accent),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

class _HubRow extends StatelessWidget {
  const _HubRow({
    super.key,
    required this.name,
    required this.detail,
    required this.icon,
    required this.onTap,
    this.onRemove,
  });

  final String name;
  final String detail;
  final IconData icon;
  final VoidCallback? onTap;
  final VoidCallback? onRemove;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: Row(
        children: [
          Expanded(
            child: Squashy(
              onTap: onTap,
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                decoration: BoxDecoration(
                  color: onTap == null ? sk.track : sk.page,
                  borderRadius: BorderRadius.circular(Sk.radius),
                  border: Border.all(color: sk.line, width: Sk.border),
                ),
                child: Row(
                  children: [
                    Icon(icon, color: sk.line),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(name,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: sk.heading),
                          Text(detail, style: sk.small),
                        ],
                      ),
                    ),
                    Icon(Icons.chevron_right_rounded, color: sk.ink),
                  ],
                ),
              ),
            ),
          ),
          if (onRemove != null) ...[
            const SizedBox(width: 8),
            SkIconButton(
              icon: Icons.close_rounded,
              label: 'Forget $name',
              size: 36,
              onTap: onRemove,
            ),
          ],
        ],
      ),
    );
  }
}
