/// The sending side: find a hub, connect, pause, report health.
///
/// Audio never passes through here. The platform's capture thread hands it to Rust
/// directly, and Rust pairs, encodes, sends and reconnects on its own.
library;

import 'dart:async';

import 'package:flutter/foundation.dart';

import 'backend.dart';
import 'models.dart';

class SourceController extends ChangeNotifier {
  SourceController(
    this._backend, {
    required this.identity,
    this.deviceName = 'Phone',
    this.platform = 'android',
    this.storePath = '',
    this.loopback = false,
    this.preferOpus = true,
    this.bitrate = 160000,
    this.approvalTimeout = const Duration(minutes: 2),
    this.pollInterval = const Duration(milliseconds: 250),
  });

  final BmpBackend _backend;

  /// Persisted label. Stable, because changing it changes the fingerprint the hub
  /// paired against.
  final String identity;
  final String deviceName;
  final String platform;

  /// Where known hubs and their keys are remembered.
  final String storePath;

  /// Rust captures this computer's own output. Phones capture natively instead.
  final bool loopback;
  final bool preferOpus;
  final int bitrate;
  final Duration approvalTimeout;
  final Duration pollInterval;

  SourceStateDto? _state;
  String? _error;
  bool _busy = false;
  bool _unreachable = false;
  Timer? _timer;

  SourceStateDto? get state => _state;

  String? get error => _error;

  bool get busy => _busy;

  bool get live => _state != null && isLive(_state!.state);

  bool get started => _state?.running ?? false;

  bool get paused => _state?.paused ?? false;

  /// The six digit code to compare with the hub. Empty until pairing gets that far.
  String get sas => _state?.sas ?? '';

  /// Milliseconds of captured audio still waiting to be sent.
  int get buffering => _state?.queueDepthMs ?? 0;

  String get hint {
    final s = _state;
    if (_error != null) {
      return _error!;
    }
    if (s == null) {
      return sourceStateHint('idle');
    }
    if (s.error.isNotEmpty) {
      return s.error;
    }
    if (live && s.paused) {
      return 'Paused.';
    }
    if (live && s.idle) {
      return 'Connected. Play something and it comes out over there.';
    }
    return sourceStateHint(s.state);
  }

  /// Seconds of audio sent. One packet is 10 ms.
  int get uptimeSeconds => _state == null ? 0 : _state!.packetCount ~/ 100;

  void startPolling() {
    _timer?.cancel();
    _timer = Timer.periodic(pollInterval, (_) => refresh());
    refresh();
  }

  void stopPolling() {
    _timer?.cancel();
    _timer = null;
  }

  /// See [`HubController.refresh`] for why a good poll does not clear [error].
  void refresh() {
    try {
      _state = _backend.sourceState();
      if (_unreachable) {
        _unreachable = false;
        _error = null;
      }
    } catch (e) {
      _unreachable = true;
      _error = '$e';
    }
    notifyListeners();
  }

  /// Start connecting. Returns false if it could not even begin, with [error] set;
  /// everything after that shows up in [state].
  Future<bool> connect(String hub, {int port = 0, String fingerprint = ''}) async {
    if (_busy) {
      return false;
    }
    _busy = true;
    _error = null;
    notifyListeners();
    try {
      if (_state != null && !started) {
        // A refused or ended session still occupies its slot.
        try {
          await _backend.stopSource();
        } catch (_) {}
      }
      _state = await _backend.startSource(SourceStartDto(
        hub: hub,
        port: port,
        name: deviceName,
        platform: platform,
        identity: identity,
        preferOpus: preferOpus,
        bitrate: bitrate,
        approvalTimeoutMs: BigInt.from(approvalTimeout.inMilliseconds),
        storePath: storePath,
        expectFingerprint: fingerprint,
        loopback: loopback,
      ));
      return true;
    } catch (e) {
      _error = 'could not connect to $hub: $e';
      return false;
    } finally {
      _busy = false;
      refresh();
    }
  }

  /// Instant on both ends: the hub drops what it had queued.
  void setPaused(bool on) {
    try {
      _backend.pauseSource(on);
    } catch (e) {
      _error = '$e';
    }
    refresh();
  }

  Future<void> disconnect() async {
    try {
      _state = await _backend.stopSource();
      _error = null;
    } catch (e) {
      _error = '$e';
    }
    notifyListeners();
  }

  Future<List<FoundHubDto>> browse(Duration timeout) async {
    try {
      return await _backend.scanHubs(timeout);
    } catch (e) {
      _error = 'discovery failed: $e';
      notifyListeners();
      return const [];
    }
  }

  @override
  void dispose() {
    stopPolling();
    super.dispose();
  }
}
