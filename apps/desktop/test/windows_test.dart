/// The runner's channel, with C++ mocked.
library;

import 'package:bmp_bridge/testing.dart';
import 'package:bmp_desktop/windows.dart';
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const _channel = MethodChannel('bmp.test/window');

void main() {
  final messenger =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  final calls = <String>[];

  setUp(() {
    calls.clear();
    messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add([call.method, call.arguments].nonNulls.join(':'));
      return null;
    });
  });

  tearDown(() => messenger.setMockMethodCallHandler(_channel, null));

  test('silencing this PC is left to Rust', () async {
    final backend = FakeBmpBackend();
    await WindowsPlatform(backend, channel: _channel).setQuiet(true);
    expect(backend.calls, ['quietSource:true']);
    expect(calls, isEmpty);
  });

  test('a device asking to play is announced once, and cleared when answered', () async {
    final w = WindowsPlatform(FakeBmpBackend(), channel: _channel);
    const asking = HubNews(asking: 'Pixel 8', code: '483920', askingId: 'ab12');
    await w.hubChanged(asking);
    await w.hubChanged(asking);
    await w.hubChanged(const HubNews(playing: ['Pixel 8']));
    expect(calls, [
      'title:BMP',
      'notify:{title: Let Pixel 8 play here?, body: Allow it only if its screen shows 483 920. Click to answer.}',
      'title:BMP',
      'title:BMP · Pixel 8 is playing',
      'clear',
    ]);
  });

  test('the title says where the sound goes while sending', () async {
    final w = WindowsPlatform(FakeBmpBackend(), channel: _channel);
    await w.sendingTo('Living Room TV');
    await w.sendingTo('');
    expect(calls, ['title:BMP · Sending to Living Room TV', 'title:BMP']);
  });

  test('outside the runner nothing throws', () async {
    final w = WindowsPlatform(FakeBmpBackend(), channel: const MethodChannel('bmp.test/absent'));
    await w.hubChanged(const HubNews(asking: 'Pixel 8', code: '483920'));
    await w.sendingTo('Office PC');
  });
}
