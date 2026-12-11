// Every state a PC can be in, as data. The preview switches between these and
// the screenshot runner walks the whole list, so a state missing here is a state
// that does not exist as far as CI is concerned.
import 'package:bmp_ui/bmp_ui.dart';

import 'view_models.dart';

/// One named state, plus what the switcher should call it.
class BmpPcStage {
  const BmpPcStage(this.name, this.model, {this.note});

  final String name;
  final BmpPcModel model;

  /// What to look for in the screenshot.
  final String? note;
}

/// First, so "no particular device" is a row like any other.
const BmpOutputDevice systemOut = BmpOutputDevice(
  id: '',
  name: 'System default output',
  isDefault: true,
);

const BmpOutputDevice speakers = BmpOutputDevice(
  id: 'realtek',
  name: 'Speakers (Realtek)',
  kind: 'speaker',
  backend: 'Windows WASAPI',
);

const BmpOutputDevice monitor = BmpOutputDevice(
  id: 'hdmi',
  name: 'Studio Display (HDMI)',
  kind: 'hdmi',
  backend: 'Windows WASAPI',
  sampleRates: [96000, 48000],
);

const BmpOutputDevice buds = BmpOutputDevice(
  id: 'bt-av',
  name: 'WH-1000XM5',
  kind: 'bluetooth',
  backend: 'Windows WASAPI',
  sampleRates: [44100],
);

const BmpOutputDevice monoHorn = BmpOutputDevice(
  id: 'mono',
  name: 'Desk Speaker (mono)',
  kind: 'speaker',
  channels: 1,
  usable: false,
);

const List<BmpOutputDevice> outputs = [systemOut, speakers, monitor, buds, monoHorn];

const BmpPairRequest firstRequest = BmpPairRequest(
  deviceId: 'a71f0c92b3d40e18',
  name: 'Pixel 9',
  sas: '483921',
  waitedSeconds: 25,
);

const BmpPairRequest secondRequest = BmpPairRequest(
  deviceId: '44b1c0de9922aa07',
  name: 'Galaxy S24',
  sas: '117460',
  platform: 'android',
  waitedSeconds: 75,
);

/// Asks while the room is already full, so Allow has to say no.
const BmpPairRequest thirdRequest = BmpPairRequest(
  deviceId: '5cd2e7b81f04a3d6',
  name: 'Xiaomi 14',
  sas: '902164',
  platform: 'android',
  waitedSeconds: 4,
);

const BmpPeer pixel = BmpPeer(
  deviceId: 'a71f0c92b3d40e18',
  name: 'Pixel 9',
  addr: '192.168.1.64',
  level: 0.62,
  peak: 0.91,
  bytesLabel: '41.2 MB',
  latencyMs: 96,
  depthMs: 78,
);

/// The same phone before Allow. `PeerDto.accepted` is false at this point, so no
/// address is in use and nothing is buffered: the row may not claim either.
const BmpPeer asking = BmpPeer(
  deviceId: 'a71f0c92b3d40e18',
  name: 'Pixel 9',
  phase: BmpPeerPhase.awaitingApproval,
  codecLabel: '',
  health: BmpHealth.offline,
  bytesLabel: '0 B',
);

const BmpPeer s24 = BmpPeer(
  deviceId: '44b1c0de9922aa07',
  name: 'Galaxy S24',
  addr: '192.168.1.71',
  level: 0.34,
  peak: 0.7,
  gain: 0.8,
  bytesLabel: '12.8 MB',
  latencyMs: 112,
  depthMs: 90,
);

const BmpPeer iPad = BmpPeer(
  deviceId: '0c92b3d4a71f0e18',
  name: 'iPad Air',
  platform: 'ios',
  addr: '192.168.1.88',
  level: 0.48,
  peak: 0.55,
  gain: 1.2,
  bytesLabel: '6.4 MB',
  latencyMs: 88,
  depthMs: 60,
);

const BmpPeer oldPhone = BmpPeer(
  deviceId: '9922aa0744b1c0de',
  name: 'Redmi Note 12',
  addr: '192.168.1.95',
  level: 0.22,
  peak: 0.4,
  codecLabel: 'PCM',
  bytesLabel: '88 MB',
  latencyMs: 240,
  depthMs: 320,
  underruns: 14,
);

const BmpPairedPhone pairedPixel = BmpPairedPhone(
  deviceId: 'a71f0c92b3d40e18',
  name: 'Pixel 9',
  lastSeen: 'just now',
  codecLabel: 'Opus 96k',
  online: true,
);

const BmpPairedPhone pairedS24 = BmpPairedPhone(
  deviceId: '44b1c0de9922aa07',
  name: 'Galaxy S24',
  lastSeen: '3 hr ago',
  codecLabel: 'Opus 96k',
);

