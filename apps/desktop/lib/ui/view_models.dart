// What a PC screen needs to know, in plain Dart. Nothing here imports the bridge:
// the app maps HubController into these shapes and the preview maps fake data
// into the same ones, which is what makes every state screenshotable.
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/foundation.dart' show VoidCallback;

/// One phone, from the side that receives it. Every name is the sender's
/// `UiState` string, minus the states only a phone can be in.
/// `test/contract_test.dart` fails if the two drift apart.
enum BmpPeerPhase {
  /// In `pending`: a person has to read the code and press a button.
  awaitingApproval('waiting for approval'),

  /// Hello received, keys not yet derived.
  connecting('connecting'),

  /// Paired and answering, but the hub is not hearing audio from it.
  connected('connected'),

  /// The hub is hearing this phone right now.
  streaming('streaming'),

  /// The session may still exist; the phone has gone quiet.
  reconnecting('reconnecting'),

  /// This side ended it, or the phone dropped out for good.
  ended('ended');

  const BmpPeerPhase(this.wire);

  /// What the shared state enum calls this.
  final String wire;

  String get label => switch (this) {
        BmpPeerPhase.awaitingApproval => 'Waiting for you',
        BmpPeerPhase.connecting => 'Connecting',
        BmpPeerPhase.connected => 'Connected',
        BmpPeerPhase.streaming => 'Streaming',
        BmpPeerPhase.reconnecting => 'Reconnecting',
        BmpPeerPhase.ended => 'Ended',
      };

  BmpTone get tone => switch (this) {
        BmpPeerPhase.streaming => BmpTone.great,
        BmpPeerPhase.connected => BmpTone.good,
        BmpPeerPhase.awaitingApproval ||
        BmpPeerPhase.connecting ||
        BmpPeerPhase.reconnecting =>
          BmpTone.weak,
        BmpPeerPhase.ended => BmpTone.neutral,
      };

  BmpPillShape get shape => switch (this) {
        BmpPeerPhase.streaming => BmpPillShape.dot,
        BmpPeerPhase.connected => BmpPillShape.ring,
        BmpPeerPhase.awaitingApproval ||
        BmpPeerPhase.connecting ||
        BmpPeerPhase.reconnecting =>
          BmpPillShape.wedge,
        BmpPeerPhase.ended => BmpPillShape.cross,
      };

  /// Worth a live meter and a fader.
  bool get live =>
      this == BmpPeerPhase.connected ||
      this == BmpPeerPhase.streaming ||
      this == BmpPeerPhase.reconnecting;
}

/// An output endpoint this PC can play through.
class BmpOutputDevice {
  const BmpOutputDevice({
    required this.id,
    required this.name,
    this.channels = 2,
    this.sampleRates = const [48000],
    this.backend = '',
    this.kind = 'system',
    this.usable = true,
    this.isDefault = false,
  });

  final String id;
  final String name;
  final int channels;

  /// Every rate this endpoint answered with, best first. `DeviceDto.sampleRates`.
  final List<int> sampleRates;

  /// The host that enumerated it, e.g. `Windows WASAPI`. Shown as a hint.
  final String backend;

  /// A UI-side guess at what the thing is, because `backend` only says who
  /// listed it: `system`, `speaker`, `headphones`, `bluetooth`, `hdmi`.
  final String kind;

  /// False when BMP cannot render to it: mono, or no usable rate.
  final bool usable;
  final bool isDefault;

  int get sampleRate => sampleRates.isEmpty ? 48000 : sampleRates.first;

  String get summary => '$name · $sampleRate Hz'
      '${channels == 1 ? ' mono' : channels > 2 ? ' $channels ch' : ''}';

  /// Second line under a row: what this endpoint costs to pick. It never repeats
  /// the name, because the name is already the first line.
  String get detail => usable
      ? [
          if (isDefault) 'Windows default',
          '$sampleRate Hz${channels == 1 ? ' mono' : channels > 2 ? ' $channels ch' : ''}',
          if (backend.isNotEmpty) backend,
        ].join(' · ')
      : 'BMP cannot play to this one';

  BmpGlyph get glyph => switch (kind) {
        'bluetooth' || 'headphones' => BmpGlyph.headphones,
        'speaker' => BmpGlyph.speaker,
        'hdmi' => BmpGlyph.desktop,
        _ => BmpGlyph.sound,
      };
}

/// A phone that has asked to pair and is waiting on this screen.
class BmpPairRequest {
  const BmpPairRequest({
    required this.deviceId,
    required this.name,
    required this.sas,
    this.platform = 'android',
    this.waitedSeconds = 0,
  });

