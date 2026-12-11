/// The desktop hub screen's model: start/stop, pairing decisions, per-source
/// mixing, and a polled snapshot of everything else.
///
/// It owns no widgets and reaches Rust only through [`BmpBackend`], so the whole
/// flow — including the approval sequence acceptance criterion 2 depends on — is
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
    this.requirePairing = true,
    this.maxSources = 4,
    this.bufferMs = 80,
    this.identity = 'bmp-hub',
    this.recordPath = '',
    this.announce = true,
    this.pollInterval = const Duration(milliseconds: 400),
  });

  final BmpBackend _backend;

  /// Where paired phones are remembered. Given by the app's documents dir.
  final String storePath;

  /// Staged until the hub next starts, which is what the settings pane says on
  /// the rows that need it.
  String name;
  int port;
  bool requirePairing;
  int maxSources;
  int bufferMs;
  final String identity;
  bool announce;

  /// The balanced target the toggle returns to when low-latency mode is off.
  static const int defaultBufferMs = 80;

  /// The tight target for low-latency mode. Below the Rust-side default, so
  /// `start_hub` also shrinks the output callback period and the phone drops
  /// its in-band FEC — one switch, retuned end to end.
  static const int lowLatencyBufferMs = 40;

  /// Whether the hub is running with a sub-default (low-latency) buffer.
  bool get lowLatency => bufferMs < defaultBufferMs;

  /// Diagnostic mode: capture the mix to this WAV instead of playing it. Empty
  /// means play normally. Needs a restart.
  String recordPath;
  final Duration pollInterval;

  /// The endpoint to open. Empty means the system default. Restart required.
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

  String _logPath = '';

  /// Starts this process's log file and remembers where it landed. Call it once at launch:
  /// asking twice answers the same, and an empty answer means there is no file.
  String openLog() => _logPath = _backend.initLogging('');

  /// Where the log is. Empty means this process could not write one, which is what a screen
  /// has to know before it offers a debug switch that would do nothing.
  String get logPath => _logPath;

  /// Turns the pairing chatter in the log on and off. Answers false when there is no log.
  bool setDebugLog(bool on) => _backend.setDebugLog(on);

  /// Copies the log and its rotations into [dir] and returns the copy of the live file.
  /// Throws when there is nothing to copy, so the screen can say so instead of lying.
  String exportLog(String dir) => _backend.exportLog(dir);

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
      }, 'could not start the hub');

  Future<void> stop() => _guard(() async {
        _state = await _backend.stopHub();
      }, 'could not stop the hub');

  /// Switch between the balanced and low-latency playout buffers. Restarting
  /// reopens the engine, so both the smaller jitter buffer and the smaller
  /// output callback period take effect immediately rather than on the next
  /// manual start. If the hub is not running this only stages the setting.
  Future<void> setLowLatency(bool on) async {
    if (lowLatency == on) {
      return;
    }
    bufferMs = on ? lowLatencyBufferMs : defaultBufferMs;
    if (!running) {
      notifyListeners();
      return;
    }
    await stop();
    await start();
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