const BmpPairedPhone pairedOld = BmpPairedPhone(
  deviceId: '9922aa0744b1c0de',
  name: 'Redmi Note 12',
  lastSeen: '2 weeks ago',
  versionOk: false,
);

const BmpPairedPhone pairedNever = BmpPairedPhone(
  deviceId: '1234abcd5678ef90',
  name: 'Pixel 6a',
);

const BmpPcSettings baseSettings = BmpPcSettings(hubName: 'Studio Desktop', port: 48090);

/// A hub that is up and carrying sound, which most states are a variation of.
const BmpPcModel _on = BmpPcModel(
  running: true,
  firstRun: false,
  hubName: 'Studio Desktop',
  address: '192.168.1.10:48090',
  fingerprint: '9f2c…44b1',
  output: speakers,
  outputs: outputs,
  phones: [pixel],
  paired: [pairedPixel, pairedS24, pairedOld, pairedNever],
  packets: 41820,
  bytesLabel: '60.4 MB',
  uptimeLabel: '18 min',
  enginePeak: 0.83,
  settings: baseSettings,
);

final List<BmpPcStage> bmpPcStages = [
  BmpPcStage(
    'Welcome',
    const BmpPcModel(pane: BmpPane.welcome, outputs: outputs, settings: baseSettings),
    note: 'what the hub does, three facts, one button',
  ),
  BmpPcStage(
    'Pick an output',
    const BmpPcModel(
      pane: BmpPane.welcome,
      welcomeStep: 1,
      outputs: outputs,
      output: speakers,
      settings: baseSettings,
    ),
    note: 'the mono endpoint says it cannot be used',
  ),
  BmpPcStage(
    'Test sound playing',
    const BmpPcModel(
      pane: BmpPane.welcome,
      welcomeStep: 1,
      outputs: outputs,
      output: speakers,
      tonePlaying: true,
      settings: baseSettings,
    ),
    note: 'the button changed and a meter appeared, so the right device is audible',
  ),
  BmpPcStage(
    'No output found',
    const BmpPcModel(
      pane: BmpPane.welcome,
      welcomeStep: 1,
      outputs: [monoHorn],
      hasBackend: false,
      settings: baseSettings,
    ),
    note: 'a reason and a way out, not a red X',
  ),
  BmpPcStage(
    'Firewall help',
    const BmpPcModel(
      pane: BmpPane.welcome,
      welcomeStep: 2,
      outputs: outputs,
      output: speakers,
      address: '192.168.1.10:48090',
      settings: baseSettings,
    ),
    note: 'the address is on the card, because that is the fix that works',
  ),
  BmpPcStage(
    'Hub stopped',
    const BmpPcModel(outputs: outputs, output: speakers, settings: baseSettings, paired: [pairedS24]),
    note: 'one button, and paired phones are not forgotten',
  ),
  BmpPcStage(
    'Waiting for a phone',
    _on.copyWith(phones: const [], requests: const []),
    note: 'listening with nothing on it: the address, and what to do next',
  ),
  BmpPcStage(
    'Approve a code',
    _on.copyWith(
      requests: [firstRequest],
      phones: [asking],
    ),
    note: 'six digits big enough to read across a desk',
  ),
  BmpPcStage(
    'Room for one more',
    _on.copyWith(requests: [thirdRequest], phones: [pixel, s24, iPad, oldPhone]),
    note: 'Allow is off and says why, in the same card',
  ),
  BmpPcStage(
    'One phone playing',
    _on.copyWith(requests: const []),
    note: 'level, its own volume, its own mute',
  ),
  BmpPcStage(
    'A phone is joining',
    _on.copyWith(requests: const [], phones: [pixel.copyWith(phase: BmpPeerPhase.connecting, health: BmpHealth.weak, level: 0, depthMs: 0, latencyMs: 0, bytesLabel: '0 B')]),
    note: 'accepted, not yet audible: the gap where most apps show a green bar',
  ),
  BmpPcStage(
    'Second phone asks',
    _on.copyWith(requests: [secondRequest]),
    note: 'the common gig case: one is already playing while another waits',
  ),
  BmpPcStage(
    'Four phones playing',
    _on.copyWith(phones: [pixel, s24, iPad, oldPhone], masterGain: 0.9),
    note: 'a mix bar appears once there is more than one',
  ),
  BmpPcStage(
    'One phone muted',
    _on.copyWith(phones: [pixel.copyWith(muted: true, level: 0), s24]),
    note: 'the fader is greyed and the row still shows its level was there',
  ),
  BmpPcStage(
    'Connected, nothing arriving',
    _on.copyWith(phones: [pixel.copyWith(phase: BmpPeerPhase.connected, level: 0, peak: 0.4, bytesLabel: '0 B', depthMs: 0, latencyMs: 0, endedNote: 'says it is playing')]),
    note: 'the honest warning, rather than a green bar',
  ),
  BmpPcStage(
    'Weak link',
    _on.copyWith(phones: [pixel.copyWith(health: BmpHealth.weak, lossBp: 380, depthMs: 420, level: 0.4)]),
    note: 'a word and a shape, plus the numbers behind it',
  ),
  BmpPcStage(
    'Reconnecting',
    _on.copyWith(phones: [pixel.copyWith(phase: BmpPeerPhase.reconnecting, health: BmpHealth.offline, level: 0, lastSeen: '9 s ago')]),
    note: 'reassuring: the pairing survives, nothing has to be approved again',
  ),
  BmpPcStage(
    'Phone ended',
    _on.copyWith(phones: [pixel.copyWith(phase: BmpPeerPhase.ended, level: 0, health: BmpHealth.offline, endedNote: 'left the network')]),
    note: 'past tense, still listed, no green anywhere',
  ),
  BmpPcStage(
    'Output lost mid-set',
    _on.copyWith(
      notice: 'Speakers (Realtek) stopped answering halfway through.',
      phones: [pixel, s24],
    ),
    note: 'the phones are still fine, so say which part broke',
  ),
  BmpPcStage(
    'No audio engine',
    const BmpPcModel(
      firstRun: false,
      bridgeError: 'bmp_bridge.dll was not found next to bmp_desktop.exe.',
      outputs: outputs,
      settings: baseSettings,
    ),
    note: 'a half-installed build explains itself instead of showing a blank window',
  ),
  BmpPcStage(
    'Phones this PC knows',
    _on.copyWith(pane: BmpPane.devices, requests: const []),
    note: 'last heard in words, and a Forget per row',
  ),
  BmpPcStage(
    'Nothing remembered',
    const BmpPcModel(
      pane: BmpPane.devices,
      running: true,
      hubName: 'Studio Desktop',
      address: '192.168.1.10:48090',
      outputs: outputs,
      settings: baseSettings,
    ),
    note: 'an empty list that still tells you where the first one comes from',
  ),
  BmpPcStage(
    'Settings',
    _on.copyWith(pane: BmpPane.settings, requests: const []),
  ),
  BmpPcStage(
    'Pairing ask is off',
    _on.copyWith(
      pane: BmpPane.settings,
      requests: const [],
      settings: baseSettings.copyWith(requirePairing: false),
    ),
    note: 'the dangerous setting carries its own warning, not a toast',
  ),
  BmpPcStage(
    'Advanced',
    _on.copyWith(
      pane: BmpPane.advanced,
      requests: const [],
      underruns: 7,
      clipped: 2,
      authFailures: 3,
      settings: baseSettings.copyWith(diagnostic: true, debugLog: true),
      logPath: r'C:\Users\studio\AppData\Local\Temp\bmp.log',
    ),
    note: 'a hold button for the destructive thing',
  ),
  BmpPcStage(
    'Components',
    _on.copyWith(pane: BmpPane.gallery, requests: const []),
    note: 'the whole library, inside the app shell',
  ),
];