  final String deviceId;
  final String name;

  /// Six digits, the same ones the phone is showing.
  final String sas;
  final String platform;

  /// How long the card has been up, so the screen can say "still waiting".
  final int waitedSeconds;

  String get platformLabel => switch (platform) {
        'ios' => 'iPhone or iPad',
        'android' => 'Android',
        _ => platform,
      };

  String get detail => [
        platform.isEmpty ? null : platformLabel,
        waitedSeconds >= 60 ? 'asked ${waitedSeconds ~/ 60} min ago' : null,
      ].whereType<String>().join(' · ');
}

/// A phone this PC remembers, whether or not it is answering now.
class BmpPairedPhone {
  const BmpPairedPhone({
    required this.deviceId,
    required this.name,
    this.platform = 'android',
    this.lastSeen,
    this.codecLabel = '',
    this.versionOk = true,
    this.online = false,
  });

  final String deviceId;
  final String name;
  final String platform;

  /// In words: "5 min ago". Null means this side has never seen it since.
  final String? lastSeen;
  final String codecLabel;

  /// False when the pairing was made on an older protocol.
  final bool versionOk;
  final bool online;

  String get detail => [
        if (!versionOk) 'paired on an older version',
        ?lastSeen,
        if (codecLabel.isNotEmpty) codecLabel,
      ].join(' · ');
}

/// One connected phone and everything the row can do with it.
class BmpPeer {
  const BmpPeer({
    required this.deviceId,
    required this.name,
    this.phase = BmpPeerPhase.streaming,
    this.platform = 'android',
    this.addr = '',
    this.codecLabel = 'Opus 96k',
    this.level = 0,
    this.peak = 0,
    this.health = BmpHealth.great,
    this.gain = 1,
    this.muted = false,
    this.bytesLabel = '0 B',
    this.latencyMs = 0,
    this.depthMs = 0,
    this.underruns = 0,
    this.lossBp,
    this.drops = 0,
    this.lastSeen,
    this.endedNote,
  });

  final String deviceId;
  final String name;
  final BmpPeerPhase phase;
  final String platform;
  final String addr;
  final String codecLabel;

  /// 0 to 1, right now.
  final double level;

  /// 0 to 1, held so a quiet stretch still shows it was loud.
  final double peak;
  final BmpHealth health;

  /// 0 to 2, where 1 is what the phone sent.
  final double gain;
  final bool muted;
  final String bytesLabel;
  final double latencyMs;

  /// Audio the hub is holding back before it plays, in milliseconds.
  final int depthMs;
  final int underruns;

  /// Holes this hub counted in this phone's sequence, in basis points (100 bp is
  /// 1%). Null means no heartbeat has been sealed yet, which is a different
  /// sentence from a link that lost nothing.
  final int? lossBp;
  final int drops;

  /// For a phone that is paired but silent, in words.
  final String? lastSeen;

  /// Why a session that was running stopped. The hub knows this; `PeerDto` has no
  /// field for it yet, which docs/INTEGRATION.md asks the backend to add.
  final String? endedNote;

  /// What this uplink is losing, in the words the row has room for. `drops` is
  /// counted by a hub that refused packets, so it is named for that rather than
  /// standing in for network loss.
  String get gapNote => <String>[
        if (lossBp != null) '${(lossBp! / 100).toStringAsFixed(1)}% missing',
        if (drops > 0) '$drops refused',
        if (underruns > 0) '$underruns starved',
      ].join(', ');

  bool get live => phase.live;

  /// A row that is up but hearing nothing, which is the state that costs people
  /// the most time to diagnose. Muted is on purpose, so it does not warn.
  bool get quiet =>
      !muted &&
      (phase == BmpPeerPhase.streaming || phase == BmpPeerPhase.connected) &&
      level <= 0.01;

  String get levelLabel => muted
      ? 'Muted'
      : phase == BmpPeerPhase.streaming && level > 0.01
          ? '${(level * 100).round()} %'
          : phase.label;

  /// The one sentence a row needs under the name.
  String get detail => _bits(counters: true).join(' · ');

  /// The same row with the packet, byte, codec and buffer figures left out, for
  /// an app that only shows those on Advanced.
  String get plainDetail => _bits(counters: false).join(' · ');

  List<String> _bits({required bool counters}) {
    return <String>[
      if (addr.isNotEmpty) addr,
      if (counters && codecLabel.isNotEmpty) codecLabel,
      if (counters && depthMs > 0) 'buffered $depthMs ms',
      ?lastSeen,
      ?endedNote,
    ];
  }

