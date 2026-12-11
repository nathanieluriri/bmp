/// Presentation logic that belongs to neither Flutter nor Rust.
///
/// Everything here is a pure function over the bridge DTOs, which is what makes
/// it unit-testable on any machine — `flutter test` runs these without the
/// native library.
library;

import 'rust/api.dart';

/// `flutter_rust_bridge` maps Rust `u64` counters to Dart `BigInt`, which is right
/// for a counter that must never wrap on the Rust side and clumsy in a widget.
/// These extensions are that translation. `BigInt.toInt` is exact for anything up
/// to 2^63, which every counter here is: they are packet and byte totals for a
/// single session.
extension CounterAccess on HubStateDto {
  int get packetCount => packets.toInt();

  int get byteCount => bytes.toInt();

  int get recordedDurationMs => recordedMs.toInt();

  /// Packets that failed decryption or the replay window. Non-zero while a phone
  /// is streaming means corruption, not interference.
  int get authFailureCount => authFailures.toInt();

  /// Pairings refused or dropped before they could stream.
  int get rejectedCount => rejected.toInt();
}

/// The mixer's own counters. `underruns` is the one that means "the user heard a
/// dropout"; the others explain why.
extension EngineCounterAccess on EngineDto {
  int get underrunCount => underruns.toInt();

  int get clippedBlockCount => clippedBlocks.toInt();

  int get starvedBlockCount => starvedBlocks.toInt();

  int get mixBlockCount => mixBlocks.toInt();

  int get frameCount => framesOutput.toInt();

  int get sourceCount => sources.length;
}

extension PeerCounterAccess on PeerDto {
  int get packetCount => packets.toInt();

  int get audioPacketCount => audioPackets.toInt();

  int get byteCount => bytes.toInt();

  int get frameCount => framesIn.toInt();

  int get lastSeenMs => lastRxMs.toInt();

  int get bufferDepthMs => depthMs.toInt();

  int get underrunCount => underruns.toInt();
}

extension SourceCounterAccess on SourceStateDto {
  int get packetCount => packets.toInt();

  int get byteCount => bytes.toInt();

  int get queueDepthMs => queueMs.toInt();

  int get dropCount => droppedFrames.toInt();

  int get encodeMicros => encodeUs.toInt();

  int get sequence => lastSeq.toInt();
}

/// Gain the mixer accepts. Above 1.0 the limiter is what stops clipping, so the
/// UI is allowed to ask for it but not to ask for nonsense.
double clampGain(double gain) => gain.isFinite ? gain.clamp(0.0, 2.0) : 0.0;

/// `"137 kbit/s"`, from the packet counters the hub reports.
String formatBitrate(int bytes, double seconds) {
  if (seconds <= 0 || bytes <= 0) {
    return '0 kbit/s';
  }
  final kbps = bytes * 8 / 1000 / seconds;
  return '${kbps.toStringAsFixed(kbps < 10 ? 1 : 0)} kbit/s';
}

/// The engine's canonical rate. `frames_in` is always counted here regardless of
/// the output device's rate, so it is the one clock that turns frames into
/// streaming seconds.
const int _canonicalSampleRate = 48000;

/// `"137 kbit/s"` over the window a peer actually streamed, not hub uptime.
///
/// Dividing a peer's byte total by engine uptime under-reports the rate for any
/// phone that joined after the hub launched — it spread the bytes over seconds
/// it was silent. `framesIn` is that peer's own received audio frames at the
/// canonical rate, so it is the honest denominator.
String formatStreamingBitrate(int bytes, int framesIn) {
  return formatBitrate(bytes, framesIn / _canonicalSampleRate);
}

/// `"42 KB"`, `"1.4 MB"`.
String formatBytes(int bytes) {
  if (bytes < 1024) {
    return '$bytes B';
  }
  if (bytes < 1024 * 1024) {
    return '${(bytes / 1024).toStringAsFixed(0)} KB';
  }
  return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB';
}

/// `"1.2 s"` / `"840 ms"`.
String formatMs(int ms) =>
    ms >= 1000 ? '${(ms / 1000).toStringAsFixed(2)} s' : '$ms ms';

/// The phone's backlog, in the words a user would use. A queue is normal for a
/// few tens of milliseconds; a growing one means the Wi-Fi cannot keep up.
String bufferingLabel(int ms) {
  if (ms <= 0) {
    return 'no backlog';
  }
  if (ms < 250) {
    return '$ms ms queued';
  }
  return 'backlog ${formatMs(ms)} — the network is behind';
}

