// See the note in apps/desktop/lib/hub_page.dart: the in-SDK Material library is
// deliberate, so this source builds on Flutter versions both sides of the 3.47
// `material_ui` split.
// ignore_for_file: deprecated_member_use

/// The phone screen: find a PC, pair with it, and say whether audio is flowing.
///
/// Nothing here encodes or sends anything — [SourceController] and Rust do that.
/// This page is discovery, the consent prompt, the six-digit code to compare with
/// the PC, and the one number that tells you whether the Wi-Fi is keeping up.
library;

import 'dart:async';
import 'dart:typed_data';

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:flutter/material.dart';

import 'capture.dart';

/// Splits `192.168.1.10:48090` into its parts. Port 0 means "use the default",
/// which is what the bridge understands and what a discovered hub reports anyway.
({String host, int port}) splitHub(String text) {
  final t = text.trim();
  final colon = t.lastIndexOf(':');
  if (colon <= 0) {
    return (host: t, port: 0);
  }
  final port = int.tryParse(t.substring(colon + 1));
  // Anything that is not `host:<a real port>` is treated as a bare host, so
  // `fe80::1` and `pc.example:http` reach Rust unchanged instead of being
  // silently rewritten. (The bridge connects by UDP to a numeric address, so
  // neither form works today; that is a documented limitation, not a surprise.)
  if (port == null || port < 1 || port > 65535) {
    return (host: t, port: 0);
  }
  return (host: t.substring(0, colon), port: port);
}

class SourcePage extends StatefulWidget {
  const SourcePage({
    super.key,
    required this.source,
    this.capture,
    this.startupError,
    this.scanTime = const Duration(seconds: 2),
  });

  final SourceController source;

  /// Null on a platform with no capture path (desktop preview, tests).
  final AudioCapture? capture;
  final String? startupError;
  final Duration scanTime;

  @override
  State<SourcePage> createState() => _SourcePageState();
}

class _SourcePageState extends State<SourcePage> {
  final TextEditingController _address = TextEditingController();

  List<FoundHubDto> _hubs = const [];
  bool _scanning = false;
  bool _capturing = false;

  /// Non-null when capture is impossible or was refused, in the user's words.
  String? _captureNote;

  /// A complaint about the address field, kept separate because it belongs to the
  /// card above, not to the capture card.
  String? _notice;
  double _peak = 0.0;
  int _blocks = 0;

  @override
  void initState() {
    super.initState();
    widget.source.addListener(_onSourceChanged);
    final capture = widget.capture;
    if (capture == null) {
      _captureNote = 'No audio capture on this platform.';
    } else {
      unawaited(_checkCapture(capture));
    }
  }

  Future<void> _checkCapture(AudioCapture capture) async {
    final ok = await capture.available();
    if (!mounted) {
      return;
    }
    setState(() {
      _captureNote = ok
          ? null
          : 'Capture is unavailable: the Android media-projection service is not '
              'reachable from this build.';
    });
  }

  /// Leaving the session means there is nothing to send, so stop capturing rather than draining
  /// a buffer nobody is reading. The gate is the session and not the state word: "connected" is
  /// what a paired phone says until the PC confirms its audio, and that is precisely the moment
  /// a person has to be allowed to start capturing. Gating on "streaming" here would guarantee
  /// it never turns true.
  void _onSourceChanged() {
    if (!widget.source.started && _capturing) {
      unawaited(_stopCapture());
    }
    if (mounted) {
      setState(() {});
    }
  }

