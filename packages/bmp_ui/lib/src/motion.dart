/// Springs, so everything overshoots a little and settles, and nothing eases in a
/// straight line. Ported from Sakuga VFX (MIT, see THIRD_PARTY.txt).
library;

import 'dart:math' as math;

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

double easeOut(double t) => 1 - math.pow(1 - t, 3).toDouble();

double easeIn(double t) => t * t * t;

double easeBack(double t) =>
    1 + 2.70158 * math.pow(t - 1, 3) + 1.70158 * math.pow(t - 1, 2);

class Spring {
  Spring(this.x, {this.stiffness = 300, this.damping = 20}) : to = x;

  double x;
  double to;
  double velocity = 0;
  final double stiffness;
  final double damping;

  bool get still => (to - x).abs() < 0.001 && velocity.abs() < 0.01;

  double step(double dt) {
    // Short steps keep a stiff spring stable after a dropped frame.
    var left = math.min(dt, 0.1);
    while (left > 0) {
      final h = math.min(left, 0.004);
      velocity += ((to - x) * stiffness - velocity * damping) * h;
      x += velocity * h;
      left -= h;
    }
    if (still) {
      x = to;
      velocity = 0;
    }
    return x;
  }

  void jump() {
    x = to;
    velocity = 0;
  }
}

/// Builds with a value that springs towards [target]. Jumps when the system asks
/// for reduced motion.
class SpringValue extends StatefulWidget {
  const SpringValue({
    super.key,
    required this.target,
    required this.builder,
    this.from,
    this.stiffness = 300,
    this.damping = 20,
    this.child,
  });

  final double target;

  /// Where to start on the first build. Defaults to [target].
  final double? from;
  final double stiffness;
  final double damping;
  final ValueWidgetBuilder<double> builder;
  final Widget? child;

  @override
  State<SpringValue> createState() => _SpringValueState();
}

class _SpringValueState extends State<SpringValue>
    with SingleTickerProviderStateMixin {
  late final Spring _spring = Spring(
    widget.from ?? widget.target,
    stiffness: widget.stiffness,
    damping: widget.damping,
  );
  late final Ticker _ticker = createTicker(_tick);
  Duration _last = Duration.zero;
  bool _calm = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _calm = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    _aim();
  }

  @override
  void didUpdateWidget(SpringValue old) {
    super.didUpdateWidget(old);
    _aim();
  }

  void _aim() {
    _spring.to = widget.target;
    if (_calm) {
      _spring.jump();
    } else if (!_spring.still && !_ticker.isActive) {
      _last = Duration.zero;
      _ticker.start();
    }
  }

  void _tick(Duration now) {
    final dt = (now - _last).inMicroseconds / 1e6;
    _last = now;
    setState(() => _spring.step(dt));
    if (_spring.still) {
      _ticker.stop();
    }
  }

  @override
  void dispose() {
    _ticker.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      widget.builder(context, _spring.x, widget.child);
}
