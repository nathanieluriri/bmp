// The phone's adapter: the one file that sees both the bridge and the design
// system. Nothing under lib/ui imports bmp_bridge, and no screen reads a DTO, so
// this is where a snapshot becomes a model and a callback becomes a call.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use

import 'dart:async';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:bmp_ui/bmp_ui.dart' show BmpHealth;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show Clipboard, ClipboardData;

import 'capture.dart';
import 'source_page.dart' show splitHub;
import 'ui/phone_app.dart';
import 'ui/view_models.dart';

/// What the app on a phone can actually honour. Every one of these switches has a
/// control on a screen, and none of them has a call in this build: Android keeps
/// the wake lock, the hub owns reconnection, and the buffer is fixed at 48 kHz by
/// the capture. They stay in the design (a preview and the UI tests still see the
/// whole of it) and go out of the shipped app, so nobody is offered a control that
/// does nothing.
const BmpPhoneFeatures shippedPhoneFeatures = BmpPhoneFeatures(
  keepAwake: false,
  battery: false,
  autoReconnect: false,
  counters: false,
  buffer: false,
  hubAddress: false,
  pairedList: false,
  reset: false,
);

/// How long a meter holds a peak after the phone was last that loud. Nothing in
/// the backend remembers it, and a bar that only shows this instant looks broken
/// during a quiet stretch.
const Duration _peakHold = Duration(seconds: 3);

/// The four quality names, in the order the picker lists them, as bitrates in
/// kbit/s. `SourceStartDto.bitrate` is the only thing a phone can ask for.
const List<int> _qualityKbit = [64, 96, 128, 256];

/// How much of the log a copy button takes, counting from the end. Enough for a
/// minute of counters and the state changes around a fault.
const int _logShareChars = 50000;

/// Loudness of one capture block. The peak is a max, which pins the meter to the
/// loudest sample; this is the block's own energy, which is what a bar should be.
double rmsOf(Float32List samples) {
  if (samples.isEmpty) {
    return 0;
  }
  var sum = 0.0;
  for (final s in samples) {
    sum += s * s;
  }
  return math.sqrt(sum / samples.length);
}

/// The phone screen, driven by a [`SourceController`] and the Android capture.
class SourceView extends StatefulWidget {
  const SourceView({
    super.key,
    required this.source,
    this.capture,
    this.startupError,
    this.scanTime = const Duration(seconds: 2),
    this.features = const BmpPhoneFeatures(),
  });

  final SourceController source;

  /// Null on a platform with no capture path (desktop preview, tests).
  final AudioCapture? capture;
  final String? startupError;
  final Duration scanTime;
  final BmpPhoneFeatures features;

  @override
  State<SourceView> createState() => _SourceViewState();
}

class _SourceViewState extends State<SourceView> {
  BmpPane _pane = BmpPane.home;

  List<BmpFoundPc> _pcs = const [];
  bool _scanning = false;
  bool _searched = false;

  bool _capturing = false;
  bool _captureAvailable = true;
  String? _captureError;

  String? _addressError;

  /// What this phone last asked to connect to, for the seconds before the first
  /// snapshot comes back with a hub in it.
  String? _asked;

  double _level = 0;
  double _peak = 0;
  DateTime? _peakAt;
  int _blocks = 0;

  late BmpPhoneSettings _settings;

  /// Where this app's log file is, and the last thing a copy button did.
  String _logPath = '';
  String _logNote = '';

  late final BmpPhoneActions _actions = BmpPhoneActions(
    onSearch: _browse,
    onPickPc: (pc) => _connect('', pc: pc),
    onConnectAddress: _connect,
    onCancel: _cancel,
    onDisconnect: _disconnect,
    onAllowCapture: () => _capturing ? _stopCapture() : _startCapture(),
    onStopCapture: _stopCapture,
    onCopyCode: () {
      final code = widget.source.sas;
      if (code.isNotEmpty) {
        unawaited(Clipboard.setData(ClipboardData(text: code)));
      }
    },
    onOpenSettings: () => setState(() => _pane = BmpPane.settings),
    onOpenAdvanced: () => setState(() => _pane = BmpPane.advanced),
    onBack: _back,
    onSettingsChanged: _changeSettings,
    onCopyLogPath: _copyLogPath,
    onCopyLogText: _copyLogText,
  );

  @override
  void initState() {
    super.initState();
    widget.source.addListener(_onSourceChanged);
    final source = widget.source;
    // No native library means no writer to start, and asking for one would throw on
    // the way to the screen that says the library is missing.
    if (widget.startupError == null) {
      _logPath = source.openLog();
    }
    _settings = BmpPhoneSettings(
      identity: source.deviceName,
      codec: source.preferOpus ? (source.bitrate >= 128000 ? 2 : 1) : 0,
      bitrate: source.bitrate ~/ 1000,
      quality: _qualityKbit.indexOf(source.bitrate ~/ 1000).clamp(0, 3),
    );
    final capture = widget.capture;
    if (capture == null) {
      _captureAvailable = false;
      _captureError = 'No audio capture on this platform.';
    } else {
      unawaited(_checkCapture(capture));
    }
  }

