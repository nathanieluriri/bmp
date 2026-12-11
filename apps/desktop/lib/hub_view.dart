// The PC's adapter: the one file that sees both the bridge and the design system.
// Nothing under lib/ui imports bmp_bridge, and no screen reads a DTO, so this is
// where a snapshot becomes a model and a callback becomes a call.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use

import 'dart:async';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:bmp_ui/bmp_ui.dart' show BmpHealth;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show Clipboard, ClipboardData;

import 'ui/pc_app.dart';
import 'ui/view_models.dart';

/// What the app on a PC can actually honour. There is no call that plays a test
/// sound, and the packet, byte, codec and drop figures belong to Advanced. They
/// stay in the design, so a preview and the UI tests still see the whole of it,
/// and only the shipped app switches them off.
const BmpPcFeatures shippedPcFeatures = BmpPcFeatures(
  gallery: false,
  testTone: false,
  counters: false,
);

/// The PC screen, driven by a [`HubController`].
class HubView extends StatefulWidget {
  const HubView({
    super.key,
    required this.hub,
    this.startupError,
    this.localIp = '',
    this.features = const BmpPcFeatures(),
  });

  final HubController hub;
  final String? startupError;

  /// The LAN address a phone should dial, empty when the app could not find one.
  final String localIp;
  final BmpPcFeatures features;

  @override
  State<HubView> createState() => _HubViewState();
}

class _HubViewState extends State<HubView> {
  /// How long a row keeps its loudest moment after the engine stopped reporting it.
  static const Duration _peakHold = Duration(seconds: 3);

  BmpPane _pane = BmpPane.hub;

  final Map<String, double> _peaks = {};
  final Map<String, DateTime> _peakAt = {};
  final Map<String, DateTime> _askedAt = {};

  /// The toggles as this app holds them, so a change can be compared against what
  /// was asked for rather than against a snapshot that has not caught up yet.
  late BmpPcSettings _settings;

  /// Where this process writes its log, and the last thing a share button did.
  String _logPath = '';
  String _logNote = '';

  HubController get hub => widget.hub;

  late final BmpPcActions _actions = BmpPcActions(
    onStart: () => unawaited(hub.start()),
    onStop: () => unawaited(hub.stop()),
    onRestart: () => unawaited(_restart()),
    onRefreshDevices: () => unawaited(hub.refreshDevices()),
    onPickOutput: _pickOutput,
    onApprove: (request) => hub.approve(request.deviceId),
    onDeny: (request) => hub.deny(request.deviceId),
    onSetGain: (peer, gain) => hub.setGain(peer.deviceId, gain),
    onSetMuted: (peer, muted) => hub.setMuted(peer.deviceId, muted),
    onSetAllMuted: (muted) => hub.setAllMuted(muted),
    onSetMasterGain: (gain) => hub.setMasterGain(gain),
    onKick: (peer) => hub.kick(peer.deviceId),
    onForget: (phone) => hub.forget(phone.deviceId),
    onWipeKeys: _wipeKeys,
    onOpenDevices: () => setState(() => _pane = BmpPane.devices),
    onOpenSettings: () => setState(() => _pane = BmpPane.settings),
    onOpenAdvanced: () => setState(() => _pane = BmpPane.advanced),
    onOpenGallery: widget.features.gallery
        ? () => setState(() => _pane = BmpPane.gallery)
        : null,
    onBack: _back,
    onSettingsChanged: _changeSettings,
    onCopyAddress: _copyAddress,
    onCopyLogPath: _copyLogPath,
    onExportLog: _exportLog,
  );

  @override
  void initState() {
    super.initState();
    hub.addListener(_onHubChanged);
    // With no native library there is no writer to start, and asking the bridge for
    // one would throw on the way to the screen that says the library is missing.
    if (widget.startupError == null) {
      _logPath = hub.openLog();
    }
    _settings = BmpPcSettings(
      lowLatency: hub.lowLatency,
      requirePairing: hub.requirePairing,
      announce: hub.announce,
      maxPhones: hub.maxSources,
      bufferMs: hub.bufferMs,
      diagnostic: hub.recordPath.isNotEmpty,
      recordPath: hub.recordPath,
      hubName: hub.name,
      port: hub.port,
    );
  }

