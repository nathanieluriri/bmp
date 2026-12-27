/// The hub screen's model: start/stop, pairing decisions, per-source
/// mixing, and a polled snapshot of everything else.
///
/// It owns no widgets and reaches Rust only through [`BmpBackend`], so the whole
/// flow, including the approval sequence acceptance criterion 2 depends on, is
/// exercisable in `flutter test` with a fake.
library;

import 'dart:async';

import 'package:flutter/foundation.dart';

import 'backend.dart';
import 'models.dart';

class HubController extends ChangeNotifier {
  HubController(
    this._backend, {
    required this.storePath,
    this.name = 'BMP Hub',
    this.port = 48090,
    this.onStarted,
    this.onStopped,
    this.requirePairing = true,
    this.maxSources = 4,
    this.bufferMs = 80,
    this.identity = 'bmp-hub',
    this.recordPath = '',
    this.announce = true,
    this.pollInterval = const Duration(milliseconds: 400),
  });

  final BmpBackend _backend;

  /// Lets the platform keep the hub alive, for instance with a service.
  final Future<void> Function()? onStarted;
  final Future<void> Function()? onStopped;

  /// Where paired devices are remembered.
  final String storePath;
  String name;
  final int port;
  final bool requirePairing;
  final int maxSources;
  /// The playout buffer to aim for. The hub grows it by itself on a bad link.
  int bufferMs;
  final String identity;
  final bool announce;

  /// Diagnostic mode: capture the mix to this WAV instead of playing it. Empty
  /// means play normally.
  final String recordPath;
  final Duration pollInterval;

  /// The endpoint to open. Empty follows the system default.
  String preferredDevice = '';

  HubStateDto? _state;
  List<DeviceDto> _devices = const [];
  String? _error;
  bool _busy = false;
  bool _unreachable = false;
  Timer? _timer;

  HubStateDto? get state => _state;

  /// Live peers, newest last. Empty before the first poll.
  List<PeerDto> get peers => _state?.peers ?? const [];

  /// Pairings waiting on this screen.
  List<PendingDto> get pending => _state?.pending ?? const [];

  List<DeviceDto> get devices => _devices;

  String? get error => _error;

  bool get busy => _busy;

  bool get running => _state?.running ?? false;

  String get hint => _state == null
      ? 'Starting…'
      : (_error ?? hubHint(_state!));

  /// Start polling. Call once, after `start()` or at app launch.
  void startPolling() {
    _timer?.cancel();
    _timer = Timer.periodic(pollInterval, (_) => refresh());
    refresh();
  }

  void stopPolling() {
    _timer?.cancel();
    _timer = null;
  }

  /// One snapshot. Cheap and synchronous by design: Rust keeps the numbers, this
  /// only reads them.
  ///
  /// A successful poll deliberately does not clear [error]: a failed `start()` is
  /// still the thing the user needs to read while the status panel keeps working.
  /// Only the next command, or the bridge coming back after being unreachable,
  /// clears it.
  void refresh() {
    try {
      _state = _backend.hubState();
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

  Future<void> start() => _guard(() async {
        _state = await _backend.startHub(HubStartDto(
          port: port,
          name: name,
          storePath: storePath,
          requirePairing: requirePairing,
          maxSources: maxSources,
          bufferMs: bufferMs,
          device: preferredDevice,
          recordPath: recordPath,
          announce: announce,
          identity: identity,
        ));
        try {
          await onStarted?.call();
        } catch (_) {
          // Without the platform's half nothing would be audible.
          await _backend.stopHub();
          rethrow;
        }
      }, 'could not start the hub');

  Future<void> stop() => _guard(() async {
        _state = await _backend.stopHub();
        await onStopped?.call();
      }, 'could not stop the hub');

  /// Change the playout buffer. A running hub is reopened, because the output
  /// device's own period depends on it; connected devices reconnect by themselves.
  Future<void> setBufferMs(int ms) async {
    if (bufferMs == ms) {
      return;
    }
    bufferMs = ms;
    await _reopen();
  }

  Future<void> setDevice(String device) async {
    preferredDevice = device;
    await _reopen();
  }

  Future<void> _reopen() async {
    notifyListeners();
    if (running) {
      await stop();
      await start();
    }
  }

  Future<void> refreshDevices() => _guard(() async {
        _devices = _backend.listDevices();
      }, 'could not list output devices');

  void approve(String deviceId) => _command(() => _backend.approve(deviceId));

  void deny(String deviceId) => _command(() => _backend.deny(deviceId));

  void kick(String deviceId) => _command(() => _backend.kick(deviceId));

  void forget(String deviceId) => _command(() => _backend.forget(deviceId));

  /// Per-source volume, independent of Windows and of every other source
  /// (acceptance criterion 6).
  void setGain(String deviceId, double gain) =>
      _command(() => _backend.setPeerGain(deviceId, clampGain(gain)));

  void setMuted(String deviceId, bool muted) =>
      _command(() => _backend.setPeerMuted(deviceId, muted));

  /// Pause or resume one device. Takes effect here at once, and the device is asked
  /// to pause its player.
  void setHeld(String deviceId, bool held) =>
      _command(() => _backend.holdPeer(deviceId, held));

  void skip(String deviceId, {required bool forward}) =>
      _command(() => _backend.skipTrack(deviceId, forward: forward));

  void setAllMuted(bool muted) => _command(() {
        _backend.setAllMuted(muted);
        return true;
      });

  void setMasterGain(double gain) => _command(() {
        _backend.setMasterGain(clampGain(gain));
        return true;
      });

  /// Commands are synchronous in Rust; polling immediately after means the row
  /// moves without waiting for the next tick.
  void _command(bool Function() op) {
    _error = null;
    try {
      op();
    } catch (e) {
      _error = '$e';
    }
    refresh();
  }

  Future<void> _guard(Future<void> Function() op, String what) async {
    if (_busy) {
      return;
    }
    _busy = true;
    _error = null;
    notifyListeners();
    try {
      await op();
    } catch (e) {
      _error = '$what: $e';
    } finally {
      _busy = false;
      refresh();
    }
  }

  @override
  void dispose() {
    stopPolling();
    super.dispose();
  }
}