  @override
  void dispose() {
    widget.source.removeListener(_onSourceChanged);
    unawaited(widget.capture?.cancel());
    super.dispose();
  }

  Future<void> _checkCapture(AudioCapture capture) async {
    final ok = await capture.available();
    if (!mounted) {
      return;
    }
    setState(() {
      _captureAvailable = ok;
      _captureError = ok
          ? null
          : 'Capture is unavailable: the Android media-projection service is not '
              'reachable from this build.';
    });
  }

  /// Leaving the session means there is nothing to send, so stop capturing rather
  /// than draining a buffer nobody is reading. The gate is the session and not the
  /// state word: "connected" is what a paired phone says until the PC confirms its
  /// audio, and that is precisely the moment a person has to be allowed to start
  /// capturing. Gating on a state word here would make capture impossible.
  void _onSourceChanged() {
    if (!widget.source.started && _capturing) {
      unawaited(_stopCapture());
    }
    if (mounted) {
      setState(() {});
    }
  }

  Future<void> _browse() async {
    setState(() => _scanning = true);
    final capture = widget.capture;
    if (capture != null) {
      // Android drops multicast replies unless the radio is told to listen.
      await capture.multicast(true);
    }
    final found = await widget.source.browse(widget.scanTime);
    if (capture != null) {
      await capture.multicast(false);
    }
    if (!mounted) {
      return;
    }
    setState(() {
      _pcs = [
        for (final h in found)
          BmpFoundPc(name: h.name, address: h.host, port: h.port, version: h.version),
      ];
      _scanning = false;
      _searched = true;
    });
  }

  Future<void> _connect(String text, {BmpFoundPc? pc}) async {
    final typed = splitHub(text);
    final host = pc?.address ?? typed.host;
    final port = pc?.port ?? typed.port;
    if (host.trim().isEmpty) {
      setState(() => _addressError = 'Type an address, or find the PC first.');
      return;
    }
    setState(() {
      _addressError = null;
      _asked = port == 0 ? host : '$host:$port';
    });
    final ok = await widget.source.connect(host, port: port);
    if (!ok && mounted) {
      // The bridge takes any string, so a refusal to even reach the PC is this
      // field's problem rather than the session's.
      setState(() => _addressError = widget.source.error);
    }
  }

  Future<void> _cancel() async {
    await widget.source.disconnect();
    if (mounted) {
      setState(() => _asked = null);
    }
  }

  Future<void> _disconnect() async {
    await _stopCapture();
    await widget.source.disconnect();
    if (mounted) {
      setState(() => _asked = null);
    }
  }

  Future<void> _startCapture() async {
    final capture = widget.capture;
    if (capture == null || _capturing) {
      return;
    }
    try {
      await capture.grant();
      await capture.listen(_onBlock);
      if (mounted) {
        setState(() {
          _capturing = true;
          _captureError = null;
        });
      }
    } catch (e) {
      // A denied consent sheet is the normal case, not a crash.
      if (mounted) {
        setState(() {
          _capturing = false;
          _captureError = 'Capture not granted: $e';
        });
      }
    }
  }

  Future<void> _stopCapture() async {
    await widget.capture?.cancel();
    if (mounted) {
      setState(() {
        _capturing = false;
        _level = 0;
        _peak = 0;
        _peakAt = null;
        _blocks = 0;
      });
    }
  }

  /// The capture callback. Feeding is a queue push in Rust, so this returns
  /// immediately and the UI never waits on the network.
  void _onBlock(Float32List samples) {
    // A Float32List *is* a List<double>, so this hands the block over without
    // copying it twice on the way into Rust.
    widget.source.feed(samples);
    final level = rmsOf(samples);
    final now = DateTime.now();
    final held =
        _peakAt != null && now.difference(_peakAt!) < _peakHold;
    if (!held || level >= _peak) {
      _peak = level;
      _peakAt = now;
    }
    _level = level;
    _blocks += 1;
    // The callback runs about 100 times a second; a meter needs ten, and the very
    // first block has to repaint so "capturing" is visibly true.
    if ((_blocks == 1 || _blocks % 10 == 0) && mounted) {
      setState(() {});
    }
  }

  void _back() {
    setState(() {
      _pane = _pane == BmpPane.advanced ? BmpPane.settings : BmpPane.home;
    });
  }

  /// The settings a phone can really honour: a label, a codec and a bitrate, all
  /// read by the bridge when the next session starts. The rest of the object
  /// belongs to controls the shipped app hides.
  void _changeSettings(BmpPhoneSettings next) {
    var s = next;
    final source = widget.source;
    if (s.identity != _settings.identity && s.identity.trim().isNotEmpty) {
      source.deviceName = s.identity.trim();
    }
    if (s.codec != _settings.codec) {
      source.preferOpus = s.codec > 0;
      if (s.codec > 0) {
        s = s.copyWith(bitrate: s.codec == 2 ? 128 : 96);
      }
    }
    if (s.quality != _settings.quality) {
      s = s.copyWith(bitrate: _qualityKbit[s.quality]);
    }
    if (s.bitrate != _settings.bitrate) {
      source.bitrate = s.bitrate * 1000;
    }
    if (s.debugLog != _settings.debugLog) {
      // The switch earns its place by the writer saying yes.
      s = s.copyWith(debugLog: source.setDebugLog(s.debugLog));
    }
    setState(() => _settings = s);
  }

