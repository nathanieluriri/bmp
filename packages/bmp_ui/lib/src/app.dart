// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The whole app. Windows and Android both run this; what differs between them is
/// the [BmpPlatform] they pass in.
library;

import 'dart:async';
import 'dart:ui' show AppExitResponse;

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'art.dart';
import 'effects.dart';
import 'home_page.dart';
import 'hub_page.dart';
import 'intro.dart';
import 'platform.dart';
import 'settings.dart';
import 'settings_page.dart';
import 'source_page.dart';
import 'theme.dart';

class BmpApp extends StatelessWidget {
  const BmpApp({
    super.key,
    required this.backend,
    required this.platform,
    required this.deviceName,
    this.directory = '',
    this.identity = '',
    this.findAddress,
    this.startupError,
    this.intro = true,
  });

  final BmpBackend backend;
  final BmpPlatform platform;

  /// What other devices call this one.
  final String deviceName;

  /// Where pairings, keys and settings live. Empty keeps nothing.
  final String directory;

  /// The sender's secret, on systems that keep it themselves.
  final String identity;
  final Future<String> Function()? findAddress;
  final String? startupError;

  /// Play the opening animation.
  final bool intro;

  @override
  Widget build(BuildContext context) => MaterialApp(
        title: 'BMP',
        debugShowCheckedModeBanner: false,
        theme: Look.theme(),
        builder: (context, child) => FxLayer(child: child!),
        home: _Shell(app: this),
      );
}

class _Shell extends StatefulWidget {
  const _Shell({required this.app});

  final BmpApp app;

  @override
  State<_Shell> createState() => _ShellState();
}

enum _Place { home, send, play }

class _ShellState extends State<_Shell> with WidgetsBindingObserver {
  late final BmpSettings _settings;
  late final HubController _hub;
  late final SourceController _source;
  late _Place _place;
  bool _ready = false;
  late final bool _resumed;
  KnownHub? _goTo;
  bool _wasSending = false;
  String _sendingTo = '';
  HubNews _news = const HubNews();
  String _address = '';
  late final Future<void> _splash = app.platform.splashDone();

  BmpApp get app => widget.app;

