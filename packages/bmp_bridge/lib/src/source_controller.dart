/// The phone side: pair with a hub, hand it captured PCM, report health.
///
/// Audio capture is Android's job (`MediaProjection` + `AudioRecord` in Kotlin).
/// This class only receives finished blocks through [feed] and forwards them to
/// Rust, which encodes and sends them. Nothing here blocks, which matters because
/// [feed] is called from the capture callback.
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
    this.preferOpus = true,
    this.bitrate = 96000,
    this.approvalTimeout = const Duration(seconds: 2),
    this.pollInterval = const Duration(milliseconds: 500),
  });

  final BmpBackend _backend;

  /// Persisted label. Stable, because changing it changes the fingerprint the hub
  /// paired against.
  final String identity;

  /// What a hub lists this phone as. Set by the sender screen, read when a session
  /// starts, so a change takes effect at the next connect.
  String deviceName;
  final String platform;
  bool preferOpus;
  int bitrate;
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

  /// True only while the PC reports it is hearing this phone.
  ///
  /// This is a word about sound, not a permission. It must not gate capture: audio has to be
  /// flowing for the PC to confirm it, so waiting for this before capturing would guarantee it
  /// never turns true. [started] is the gate for that, and a screen may print "streaming" only
  /// for this.
  bool get live => _state != null && isLive(_state!.state);

  bool get started => _state?.running ?? false;

  /// The six digit code to compare with the PC. Empty until pairing gets that far.
  String get sas => _state?.sas ?? '';

  /// Rust's own sentence about why the session is not running, empty while it has not stopped.
  /// Item 7 wants a refusal and its reason on screen together, and the reason travels here
  /// rather than inside the state word.
  String get reason => _state?.error ?? '';

  String get hint {
    if (_error != null) {
      return _error!;
    }
    if (reason.isNotEmpty) {
      return reason;
    }
    return sourceStateHint(_state?.state ?? 'idle');
  }

  /// Seconds of streaming. One packet is 10 ms of audio, so the counter divides
  /// straight out.
  int get uptimeSeconds => _state == null ? 0 : _state!.packets.toInt() ~/ 100;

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

  /// Pair and begin. Returns false if the hub refused, with [error] set.
  Future<bool> connect(String hub, {int port = 0}) async {
    if (_busy) {
      return false;
    }
    _busy = true;
    _error = null;
    notifyListeners();
    try {
      _state = await _backend.startSource(SourceStartDto(
        hub: hub,
        port: port,
        name: deviceName,
        platform: platform,
        identity: identity,
        preferOpus: preferOpus,
        bitrate: bitrate,
        approvalTimeoutMs: BigInt.from(approvalTimeout.inMilliseconds),
      ));
      return true;
    } catch (e) {
      _error = 'could not pair with $hub: $e';
      return false;
    } finally {
      _busy = false;
      refresh();
    }
  }

  /// Called from the capture callback. Never blocks: Rust queues the audio and
  /// drops the oldest samples if the network stalls, and the queue depth it
  /// reports back is what [buffering] shows between polls.
  int _queueMs = 0;

  /// Milliseconds of captured audio still waiting to be sent.
  int get buffering => _queueMs;

  void feed(List<double> samples) {
    if (samples.isEmpty || !started) {
      return;
    }
    try {
      _queueMs = _backend.pushPcm(samples);
      _error = null;
    } catch (e) {
      _error = '$e';
    }
  }

  Future<void> disconnect() async {
    stopPolling();
    try {
      // Rust's stop already reports running:false / state "idle", and it carries
      // the final packet counts, so there is nothing to invent here.
      _state = await _backend.stopSource();
    } catch (e) {
      _error = '$e';
    }
    _queueMs = 0;
    notifyListeners();
  }

  Future<List<FoundHubDto>> browse(Duration timeout) async {
    try {
      return await _backend.scanHubs(timeout);
    } catch (e) {
      _error = 'discovery failed: $e';
      return const [];
    }
  }

  @override
  void dispose() {
    stopPolling();
    super.dispose();
  }
}