  /// Same phone, a few fields different. Here because a hub re-sends the whole
  /// peer list every poll, and a screen wants to show one change at a time.
  BmpPeer copyWith({
    BmpPeerPhase? phase,
    double? level,
    double? peak,
    BmpHealth? health,
    double? gain,
    bool? muted,
    String? bytesLabel,
    double? latencyMs,
    int? depthMs,
    int? underruns,
    int? lossBp,
    int? drops,
    String? lastSeen,
    String? endedNote,
  }) {
    return BmpPeer(
      deviceId: deviceId,
      name: name,
      phase: phase ?? this.phase,
      platform: platform,
      addr: addr,
      codecLabel: codecLabel,
      level: level ?? this.level,
      peak: peak ?? this.peak,
      health: health ?? this.health,
      gain: gain ?? this.gain,
      muted: muted ?? this.muted,
      bytesLabel: bytesLabel ?? this.bytesLabel,
      latencyMs: latencyMs ?? this.latencyMs,
      depthMs: depthMs ?? this.depthMs,
      underruns: underruns ?? this.underruns,
      lossBp: lossBp ?? this.lossBp,
      drops: drops ?? this.drops,
      lastSeen: lastSeen ?? this.lastSeen,
      endedNote: endedNote ?? this.endedNote,
    );
  }
}

/// Which controls the app behind this model can actually honour. Every flag is
/// on by default, so the preview and the UI tests see the whole design. The
/// shipped app turns off what has no backend, so nobody is offered a switch that
/// does nothing.
class BmpPcFeatures {
  const BmpPcFeatures({
    this.gallery = true,
    this.testTone = true,
    this.debugLog = true,
    this.counters = true,
    this.wipeKeys = true,
  });

  final bool gallery;
  final bool testTone;
  final bool debugLog;

  /// Packet, byte, codec and drop figures. Only Advanced ever shows them.
  final bool counters;
  final bool wipeKeys;
}

/// The toggles this PC owns. Mirrors the fields `HubStartDto` and the engine take.
class BmpPcSettings {
  const BmpPcSettings({
    this.lowLatency = false,
    this.requirePairing = true,
    this.announce = true,
    this.maxPhones = 4,
    this.bufferMs = 80,
    this.diagnostic = false,
    this.debugLog = false,
    this.recordPath = '',
    this.hubName = 'BMP Hub',
    this.port = 48090,
  });

  final bool lowLatency;

  /// When false, a phone that has this PC's fingerprint streams without asking.
  final bool requirePairing;

  /// Advertise on the local network over mDNS.
  final bool announce;
  final int maxPhones;
  final int bufferMs;

  /// Play to the phone instead of the speakers, for a link test.
  final bool diagnostic;
  final bool debugLog;
  final String recordPath;
  final String hubName;
  final int port;

  static const List<String> bufferOptions = [
    'Tight, 40 ms',
    'Balanced, 80 ms',
    'Safe, 160 ms',
  ];

  static const List<int> bufferValues = [40, 80, 160];

  int get bufferIndex => bufferValues.indexOf(bufferMs).clamp(0, bufferValues.length - 1);

  BmpPcSettings copyWith({
    bool? lowLatency,
    bool? requirePairing,
    bool? announce,
    int? maxPhones,
    int? bufferMs,
    bool? diagnostic,
    bool? debugLog,
    String? recordPath,
    String? hubName,
    int? port,
  }) {
    return BmpPcSettings(
      lowLatency: lowLatency ?? this.lowLatency,
      requirePairing: requirePairing ?? this.requirePairing,
      announce: announce ?? this.announce,
      maxPhones: maxPhones ?? this.maxPhones,
      bufferMs: bufferMs ?? this.bufferMs,
      diagnostic: diagnostic ?? this.diagnostic,
      debugLog: debugLog ?? this.debugLog,
      recordPath: recordPath ?? this.recordPath,
      hubName: hubName ?? this.hubName,
      port: port ?? this.port,
    );
  }
}

/// Which part of the PC app is up. A route in the real app, a field in the
/// preview, and the same widget either way.
enum BmpPane { hub, welcome, devices, settings, advanced, gallery }