  void _copyLogPath() {
    if (_logPath.isNotEmpty) {
      unawaited(Clipboard.setData(ClipboardData(text: _logPath)));
    }
  }

  /// The tail rather than the whole file, because a rotated log can hold a megabyte
  /// and no messaging app pastes one. Reading is off the audio path by definition:
  /// this only runs when a person taps the button.
  Future<void> _copyLogText() async {
    if (_logPath.isEmpty) {
      return;
    }
    try {
      final text = await File(_logPath).readAsString();
      final tail = text.length > _logShareChars
          ? text.substring(text.length - _logShareChars)
          : text;
      await Clipboard.setData(ClipboardData(text: tail));
      if (mounted) {
        setState(() => _logNote = 'Copied ${tail.length} characters.');
      }
    } catch (e) {
      if (mounted) {
        setState(() => _logNote = 'Could not read the log: $e');
      }
    }
  }

  BmpPhase _phaseOf(SourceStateDto? st) {
    if (_scanning) {
      return BmpPhase.searching;
    }
    if (widget.source.busy) {
      return BmpPhase.connecting;
    }
    if (st == null) {
      return BmpPhase.idle;
    }
    for (final phase in BmpPhase.values) {
      if (phase.wire == st.state) {
        return phase;
      }
    }
    return BmpPhase.idle;
  }

  /// A code, matched against the enum rather than against English, which is what
  /// `SourceStateDto.reason` is for. An unknown code reads as the generic screen.
  BmpRefusal? _refusalOf(String code) {
    for (final value in BmpRefusal.values) {
      if (value.name == code) {
        return value;
      }
    }
    return null;
  }

  BmpEnded? _endedOf(String code) {
    for (final value in BmpEnded.values) {
      if (value.name == code) {
        return value;
      }
    }
    return BmpEnded.unknown;
  }

  BmpHealth _healthOf(SourceStateDto? st) {
    if (st == null) {
      return BmpHealth.offline;
    }
    for (final value in BmpHealth.values) {
      if (value.name == st.health) {
        return value;
      }
    }
    return BmpHealth.offline;
  }

  /// The name from the discovery list if this phone found the PC by itself, and
  /// the address otherwise, because that is all a typed connection ever knows.
  String _nameFor(String hub) {
    for (final pc in _pcs) {
      if (hub == pc.address || hub.startsWith('${pc.address}:')) {
        return pc.name;
      }
    }
    return hub;
  }

  /// Which PC to name, if any. The bridge keeps reporting the address of the last
  /// session even while the phone is idle, and naming that machine on a screen
  /// whose job is to ask for a choice prints the same words twice.
  String? _hubNameFor(BmpPhase phase, String hub) {
    if (phase != BmpPhase.idle && phase != BmpPhase.searching && hub.isNotEmpty) {
      return _nameFor(hub);
    }
    final asked = _asked;
    return (asked == null || asked.isEmpty) ? null : asked;
  }

  String _codecLabelOf(SourceStateDto st) {
    return switch (st.codec) {
      '' => '',
      'opus' => 'Opus ${_settings.bitrate}k',
      'pcm-s16' || 'pcm-f32' => 'PCM',
      _ => st.codec,
    };
  }

  BmpPhoneModel _model() {
    final source = widget.source;
    final st = source.state;
    final phase = _phaseOf(st);
    final hub = st?.hub ?? '';
    final reason = st?.reason ?? '';
    return BmpPhoneModel(
      pane: _pane,
      phase: phase,
      pcs: _pcs,
      searched: _searched,
      addressError: _addressError,
      sas: (st == null || st.sas.isEmpty) ? null : st.sas,
      hubName: _hubNameFor(phase, hub),
      fingerprint: (st == null || st.fingerprint.isEmpty) ? null : st.fingerprint,
      refusal: phase == BmpPhase.refused ? _refusalOf(reason) : null,
      ended: phase == BmpPhase.ended ? _endedOf(reason) : null,
      bridgeError: widget.startupError,
      captureAvailable: _captureAvailable,
      captureGranted: _capturing,
      captureError: _captureError,
      level: _level,
      peak: _peak,
      backlogMs: source.buffering,
      health: _healthOf(st),
      packets: st?.packetCount ?? 0,
      bytesLabel: formatBytes(st?.byteCount ?? 0),
      codecLabel: st == null ? '' : _codecLabelOf(st),
      datagram: st?.datagramBytes ?? 0,
      drops: st?.dropCount ?? 0,
      settings: _settings,
      features: widget.features,
      logPath: _logPath,
      logNote: _logNote,
    );
  }

  @override
  Widget build(BuildContext context) {
    return BmpPhoneShell(model: _model(), actions: _actions);
  }
}
