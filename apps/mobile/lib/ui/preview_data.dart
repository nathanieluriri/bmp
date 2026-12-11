// Every state a phone can be in, as data. The preview switches between these and
// the screenshot runner walks the whole list, so a state that is not in here does
// not exist as far as CI is concerned.
import 'package:bmp_ui/bmp_ui.dart';

import 'view_models.dart';

/// One named state, plus what the switcher should call it.
class BmpPhoneStage {
  const BmpPhoneStage(this.name, this.model, {this.note});

  final String name;
  final BmpPhoneModel model;

  /// What to look for in the screenshot.
  final String? note;
}

const BmpFoundPc deskPc = BmpFoundPc(
  name: 'DESKTOP-A7Q2',
  address: '192.168.1.10',
  port: 9413,
  version: 'v0.1.0',
);

const BmpFoundPc laptopPc = BmpFoundPc(
  name: 'Studio-14',
  address: '192.168.1.22',
  port: 9413,
  version: 'v0.1.0',
);

const BmpFoundPc oldPc = BmpFoundPc(
  name: 'OLD-OFFICE',
  address: '192.168.1.31',
  port: 9413,
  version: 'v0.0.4',
  compatible: false,
);

const BmpFoundPc gonePc = BmpFoundPc(
  name: 'DESKTOP-A7Q2',
  address: '192.168.1.10',
  port: 9413,
  version: 'v0.1.0',
  lastSeen: '2 min ago',
);

const BmpPhoneSettings baseSettings = BmpPhoneSettings(
  identity: 'Pixel-8a',
  hubAddress: '192.168.1.10:9413',
);

/// A session that is running: 3.1 MB sent, Opus at 96 kbit/s, 1180 byte packets.
const BmpPhoneModel _live = BmpPhoneModel(
  phase: BmpPhase.streaming,
  hubName: 'DESKTOP-A7Q2',
  captureGranted: true,
  level: 0.62,
  peak: 0.91,
  health: BmpHealth.great,
  packets: 2740,
  bytesLabel: '3.1 MB',
  codecLabel: 'Opus 96k',
  datagram: 1180,
  settings: baseSettings,
);