  String _file(String name) => app.directory.isEmpty ? '' : '${app.directory}/$name';

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    Art.warmUp(context);
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _settings = BmpSettings(_file('bmp-settings.json'));
    _hub = HubController(
      app.backend,
      storePath: _file('bmp-peers.json'),
      name: app.deviceName,
      bufferMs: _settings.bufferMs,
      onStarted: () => app.platform.hubStarted(_address),
      onStopped: app.platform.hubStopped,
    )..preferredDevice = _settings.device;
    _source = SourceController(
      app.backend,
      identity: app.identity,
      deviceName: app.deviceName,
      platform: app.platform.isPhone ? 'android' : 'windows',
      storePath: _file('bmp-hubs.json'),
      loopback: !app.platform.isPhone,
    )..addListener(_onSource);
    _hub.addListener(_onHub);
    app.platform.onAnswer = (id, allow) {
      if (_hub.pending.any((p) => p.deviceId == id)) {
        allow ? _hub.approve(id) : _hub.deny(id);
      }
    };
    _hub.startPolling();
    _source.startPolling();
    if (!app.platform.isPhone && app.startupError == null) {
      _hub.refreshDevices();
    }
    // A service can outlive the window, and then this is a return, not a start.
    _place = _source.started
        ? _Place.send
        : _hub.running
            ? _Place.play
            : _Place.home;
    _resumed = _place != _Place.home;
    _ready = true;
    unawaited(_findAddress());
  }

  @override
  void dispose() {
    app.platform.onAnswer = null;
    WidgetsBinding.instance.removeObserver(this);
    _hub.dispose();
    _source.dispose();
    super.dispose();
  }

  /// A PC muted for sending must not stay mute after BMP is closed.
  @override
  Future<AppExitResponse> didRequestAppExit() async {
    if (_source.started) {
      await _source.disconnect().timeout(const Duration(seconds: 2), onTimeout: () {});
    }
    return AppExitResponse.exit;
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    switch (state) {
      case AppLifecycleState.resumed:
        _hub.startPolling();
        _source.startPolling();
        unawaited(_findAddress());
      case AppLifecycleState.paused:
        // Nobody is looking. The audio does not depend on this, but a running hub
        // still has to notice a device asking to play.
        if (!_hub.running) _hub.stopPolling();
        _source.stopPolling();
      default:
    }
  }

  Future<void> _findAddress() async {
    final found = await app.findAddress?.call() ?? '';
    if (mounted && found != _address) {
      setState(() => _address = found);
    }
  }

  /// The capture never outlives the sending, whichever side ended it.
  void _onSource() {
    final sending = _source.started;
    if (_wasSending && !sending) {
      unawaited(app.platform.stopCapture());
    }
    _wasSending = sending;
    final s = _source.state;
    final to = _source.live && s != null ? (s.hubName.isEmpty ? s.hub : s.hubName) : '';
    if (to != _sendingTo) {
      _sendingTo = to;
      unawaited(app.platform.sendingTo(to));
    }
    _follow();
  }

  void _onHub() {
    final joined = _hub.peers.where((p) => p.accepted).toList();
    final asking = _hub.pending.firstOrNull;
    final news = _hub.running
        ? HubNews(
            playing: [
              for (final p in joined)
                if (!p.stale && p.streaming && !p.held && !p.muted && !p.paused) p.name,
            ],
            held: joined.isNotEmpty && joined.every((p) => p.held),
            asking: asking?.name ?? '',
            code: asking?.sas ?? '',
            askingId: asking?.deviceId ?? '',
          )
        : const HubNews();
    if (news != _news) {
      _news = news;
      unawaited(app.platform.hubChanged(news));
    }
    _follow();
  }

  /// Something can still be starting when the user goes back to the question.
  void _follow() {
    if (_ready && _place == _Place.home) {
      if (_source.started) {
        _go(_Place.send);
      } else if (_hub.running) {
        _go(_Place.play);
      }
    }
  }

  Future<void> _startHub() async {
    if (_source.started) {
      await _source.disconnect();
      await app.platform.stopCapture();
    }
    await _findAddress();
    await _hub.start();
  }

  Future<void> _stopHub() async {
    if (_hub.running) {
      await _hub.stop();
    }
  }

  void _go(_Place place, {KnownHub? to}) => setState(() {
        _place = place;
        _goTo = to;
      });

  void _play() {
    _go(_Place.play);
    if (app.startupError == null) {
      unawaited(_startHub());
    }
  }

  void _openSettings() => Navigator.of(context).push(PageRouteBuilder<void>(
        transitionDuration: const Duration(milliseconds: 240),
        reverseTransitionDuration: const Duration(milliseconds: 200),
        pageBuilder: (_, _, _) => SettingsPage(
          hub: _hub,
          source: _source,
          platform: app.platform,
          settings: _settings,
        ),
        transitionsBuilder: (_, a, _, child) => _slide(child, a),
      )).then((_) {
        if (mounted) setState(() {});
      });

  static Widget _slide(Widget child, Animation<double> a) => FadeTransition(
        opacity: a,
        child: SlideTransition(
          position: Tween(begin: const Offset(0, 0.06), end: Offset.zero)
              .chain(CurveTween(curve: Curves.easeOutBack))
              .animate(a),
          child: child,
        ),
      );

  Widget _page() => switch (_place) {
        _Place.home => HomePage(
            key: const ValueKey(_Place.home),
            isPhone: app.platform.isPhone,
            last: _settings.hubs.firstOrNull,
            onLast: app.startupError != null
                ? null
                : () => _go(_Place.send, to: _settings.hubs.first),
            onSend: () => _go(_Place.send),
            onPlay: _play,
            onSettings: _openSettings,
            problem: app.startupError == null
                ? null
                : 'BMP could not load its audio engine: ${app.startupError}',
          ),
        _Place.send => SourcePage(
            key: const ValueKey(_Place.send),
            source: _source,
            platform: app.platform,
            settings: _settings,
            beforeStart: _stopHub,
            autoScan: app.startupError == null,
            goTo: _goTo,
            onBack: () => _go(_Place.home),
            onSettings: _openSettings,
          ),
        _Place.play => HubPage(
            key: const ValueKey(_Place.play),
            hub: _hub,
            localIp: _address,
            isPhone: app.platform.isPhone,
            onStart: _startHub,
            onBack: () => _go(_Place.home),
            onSettings: _openSettings,
          ),
      };

  @override
  Widget build(BuildContext context) {
    final page = ListenableBuilder(
      listenable: Listenable.merge([_hub, _source]),
      // While sound is moving, Back leaves the app and the sound keeps going.
      builder: (context, child) => PopScope(
        canPop: _place == _Place.home || _source.started || _hub.running,
        onPopInvokedWithResult: (popped, _) {
          if (!popped) _go(_Place.home);
        },
        child: child!,
      ),
      child: AnimatedSwitcher(
        duration: const Duration(milliseconds: 240),
        transitionBuilder: _slide,
        child: _page(),
      ),
    );
    return app.intro && !_resumed
        ? Intro(ready: _splash, child: page)
        : page;
  }
}
