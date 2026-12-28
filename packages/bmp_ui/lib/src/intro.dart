/// The opening: the rings the system's splash screen leaves on screen turn once,
/// the name appears, and they fly past the viewer into the app.
library;

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'effects.dart';
import 'motion.dart';
import 'theme.dart';

class Intro extends StatefulWidget {
  const Intro({super.key, required this.ready, required this.child});

  /// When the system's own splash screen has finished.
  final Future<void> ready;
  final Widget child;

  @override
  State<Intro> createState() => _IntroState();
}

class _IntroState extends State<Intro> with SingleTickerProviderStateMixin {
  /// The rings have to be as large as in the system's splash screen, where they are
  /// 176 of its 288 points. They fill [_fill] of the rendered turn.
  static const _fill = 0.766;
  static const _size = 176 / _fill;

  static const _turn = AssetImage('assets/art/turn.webp', package: 'bmp_ui');
  static const _still = AssetImage('assets/art/turn_still.webp', package: 'bmp_ui');

  late final _time =
      AnimationController(vsync: this, duration: const Duration(milliseconds: 2050));
  bool _started = false;
  bool _done = false;
  bool _burst = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started || _done) {
      return;
    }
    if (MediaQuery.maybeDisableAnimationsOf(context) ?? false) {
      _done = true;
      return;
    }
    unawaited(_play());
  }

  void _onTime() {
    if (!_burst && _time.value >= _leave) {
      _burst = true;
      final box = context.box;
      FxLayer.of(context)
        ..focus(Rect.fromCircle(center: box.center, radius: 90))
        ..burst(box.center, radius: 130)
        ..ring(box.center, radius: 190, life: 0.6)
        ..shards(box.center, count: 18, speed: 700, size: 24, arc: math.pi * 2)
        ..notes(box.center, count: 6, spread: 170, rise: 260);
    }
  }

  @override
  void initState() {
    super.initState();
    _time.addListener(_onTime);
  }

  Future<void> _play() async {
    await widget.ready.timeout(const Duration(milliseconds: 1500), onTimeout: () {});
    if (!mounted || _started) {
      return;
    }
    // Decoded frames that were cached by an earlier run would start part way.
    await _turn.evict();
    setState(() => _started = true);
    await _time.forward().orCancel.catchError((_) {});
    _finish();
  }

  void _finish() {
    if (mounted && !_done) {
      setState(() => _done = true);
    }
  }

  void _skip() {
    if (_time.value < _leave) {
      _time.forward(from: _leave);
    }
  }

  @override
  void dispose() {
    _time.dispose();
    super.dispose();
  }

  static const _leave = 0.78;

  static double _span(double t, double from, double to) =>
      ((t - from) / (to - from)).clamp(0.0, 1.0);

  @override
  Widget build(BuildContext context) => Stack(
        fit: StackFit.expand,
        children: [
          TickerMode(enabled: _done || _started, child: widget.child),
          if (!_done)
            GestureDetector(
              key: const Key('intro'),
              behavior: HitTestBehavior.opaque,
              onTap: _skip,
              child: AnimatedBuilder(
                animation: _time,
                builder: (context, rings) => _frame(_time.value, rings!),
                child: Image(
                  image: _started ? _turn : _still,
                  width: _size,
                  height: _size,
                  gaplessPlayback: true,
                  filterQuality: FilterQuality.medium,
                  excludeFromSemantics: true,
                ),
              ),
            ),
        ],
      );

  Widget _frame(double t, Widget rings) {
    final out = easeIn(_span(t, _leave, 1));
    return Stack(
      alignment: Alignment.center,
      children: [
        Positioned.fill(
          child: Opacity(
            opacity: 1 - _span(t, _leave + 0.04, 0.97),
            child: const ColoredBox(color: Look.page),
          ),
        ),
        Transform.scale(
          scale: 1 + out * 7,
          child: Opacity(opacity: 1 - _span(out, 0.25, 0.9), child: rings),
        ),
        Transform.translate(
          offset: const Offset(0, 128),
          child: Opacity(
            opacity: 1 - _span(t, _leave, _leave + 0.1),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final (i, letter) in 'BMP'.split('').indexed)
                  _letter(letter, _span(t, 0.26 + i * 0.06, 0.52 + i * 0.06)),
              ],
            ),
          ),
        ),
      ],
    );
  }

  Widget _letter(String letter, double t) => Opacity(
        opacity: easeOut(t),
        child: Transform(
          alignment: Alignment.bottomCenter,
          transform: Matrix4.identity()
            ..setEntry(3, 2, 0.003)
            ..translateByDouble(0, (1 - easeOut(t)) * 26, 0, 1)
            ..rotateX((1 - easeOut(t)) * 1.3),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 3),
            child: Text(letter,
                textDirection: TextDirection.ltr,
                style: Look.display
                    .copyWith(fontSize: 38, decoration: TextDecoration.none)),
          ),
        ),
      );
}