/// One-word status for a peer row, in the order the user cares about.
String peerStatus(PeerDto p) {
  if (!p.accepted) {
    return 'awaiting approval';
  }
  if (p.stale) {
    return 'silent';
  }
  if (p.muted) {
    return 'muted';
  }
  if (p.streaming) {
    return 'streaming';
  }
  return 'connected';
}

/// Whether the hub screen should show an "Allow" button for this peer.
bool peerNeedsDecision(PeerDto p) => !p.accepted;

/// What the phone's one state word means to a person holding the phone.
///
/// The keys are item 7's vocabulary: `UiState::as_str` in rust/bmp-networking/src/sender.rs,
/// which is the only set of words a screen may print. The sender's own states (verifying, live,
/// disconnected, rejected, lost) are its machinery and never reach this map, because each one is
/// a claim about the transport that the PC has not confirmed.
String sourceStateHint(String state) => switch (state) {
      'idle' => 'Not connected.',
      'connecting' => 'Saying hello to the PC…',
      'comparing code' => 'Compare the code on both screens, then continue.',
      'waiting for approval' => 'Waiting for someone to press Allow on the PC.',
      'connected' => 'Paired. The PC has not said it can hear you yet.',
      'streaming' => 'Streaming.',
      'reconnecting' => 'The PC went quiet. This phone is asking again.',
      'refused' => 'The PC refused this pairing.',
      'ended' => 'The PC ended this pairing.',
      _ => state,
    };

/// True only while the PC reports it is hearing this phone. Not a transport flag: a paired
/// phone that has captured nothing is 'connected', and must not be drawn as streaming.
bool isLive(String state) => state == 'streaming';

/// Item 9's four words, spelled as `Health::as_str` in
/// rust/bmp-common/src/health.rs spells them. They are the only grades a screen
/// may print, and both rows carry one: `PeerDto.health` is the hub's own reading
/// of an uplink, `SourceStateDto.health` the phone's reading of the same link,
/// capped by whatever the hub sealed about it.
const List<String> healthWords = ['offline', 'weak', 'good', 'great'];

/// What a link grade says to a person looking at the row.
///
/// Each sentence is the screen-facing form of one `Health` variant doc in
/// rust/bmp-common/src/health.rs, so a word on a row can be read back against
/// the bar that produced it. An empty grade says nothing, which is the correct
/// answer for a hub row whose first heartbeat has not gone out; any other word
/// is one this build does not know and is passed through, as `sourceStateHint`
/// does, so the mismatch is visible instead of smoothed into a reassuring
/// sentence.
String healthHint(String health) => switch (health) {
      'offline' => 'No link to the PC.',
      'weak' => 'Something is arriving, too patchily to trust.',
      'good' => 'Arriving, with room to spare.',
      'great' => 'Arriving as fresh as this link can make it.',
      _ => health,
    };

/// Item 9's figures are nullable, and `null` is not zero: it means the PC has
/// not looked, which is a different sentence from a link that measured clean.
/// This is the one wording for that absence.
const String noFigure = 'no reading';

/// Loss as a percentage. The wire carries basis points (100 bp = 1%) because the
/// hub counts them in a u16, so the division happens here rather than at either
/// end of the link.
String formatLoss(int? bp) =>
    bp == null ? noFigure : '${(bp / 100).toStringAsFixed(1)}% lost';

/// One of item 9's ms figures, or the words that say it was never measured.
String formatFigure(int? ms) => ms == null ? noFigure : formatMs(ms);

/// A short, stable label for a device dropdown entry.
String deviceLabel(DeviceDto d) => d.usable
    ? d.summary
    : '${d.summary} — not usable by BMP';

/// Which pairing step the hub screen is in, so it can show one instruction at a
/// time instead of a wall of numbers.
String hubHint(HubStateDto s) {
  if (!s.running) {
    return 'Start the hub to let this PC accept audio from a phone.';
  }
  if (s.pending.isNotEmpty) {
    final p = s.pending.first;
    return '${p.name} wants to stream. Check its code is ${p.sas}, then Allow or Deny.';
  }
  if (!s.hasBackend && !s.recording) {
    return 'No audio output device found. Pick one, or connect headphones.';
  }
  if (s.peers.isEmpty) {
    return 'Waiting for a paired phone to connect.';
  }
  final live = s.peers.where((p) => p.streaming).length;
  if (live == 0) {
    return 'Connected, but nothing is streaming yet.';
  }
  return 'Playing $live stream${live == 1 ? '' : 's'} through ${s.engine.device}.';
}
