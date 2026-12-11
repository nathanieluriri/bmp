/// Scripted stand-ins for the native bridge.
///
/// The whole point of [`BmpBackend`] being an interface is that nothing in the UI
/// layer needs the cdylib, a Windows host, or a phone to be tested. These are the
/// fakes the bridge package's own tests use, exported so the two apps' widget
/// tests share them instead of each inventing their own.
library;
import 'dart:typed_data';

import 'bmp_bridge.dart';

/// A hub's row for one phone, as the bridge would have returned it.
///
/// Item 9: a grade and the figures come out of one sealed heartbeat, so a fake
/// that prints one without the other is scripting a row the bridge cannot send.
/// `health: ''` is the honest shape for "no heartbeat has gone out yet", and it
/// belongs with null figures.
PeerDto fakePeer({
  String deviceId = '0011223344556677',
  String name = 'Pixel 8',
  String platform = 'android',
  String codec = 'opus',
  String sas = '483920',
  bool accepted = true,
  bool streaming = true,
  bool stale = false,
  bool muted = false,
  double gain = 1.0,
  int packets = 250,
  int bytes = 43_000,
  int framesIn = 120_000,
  int lastRxMs = 4,
  int depthMs = 82,
  int underruns = 0,
  String health = 'great',
  int? lossBp = 0,
  int? audioAgeMs = 40,
  int? jitterMs = 6,
}) =>
    PeerDto(
      deviceId: deviceId,
      name: name,
      platform: platform,
      addr: '192.168.1.30:51234',
      sourceId: 1,
      codec: codec,
      sas: sas,
      tokenOk: true,
      accepted: accepted,
      resumed: false,
      stale: stale,
      streaming: streaming,
      packets: BigInt.from(packets),
      audioPackets: BigInt.from(packets),
      bytes: BigInt.from(bytes),
      framesIn: BigInt.from(framesIn),
      authFailures: BigInt.zero,
      lastRxMs: BigInt.from(lastRxMs),
      gain: gain,
      muted: muted,
      depthMs: BigInt.from(depthMs),
      level: 0.42,
      underruns: BigInt.from(underruns),
      meanLatencyMs: 74.5,
      maxLatencyMs: 121.0,
      health: health,
      lossBp: lossBp,
      audioAgeMs: audioAgeMs,
      jitterMs: jitterMs,
    );

PendingDto fakePending({
  String deviceId = 'aabbccddeeff0011',
  String name = 'Pixel 8',
  String platform = 'android',
  String sas = '483920',
}) =>
    PendingDto(
      deviceId: deviceId,
      name: name,
      platform: platform,
      sas: sas,
    );

DeviceDto fakeDevice({
  String name = 'WH-1000XM5',
  bool isDefault = true,
  bool usable = true,
}) =>
    DeviceDto(
      id: 'render-0',
      name: name,
      isDefault: isDefault,
      channels: 2,
      sampleRates: Uint32List.fromList(const [44100, 48000]),
      backend: 'WASAPI (shared)',
      summary: '$name (2 ch, 44100..48000 Hz)${isDefault ? ' [default]' : ''}',
      usable: usable,
    );

/// One mixer input, as the engine reports it.
SourceMeterDto fakeSourceMeter({
  int id = 1,
  String label = 'Pixel 8',
  double gain = 1.0,
  bool muted = false,
  bool streaming = true,
  int depthMs = 82,
  double level = 0.42,
  int packetsIn = 620,
  int underruns = 0,
  bool stale = false,
}) =>
    SourceMeterDto(
      id: id,
      label: label,
      gain: gain,
      muted: muted,
      streaming: streaming,
      depthMs: BigInt.from(depthMs),
      level: level,
      packetsIn: BigInt.from(packetsIn),
      framesIn: BigInt.from(packetsIn * 480),
      framesPlayed: BigInt.from(packetsIn * 480 - 960),
      underruns: BigInt.from(underruns),
      stale: stale,
    );

EngineDto fakeEngine({
  bool running = true,
  String deviceName = 'WH-1000XM5',
  int underruns = 0,
  double masterGain = 1.0,
  List<SourceMeterDto> sources = const [],
}) =>
    EngineDto(
      running: running,
      device: deviceName,
      sampleRate: 48000,
      channels: 2,
      resampling: false,
      decoupled: true,
      masterGain: masterGain,
      framesOutput: BigInt.from(48000 * 12),
      uptimeSeconds: 12.0,
      underruns: BigInt.from(underruns),
      clippedBlocks: BigInt.zero,
      starvedBlocks: BigInt.from(30),
      mixBlocks: BigInt.from(1200),
      silenceFrames: BigInt.from(1440),
      peak: 0.54,
      meanLatencyMs: 74.5,
      maxLatencyMs: 121.0,
      sources: sources,
    );