/// Everything the PC screens draw from. One object, so the preview can hold a
/// table of states and a real adapter can build one from a controller.
class BmpPcModel {
  const BmpPcModel({
    this.pane = BmpPane.hub,
    this.welcomeStep = 0,
    this.running = false,
    this.busy = false,
    this.firstRun = true,
    this.hubName = 'BMP Hub',
    this.address = '',
    this.fingerprint = '',
    this.bridgeError,
    this.output,
    this.outputs = const [],
    this.hasBackend = true,
    this.notice,
    this.tonePlaying = false,
    this.requests = const [],
    this.phones = const [],
    this.paired = const [],
    this.masterGain = 1,
    this.allMuted = false,
    this.packets = 0,
    this.bytesLabel = '0 B',
    this.authFailures = 0,
    this.rejected = 0,
    this.uptimeLabel = '',
    this.sampleRate = 48000,
    this.channels = 2,
    this.enginePeak = 0,
    this.underruns = 0,
    this.clipped = 0,
    this.recording = false,
    this.recordedLabel = '',
    this.logPath = '',
    this.logNote = '',
    this.settings = const BmpPcSettings(),
    this.features = const BmpPcFeatures(),
  });

  final BmpPane pane;

  /// How far through the first-run tour: 0 is what this does, 1 is the output and
  /// a test sound, 2 is the firewall. Ignored once the tour was finished.
  final int welcomeStep;

  final bool running;

  /// A start or stop is in flight, so the button is a spinner.
  final bool busy;

  /// No phone has ever been paired here, which is the only reason to show the
  /// tour again.
  final bool firstRun;
  final String hubName;

  /// What to type on a phone that cannot see this PC: `192.168.1.10:48090`.
  final String address;

  /// Short hub fingerprint, for the fine print beside a code.
  final String fingerprint;

  /// The native library is missing or a call threw, already in words.
  final String? bridgeError;

  /// The endpoint audio is going to. Null means the Windows default.
  final BmpOutputDevice? output;

  /// What the output picker lists. Whoever builds this puts the system default
  /// first, with an empty id, so "no particular device" is a row like any other.
  final List<BmpOutputDevice> outputs;

  /// False when no endpoint could be opened at all.
  final bool hasBackend;

  /// The chosen endpoint vanished mid-run, straight from `HubStateDto.notice`.
  final String? notice;

  /// True while the first-run tour is playing a tone through the chosen output.
  final bool tonePlaying;
  final List<BmpPairRequest> requests;
  final List<BmpPeer> phones;
  final List<BmpPairedPhone> paired;

  /// 0 to 2. Windows has its own volume too, which this does not touch.
  final double masterGain;
  final bool allMuted;

  final int packets;
  final String bytesLabel;
  final int authFailures;
  final int rejected;
  final String uptimeLabel;
  final int sampleRate;
  final int channels;
  final double enginePeak;
  final int underruns;
  final int clipped;
  final bool recording;
  final String recordedLabel;

  /// Where this process writes its log, empty when it could not open one. The
  /// debug switch only appears with a file behind it.
  final String logPath;

  /// What the last export did, in one sentence: where the copy went, or why it
  /// did not. Empty until a person asks.
  final String logNote;
  final BmpPcSettings settings;
  final BmpPcFeatures features;

  int get streamingCount =>
      phones.where((p) => p.phase == BmpPeerPhase.streaming && !p.muted).length;

  bool get anyLive => phones.any((p) => p.live);

  /// The hub is up but has nowhere to put sound, which is the failure people
  /// reach for a firewall guide over.
  bool get outputLost => running && (notice != null || !hasBackend);

  /// A phone wants an answer, which is the only thing worth interrupting for.
  BmpPairRequest? get request => requests.isEmpty ? null : requests.first;

  bool get full => phones.length >= settings.maxPhones;

