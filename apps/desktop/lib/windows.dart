/// The PC's half of [BmpPlatform]: the window title and a Windows notification
/// when a device asks to play, both drawn by the runner in C++, and the PC's own
/// speakers, which Rust mutes.
library;

import 'package:bmp_bridge/bmp_bridge.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/services.dart';

const String windowChannelName = 'bmp.local.bmp/window';

class WindowsPlatform extends BmpPlatform {
  WindowsPlatform(
    this._backend, {
    this._channel = const MethodChannel(windowChannelName),
  });

  final BmpBackend _backend;
  final MethodChannel _channel;
  String _asked = '';
  String _hubTitle = '';
  String _sendTitle = '';

  @override
  Future<void> setQuiet(bool on) async => _backend.quietSource(on);

  @override
  Future<void> sendingTo(String name) {
    _sendTitle = name.isEmpty ? '' : 'BMP · Sending to $name';
    return _title();
  }

  @override
  Future<void> hubChanged(HubNews news) async {
    _hubTitle = switch (news.playing.length) {
      0 => news.held ? 'BMP · Paused' : '',
      1 => 'BMP · ${news.playing.first} is playing',
      _ => 'BMP · ${news.playing.length} devices playing',
    };
    await _title();
    final ask = '${news.askingId}/${news.code}';
    if (news.asking.isEmpty) {
      if (_asked.isNotEmpty) await _call('clear');
      _asked = '';
    } else if (ask != _asked) {
      _asked = ask;
      final code = news.code.length == 6
          ? '${news.code.substring(0, 3)} ${news.code.substring(3)}'
          : news.code;
      await _call('notify', {
        'title': 'Let ${news.asking} play here?',
        'body': 'Allow it only if its screen shows $code. Click to answer.',
      });
    }
  }

  Future<void> _title() =>
      _call('title', _sendTitle.isNotEmpty ? _sendTitle : (_hubTitle.isNotEmpty ? _hubTitle : 'BMP'));

  Future<void> _call(String method, [Object? args]) async {
    try {
      await _channel.invokeMethod<void>(method, args);
    } on MissingPluginException {
      // Not running in the Windows runner, as in tests.
    } on PlatformException {
      // A notification that cannot be shown must not stop the music.
    }
  }
}