HubStateDto fakeHubState({
  bool running = true,
  List<PeerDto> peers = const [],
  List<PendingDto> pending = const [],
  bool hasBackend = true,
  EngineDto? engineState,
  bool recording = false,
  int packets = 250,
  int bytes = 43_000,
}) =>
    HubStateDto(
      running: running,
      name: 'BMP Hub',
      port: 48090,
      addr: '0.0.0.0:48090',
      fingerprint: 'DB94-0E0F-38ED-9B88',
      requirePairing: true,
      announced: true,
      peers: peers,
      pending: pending,
      trusted: const ['Pixel 8 (0011223344556677)'],
      packets: BigInt.from(packets),
      bytes: BigInt.from(bytes),
      authFailures: BigInt.zero,
      rejected: BigInt.zero,
      streaming: peers.where((p) => p.streaming).length,
      engine: engineState ?? fakeEngine(running: running),
      devices: [fakeDevice()],
      hasBackend: hasBackend,
      recording: recording,
      recordPath: '',
      recordedMs: BigInt.zero,
      notice: '',
    );

/// A source row, as the bridge would have returned it.
///
/// `sas` defaults to empty on purpose: Rust blanks the pairing code in the row unless the state
/// word is one a person still has something to do with, so a fake that carried a code with
/// every state would let a test pass against a row the bridge can never send.
///
/// Item 9 adds the same rule twice more: the grade is `offline` exactly when
/// the state word says there is no session to grade, and the PC's four figures
/// are present exactly when a heartbeat was sealed under that session. Both are
/// enforced in Rust, so a free-mixing fake would hide a widget test passing
/// against a row that cannot arrive.
SourceStateDto fakeSourceState({
  bool running = true,
  String state = 'streaming',
  String sas = '',
  String codec = 'opus',
  int packets = 0,
  int bytes = 0,
  int queueMs = 12,
  int droppedFrames = 0,
  String error = '',
  String health = 'great',
  int? lossBp = 0,
  int? depthMs = 82,
  int? audioAgeMs = 40,
  int? hubJitterMs = 6,
}) =>
    SourceStateDto(
      running: running,
      state: state,
      hub: '192.168.1.10:48090',
      fingerprint: 'DB94-0E0F-38ED-9B88',
      sas: sas,
      codec: codec,
      streamId: 1,
      datagramBytes: 188,
      packets: BigInt.from(packets),
      bytes: BigInt.from(bytes),
      encodeUs: BigInt.from(75),
      lastSeq: BigInt.from(packets),
      queueMs: BigInt.from(queueMs),
      droppedFrames: BigInt.from(droppedFrames),
      error: error,
      health: health,
      lossBp: lossBp,
      depthMs: depthMs,
      audioAgeMs: audioAgeMs,
      hubJitterMs: hubJitterMs,
    );

/// Records commands and replays scripted snapshots.
class FakeBmpBackend implements BmpBackend {
  FakeBmpBackend({HubStateDto? hub, SourceStateDto? source})
      : hubStateValue = hub ?? fakeHubState(running: false),
        sourceStateValue = source ?? fakeSourceState(running: false, state: 'idle');

  HubStateDto hubStateValue;
  SourceStateDto sourceStateValue;

  final List<String> calls = [];
  final Map<String, double> gains = {};
  final Map<String, bool> mutes = {};
  List<DeviceDto> deviceList = [fakeDevice()];
  Object? failOn;

  /// The jitter/playout buffer the last `startHub` asked for, so a test can prove
  /// the low-latency toggle actually reaches the config (the call string stays
  /// stable for the other assertions).
  int? lastBufferMs;

  void _maybeThrow(String what) {
    if (failOn == what) {
      throw StateError('boom from $what');
    }
  }

  @override
  Future<HubStateDto> startHub(HubStartDto cfg) async {
    calls.add('startHub:${cfg.port}:${cfg.requirePairing}');
    lastBufferMs = cfg.bufferMs;
    _maybeThrow('startHub');
    hubStateValue = fakeHubState(running: true);
    return hubStateValue;
  }

  @override
  Future<HubStateDto> stopHub() async {
    calls.add('stopHub');
    _maybeThrow('stopHub');
    hubStateValue = fakeHubState(running: false);
    return hubStateValue;
  }

  @override
  HubStateDto hubState() => hubStateValue;

  @override
  List<DeviceDto> listDevices() => deviceList;

  @override
  bool approve(String deviceId) {
    calls.add('approve:$deviceId');
    hubStateValue = hubStateValue.copyWithPending(const []);
    return true;
  }

