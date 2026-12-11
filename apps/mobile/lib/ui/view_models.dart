// What a phone screen needs to know, in plain Dart. Nothing here imports the
// bridge: the app maps its controller into these shapes, and the preview maps
// fake data into the same ones, which is what makes every state screenshotable.
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/foundation.dart' show VoidCallback;

/// The phone's steps. Every name is the sender's `UiState` string, with
/// `searching` added because the UI knows it is looking before Rust has an
/// address. `test/contract_test.dart` fails if the two drift apart.
enum BmpPhase {
  idle('idle'),
  searching('searching'),
  connecting('connecting'),
  comparingCode('comparing code'),
  waitingForApproval('waiting for approval'),
  connected('connected'),
  streaming('streaming'),
  reconnecting('reconnecting'),
  refused('refused'),
  ended('ended');

  const BmpPhase(this.wire);

  /// What Rust calls this state.
  final String wire;

  /// The word a pill shows. Short, because it sits next to a number.
  String get label => switch (this) {
        BmpPhase.idle => 'Not connected',
        BmpPhase.searching => 'Searching',
        BmpPhase.connecting => 'Connecting',
        BmpPhase.comparingCode => 'Check the code',
        BmpPhase.waitingForApproval => 'Waiting for the PC',
        BmpPhase.connected => 'Connected',
        BmpPhase.streaming => 'Streaming',
        BmpPhase.reconnecting => 'Reconnecting',
        BmpPhase.refused => 'Refused',
        BmpPhase.ended => 'Ended',
      };

  BmpTone get tone => switch (this) {
        BmpPhase.streaming => BmpTone.great,
        BmpPhase.connected => BmpTone.good,
        BmpPhase.comparingCode ||
        BmpPhase.waitingForApproval ||
        BmpPhase.searching ||
        BmpPhase.connecting =>
          BmpTone.weak,
        BmpPhase.reconnecting => BmpTone.weak,
        BmpPhase.refused || BmpPhase.ended => BmpTone.danger,
        BmpPhase.idle => BmpTone.neutral,
      };

  BmpPillShape get shape => switch (this) {
        BmpPhase.streaming => BmpPillShape.dot,
        BmpPhase.connected => BmpPillShape.ring,
        BmpPhase.comparingCode ||
        BmpPhase.waitingForApproval ||
        BmpPhase.searching ||
        BmpPhase.connecting ||
        BmpPhase.reconnecting =>
          BmpPillShape.wedge,
        BmpPhase.refused || BmpPhase.ended => BmpPillShape.cross,
        BmpPhase.idle => BmpPillShape.dash,
      };

  /// True when there is a session worth showing a live meter for.
  bool get live => this == BmpPhase.connected || this == BmpPhase.streaming;
}

/// Why the PC said no. Mirrors `RejectReason` in `rust/bmp-common/src/protocol.rs`.
enum BmpRefusal {
  notPaired,
  keyChanged,
  busy,
  versionMismatch,
  rateLimited,
  updateRequired;

  /// The headline, in the user's words.
  String get title => switch (this) {
        BmpRefusal.notPaired => 'This PC does not know this phone',
        BmpRefusal.keyChanged => 'This phone has a new key',
        BmpRefusal.busy => 'The PC is already busy',
        BmpRefusal.versionMismatch => 'The two apps disagree',
        BmpRefusal.rateLimited => 'Too many tries',
        BmpRefusal.updateRequired => 'One app is too old',
      };

  String get body => switch (this) {
        BmpRefusal.notPaired =>
          'BMP on the PC has not approved this phone yet, so it will not take '
              'audio from it.',
        BmpRefusal.keyChanged =>
          'The key this phone pairs with is not the one the PC kept. That '
              'happens after a reinstall or a restore.',
        BmpRefusal.busy =>
          'A PC plays four phones at once and no more. Everything it has is '
              'still going.',
        BmpRefusal.versionMismatch =>
          'This phone and that PC cannot agree on how audio travels between '
              'them.',
        BmpRefusal.rateLimited =>
          'The PC is refusing new attempts for a short while because it got '
              'too many just now.',
        BmpRefusal.updateRequired =>
          'The PC is waiting for a version of BMP that speaks this protocol.',
      };