/// What the preview wires every control to. One tap deep on purpose: enough that
/// a reviewer can walk the flow, not a second state machine.
///
/// It reads the model through a closure rather than capturing it, because one
/// tap can fire two actions and the second must see what the first wrote.
BmpPcActions bmpPreviewPcActions(BmpPcModel Function() read, void Function(BmpPcModel) set) {
  void edit(BmpPcModel Function(BmpPcModel m) f) => set(f(read()));
  return BmpPcActions(
    onStart: () => edit((m) => m.copyWith(running: true, firstRun: false)),
    onStop: () => edit(
      (m) => m.copyWith(
        running: false,
        phones: const [],
        requests: const [],
        clearNotice: true,
        packets: 0,
        bytesLabel: '0 B',
        uptimeLabel: '',
      ),
    ),
    onRestart: () => edit((m) => m.copyWith(running: true, clearNotice: true)),
    onRefreshDevices: () => edit((m) => m.copyWith(hasBackend: m.outputs.any((d) => d.usable))),
    // "Use the Windows default" is a real choice, not an absence of one.
    onPickOutput: (d) => edit((m) => d.id.isEmpty
        ? m.copyWith(output: systemOut, useSystemOutput: true)
        : m.copyWith(output: d)),
    onPlayTest: () => edit((m) => m.copyWith(tonePlaying: true)),
    onStopTest: () => edit((m) => m.copyWith(tonePlaying: false)),
    onWelcomeStep: (i) => edit((m) => m.copyWith(welcomeStep: i)),
    onWelcomeNext: () => edit((m) => m.copyWith(welcomeStep: m.welcomeStep + 1)),
    onFinishWelcome: () => edit((m) => m.copyWith(pane: BmpPane.hub, firstRun: false)),
    onApprove: (r) => edit((m) => m.copyWith(
          requests: [for (final x in m.requests) if (x.deviceId != r.deviceId) x],
          // A phone that is already on air keeps its row instead of doubling up.
          phones: [
            for (final p in m.phones)
              if (p.deviceId == r.deviceId)
                p.copyWith(phase: BmpPeerPhase.connected, level: 0.4)
              else
                p,
            if (!m.phones.any((p) => p.deviceId == r.deviceId))
              BmpPeer(
                deviceId: r.deviceId,
                name: r.name,
                platform: r.platform,
                level: 0.4,
                peak: 0.6,
                bytesLabel: '0 B',
                latencyMs: 90,
                depthMs: 70,
              ),
          ],
          paired: [
            for (final x in m.paired) x,
            if (!m.paired.any((x) => x.deviceId == r.deviceId))
              BmpPairedPhone(deviceId: r.deviceId, name: r.name, lastSeen: 'just now', online: true),
          ],
        )),
    onDeny: (r) => edit((m) => m.copyWith(
          requests: [for (final x in m.requests) if (x.deviceId != r.deviceId) x],
          rejected: m.rejected + 1,
        )),
    onSetGain: (peer, gain) => edit((m) => m.copyWith(
          phones: [for (final p in m.phones) if (p.deviceId == peer.deviceId) p.copyWith(gain: gain) else p],
        )),
    onSetMuted: (peer, muted) => edit((m) => m.copyWith(
          phones: [
            for (final p in m.phones)
              if (p.deviceId == peer.deviceId) p.copyWith(muted: muted, level: muted ? 0 : 0.4) else p,
          ],
        )),
    onSetAllMuted: (muted) => edit((m) => m.copyWith(
          allMuted: muted,
          phones: [for (final p in m.phones) p.copyWith(muted: muted, level: muted ? 0 : p.level)],
        )),
    onSetMasterGain: (gain) => edit((m) => m.copyWith(masterGain: gain)),
    onKick: (peer) => edit((m) => m.copyWith(
          phones: [for (final p in m.phones) if (p.deviceId != peer.deviceId) p],
        )),
    onForget: (phone) => edit((m) => m.copyWith(
          paired: [for (final x in m.paired) if (x.deviceId != phone.deviceId) x],
        )),
    onWipeKeys: () => edit((m) => m.copyWith(paired: const [], phones: const [], running: false)),
    onCopyLogPath: () => edit((m) => m.copyWith(logNote: 'Path copied.')),
    onExportLog: () => edit((m) => m.copyWith(logNote: r'C:\Users\studio\Documents\bmp.log')),
    onOpenDevices: () => edit((m) => m.copyWith(pane: BmpPane.devices)),
    onOpenSettings: () => edit((m) => m.copyWith(pane: BmpPane.settings)),
    onOpenAdvanced: () => edit((m) => m.copyWith(pane: BmpPane.advanced)),
    onOpenGallery: () => edit((m) => m.copyWith(pane: BmpPane.gallery)),
    onBack: () => edit((m) => m.copyWith(pane: BmpPane.hub)),
    onSettingsChanged: (next) => edit((m) => m.copyWith(
          settings: next,
          hubName: next.hubName,
          address: next.hubName.isEmpty
              ? m.address
              : '${m.address.split(':').first}:${next.port}',
        )),
    onToggleRecording: () => edit((m) => m.copyWith(
          settings: m.settings.copyWith(diagnostic: !m.settings.diagnostic),
        )),
  );
}

/// The mark the switcher shows per pane, so the list reads as a journey.
BmpGlyph bmpPcStageGlyph(BmpPcStage stage) {
  final m = stage.model;
  if (m.pane == BmpPane.gallery) {
    return BmpGlyph.check;
  }
  if (m.pane == BmpPane.settings || m.pane == BmpPane.advanced) {
    return BmpGlyph.settings;
  }
  if (m.pane == BmpPane.devices) {
    return BmpGlyph.phone;
  }
  if (m.pane == BmpPane.welcome) {
    return switch (m.welcomeStep) { 1 => BmpGlyph.speaker, 2 => BmpGlyph.lock, _ => BmpGlyph.desktop };
  }
  if (m.bridgeError != null) {
    return BmpGlyph.warning;
  }
  if (m.requests.isNotEmpty) {
    return BmpGlyph.key;
  }
  if (!m.running) {
    return BmpGlyph.stop;
  }
  if (m.outputLost) {
    return BmpGlyph.mute;
  }
  if (m.phones.any((p) => p.phase == BmpPeerPhase.streaming && !p.muted)) {
    return BmpGlyph.sound;
  }
  return BmpGlyph.wifi;
}
