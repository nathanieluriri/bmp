// The motion model: one spring integrator, one reduced-motion gate.
//
// The integrator is the reference core's, restated: acceleration
// `-k * (x - to) - d * v`, advanced in fixed sub-steps so the trajectory a
// control follows does not depend on how fast frames happen to arrive. That
// determinism is what makes a screenshot reproducible.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:math' as math;

import 'package:flutter/material.dart';

/// The reference's three curves.
abstract final class BmpEasing {
  /// Decelerate hard: `1 - (1 - t)^3`.
  static double out(double t) => 1 - math.pow(1 - t, 3).toDouble();

  /// Accelerate hard: `t^3`. Used for things leaving, never for things arriving.
  static double inn(double t) => t * t * t;

  /// Overshoot: crosses 1 and comes back. The reference's own constants.
  static double back(double t) =>
      1 + 2.70158 * math.pow(t - 1, 3).toDouble() + 1.70158 * math.pow(t - 1, 2).toDouble();
}

/// A critically-integrated spring on one scalar.
class BmpSpring {
  BmpSpring(this.x, {required this.k, required this.d}) : to = x;

  /// Stiffness and damping, in the reference's units.
  final double k;
  final double d;

  double x;
  double v = 0;
  double to;

  /// Sub-step ceiling in seconds. The reference integrates at 8 ms; below that a
  /// stiff spring starts to gain energy instead of losing it.
  static const double _h = 0.008;

  /// Advance by `dt` seconds and return the new position.
  double step(double dt) {
    if (dt <= 0) {
      return x;
    }
    final n = math.max(1, (dt / _h).ceil());
    final h = dt / n;
    for (var i = 0; i < n; i++) {
      v += (-k * (x - to) - d * v) * h;
      x += v * h;
    }
    return x;
  }

  /// Snap to the target. Used when reduced motion is on, and at the end of a
  /// settle so a resting control holds an exactly round number.
  void land() {
    x = to;
    v = 0;
  }

  bool get settled => (x - to).abs() < 0.0005 && v.abs() < 0.01;

  /// The reference's `squashy` press spring.
  factory BmpSpring.press() => BmpSpring(1, k: 520, d: 15);

  /// The reference's release overshoot.
  factory BmpSpring.pop() => BmpSpring(1, k: 300, d: 12);

  /// The reference's lean on a fast release.
  factory BmpSpring.tilt() => BmpSpring(0, k: 260, d: 10);

  /// Something travelling to where it was put.
  factory BmpSpring.glide(double from) => BmpSpring(from, k: 300, d: 20);

  /// A knob slamming into a wall.
  factory BmpSpring.snap(double from) => BmpSpring(from, k: 520, d: 17);

  /// A needle or a meter bar.
  factory BmpSpring.needle(double from) => BmpSpring(from, k: 260, d: 10);
}

/// The same six springs for Flutter's own integrator, so widget motion runs on the
/// ticker the frame already has. Mass 1 keeps the stiffness and damping numbers
/// identical to the reference's, which means a value here and a value above are
/// the same spring described twice rather than two guesses.
abstract final class BmpSpringDesc {
  static const SpringDescription press = SpringDescription(mass: 1, stiffness: 520, damping: 15);
  static const SpringDescription pop = SpringDescription(mass: 1, stiffness: 300, damping: 12);
  static const SpringDescription tilt = SpringDescription(mass: 1, stiffness: 260, damping: 10);
  static const SpringDescription glide = SpringDescription(mass: 1, stiffness: 300, damping: 20);
  static const SpringDescription snap = SpringDescription(mass: 1, stiffness: 520, damping: 17);
  static const SpringDescription needle = SpringDescription(mass: 1, stiffness: 260, damping: 10);
}

/// A spring run to rest, returned as the seconds it took. Used to size effect
/// durations so a word and the thing that fired it land together.
double bmpSettleSeconds({required double k, required double d, double distance = 1}) {
  final s = BmpSpring(0, k: k, d: d)..to = distance;
  var t = 0.0;
  while (!s.settled && t < 4) {
    s.step(0.016);
    t += 0.016;
  }
  return t;
}

/// How much motion this build should draw.
///
/// Read through the widget tree so a preview or a screenshot can pin it without
/// touching a platform setting. Outside any `BmpMotion` ancestor the platform
/// setting decides.
@immutable
class BmpMotion extends InheritedWidget {
  const BmpMotion({super.key, required this.scale, required super.child});

  /// 1 draws everything, 0 draws nothing that moves on its own.
  final double scale;

  static const double full = 1;
  static const double off = 0;

  bool get isOff => scale <= 0;

  /// The effective scale for `context`: this ancestor's, or the platform's.
  static double of(BuildContext context) {
    final widget = context.dependOnInheritedWidgetOfExactType<BmpMotion>();
    if (widget != null) {
      return widget.scale;
    }
    if (MediaQuery.maybeDisableAnimationsOf(context) ?? false) {
      return off;
    }
    final f = WidgetsBinding.instance.platformDispatcher.accessibilityFeatures;
    return f.disableAnimations || f.reduceMotion ? off : full;
  }

  static bool enabled(BuildContext context) => of(context) > 0;

  /// Wraps a subtree in a fixed motion scale. Screens use the platform value;
  /// screenshots and tests use this, so a golden never depends on a runner's
  /// accessibility settings.
  static BmpMotion pinned({required double scale, required Widget child}) =>
      BmpMotion(scale: scale, child: child);

  @override
  bool updateShouldNotify(BmpMotion oldWidget) => oldWidget.scale != scale;
}

/// Scales a duration by the motion setting. At zero the duration is zero, which
/// every animated builder in the package treats as "jump to the end state".
Duration bmpDuration(BuildContext context, Duration d) {
  final s = BmpMotion.of(context);
  if (s <= 0) {
    return Duration.zero;
  }
  if (s >= 1) {
    return d;
  }
  return d * s;
}