  @override
  void dispose() {
    widget.source.removeListener(_onSourceChanged);
    unawaited(widget.capture?.cancel());
    _address.dispose();
    super.dispose();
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
      _hubs = found;
      _scanning = false;
    });
  }

  Future<void> _connect(FoundHubDto? hub) async {
    final typed = splitHub(_address.text);
    final host = hub?.host ?? typed.host;
    final port = hub?.port ?? typed.port;
    if (host.trim().isEmpty) {
      setState(() => _notice = 'Type an address, or find the PC first.');
      return;
    }
    setState(() => _notice = null);
    await widget.source.connect(host, port: port);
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
          _captureNote = null;
        });
      }
    } catch (e) {
      // A denied consent sheet is the normal case, not a crash.
      if (mounted) {
        setState(() {
          _capturing = false;
          _captureNote = 'Capture not granted: $e';
        });
      }
    }
  }

  Future<void> _stopCapture() async {
    await widget.capture?.cancel();
    if (mounted) {
      setState(() {
        _capturing = false;
        _peak = 0;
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
    _blocks += 1;
    // The capture callback runs about 100 times a second; a meter needs ten, and
    // the very first block has to repaint so "capturing" is visibly true.
    if ((_blocks == 1 || _blocks % 10 == 0) && mounted) {
      setState(() => _peak = peakOf(samples));
    }
  }

  @override
  Widget build(BuildContext context) {
    final source = widget.source;
    final state = source.state;
    return Scaffold(
      appBar: AppBar(
        title: const Text('BMP sender'),
        actions: [
          if (state != null && state.running)
            Center(
              child: Padding(
                padding: const EdgeInsets.only(right: 16),
                child: Text(state.fingerprint,
                    style: Theme.of(context).textTheme.labelLarge),
              ),
            ),
        ],
      ),
      body: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          if (widget.startupError != null)
            _Note(
              key: const Key('startup-error'),
              tone: NoteTone.error,
              text: 'native bridge: ${widget.startupError}',
            ),
          Card(
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    source.started
                        ? 'Connected to ${state!.hub}'
                        : 'Not connected',
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                  const SizedBox(height: 4),
                  Text(source.hint, key: const Key('hint')),
                  const SizedBox(height: 12),
                  Row(
                    children: [
                      Expanded(
                        child: OutlinedButton.icon(
                          key: const Key('browse'),
                          onPressed:
                              source.started || _scanning ? null : _browse,
                          icon: _scanning
                              ? const SizedBox(
                                  width: 14,
                                  height: 14,
                                  child: CircularProgressIndicator(
                                      strokeWidth: 2),
                                )
                              : const Icon(Icons.search),
                          label: Text(_scanning ? 'Looking…' : 'Find PCs'),
                        ),
                      ),
                      const SizedBox(width: 8),
                      if (source.started)
                        FilledButton.icon(
                          key: const Key('disconnect'),
                          onPressed: () async {
                            await _stopCapture();
                            await source.disconnect();
                          },
                          icon: const Icon(Icons.link_off),
                          label: const Text('Disconnect'),
                        )
                      else
                        FilledButton.icon(
                          key: const Key('connect'),
                          onPressed: source.busy ? null : () => _connect(null),
                          icon: const Icon(Icons.link),
                          label: const Text('Connect'),
                        ),
                    ],
                  ),
                  if (!source.started) ...[
                    const SizedBox(height: 12),
                    TextField(
                      key: const Key('address'),
                      controller: _address,
                      enabled: !_scanning,
                      keyboardType: TextInputType.url,
                      decoration: const InputDecoration(
                        labelText: 'PC address',
                        hintText: '192.168.1.10 or 192.168.1.10:48090',
                        helperText:
                            'mDNS gives you the list; typing is the fallback.',
                        border: OutlineInputBorder(),
                        isDense: true,
                      ),
                    ),
                  ],
                  for (final h in _hubs)
                    ListTile(
                      key: Key('hub-${h.host}:${h.port}'),
                      dense: true,
                      contentPadding: EdgeInsets.zero,
                      leading: const Icon(Icons.desktop_mac),
                      title: Text(h.name),
                      subtitle: Text('${h.host}:${h.port} · ${h.version}'),
                      trailing: const Icon(Icons.play_arrow),
                      onTap: source.started ? null : () => _connect(h),
                    ),
                  if (_notice != null)
                    Text(_notice!,
                        key: const Key('notice'),
                        style: TextStyle(
                            color: Theme.of(context).colorScheme.error)),
                  if (_scanning && _hubs.isEmpty)
                    Text('Searching the local network…',
                        key: const Key('scanning')),
                  if (!_scanning && _hubs.isEmpty && !source.started)
                    Text(
                      'Nothing found. The BMP hub has to be running on the PC, on '
                      'the same Wi-Fi.',
                      key: const Key('empty-hubs'),
                    ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 12),
          if (source.sas.isNotEmpty)
            Card(
              color: Theme.of(context).colorScheme.secondaryContainer,
              child: Padding(
                padding: const EdgeInsets.all(16),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text('Confirm this code on the PC',
                        style: Theme.of(context).textTheme.titleSmall),
                    Text(source.sas,
                        key: const Key('sas'),
                        style: Theme.of(context).textTheme.displaySmall),
                    Text('hub fingerprint ${state?.fingerprint ?? ''}',
                        style: Theme.of(context).textTheme.bodySmall),
                  ],
                ),
              ),
            ),
          const SizedBox(height: 12),
          Card(
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Text('Captured audio',
                            style: Theme.of(context).textTheme.titleSmall),
                      ),
                      if (widget.capture == null || _captureNote != null)
                        Icon(Icons.warning_amber,
                            color: Theme.of(context).colorScheme.error),
                      Text(_capturing ? 'capturing' : 'idle',
                          key: const Key('capture-state')),
                    ],
                  ),
                  const SizedBox(height: 6),
                  LinearProgressIndicator(
                    value: _peak.clamp(0.0, 1.0),
                    minHeight: 8,
                  ),
                  const SizedBox(height: 6),
                  Text(
                    _capturing
                        ? 'peak ${_peak.toStringAsFixed(2)} · $_blocks blocks · '
                            '${source.buffering} ms queued'
                        : 'Nothing is being sent yet.',
                    key: const Key('buffering'),
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                  const SizedBox(height: 8),
                  FilledButton.tonalIcon(
                    key: const Key('grant'),
                    onPressed: !_capturing && source.started
                        ? _startCapture
                        : (_capturing ? _stopCapture : null),
                    icon: Icon(_capturing ? Icons.stop : Icons.graphic_eq),
                    label: Text(_capturing ? 'Stop capture' : 'Allow capture'),
                  ),
                  if (_captureNote != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 8),
                      child: Text(
                        _captureNote!,
                        key: const Key('capture-error'),
                        style: TextStyle(
                            color: Theme.of(context).colorScheme.error),
                      ),
                    ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 12),
          Card(
            key: const Key('stats'),
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('This session',
                      style: Theme.of(context).textTheme.titleSmall),
                  const SizedBox(height: 6),
                  Text(
                    state == null
                        ? 'No snapshot yet.'
                        : '${state.packetCount} packets · '
                            '${formatBytes(state.byteCount)} · ${state.codec} · '
                            '${state.datagramBytes} B/datagram',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                  Text(
                    bufferingLabel(source.buffering),
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                  if (state != null && state.dropCount > 0)
                    Text(
                      'dropped ${state.dropCount} frames — the network could not '
                      'keep up',
                      style: TextStyle(
                          color: Theme.of(context).colorScheme.error),
                    ),
                  if (state != null && state.encodeMicros > 0)
                    Text('encode ${state.encodeMicros} µs/block',
                        style: Theme.of(context).textTheme.bodySmall),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

enum NoteTone { error, info }

class _Note extends StatelessWidget {
  const _Note({super.key, required this.tone, required this.text});

  final NoteTone tone;
  final String text;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Material(
        color: tone == NoteTone.error
            ? scheme.errorContainer
            : scheme.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(12),
        child: Padding(
          padding: const EdgeInsets.all(12),
          child: Text(text),
        ),
      ),
    );
  }
}