  @override
  void dispose() {
    hub.removeListener(_onHubChanged);
    super.dispose();
  }

  void _onHubChanged() {
    if (mounted) {
      setState(() {});
    }
  }

  Future<void> _restart() async {
    await hub.stop();
    await hub.start();
  }

  void _pickOutput(BmpOutputDevice device) {
    hub.preferredDevice = device.id;
    if (!hub.running) {
      unawaited(hub.start());
    }
  }

  void _back() {
    setState(() {
      _pane = _pane == BmpPane.advanced ? BmpPane.settings : BmpPane.hub;
    });
  }

  void _copyAddress() {
    final address = _address(hub.state);
    if (address.isNotEmpty) {
      unawaited(Clipboard.setData(ClipboardData(text: address)));
    }
  }

  /// `forget` clears the stored key for one phone, which is the whole record.
  void _wipeKeys() {
    for (final phone in _paired(hub.state, const [])) {
      hub.forget(phone.deviceId);
    }
  }

  /// Which of these actually reopen the engine is what the screens say on the row,
  /// so nothing here restarts on a keystroke: only the buffer and the recording
  /// switch do, and only because a hub cannot change them while it runs.
  void _changeSettings(BmpPcSettings next) {
    var s = next;
    if (s.hubName != _settings.hubName && s.hubName.trim().isNotEmpty) {
      hub.name = s.hubName.trim();
    }
    if (s.port != _settings.port) {
      hub.port = s.port;
    }
    if (s.requirePairing != _settings.requirePairing) {
      hub.requirePairing = s.requirePairing;
    }
    if (s.announce != _settings.announce) {
      hub.announce = s.announce;
    }
    if (s.maxPhones != _settings.maxPhones) {
      hub.maxSources = s.maxPhones;
    }
    if (s.diagnostic != _settings.diagnostic) {
      hub.recordPath = s.diagnostic ? _recordPath(s.recordPath) : '';
      s = s.copyWith(recordPath: hub.recordPath);
      if (hub.running) {
        unawaited(_restart());
      }
    } else if (s.diagnostic && s.recordPath != _settings.recordPath) {
      hub.recordPath = s.recordPath.trim();
    }
    if (s.debugLog != _settings.debugLog) {
      // The switch is only worth its place on the pane if the writer says yes.
      s = s.copyWith(debugLog: hub.setDebugLog(s.debugLog));
    }
    final ms = s.lowLatency != _settings.lowLatency
        ? (s.lowLatency ? HubController.lowLatencyBufferMs : HubController.defaultBufferMs)
        : s.bufferMs;
    s = s.copyWith(bufferMs: ms);
    if (ms != hub.bufferMs) {
      final on = ms == HubController.lowLatencyBufferMs;
      if (on || ms == HubController.defaultBufferMs) {
        unawaited(hub.setLowLatency(on));
      } else {
        hub.bufferMs = ms;
        if (hub.running) {
          unawaited(_restart());
        }
      }
    }
    setState(() => _settings = s);
  }

  void _copyLogPath() {
    if (_logPath.isNotEmpty) {
      unawaited(Clipboard.setData(ClipboardData(text: _logPath)));
    }
  }

  /// The copy lands next to the recording, which is the folder a bug report already
  /// points at. Whatever happened goes on the pane, because a button that fails
  /// quietly is the same as one that was never pressed.
  void _exportLog() {
    final store = hub.storePath;
    final at = store.lastIndexOf(RegExp(r'[\\/]'));
    if (at <= 0) {
      setState(() => _logNote = 'No BMP folder to copy into.');
      return;
    }
    try {
      setState(() => _logNote = hub.exportLog(store.substring(0, at)));
    } catch (e) {
      setState(() => _logNote = 'Copy failed: $e');
    }
  }

  String _recordPath(String typed) {
    if (typed.trim().isNotEmpty) {
      return typed.trim();
    }
    final store = hub.storePath;
    final at = store.lastIndexOf(RegExp(r'[\\/]'));
    if (at <= 0) {
      return 'bmp-mix.wav';
    }
    return '${store.substring(0, at)}${store[at]}bmp-mix.wav';
  }