  /// What to do about it, as a button label.
  String get action => switch (this) {
        BmpRefusal.notPaired => 'Find the PC again',
        BmpRefusal.keyChanged => 'Forget and re-pair',
        BmpRefusal.busy => 'Try another PC',
        BmpRefusal.versionMismatch => 'Update both apps',
        BmpRefusal.rateLimited => 'Wait and try again',
        BmpRefusal.updateRequired => 'Update both apps',
      };
}

/// Why a running session stopped. Mirrors `EndReason` in the same file.
enum BmpEnded {
  denied,
  kicked,
  timeout,
  expired,
  hubStopping,
  replaced,
  unknown;

  String get title => switch (this) {
        BmpEnded.denied => 'You pressed Deny on the PC',
        BmpEnded.kicked => 'The PC disconnected this phone',
        BmpEnded.timeout => 'The PC stopped hearing anything',
        BmpEnded.expired => 'The pairing was never approved',
        BmpEnded.hubStopping => 'BMP closed on the PC',
        BmpEnded.replaced => 'This phone connected again somewhere else',
        BmpEnded.unknown => 'The PC ended the session',
      };

  String get body => switch (this) {
        BmpEnded.denied =>
          'Nothing was sent. You can ask again from this phone whenever you '
              'want.',
        BmpEnded.kicked =>
          'It is still paired, so asking again does not need a code.',
        BmpEnded.timeout =>
          'It had not heard from this phone for a while, so it let the slot '
              'go.',
        BmpEnded.expired =>
          'Nobody was at the PC when the code came up.',
        BmpEnded.hubStopping => 'Start BMP on the PC, then connect again.',
        BmpEnded.replaced => 'The older one of the two was dropped.',
        BmpEnded.unknown => 'The PC did not say why.',
      };

  String get action => switch (this) {
        BmpEnded.denied || BmpEnded.kicked || BmpEnded.timeout => 'Connect again',
        BmpEnded.expired || BmpEnded.unknown => 'Find the PC again',
        BmpEnded.hubStopping || BmpEnded.replaced => 'Start over',
      };
}

/// A PC the phone can see.
class BmpFoundPc {
  const BmpFoundPc({
    required this.name,
    required this.address,
    this.port = 0,
    this.version = '',
    this.compatible = true,
    this.lastSeen,
  });

  final String name;
  final String address;
  final int port;
  final String version;

  /// False when the version is too far behind to carry audio.
  final bool compatible;

  /// For a paired device that is not answering right now, in words: "2 min ago".
  final String? lastSeen;

  /// What a row shows under the name.
  String get detail => [
        port == 0 ? address : '$address:$port',
        if (version.isNotEmpty) version,
        ?lastSeen,
      ].join(' · ');
}

/// Which controls the app behind this model can actually honour. Every flag is
/// on by default, so the preview and the UI tests see the whole design. The
/// shipped app turns off what has no backend, so nobody is offered a switch that
/// does nothing.
class BmpPhoneFeatures {
  const BmpPhoneFeatures({
    this.keepAwake = true,
    this.battery = true,
    this.autoReconnect = true,
    this.debugLog = true,
    this.counters = true,
    this.buffer = true,
    this.hubAddress = true,
    this.pairedList = true,
    this.reset = true,
  });

  final bool keepAwake;
  final bool battery;
  final bool autoReconnect;
  final bool debugLog;

  /// Packet, byte, codec and drop figures. Only Advanced ever shows them.
  final bool counters;
  final bool buffer;
  final bool hubAddress;
  final bool pairedList;
  final bool reset;
}

/// The toggles and numbers the phone owns.
class BmpPhoneSettings {
  const BmpPhoneSettings({
    this.keepAwake = true,
    this.autoStart = false,
    this.debugLog = false,
    this.quality = 2,
    this.codec = 1,
    this.bufferMs = 120,
    this.bitrate = 96,
    this.identity = '',
    this.hubAddress = '',
  });

  final bool keepAwake;
  final bool autoStart;
  final bool debugLog;

  /// Index into [qualityOptions].
  final int quality;
  final int codec;

  /// How much audio the phone holds back, in milliseconds.
  final int bufferMs;
  final int bitrate;
  final String identity;
  final String hubAddress;

  static const List<String> qualityOptions = ['Low', 'Standard', 'High', 'Best'];
  static const List<String> codecOptions = ['PCM', 'Opus 96k', 'Opus 128k'];

