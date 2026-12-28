// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// Play: this device's sound comes out of another. Pick a hub, compare the code, and see that audio is moving.
library;

import 'dart:async';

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
        FxLayer.of(context).linked(Rect.fromCenter(
            center: Offset(size.width / 2, size.height * 0.34), width: 320, height: 130));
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
        builder: (context, _) => Swap(
          child: source.live
              ? KeyedSubtree(key: const ValueKey('live'), child: _live())
              : source.started
                  ? KeyedSubtree(key: const ValueKey('connecting'), child: _connecting())
                  : KeyedSubtree(key: const ValueKey('idle'), child: _idle()),
        ),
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

  Widget _settingsButton() => RoundButton(
        key: const Key('settings'),
        icon: Art.gear,
        label: 'Settings',
        color: Look.card,
        beat: true, turn: 1.6, fx: (fx, box) => fx.open(box),
        onTap: widget.onSettings,
      );

  Widget _idle() {
    final state = source.state;
    final ended = source.error != null || (state?.error.isNotEmpty ?? false);
    final known = [
      for (final h in widget.settings.hubs)
        if (!_found.any((f) => f.fingerprint == h.fingerprint)) h,
    ];
    final phone = widget.platform.isPhone;
    return Stage(
      leading: widget.onBack == null
          ? null
          : RoundButton(
              key: const Key('back'),
              icon: Art.back,
              label: 'Back',
              color: Look.card,
              fx: (fx, box) => fx.back(box),
              onTap: widget.onBack,
            ),
      actions: [
        RoundButton(
          key: const Key('browse'),
          icon: Art.refresh,
          label: 'Look again',
          color: Look.card,
          busy: _scanning,
          fx: (fx, box) => fx.looked(box),
          onTap: _scan,
        ),
      ],
      children: [
        const SizedBox(height: 12),
        Text('Where should it play?', style: Look.display),
        const SizedBox(height: 8),
        Text('Tap the device you want to hear it on.',
            style: Look.body.copyWith(color: Look.dim)),
        const SizedBox(height: 20),
        ..._notes,
        if (ended) Note(source.hint, key: const Key('ended')),
        for (final h in _found)
          Arrive(
            key: ValueKey('found-${h.fingerprint}'),
            fx: (fx, box) => fx.landed(box),
            child: _Pick(
              key: Key('hub-${h.host}:${h.port}'),
              name: h.name,
              detail: h.compatible
                  ? 'Ready. Tap to play here.'
                  : 'Has another BMP version. Update both devices.',
              isPhone: !phone,
              onTap: _starting || !h.compatible
                  ? null
                  : () => _connect('${h.host}:${h.port}', fingerprint: h.fingerprint),
            ),
          ),
        for (final h in known)
          _Pick(
            key: Key('known-${h.address}'),
            name: h.name,
            detail: 'Used before. Tap to try.',
            isPhone: !phone,
            onTap: _starting
                ? null
                : () => _connect(h.address, fingerprint: h.fingerprint),
          ),
        if (_found.isEmpty) ...[
          if (known.isEmpty) ...[
            const SizedBox(height: 8),
            SoundPath(fromPhone: phone, mode: SoundPathMode.calling),
          ],
          const SizedBox(height: 8),
          Text('Looking for your other device',
              key: Key(_scanning ? 'looking' : 'nothing-found'),
              textAlign: TextAlign.center,
              style: Look.title),
          const SizedBox(height: 16),
          const Steps([
            'Take your other device',
            'Open BMP on it, on the same Wi-Fi',
            'Tap Listen',
          ]),
        ],
        const SizedBox(height: 14),
        if (_typing)
          Row(
            children: [
              Expanded(
                child: Builder(builder: (context) => TextField(
                  key: const Key('address'),
                  controller: _address,
                  autofocus: _typing,
                  keyboardType: TextInputType.url,
                  autocorrect: false,
                  style: Look.body,
                  decoration: const InputDecoration(
                      hintText: 'The numbers it shows, like 192.168.1.20'),
                  onTap: () => FxLayer.of(context).open(context.box),
                  onChanged: (_) => FxLayer.of(context).ticks(
                      context.box.centerRight - const Offset(16, 0),
                      radius: 6),
                  onSubmitted: _starting ? null : _connect,
                )),
              ),
              const SizedBox(width: 12),
              RoundButton(
                key: const Key('connect'),
                icon: Art.forward,
                label: 'Connect to this address',
                color: Look.deep,
                size: 54,
                fx: (fx, box) => fx.skip(box, forward: true),
                onTap: _starting ? null : () => _connect(_address.text),
              ),
            ],
          )
        else
          Center(
            child: Pressable(
              key: const Key('type-address'),
              onTap: () => setState(() => _typing = true),
              child: Padding(
                padding: const EdgeInsets.all(14),
                child: Text('Can\'t see your device?',
                    style: Look.body.copyWith(color: Look.accent)),
              ),
            ),
          ),
        const SizedBox(height: 18),
        if (phone)
          Text(
            'Android will ask to share your screen. That is only how it shares sound: '
            'BMP never sees your screen or your calls.',
            textAlign: TextAlign.center,
            style: Look.small,
          ),
      ],
    );
  }

  Widget _connecting() {
    final asking = source.sas.isNotEmpty;
    return Stage(
      align: MainAxisAlignment.center,
      dockSurface: false,
      dock: PillButton(
        key: const Key('disconnect'),
        label: 'Cancel',
        beat: true,
        fx: (fx, box) => fx.refused(box),
        onTap: _disconnect,
      ),
      children: [
        ..._notes,
        SoundPath(
          fromPhone: widget.platform.isPhone,
          toPhone: !widget.platform.isPhone,
          mode: SoundPathMode.meeting,
        ),
        const SizedBox(height: 30),
        Text(asking ? 'Same numbers?' : 'Connecting',
            textAlign: TextAlign.center, style: Look.display),
        const SizedBox(height: 10),
        Text(source.hint,
            key: const Key('hint'),
            textAlign: TextAlign.center,
            style: Look.body.copyWith(color: Look.dim)),
        const SizedBox(height: 28),
        if (asking)
          SasDigits(source.sas, key: const Key('sas')),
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
      align: MainAxisAlignment.spaceEvenly,
      actions: [_settingsButton()],
      dock: Row(
        mainAxisAlignment: MainAxisAlignment.spaceEvenly,
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          _Captioned(
            caption: 'Stop',
            child: RoundButton(
              key: const Key('disconnect'),
              icon: Art.stop,
              label: 'Stop playing there',
              color: Look.track,
              size: 60,
              beat: true,
              fx: (fx, box) => fx.stop(box),
              onTap: _disconnect,
            ),
          ),
          _Captioned(
            caption: s.paused ? 'Resume' : 'Pause',
            child: RoundButton.coin(
              key: const Key('pause'),
              plays: s.paused,
              label: s.paused ? 'Resume' : 'Pause',
              color: Look.play,
              size: 88,
              fx: (fx, box) => s.paused ? fx.resume(box) : fx.pause(box),
              onTap: () => _pause(!s.paused),
            ),
          ),
          _Captioned(
            caption: quiet ? 'Unmute here' : 'Mute here',
            child: RoundButton(
              key: const Key('quiet'),
              icon: quiet ? Art.muted : Art.speaker,
              label: quiet
                  ? 'Play on this $here too'
                  : 'Mute this $here',
              active: quiet,
              color: Look.track,
              size: 60,
              fx: (fx, box) => quiet ? fx.resume(box) : fx.pause(box),
              onTap: _toggleQuiet,
            ),
          ),
        ],
      ),
      children: [
        ..._notes,
        SoundPath(
          fromPhone: widget.platform.isPhone,
          toPhone: !widget.platform.isPhone,
          mode: silent ? SoundPathMode.still : SoundPathMode.flowing,
          level: s.level,
        ),
        Column(
          children: [
            Text(
              s.paused
                  ? 'Paused'
                  : s.idle
                      ? 'Connected. Now play a song.'
                      : 'Playing on',
              key: const Key('capture-state'),
              textAlign: TextAlign.center,
              style: Look.body.copyWith(color: silent ? Look.dim : Look.accent),
            ),
            const SizedBox(height: 4),
            Text(name,
                maxLines: 2,
                textAlign: TextAlign.center,
                overflow: TextOverflow.ellipsis,
                style: Look.display),
            const SizedBox(height: 26),
            Waveform(level: silent ? 0 : s.level, height: 56, color: Look.accent),
            const SizedBox(height: 26),
            _Signal(sendQuality(s), key: const Key('signal')),
            if (s.quietRefused)
              _small(
                  'This PC cannot go quiet by itself. Install the free VB-CABLE, '
                  'then choose "CABLE Input" as the speaker in Windows.',
                  key: const Key('quiet-refused'),
                  color: Look.warn)
            else if (quiet && (widget.platform.isPhone || s.silentHere))
              _small('This $here is muted. Its sound comes back when you stop.',
                  key: const Key('silent-here')),
            if (s.dropCount > 0)
              _small('The Wi-Fi could not keep up for ${formatMs(s.dropCount * 10)}.',
                  key: const Key('dropped'), color: Look.warn),
          ],
        ),
      ],
    );
  }

  Widget _small(String text, {required Key key, Color color = Look.dim}) => Padding(
        padding: const EdgeInsets.only(top: 14),
        child: Text(text,
            key: key,
            textAlign: TextAlign.center,
            style: Look.small.copyWith(color: color)),
      );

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
        width: 88,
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
      'fair Wi-Fi' => Look.listen,
      'weak Wi-Fi' => Look.warn,
      _ => Look.dim,
    };
    final words = switch (quality) {
      'measuring' => 'Checking the Wi-Fi',
      'weak Wi-Fi' => 'Weak Wi-Fi. Move closer to the router if it stutters.',
      _ => '${quality[0].toUpperCase()}${quality.substring(1)}',
    };
    return Row(
      mainAxisAlignment: MainAxisAlignment.center,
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

/// A device to tap.
class _Pick extends StatelessWidget {
  const _Pick({
    super.key,
    required this.name,
    required this.detail,
    required this.isPhone,
    required this.onTap,
  });

  final String name;
  final String detail;
  final bool isPhone;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) => Panel(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
        child: DeviceRow(
          name: name,
          detail: detail,
          isPhone: isPhone,
          fx: (fx, box) => fx.picked(box),
          onTap: onTap,
          trailing: Opacity(
            opacity: onTap == null ? 0.3 : 1,
            child: const Coin(plays: true, yellow: false, size: 48),
          ),
        ),
      );
}
