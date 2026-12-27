/// Presentation logic that belongs to neither Flutter nor Rust.
///
/// Everything here is a pure function over the bridge DTOs, which is what makes
/// it unit-testable on any machine: `flutter test` runs these without the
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

  int get lostCount => lost.toInt();

  int get recoveredCount => recovered.toInt();
}

extension SourceCounterAccess on SourceStateDto {
  int get packetCount => packets.toInt();

  int get byteCount => bytes.toInt();

  int get queueDepthMs => queueMs.toInt();

  int get dropCount => droppedFrames.toInt();

  int get encodeMicros => encodeUs.toInt();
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
/// phone that joined after the hub launched: it spread the bytes over seconds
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
  if (ms < 150) {
    return '$ms ms queued';
  }
  return '${formatMs(ms)} behind, the network cannot keep up';
}

/// One-word status for a peer row, in the order the user cares about.
String peerStatus(PeerDto p) {
  if (!p.accepted) {
    return 'awaiting approval';
  }
  if (p.stale) {
    return 'silent';
  }
  if (p.held) {
    return 'paused here';
  }
  if (p.muted) {
    return 'muted';
  }
  if (p.paused) {
    return 'nothing playing';
  }
  if (p.streaming) {
    return 'streaming';
  }
  return 'connected';
}

/// Whether the hub screen should show an "Allow" button for this peer.
bool peerNeedsDecision(PeerDto p) => !p.accepted;

/// What the sender's state string means to a person holding the device.
String sourceStateHint(String state) => switch (state) {
      'idle' => 'Not sending.',
      'connecting' => 'Saying hello…',
      'verifying' => 'Check that both screens show the same numbers.',
      'waiting for approval' =>
        'Check that both screens show the same numbers, then press Allow on the other device.',
      'live' => 'Sending.',
      'lost' => 'Connection lost, trying again…',
      'rejected' => 'The other device refused.',
      _ => state,
    };

/// How well the link is doing, in words, from what the hub measures.
String linkQuality(PeerDto p) {
  final total = p.audioPacketCount + p.lostCount + p.recoveredCount;
  if (total < 100) {
    return 'measuring';
  }
  final audible = p.lostCount / total;
  if (audible > 0.01) {
    return 'poor Wi-Fi';
  }
  if (audible > 0.001 || p.recoveredCount / total > 0.03) {
    return 'fair Wi-Fi';
  }
  return 'good Wi-Fi';
}

/// How the sender's link looks from its side, from the round trip it measures.
String sendQuality(SourceStateDto s) {
  if (s.rttMs <= 0) {
    return 'measuring';
  }
  if (s.rttMs > 120) {
    return 'weak Wi-Fi';
  }
  return s.rttMs > 40 ? 'fair Wi-Fi' : 'good Wi-Fi';
}

/// True when a source is sending audio the hub can play.
bool isLive(String state) => state == 'live';

/// A short, stable label for a device dropdown entry.
String deviceLabel(DeviceDto d) => d.usable
    ? d.summary
    : '${d.summary} (not usable by BMP)';

/// Which pairing step the hub screen is in, so it can show one instruction at a
/// time instead of a wall of numbers.
String hubHint(HubStateDto s) {
  if (!s.running) {
    return 'Start the hub and any paired device can play here.';
  }
  if (s.pending.isNotEmpty) {
    final p = s.pending.first;
    return '${p.name} wants to play here. Check its code is ${p.sas}, then Allow or Deny.';
  }
  if (!s.hasBackend && !s.recording) {
    return 'No audio output device found. Pick one, or connect headphones.';
  }
  if (s.peers.isEmpty) {
    return 'Waiting for a device to connect.';
  }
  final live = s.peers.where((p) => p.streaming && !p.held && !p.paused).length;
  if (live == 0) {
    return 'Connected, nothing is playing right now.';
  }
  return 'Playing $live stream${live == 1 ? '' : 's'} through ${s.engine.device}.';
}