  BmpPhoneSettings copyWith({
    bool? keepAwake,
    bool? autoStart,
    bool? debugLog,
    int? quality,
    int? codec,
    int? bufferMs,
    int? bitrate,
    String? identity,
    String? hubAddress,
  }) {
    return BmpPhoneSettings(
      keepAwake: keepAwake ?? this.keepAwake,
      autoStart: autoStart ?? this.autoStart,
      debugLog: debugLog ?? this.debugLog,
      quality: quality ?? this.quality,
      codec: codec ?? this.codec,
      bufferMs: bufferMs ?? this.bufferMs,
      bitrate: bitrate ?? this.bitrate,
      identity: identity ?? this.identity,
      hubAddress: hubAddress ?? this.hubAddress,
    );
  }
}

/// Everything the phone screens draw from. One object, so the preview can hold a
/// table of states and a real adapter can build one from a controller.
class BmpPhoneModel {
  const BmpPhoneModel({
    this.pane = BmpPane.home,
    this.phase = BmpPhase.idle,
    this.welcomeStep = 0,
    this.pcs = const [],
    this.searched = false,
    this.lastPc,
    this.address = '',
    this.addressError,
    this.sas,
    this.hubName,
    this.fingerprint,
    this.refusal,
    this.ended,
    this.bridgeError,
    this.captureAvailable = true,
    this.captureGranted = false,
    this.captureError,
    this.level = 0,
    this.peak = 0,
    this.backlogMs = 0,
    this.health = BmpHealth.offline,
    this.packets = 0,
    this.bytesLabel = '0 B',
    this.codecLabel = '',
    this.datagram = 0,
    this.drops = 0,
    this.logPath = '',
    this.logNote = '',
    this.settings = const BmpPhoneSettings(),
    this.features = const BmpPhoneFeatures(),
  });

  /// Which of the phone's panes is up.
  final BmpPane pane;
  final BmpPhase phase;

  /// How far through the first-run tour the phone is: 0 is what BMP does, 1 is
  /// "open the other half on your PC". Ignored once the tour was finished.
  final int welcomeStep;

  /// What a search turned up.
  final List<BmpFoundPc> pcs;

  /// True once a search has finished, so an empty list means "looked and found
  /// nothing" rather than "has not looked yet".
  final bool searched;

  /// The PC this phone sent audio to last, if any.
  final BmpFoundPc? lastPc;
  final String address;

  /// A complaint about the typed address, shown by the field itself.
  final String? addressError;

  /// The six digits to compare, once keys are derived.
  final String? sas;
  final String? hubName;

  /// The hub's short fingerprint, for the fine print under a code.
  final String? fingerprint;
  final BmpRefusal? refusal;
  final BmpEnded? ended;

  /// The native library is missing or a call threw, already in words. Nothing in
  /// the app can work when this is set, so it is said by the shell rather than by
  /// whichever pane happens to be up.
  final String? bridgeError;

  final bool captureAvailable;
  final bool captureGranted;

  /// Why capture is impossible or was refused, already in plain words.
  final String? captureError;

  /// 0 to 1, this moment.
  final double level;

  /// 0 to 1, held on the meter so a quiet stretch still shows it was loud.
  final double peak;
  final int backlogMs;
  final BmpHealth health;
  final int packets;
  final String bytesLabel;
  final String codecLabel;
  final int datagram;
  final int drops;

  /// Where this phone writes its log, empty when it could not open one. The debug
  /// switch only appears with a file behind it.
  final String logPath;

  /// What the last share did, in one sentence: where the copy went, or why it did
  /// not. Empty until a person asks.
  final String logNote;
  final BmpPhoneSettings settings;
  final BmpPhoneFeatures features;

  /// True when the phone is connected and the PC says it is hearing this phone.
  bool get streaming => phase == BmpPhase.streaming;

  /// Connected, sending nothing: the warning that costs people the most time.
  bool get silent => streaming && level <= 0.01;

  bool get searching => phase == BmpPhase.searching;

