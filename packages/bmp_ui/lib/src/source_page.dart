// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The sending side: pick a hub, compare the code, and see that audio is moving.
library;

import 'dart:async';
import 'dart:math' as math;

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'art.dart';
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
    this.onBack,
    this.onSettings,
    this.autoScan = true,
    this.goTo,
  });

  final SourceController source;
  final BmpPlatform platform;
  final BmpSettings settings;

  /// Lets the shell stop the hub first: a device is one or the other.
  final Future<void> Function()? beforeStart;
  final VoidCallback? onBack;
  final VoidCallback? onSettings;
  final bool autoScan;

  /// Connect here straight away instead of asking.
  final KnownHub? goTo;

  @override
  State<SourcePage> createState() => _SourcePageState();
}

class _SourcePageState extends State<SourcePage> {
  final _address = TextEditingController();
  List<FoundHubDto> _found = const [];
  bool _scanning = false;
  bool _starting = false;
  bool _wasLive = false;
  bool _typing = false;
  String? _notice;
  Timer? _rescan;

  /// Devices come and go, so the list keeps itself fresh while it is shown.
  static const _rescanEvery = Duration(seconds: 6);

  SourceController get source => widget.source;

  @override
  void initState() {
    super.initState();
    _wasLive = source.live;
    source.addListener(_onSource);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final to = widget.goTo;
      if (to != null && !source.started) {
        unawaited(_connect(to.address, fingerprint: to.fingerprint).then((_) => _scan()));
      } else if (widget.autoScan) {
        _scan();
      }
    });
    if (widget.autoScan) {
      _rescan = Timer.periodic(_rescanEvery, (_) {
        if (!_starting) _scan();
      });
    }
  }

  @override
  void dispose() {
    _rescan?.cancel();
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
        FxLayer.of(context).snap(Offset(size.width / 2, size.height * 0.34));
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
  Widget build(BuildContext context) => ListenableBuilder(
        listenable: Listenable.merge([source, widget.platform]),
        builder: (context, _) => source.live
            ? _live()
            : source.started
                ? _connecting()
                : _idle(),
      );

  List<Widget> get _notes => [
        if (widget.platform.captureError case final error?)
          Note(error,
              key: const Key('capture-error'),
              onDismiss: widget.platform.clearCaptureError),
        if (_notice case final notice?)
          Note(notice,
              key: const Key('notice'),
              onDismiss: () => setState(() => _notice = null)),
      ];

  Widget _settingsButton() => GlassButton(
        key: const Key('settings'),
        icon: Icons.settings_rounded,
        label: 'Settings',
        onTap: widget.onSettings,
      );

  Widget _idle() {
    final state = source.state;
    final ended = source.error != null || (state?.error.isNotEmpty ?? false);
    final known = [
      for (final h in widget.settings.hubs)
        if (!_found.any((f) => f.fingerprint == h.fingerprint)) h,
    ];
    final there = Art.device(!widget.platform.isPhone);
    return Stage(
      color: Look.teal,
      leading: widget.onBack == null
          ? null
          : GlassButton(
              key: const Key('back'),
              icon: Icons.arrow_back_rounded,
              label: 'Back',
              onTap: widget.onBack,
            ),
      actions: [
        GlassButton(
          key: const Key('browse'),
          icon: Icons.refresh_rounded,
          label: 'Look again',
          busy: _scanning,
          onTap: _scan,
        ),
      ],
      children: [
        const SizedBox(height: 20),
        Text('Choose a device', style: Look.display),
        const SizedBox(height: 8),
        Text('Both devices need BMP open and the same Wi-Fi.',
            style: Look.body.copyWith(color: Look.dim)),
        const SizedBox(height: 20),
        ..._notes,
        if (ended) Note(source.hint, key: const Key('ended')),
        for (final h in _found)
          DeviceRow(
            key: Key('hub-${h.host}:${h.port}'),
            name: h.name,
            detail: h.compatible
                ? 'Ready to play'
                : 'Runs another BMP version. Update both devices.',
            art: there,
            onTap: _starting || !h.compatible
                ? null
                : () => _connect('${h.host}:${h.port}', fingerprint: h.fingerprint),
          ),
        for (final h in known)
          DeviceRow(
            key: Key('known-${h.address}'),
            name: h.name,
            detail: 'Used before',
            art: there,
            onTap: _starting
                ? null
                : () => _connect(h.address, fingerprint: h.fingerprint),
          ),
        if (_found.isEmpty)
          Panel(
            child: Text(
              _scanning
                  ? 'Looking for devices on your Wi-Fi.'
                  : 'Nothing found yet. On the other device, open BMP and choose '
                      '"On this ${widget.platform.isPhone ? 'PC' : 'phone'}". '
                      'It shows up here by itself.',
              key: Key(_scanning ? 'looking' : 'nothing-found'),
              style: Look.body,
            ),
          ),
        const SizedBox(height: 18),
        if (_typing || (_found.isEmpty && known.isEmpty && !_scanning))
          Row(
            children: [
              Expanded(
                child: TextField(
                  key: const Key('address'),
                  controller: _address,
                  autofocus: _typing,
                  keyboardType: TextInputType.url,
                  autocorrect: false,
                  style: Look.body,
                  decoration: const InputDecoration(
                      hintText: 'Or type the address it shows'),
                  onSubmitted: _starting ? null : _connect,
                ),
              ),
              const SizedBox(width: 12),
              RoundButton(
                key: const Key('connect'),
                icon: Icons.arrow_forward_rounded,
                label: 'Connect to this address',
                primary: true,
                onTap: _starting ? null : () => _connect(_address.text),
              ),
            ],
          )
        else
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton.icon(
              key: const Key('type-address'),
              onPressed: () => setState(() => _typing = true),
              style: TextButton.styleFrom(foregroundColor: Look.dim),
              icon: const Icon(Icons.keyboard_rounded, size: 20),
              label: Text('Not in the list? Type its address',
                  style: Look.body.copyWith(color: Look.dim)),
            ),
          ),
        const SizedBox(height: 18),
        Text(
          widget.platform.isPhone
              ? 'Android asks to share the screen because that is how it shares '
                  'sound. BMP only takes the sound, and never calls.'
              : 'Sends everything this PC plays. Your own speakers keep playing as '
                  'they are.',
          style: Look.small,
        ),
      ],
    );
  }

  Widget _connecting() {
    final asking = source.sas.isNotEmpty;
    return Stage(
      color: Look.teal,
      align: MainAxisAlignment.center,
      dock: PillButton(
        key: const Key('disconnect'),
        label: 'Cancel',
        onTap: _disconnect,
      ),
      children: [
        ..._notes,
        const _Pair(),
        const SizedBox(height: 18),
        Text(asking ? 'Do the numbers match?' : 'Connecting',
            textAlign: TextAlign.center, style: Look.display),
        const SizedBox(height: 10),
        Text(source.hint,
            key: const Key('hint'),
            textAlign: TextAlign.center,
            style: Look.body.copyWith(color: Look.dim)),
        const SizedBox(height: 28),
        if (asking)
          SasDigits(source.sas, key: const Key('sas'))
        else
          const Center(
            child: SizedBox(
              width: 160,
              child: LinearProgressIndicator(
                minHeight: 4,
                color: Look.ink,
                backgroundColor: Color(0x33FFFFFF),
                borderRadius: BorderRadius.all(Radius.circular(2)),
              ),
            ),
          ),
      ],
    );
  }

  Widget _live() {
    final s = source.state!;
    final name = s.hubName.isEmpty ? s.hub : s.hubName;
    final here = widget.platform.isPhone ? 'phone' : 'PC';
    final quiet = widget.settings.quiet && !s.quietRefused;
    final silent = s.paused || s.idle;
    return Stage(
      color: Look.of(name),
      align: MainAxisAlignment.spaceEvenly,
      actions: [_settingsButton()],
      dock: Row(
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          _Captioned(
            caption: 'Stop',
            child: RoundButton(
              key: const Key('disconnect'),
              icon: Icons.stop_rounded,
              label: 'Stop sending',
              size: 56,
              onTap: _disconnect,
            ),
          ),
          _Captioned(
            caption: s.paused ? 'Resume' : 'Pause',
            child: FromHere(
              builder: (context, fx, at) => RoundButton(
                key: const Key('pause'),
                icon: s.paused ? Icons.play_arrow_rounded : Icons.pause_rounded,
                label: s.paused ? 'Resume' : 'Pause',
                primary: true,
                size: 64,
                onTap: () {
                  s.paused ? fx.shards(at(), count: 5) : fx.puff(at());
                  _pause(!s.paused);
                },
              ),
            ),
          ),
          _Captioned(
            caption: quiet ? 'Silent here' : 'Also here',
            child: RoundButton(
              key: const Key('quiet'),
              icon: quiet ? Icons.volume_off_rounded : Icons.volume_up_rounded,
              label: quiet
                  ? 'Play on this $here too'
                  : 'Silence this $here while sending',
              active: quiet,
              size: 56,
              onTap: _toggleQuiet,
            ),
          ),
        ],
      ),
      children: [
        ..._notes,
        Center(
          child: Floating(
            moving: !silent,
            child: ArtImage(Art.device(!widget.platform.isPhone), size: math.min(340, MediaQuery.sizeOf(context).height * 0.4)),
          ),
        ),
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
        Text(name,
            maxLines: 1, overflow: TextOverflow.ellipsis, style: Look.display),
        const SizedBox(height: 6),
        Text(
          s.paused
              ? 'Paused'
              : s.idle
                  ? 'Connected. Play something and it comes out over there.'
                  : 'Playing there now',
          key: const Key('capture-state'),
          style: Look.body.copyWith(color: silent ? Look.dim : Look.accent),
        ),
        const SizedBox(height: 10),
        _Signal(sendQuality(s), key: const Key('signal')),
        const SizedBox(height: 26),
        Waveform(level: silent ? 0 : s.level, height: 56),
        if (s.quietRefused) ...[
          const SizedBox(height: 20),
          Text(
              'Muting this PC would silence the other device too. '
              'Try a plug in its headphone jack.',
              key: const Key('quiet-refused'),
              style: Look.small.copyWith(color: Look.warn)),
        ] else if (quiet && (widget.platform.isPhone || s.silentHere)) ...[
          const SizedBox(height: 20),
          Text('This $here is silent. Its sound comes back when you stop.',
              key: const Key('silent-here'), style: Look.small),
        ],
        if (s.dropCount > 0) ...[
          const SizedBox(height: 20),
          Text('The Wi-Fi could not keep up for ${formatMs(s.dropCount * 10)}.',
              key: const Key('dropped'),
              style: Look.small.copyWith(color: Look.warn)),
        ],
          ],
        ),
      ],
    );
  }

  void _toggleQuiet() {
    // After a refusal the setting is still on, and a tap is another try.
    final again = source.state?.quietRefused ?? false;
    final on = again || !widget.settings.quiet;
    setState(() => widget.settings.quiet = on);
    widget.settings.save();
    unawaited(widget.platform.setQuiet(on));
  }
}