  String _address(HubStateDto? st) {
    if (widget.localIp.isEmpty) {
      return '';
    }
    return '${widget.localIp}:${st?.port ?? hub.port}';
  }

  /// `HubStartDto.device` is matched against the endpoint's name, so the name is
  /// what a row has to carry back.
  BmpOutputDevice _device(DeviceDto d) => BmpOutputDevice(
        id: d.name,
        name: d.name,
        channels: d.channels,
        sampleRates: [for (final r in d.sampleRates) r],
        backend: d.backend,
        kind: _kindOf(d.name),
        usable: d.usable,
        isDefault: d.isDefault,
      );

  List<BmpOutputDevice> _outputs() => [
        const BmpOutputDevice(id: '', name: 'System default', isDefault: true),
        for (final d in hub.devices) _device(d),
      ];

  BmpOutputDevice? _output() {
    final wanted = hub.preferredDevice;
    if (wanted.isEmpty) {
      return null;
    }
    for (final d in hub.devices) {
      if (d.name == wanted) {
        return _device(d);
      }
    }
    return null;
  }

  String _kindOf(String name) {
    final n = name.toLowerCase();
    if (n.contains('bluetooth') || n.contains('buds') || n.contains('galaxy')) {
      return 'bluetooth';
    }
    if (n.contains('headphone') || n.contains('earbud')) {
      return 'headphones';
    }
    if (n.contains('hdmi') || n.contains('tv') || n.contains('monitor')) {
      return 'hdmi';
    }
    if (n.contains('speaker') || n.contains('realtek')) {
      return 'speaker';
    }
    return 'system';
  }

  double _peakOf(String id, double level, DateTime now) {
    final at = _peakAt[id];
    final held = at != null && now.difference(at) < _peakHold;
    final prev = _peaks[id] ?? 0;
    if (!held || level >= prev) {
      _peaks[id] = level;
      _peakAt[id] = now;
    }
    return _peaks[id] ?? 0;
  }

  List<BmpPairRequest> _requests(HubStateDto? st, DateTime now) {
    final pending = st?.pending ?? const <PendingDto>[];
    final ids = {for (final p in pending) p.deviceId};
    _askedAt.removeWhere((id, _) => !ids.contains(id));
    return [
      for (final p in pending)
        BmpPairRequest(
          deviceId: p.deviceId,
          name: p.name,
          platform: p.platform,
          sas: p.sas,
          waitedSeconds:
              now.difference(_askedAt.putIfAbsent(p.deviceId, () => now)).inSeconds,
        ),
    ];
  }

  List<BmpPairedPhone> _paired(HubStateDto? st, List<PeerDto> peers) {
    return [
      for (final entry in st?.trusted ?? const <String>[]) _trusted(entry, peers),
    ];
  }

  /// A trusted entry arrives as `"Name (device id)"`, and a phone that is answering
  /// right now is the only source of when it was last heard.
  BmpPairedPhone _trusted(String entry, List<PeerDto> peers) {
    final open = entry.lastIndexOf('(');
    final close = entry.lastIndexOf(')');
    final hasId = open > 0 && close > open;
    final id = hasId ? entry.substring(open + 1, close).trim() : entry.trim();
    final name = hasId ? entry.substring(0, open).trim() : entry.trim();
    PeerDto? live;
    for (final p in peers) {
      if (p.deviceId == id) {
        live = p;
      }
    }
    return BmpPairedPhone(
      deviceId: id,
      name: name.isEmpty ? id : name,
      platform: live?.platform ?? '',
      lastSeen: live == null ? null : _ago(live.lastSeenMs),
      codecLabel: live == null ? '' : _codecLabel(live.codec),
      online: live != null,
    );
  }

  BmpPeer _peer(PeerDto p, DateTime now) {
    final phase = !p.accepted
        ? BmpPeerPhase.awaitingApproval
        : p.stale
            ? BmpPeerPhase.reconnecting
            : p.streaming
                ? BmpPeerPhase.streaming
                : BmpPeerPhase.connected;
    return BmpPeer(
      deviceId: p.deviceId,
      name: p.name,
      phase: phase,
      platform: p.platform,
      addr: p.addr,
      codecLabel: _codecLabel(p.codec),
      level: p.level,
      peak: _peakOf(p.deviceId, p.level, now),
      health: _healthOf(p),
      gain: p.gain,
      muted: p.muted,
      bytesLabel: formatBytes(p.byteCount),
      latencyMs: p.meanLatencyMs,
      depthMs: p.bufferDepthMs,
      underruns: p.underrunCount,
      lossBp: p.lossBp,
      drops: p.authFailures.toInt(),
      lastSeen: _ago(p.lastSeenMs),
    );
  }

