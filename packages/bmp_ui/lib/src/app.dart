// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The whole app. Windows and Android both run this; what differs between them is
/// the [BmpPlatform] they pass in and which side opens first.
library;

import 'dart:async';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'controls.dart';
import 'effects.dart';
import 'hub_page.dart';
import 'platform.dart';
import 'settings.dart';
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

  @override
  Widget build(BuildContext context) => MaterialApp(
        title: 'BMP',
        debugShowCheckedModeBanner: false,
        theme: Sk.theme(Brightness.light),
        darkTheme: Sk.theme(Brightness.dark),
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

class _ShellState extends State<_Shell> with WidgetsBindingObserver {
  late final BmpSettings _settings;
  late final HubController _hub;
  late final SourceController _source;
  late bool _sending;
  bool _wasSending = false;
  String _address = '';

  BmpApp get app => widget.app;

  String _file(String name) => app.directory.isEmpty ? '' : '${app.directory}/$name';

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
    _hub.startPolling();
    _source.startPolling();
    if (!app.platform.isPhone && app.startupError == null) {
      _hub.refreshDevices();
    }
    // Whatever is already running (a service that outlived the window) wins over
    // the remembered side.
    _sending = _source.started ||
        !_hub.running && (_settings.sending ?? app.platform.isPhone);
    unawaited(_findAddress());
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _hub.dispose();
    _source.dispose();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    switch (state) {
      case AppLifecycleState.resumed:
        _hub.startPolling();
        _source.startPolling();
        unawaited(_findAddress());
      case AppLifecycleState.paused:
        // Nobody is looking. The audio does not depend on this.
        _hub.stopPolling();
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

  void _show(bool sending) {
    setState(() => _sending = sending);
    _settings
      ..sending = sending
      ..save();
  }

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 1080),
            child: ListView(
              padding: const EdgeInsets.fromLTRB(20, 16, 14, 24),
              children: [
                Padding(
                  padding: const EdgeInsets.only(right: 6, bottom: 18),
                  child: Row(
                    children: [
                      Text('BMP', style: sk.title.copyWith(fontSize: 28)),
                      const SizedBox(width: 18),
                      Expanded(
                        child: Align(
                          alignment: Alignment.centerRight,
                          child: ConstrainedBox(
                            constraints: const BoxConstraints(maxWidth: 340),
                            child: SkSegmented<bool>(
                              keyPrefix: 'send',
                              options: const [
                                (false, 'Receive', Icons.speaker_rounded),
                                (true, 'Send', Icons.cast_rounded),
                              ],
                              value: _sending,
                              onChanged: _show,
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
                if (app.startupError != null)
                  SkNote('BMP could not load its audio engine: ${app.startupError}',
                      key: const Key('startup-error')),
                if (_sending)
                  SourcePage(
                    source: _source,
                    platform: app.platform,
                    settings: _settings,
                    beforeStart: _stopHub,
                    autoScan: app.startupError == null,
                  )
                else
                  HubPage(
                    hub: _hub,
                    localIp: _address,
                    isPhone: app.platform.isPhone,
                    onStart: _startHub,
                    onChanged: () => _settings
                      ..bufferMs = _hub.bufferMs
                      ..device = _hub.preferredDevice
                      ..save(),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