final List<BmpPhoneStage> bmpPhoneStages = [
  BmpPhoneStage(
    'Welcome',
    const BmpPhoneModel(pane: BmpPane.welcome, settings: baseSettings),
    note: 'three numbered lines, one primary button',
  ),
  BmpPhoneStage(
    'Open BMP on your PC',
    const BmpPhoneModel(pane: BmpPane.welcome, welcomeStep: 1, settings: baseSettings),
    note: 'the PC half spelled out, plus the fallback address field',
  ),
  BmpPhoneStage(
    'First run',
    const BmpPhoneModel(settings: baseSettings),
    note: 'nothing paired: one big search button, no last-time card',
  ),
  BmpPhoneStage(
    'Returning user',
    const BmpPhoneModel(lastPc: deskPc, searched: false, settings: baseSettings),
    note: 'the paired PC is the hero, search is secondary',
  ),
  BmpPhoneStage(
    'Searching',
    const BmpPhoneModel(phase: BmpPhase.searching, settings: baseSettings),
    note: 'meter moves, words say it is quick',
  ),
  BmpPhoneStage(
    'One PC found',
    const BmpPhoneModel(pcs: [deskPc], searched: true, settings: baseSettings),
  ),
  BmpPhoneStage(
    'Several PCs found',
    const BmpPhoneModel(pcs: [deskPc, laptopPc, oldPc], searched: true, settings: baseSettings),
    note: 'the old version is not tappable and says why',
  ),
  BmpPhoneStage(
    'None found',
    const BmpPhoneModel(searched: true, settings: baseSettings),
    note: 'drawn empty mark, one way out, address field below',
  ),
  BmpPhoneStage(
    'Bad address',
    const BmpPhoneModel(
      searched: true,
      address: '192.168.1',
      addressError: 'That is not a complete address.',
      settings: baseSettings,
    ),
    note: 'the field carries the complaint, not a toast',
  ),
  BmpPhoneStage(
    'Connecting',
    const BmpPhoneModel(
      phase: BmpPhase.connecting,
      hubName: 'DESKTOP-A7Q2',
      settings: baseSettings,
    ),
  ),
  BmpPhoneStage(
    'Compare the code',
    const BmpPhoneModel(
      phase: BmpPhase.comparingCode,
      hubName: 'DESKTOP-A7Q2',
      sas: '483921',
      fingerprint: '9f2c…44b1',
      settings: baseSettings,
    ),
    note: 'six plates, big enough to read across a room',
  ),
  BmpPhoneStage(
    'Waiting for the PC',
    const BmpPhoneModel(
      phase: BmpPhase.waitingForApproval,
      hubName: 'DESKTOP-A7Q2',
      sas: '483921',
      fingerprint: '9f2c…44b1',
      settings: baseSettings,
    ),
    note: 'the code stays up, a weak banner says nothing is playing',
  ),
  for (final refusal in BmpRefusal.values)
    BmpPhoneStage(
      'Refused: ${refusal.name}',
      BmpPhoneModel(
        phase: BmpPhase.refused,
        refusal: refusal,
        hubName: deskPc.name,
        settings: baseSettings,
      ),
      note: 'a reason and one way forward',
    ),
  for (final end in BmpEnded.values)
    BmpPhoneStage(
      'Ended: ${end.name}',
      BmpPhoneModel(
        phase: BmpPhase.ended,
        ended: end,
        hubName: deskPc.name,
        packets: 1180,
        bytesLabel: '1.4 MB',
        fingerprint: '9f2c…44b1',
        settings: baseSettings,
      ),
      note: 'past tense, and a way back in',
    ),
  BmpPhoneStage(
    'Capture explainer',
    _live.copyWith(phase: BmpPhase.connected, captureGranted: false),
    note: 'says it does not use the microphone',
  ),
  BmpPhoneStage(
    'Capture denied',
    _live.copyWith(
      phase: BmpPhase.connected,
      captureGranted: false,
      captureError: 'Android did not allow the capture, so there is nothing to '
          'send yet.',
    ),
  ),
  BmpPhoneStage(
    'No capture here',
    _live.copyWith(
      phase: BmpPhase.connected,
      captureGranted: false,
      captureAvailable: false,
    ),
    note: 'the honest version on a phone that cannot do this',
  ),
  BmpPhoneStage(
    'Connected, quiet',
    _live.copyWith(phase: BmpPhase.connected, level: 0, peak: 0, packets: 0, bytesLabel: '0 B'),
    note: 'link is open, meter is flat, no green anywhere',
  ),
  BmpPhoneStage('Streaming', _live),
  BmpPhoneStage(
    'Silent audio',
    _live.copyWith(level: 0, peak: 0.34),
    note: 'the warning that saves ten minutes of guessing',
  ),
  BmpPhoneStage(
    'Weak link',
    _live.copyWith(health: BmpHealth.weak, drops: 43, level: 0.4),
    note: 'a word and a shape, not only an amber bar',
  ),
  BmpPhoneStage(
    'Big backlog',
    _live.copyWith(health: BmpHealth.weak, backlogMs: 1400, level: 0.55),
    note: 'says the Wi-Fi is behind in seconds',
  ),
  BmpPhoneStage(
    'Reconnecting',
    _live.copyWith(
      phase: BmpPhase.reconnecting,
      health: BmpHealth.offline,
      level: 0,
      backlogMs: 260,
    ),
    note: 'reassuring, not an error',
  ),
  BmpPhoneStage(
    'Bridge failed',
    const BmpPhoneModel(
      bridgeError: 'The native sender library did not load. Reinstall BMP.',
      settings: baseSettings,
    ),
    note: 'the one failure that is not the network',
  ),
  BmpPhoneStage(
    'Paired with an old PC',
    const BmpPhoneModel(lastPc: gonePc, searched: true, settings: baseSettings),
    note: 'last seen in words',
  ),
  BmpPhoneStage(
    'Settings',
    const BmpPhoneModel(
      pane: BmpPane.settings,
      lastPc: deskPc,
      settings: baseSettings,
      logPath: '/data/user/0/local.bmp.bmp_mobile/cache/bmp.log',
    ),
  ),
  BmpPhoneStage(
    'Advanced',
    const BmpPhoneModel(
      pane: BmpPane.advanced,
      lastPc: deskPc,
      pcs: [deskPc, laptopPc],
      settings: baseSettings,
      packets: 2740,
      bytesLabel: '3.1 MB',
      drops: 12,
      backlogMs: 140,
      logPath: '/data/user/0/local.bmp.bmp_mobile/cache/bmp.log',
      logNote: 'Copied 14 kB of text.',
    ),
    note: 'a hold button for the destructive thing',
  ),
  BmpPhoneStage(
    'Components',
    const BmpPhoneModel(pane: BmpPane.gallery, settings: baseSettings),
    note: 'the whole library, inside the app shell',
  ),
];