  /// A hub cannot know the bitrate a phone asked for, only which codec won.
  String _codecLabel(String codec) => switch (codec) {
        '' => '',
        'opus' => 'Opus',
        'pcm-s16' || 'pcm-f32' => 'PCM',
        _ => codec,
      };

  /// The hub's own grade word. It is empty for the second or so before the first
  /// heartbeat is sealed, and a phone that is arriving is not a link with nothing
  /// on it, so that case says "fair" rather than inventing a measurement.
  BmpHealth _healthOf(PeerDto p) {
    for (final value in BmpHealth.values) {
      if (value.name == p.health) {
        return value;
      }
    }
    return p.streaming && !p.stale ? BmpHealth.good : BmpHealth.offline;
  }

  /// `PeerDto.lastRxMs` is how long ago the last packet arrived, not a timestamp.
  String _ago(int ms) {
    if (ms < 1000) {
      return 'just now';
    }
    final s = ms ~/ 1000;
    if (s < 60) {
      return '$s s ago';
    }
    final m = s ~/ 60;
    if (m < 60) {
      return '$m min ago';
    }
    final h = m ~/ 60;
    if (h < 24) {
      return '$h h ago';
    }
    final day = DateTime.now().subtract(Duration(milliseconds: ms));
    return 'on ${day.year}-${day.month}-${day.day}';
  }

  String _uptime(double seconds) {
    final total = seconds.round();
    if (total < 60) {
      return '$total s';
    }
    final m = total ~/ 60;
    if (m < 60) {
      return '$m min';
    }
    return '${m ~/ 60} h ${m % 60} m';
  }

  String _durationMs(int ms) {
    final total = (ms / 1000).round();
    if (total < 60) {
      return '$total s';
    }
    return '${total ~/ 60} min ${total % 60} s';
  }

  BmpPcModel _model() {
    final st = hub.state;
    final now = DateTime.now();
    final engine = st?.engine;
    final peers = st?.peers ?? const <PeerDto>[];
    return BmpPcModel(
      pane: _pane,
      running: hub.running,
      busy: hub.busy,
      firstRun: st == null || st.trusted.isEmpty,
      hubName: (st == null || st.name.isEmpty) ? hub.name : st.name,
      address: _address(st),
      fingerprint: st?.fingerprint ?? '',
      bridgeError: widget.startupError ?? hub.error,
      output: _output(),
      outputs: _outputs(),
      hasBackend: st?.hasBackend ?? true,
      notice: (st == null || st.notice.isEmpty) ? null : st.notice,
      requests: _requests(st, now),
      phones: [for (final p in peers) _peer(p, now)],
      paired: _paired(st, peers),
      masterGain: engine?.masterGain ?? 1,
      allMuted: peers.isNotEmpty && peers.every((p) => p.muted),
      packets: st?.packetCount ?? 0,
      bytesLabel: formatBytes(st?.byteCount ?? 0),
      authFailures: st?.authFailureCount ?? 0,
      rejected: st?.rejectedCount ?? 0,
      uptimeLabel: engine == null ? '' : _uptime(engine.uptimeSeconds),
      sampleRate: engine?.sampleRate ?? 48000,
      channels: engine?.channels ?? 2,
      enginePeak: engine?.peak ?? 0,
      underruns: engine?.underrunCount ?? 0,
      clipped: engine?.clippedBlockCount ?? 0,
      recording: st?.recording ?? false,
      recordedLabel: _durationMs(st?.recordedDurationMs ?? 0),
      settings: _settings,
      features: widget.features,
      logPath: _logPath,
      logNote: _logNote,
    );
  }

  @override
  Widget build(BuildContext context) {
    return BmpPcShell(model: _model(), actions: _actions);
  }
}