/// A dock button with its word under it, so nobody has to guess what an icon does.
class _Captioned extends StatelessWidget {
  const _Captioned({required this.caption, required this.child});

  final String caption;
  final Widget child;

  @override
  Widget build(BuildContext context) => SizedBox(
        width: 72,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            child,
            const SizedBox(height: 6),
            ExcludeSemantics(
              child: Text(caption,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  textAlign: TextAlign.center,
                  style: Look.small.copyWith(color: Look.ink)),
            ),
          ],
        ),
      );
}

/// The Wi-Fi in one word and a coloured dot.
class _Signal extends StatelessWidget {
  const _Signal(this.quality, {super.key});

  final String quality;

  @override
  Widget build(BuildContext context) {
    final color = switch (quality) {
      'good Wi-Fi' => Look.accent,
      'fair Wi-Fi' => const Color(0xFFFFD27A),
      'weak Wi-Fi' => Look.warn,
      _ => Look.dim,
    };
    final words = switch (quality) {
      'measuring' => 'Checking the Wi-Fi',
      'weak Wi-Fi' => 'Weak Wi-Fi. Move closer to the router if it stutters.',
      _ => '${quality[0].toUpperCase()}${quality.substring(1)}',
    };
    return Row(
      children: [
        Container(
          width: 8,
          height: 8,
          decoration: BoxDecoration(shape: BoxShape.circle, color: color),
        ),
        const SizedBox(width: 8),
        Flexible(child: Text(words, style: Look.small.copyWith(color: color))),
      ],
    );
  }
}

/// The two devices, held together by the rings.
class _Pair extends StatelessWidget {
  const _Pair();

  @override
  Widget build(BuildContext context) => const FittedBox(
        fit: BoxFit.scaleDown,
        child: SizedBox(
          width: 350,
          height: 220,
          child: Stack(
            children: [
              Positioned(
                  left: 128,
                  top: 0,
                  child: Floating(child: ArtImage(Art.laptop, size: 220))),
              Positioned(
                  left: -8,
                  top: 12,
                  child: Floating(shift: 0.4, child: ArtImage(Art.phone, size: 200))),
              Positioned(
                  left: 122,
                  top: 118,
                  child: Floating(shift: 0.7, child: ArtImage(Art.rings, size: 96))),
            ],
          ),
        ),
      );
}