  /// A new model with these fields swapped. Passing null means "leave it", which
  /// is why three switches carry the opposite reading: an attempt that ended has
  /// to drop what it left behind, and a forgotten PC has to stop being remembered.
  BmpPhoneModel copyWith({
    BmpPane? pane,
    BmpPhase? phase,
    int? welcomeStep,
    List<BmpFoundPc>? pcs,
    bool? searched,
    BmpFoundPc? lastPc,
    String? address,
    String? addressError,
    String? sas,
    String? hubName,
    String? fingerprint,
    BmpRefusal? refusal,
    BmpEnded? ended,
    String? bridgeError,
    bool? captureAvailable,
    bool? captureGranted,
    String? captureError,
    double? level,
    double? peak,
    int? backlogMs,
    BmpHealth? health,
    int? packets,
    String? bytesLabel,
    String? codecLabel,
    int? datagram,
    int? drops,
    String? logPath,
    String? logNote,
    BmpPhoneSettings? settings,
    BmpPhoneFeatures? features,
    /// The code, the PC's name and every complaint belonged to the attempt that
    /// just ended, so none of them outlive it.
    bool endedAttempt = false,
    /// Stop remembering the PC this phone last sent to.
    bool forgetPc = false,
    /// Capture was granted, which spends the reason it was refused.
    bool clearCaptureError = false,
  }) {
    return BmpPhoneModel(
      pane: pane ?? this.pane,
      phase: phase ?? this.phase,
      welcomeStep: welcomeStep ?? this.welcomeStep,
      pcs: pcs ?? this.pcs,
      searched: searched ?? this.searched,
      lastPc: forgetPc ? null : (lastPc ?? this.lastPc),
      address: address ?? this.address,
      addressError: endedAttempt ? null : (addressError ?? this.addressError),
      sas: endedAttempt ? null : (sas ?? this.sas),
      hubName: endedAttempt ? null : (hubName ?? this.hubName),
      fingerprint: endedAttempt ? null : (fingerprint ?? this.fingerprint),
      refusal: endedAttempt ? null : (refusal ?? this.refusal),
      ended: endedAttempt ? null : (ended ?? this.ended),
      bridgeError: bridgeError ?? this.bridgeError,
      captureAvailable: captureAvailable ?? this.captureAvailable,
      captureGranted: captureGranted ?? this.captureGranted,
      captureError: clearCaptureError ? null : (captureError ?? this.captureError),
      level: level ?? this.level,
      peak: peak ?? this.peak,
      backlogMs: backlogMs ?? this.backlogMs,
      health: health ?? this.health,
      packets: packets ?? this.packets,
      bytesLabel: bytesLabel ?? this.bytesLabel,
      codecLabel: codecLabel ?? this.codecLabel,
      datagram: datagram ?? this.datagram,
      drops: drops ?? this.drops,
      logPath: logPath ?? this.logPath,
      logNote: logNote ?? this.logNote,
      settings: settings ?? this.settings,
      features: features ?? this.features,
    );
  }
}

/// Which of the phone's panes is on screen. A route in the real app, a field in
/// the preview, and the same widget either way.
enum BmpPane { home, welcome, settings, advanced, gallery }

/// What the screens can ask for. Every one is optional so a preview or a test can
/// pass the handful a state actually needs.
class BmpPhoneActions {
  const BmpPhoneActions({
    this.onSearch,
    this.onWelcomeNext,
    this.onFinishWelcome,
    this.onPickPc,
    this.onConnectAddress,
    this.onCancel,
    this.onDisconnect,
    this.onAllowCapture,
    this.onStopCapture,
    this.onCopyCode,
    this.onOpenSettings,
    this.onOpenAdvanced,
    this.onOpenGallery,
    this.onBack,
    this.onSettingsChanged,
    this.onForgetPc,
    this.onCopyLogPath,
    this.onCopyLogText,
  });

  final VoidCallback? onSearch;

  /// Next page of the first-run tour, and leaving the tour for good.
  final VoidCallback? onWelcomeNext;
  final VoidCallback? onFinishWelcome;
  final void Function(BmpFoundPc pc)? onPickPc;
  final void Function(String address)? onConnectAddress;
  final VoidCallback? onCancel;
  final VoidCallback? onDisconnect;
  final VoidCallback? onAllowCapture;
  final VoidCallback? onStopCapture;
  final VoidCallback? onCopyCode;
  final VoidCallback? onOpenSettings;
  final VoidCallback? onOpenAdvanced;
  final VoidCallback? onOpenGallery;
  final VoidCallback? onBack;
  final void Function(BmpPhoneSettings settings)? onSettingsChanged;
  final void Function(BmpFoundPc pc)? onForgetPc;

  /// Put the log's path on the clipboard, and put the log itself there so it can
  /// be pasted into a bug report. A phone has no folder a person can browse.
  final VoidCallback? onCopyLogPath;
  final VoidCallback? onCopyLogText;
}