/// What the preview wires every button to. The chain is one tap deep on purpose:
/// enough that a reviewer can walk the flow, not a second state machine.
BmpPhoneActions bmpPreviewActions(BmpPhoneModel m, void Function(BmpPhoneModel) set) {
  return BmpPhoneActions(
    onSearch: () => set(m.copyWith(phase: BmpPhase.searching, pcs: const [], searched: false)),
    onWelcomeNext: () => set(m.copyWith(welcomeStep: 1)),
    onFinishWelcome: () => set(m.copyWith(pane: BmpPane.home, welcomeStep: 0)),
    onPickPc: (pc) => set(m.copyWith(
      pane: BmpPane.home,
      phase: BmpPhase.connecting,
      hubName: pc.name,
      address: pc.address,
      lastPc: pc,
    )),
    onConnectAddress: (value) => set(m.copyWith(
      pane: BmpPane.home,
      phase: BmpPhase.connecting,
      address: value,
      hubName: deskPc.name,
    )),
    onCancel: () => set(m.copyWith(phase: BmpPhase.idle, endedAttempt: true)),
    onDisconnect: () => set(m.copyWith(
      phase: BmpPhase.idle,
      pane: BmpPane.home,
      endedAttempt: true,
      captureGranted: false,
      level: 0,
      peak: 0,
      packets: 0,
      bytesLabel: '0 B',
      drops: 0,
      backlogMs: 0,
      health: BmpHealth.offline,
    )),
    onAllowCapture: () => set(m.copyWith(
      captureGranted: true,
      clearCaptureError: true,
      phase: BmpPhase.streaming,
      health: BmpHealth.great,
    )),
    onStopCapture: () => set(m.copyWith(
      captureGranted: false,
      phase: BmpPhase.connected,
      level: 0,
      peak: 0,
      health: BmpHealth.good,
    )),
    onOpenSettings: () => set(m.copyWith(pane: BmpPane.settings)),
    onOpenAdvanced: () => set(m.copyWith(pane: BmpPane.advanced)),
    onOpenGallery: () => set(m.copyWith(pane: BmpPane.gallery)),
    onBack: () => set(m.copyWith(pane: BmpPane.home)),
    onCopyLogPath: () => set(m.copyWith(logNote: 'Copied the path.')),
    onCopyLogText: () => set(m.copyWith(logNote: 'Copied 14 kB of text.')),
    onSettingsChanged: (next) => set(m.copyWith(settings: next)),
    onForgetPc: (pc) => set(m.copyWith(forgetPc: true, searched: true)),
  );
}

/// The glyph the switcher shows per pane, so the list reads as a journey.
BmpGlyph bmpStageGlyph(BmpPhoneStage stage) {
  final pane = stage.model.pane;
  if (pane == BmpPane.gallery) {
    return BmpGlyph.check;
  }
  if (pane == BmpPane.settings || pane == BmpPane.advanced) {
    return BmpGlyph.settings;
  }
  if (pane == BmpPane.welcome) {
    return BmpGlyph.phone;
  }
  return switch (stage.model.phase) {
    BmpPhase.searching => BmpGlyph.search,
    BmpPhase.connecting => BmpGlyph.link,
    BmpPhase.comparingCode || BmpPhase.waitingForApproval => BmpGlyph.key,
    BmpPhase.refused || BmpPhase.ended => BmpGlyph.warning,
    BmpPhase.connected => BmpGlyph.desktop,
    BmpPhase.streaming => BmpGlyph.sound,
    BmpPhase.reconnecting => BmpGlyph.wifi,
    BmpPhase.idle => BmpGlyph.desktop,
  };
}