  /// A new model with these fields swapped. Passing null means "leave it", so the
  /// two things that have to disappear carry their own switch.
  BmpPcModel copyWith({
    BmpPane? pane,
    int? welcomeStep,
    bool? running,
    bool? busy,
    bool? firstRun,
    String? hubName,
    String? address,
    String? fingerprint,
    String? bridgeError,
    BmpOutputDevice? output,
    List<BmpOutputDevice>? outputs,
    bool? hasBackend,
    String? notice,
    bool? tonePlaying,
    List<BmpPairRequest>? requests,
    List<BmpPeer>? phones,
    List<BmpPairedPhone>? paired,
    double? masterGain,
    bool? allMuted,
    int? packets,
    String? bytesLabel,
    int? authFailures,
    int? rejected,
    String? uptimeLabel,
    int? sampleRate,
    int? channels,
    double? enginePeak,
    int? underruns,
    int? clipped,
    bool? recording,
    String? recordedLabel,
    String? logPath,
    String? logNote,
    BmpPcSettings? settings,
    BmpPcFeatures? features,
    /// Back to the Windows default: choosing "no particular device" is a real
    /// choice, and it cannot be spelled with null.
    bool useSystemOutput = false,
    /// A phone stopped, so its complaint stops being true.
    bool clearNotice = false,
  }) {
    return BmpPcModel(
      pane: pane ?? this.pane,
      welcomeStep: welcomeStep ?? this.welcomeStep,
      running: running ?? this.running,
      busy: busy ?? this.busy,
      firstRun: firstRun ?? this.firstRun,
      hubName: hubName ?? this.hubName,
      address: address ?? this.address,
      fingerprint: fingerprint ?? this.fingerprint,
      bridgeError: bridgeError ?? this.bridgeError,
      output: useSystemOutput ? null : (output ?? this.output),
      outputs: outputs ?? this.outputs,
      hasBackend: hasBackend ?? this.hasBackend,
      notice: clearNotice ? null : (notice ?? this.notice),
      tonePlaying: tonePlaying ?? this.tonePlaying,
      requests: requests ?? this.requests,
      phones: phones ?? this.phones,
      paired: paired ?? this.paired,
      masterGain: masterGain ?? this.masterGain,
      allMuted: allMuted ?? this.allMuted,
      packets: packets ?? this.packets,
      bytesLabel: bytesLabel ?? this.bytesLabel,
      authFailures: authFailures ?? this.authFailures,
      rejected: rejected ?? this.rejected,
      uptimeLabel: uptimeLabel ?? this.uptimeLabel,
      sampleRate: sampleRate ?? this.sampleRate,
      channels: channels ?? this.channels,
      enginePeak: enginePeak ?? this.enginePeak,
      underruns: underruns ?? this.underruns,
      clipped: clipped ?? this.clipped,
      recording: recording ?? this.recording,
      recordedLabel: recordedLabel ?? this.recordedLabel,
      logPath: logPath ?? this.logPath,
      logNote: logNote ?? this.logNote,
      settings: settings ?? this.settings,
      features: features ?? this.features,
    );
  }
}

/// What the PC screens can ask for. Every one is optional so a preview or a test
/// can pass the handful a state actually needs.
class BmpPcActions {
  const BmpPcActions({
    this.onStart,
    this.onStop,
    this.onRestart,
    this.onRefreshDevices,
    this.onPickOutput,
    this.onPlayTest,
    this.onStopTest,
    this.onWelcomeNext,
    this.onWelcomeStep,
    this.onShowFirewall,
    this.onFinishWelcome,
    this.onApprove,
    this.onDeny,
    this.onSetGain,
    this.onSetMuted,
    this.onSetAllMuted,
    this.onSetMasterGain,
    this.onKick,
    this.onForget,
    this.onWipeKeys,
    this.onOpenDevices,
    this.onOpenSettings,
    this.onOpenAdvanced,
    this.onOpenGallery,
    this.onBack,
    this.onSettingsChanged,
    this.onCopyAddress,
    this.onToggleRecording,
    this.onCopyLogPath,
    this.onExportLog,
  });

  final VoidCallback? onStart;
  final VoidCallback? onStop;

  /// Changing an endpoint means reopening the stream.
  final VoidCallback? onRestart;
  final VoidCallback? onRefreshDevices;
  final void Function(BmpOutputDevice device)? onPickOutput;
  final VoidCallback? onPlayTest;
  final VoidCallback? onStopTest;
  final VoidCallback? onWelcomeNext;

  /// Go to a numbered card of the tour, which is how Back and a tapped step work.
  final void Function(int step)? onWelcomeStep;
  final VoidCallback? onShowFirewall;
  final VoidCallback? onFinishWelcome;
  final void Function(BmpPairRequest request)? onApprove;
  final void Function(BmpPairRequest request)? onDeny;
  final void Function(BmpPeer peer, double gain)? onSetGain;
  final void Function(BmpPeer peer, bool muted)? onSetMuted;
  final void Function(bool muted)? onSetAllMuted;
  final void Function(double gain)? onSetMasterGain;
  final void Function(BmpPeer peer)? onKick;
  final void Function(BmpPairedPhone phone)? onForget;

  /// The destructive one, behind a hold.
  final VoidCallback? onWipeKeys;
  final VoidCallback? onOpenDevices;
  final VoidCallback? onOpenSettings;
  final VoidCallback? onOpenAdvanced;
  final VoidCallback? onOpenGallery;
  final VoidCallback? onBack;
  final void Function(BmpPcSettings settings)? onSettingsChanged;
  final VoidCallback? onCopyAddress;
  final VoidCallback? onToggleRecording;

  /// Put the log's path on the clipboard, and copy the log next to the store file.
  final VoidCallback? onCopyLogPath;
  final VoidCallback? onExportLog;
}
