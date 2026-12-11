import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:bmp_bridge/testing.dart';

void main() {
  group('formatting', () {
    test('bitrate divides by the window, not by zero', () {
      expect(formatBitrate(43_000, 2.5), '138 kbit/s');
      expect(formatBitrate(0, 0), '0 kbit/s');
      expect(formatBitrate(100, 2), '0.4 kbit/s');
    });

    test('peer bitrate uses streaming frames, not hub uptime', () {
      // 96000 canonical frames = 2 s of audio; 34 KB over 2 s = 136 kbit/s.
      expect(formatStreamingBitrate(34_000, 96_000), '136 kbit/s');
      // No frames decoded yet: never divide by zero, even with bytes counted.
      expect(formatStreamingBitrate(1_800, 0), '0 kbit/s');
      // A late joiner reports its own rate, not the rate smeared over uptime.
      expect(formatStreamingBitrate(60_000, 240_000), '96 kbit/s');
    });

    test('byte and duration units stay short enough to fit a row', () {
      expect(formatBytes(512), '512 B');
      expect(formatBytes(43_000), '42 KB');
      expect(formatBytes(3_200_000), '3.1 MB');
      expect(formatMs(840), '840 ms');
      expect(formatMs(1500), '1.50 s');
    });

    test('gain is clamped to what the mixer accepts', () {
      expect(clampGain(-1), 0.0);
      expect(clampGain(9), 2.0);
      expect(clampGain(double.nan), 0.0);
    });
  });

  group('peer status', () {
    test('an unapproved peer reads as awaiting approval even while streaming',
        () {
      expect(peerStatus(fakePeer(accepted: false, streaming: true)),
          'awaiting approval');
      expect(peerNeedsDecision(fakePeer(accepted: false)), isTrue);
      expect(peerNeedsDecision(fakePeer()), isFalse);
    });

    test('muted beats streaming, silent beats both', () {
      expect(peerStatus(fakePeer(muted: true)), 'muted');
      expect(peerStatus(fakePeer(stale: true, muted: true)), 'silent');
      expect(peerStatus(fakePeer()), 'streaming');
      expect(peerStatus(fakePeer(streaming: false)), 'connected');
    });
  });

  group('source state', () {
    test('every state the Rust side can report has an explanation', () {
      // Keep this list in step with UiState::as_str in bmp-networking. Item 7 gives a screen
      // exactly one set of words, and this is it.
      const states = [
        'idle',
        'connecting',
        'comparing code',
        'waiting for approval',
        'connected',
        'streaming',
        'reconnecting',
        'refused',
        'ended',
      ];
      for (final s in states) {
        expect(sourceStateHint(s), isNot(s), reason: '$s needs a message');
      }
      // The sender's own states are machinery. If one of these ever reaches Dart the row came
      // from the transport rather than from the UI enum, so it gets no friendly sentence here.
      const machinery = ['live', 'verifying', 'rejected', 'disconnected', 'lost'];
      for (final word in machinery) {
        expect(sourceStateHint(word), word,
            reason: '$word belongs to the sender, not to the screen');
      }
      // Streaming is the PC's confirmation that it hears this phone, so the quiet word for a
      // paired-but-silent session must not read as live.
      expect(isLive('streaming'), isTrue);
      expect(isLive('connected'), isFalse);
      expect(isLive('waiting for approval'), isFalse);
    });

    test('an unknown state is passed through, not hidden', () {
      expect(sourceStateHint('something-new'), 'something-new');
    });

    test('buffering words escalate with the backlog', () {
      expect(bufferingLabel(0), 'no backlog');
      expect(bufferingLabel(120), '120 ms queued');
      expect(bufferingLabel(900), contains('behind'));
    });
  });

  group('hub hint', () {
    test('a pending pairing is the one instruction that matters', () {
      final s = fakeHubState(pending: [fakePending(sas: '123456')]);
      expect(hubHint(s), contains('123456'));
      expect(hubHint(s), contains('Allow'));
    });

    test('no backend says so instead of claiming to play', () {
      expect(hubHint(fakeHubState(hasBackend: false)), contains('output device'));
    });

    test('a live stream reports the endpoint it is playing through', () {
      final s = fakeHubState(peers: [fakePeer()], engineState: fakeEngine(deviceName: 'XM5'));
      expect(hubHint(s), contains('1 stream'));
      expect(hubHint(s), contains('XM5'));
    });

    test('stopped hub tells the user to start it', () {
      expect(hubHint(fakeHubState(running: false)), contains('Start the hub'));
    });
  });

  test('device labels mark unusable endpoints', () {
    expect(deviceLabel(fakeDevice()), contains('WH-1000XM5'));
    expect(deviceLabel(fakeDevice(usable: false)), contains('not usable'));
  });

  test('counters come through as plain ints', () {
    final s = fakeHubState(packets: 250, bytes: 43_000);
    expect(s.packetCount, 250);
    expect(s.byteCount, 43_000);
    expect(fakePeer(packets: 250).packetCount, 250);
    expect(fakeSourceState(packets: 1200).packetCount ~/ 100, 12);
  });
}