  @override
  bool deny(String deviceId) {
    calls.add('deny:$deviceId');
    hubStateValue = hubStateValue.copyWithPending(const []);
    return true;
  }

  @override
  bool kick(String deviceId) {
    calls.add('kick:$deviceId');
    return true;
  }

  @override
  bool forget(String deviceId) {
    calls.add('forget:$deviceId');
    return true;
  }

  @override
  bool setPeerGain(String deviceId, double gain) {
    gains[deviceId] = gain;
    return true;
  }

  @override
  bool setPeerMuted(String deviceId, bool muted) {
    mutes[deviceId] = muted;
    return true;
  }

  @override
  void setMasterGain(double gain) => calls.add('masterGain:$gain');

  @override
  void setAllMuted(bool muted) => calls.add('allMuted:$muted');

  @override
  Future<SourceStateDto> startSource(SourceStartDto cfg) async {
    calls.add('startSource:${cfg.hub}:${cfg.port}');
    _maybeThrow('startSource');
    sourceStateValue = fakeSourceState(
      running: true,
      state: 'waiting for approval',
      sas: '483920',
    );
    return sourceStateValue;
  }

  @override
  SourceStateDto sourceState() => sourceStateValue;

  @override
  int pushPcm(List<double> samples) {
    calls.add('pushPcm:${samples.length}');
    sourceStateValue = sourceStateValue.copyWithPackets(
      sourceStateValue.packets.toInt() + 1,
    );
    return 20;
  }

  @override
  Future<SourceStateDto> stopSource() async {
    calls.add('stopSource');
    sourceStateValue = fakeSourceState(running: false, state: 'idle');
    return sourceStateValue;
  }

  @override
  Future<List<FoundHubDto>> scanHubs(Duration timeout) async {
    calls.add('scanHubs:${timeout.inMilliseconds}');
    return [
      FoundHubDto(
        name: 'Living Room PC',
        host: '192.168.1.10',
        port: 48090,
        fingerprint: 'DB94-0E0F-38ED-9B88',
        version: '0.1.0',
      ),
    ];
  }

  @override
  String version() => 'bmp 0.1.0 (protocol v1)';

  @override
  String codecs() => 'opus, pcm-s16, aes-256-gcm';

  @override
  bool backendAvailable() => true;

  /// Where the fake says its log lives. Empty until `initLogging` is called, which is how a
  /// test can cover a backend that has no file to show.
  String logPathValue = '';

  /// Whether the fake's debug switch worked, so a test can assert the screen only offers it
  /// when there is a log behind it.
  bool debugLogValue = false;

  /// Set to make `exportLog` fail the way a full disk does.
  bool exportFails = false;

  @override
  String initLogging(String dir) {
    calls.add('initLogging:$dir');
    final folder = dir.isEmpty ? '/tmp' : dir;
    return logPathValue = '$folder/bmp.log';
  }

  @override
  String logPath() => logPathValue;

  @override
  String exportLog(String destDir) {
    calls.add('exportLog:$destDir');
    _maybeThrow('exportLog');
    if (exportFails || logPathValue.isEmpty) {
      throw StateError('no log file to export');
    }
    return '$destDir/bmp.log';
  }

  @override
  bool setDebugLog(bool on) {
    calls.add('setDebugLog:$on');
    if (logPathValue.isEmpty) {
      return false;
    }
    return debugLogValue = on;
  }
}

extension on HubStateDto {
  HubStateDto copyWithPending(List<PendingDto> pending) => HubStateDto(
        running: running,
        name: name,
        port: port,
        addr: addr,
        fingerprint: fingerprint,
        requirePairing: requirePairing,
        announced: announced,
        peers: peers,
        pending: pending,
        trusted: trusted,
        packets: packets,
        bytes: bytes,
        authFailures: authFailures,
        rejected: rejected,
        streaming: streaming,
        engine: engine,
        devices: devices,
        hasBackend: hasBackend,
        recording: recording,
        recordPath: recordPath,
        recordedMs: recordedMs,
        notice: notice,
      );
}

extension on SourceStateDto {
  SourceStateDto copyWithPackets(int packets) => SourceStateDto(
        running: running,
        state: state,
        hub: hub,
        fingerprint: fingerprint,
        sas: sas,
        codec: codec,
        streamId: streamId,
        datagramBytes: datagramBytes,
        packets: BigInt.from(packets),
        bytes: bytes,
        encodeUs: encodeUs,
        lastSeq: BigInt.from(packets),
        queueMs: queueMs,
        droppedFrames: droppedFrames,
        error: error,
        reason: reason,
        health: health,
        lossBp: lossBp,
        depthMs: depthMs,
        audioAgeMs: audioAgeMs,
        hubJitterMs: hubJitterMs,
      );
}
