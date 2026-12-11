// The drawn effects, ported from the reference's v1 primitives. Each one is a
// function of progress 0..1 onto a canvas, so a screenshot and a live frame go
// through the same code.
//
// Rules from docs/DESIGN.md that bind every function here: nothing loops on its
// own, nothing carries information that the text beside it does not already say,
// and every one of them is skipped outright when reduced motion is on.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../design/palette.dart';
import '../motion/spring.dart';

/// How far along an effect is, 0 at the trigger and 1 when it is gone.
typedef BmpFxPaint = void Function(Canvas canvas, Rect box, double t, BmpPalette p);

/// Where an effect is anchored inside its box.
enum BmpFxAnchor { center, topLeft, topRight, bottomRight, bottomLeft }

Offset _anchorPoint(Rect box, BmpFxAnchor a) => switch (a) {
      BmpFxAnchor.center => box.center,
      BmpFxAnchor.topLeft => box.topLeft,
      BmpFxAnchor.topRight => box.topRight,
      BmpFxAnchor.bottomRight => box.bottomRight,
      BmpFxAnchor.bottomLeft => box.bottomLeft,
    };

/// A smoke cloud: lobes that grow outward and drop a little while they thin.
/// Fires on something arriving or leaving, never on a resting screen.
BmpFxPaint puffPaint({int lobes = 6, double size = 34, Color? color, int seed = 7}) {
  final rng = math.Random(seed);
  final angles = List<double>.generate(lobes, (i) => (i / lobes) * math.pi * 2 + rng.nextDouble() * 0.5);
  final radii = List<double>.generate(lobes, (_) => 0.6 + rng.nextDouble() * 0.7);
  return (canvas, box, t, p) {
    final o = _anchorPoint(box, BmpFxAnchor.center);
    final e = BmpEasing.out(t);
    final fade = (1 - t).clamp(0.0, 1.0);
    final fill = Paint()..color = (color ?? p.raised).withValues(alpha: 0.95 * fade);
    final ink = Paint()
      ..color = p.line.withValues(alpha: 0.8 * fade)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2;
    for (var i = 0; i < lobes; i++) {
      final r = size * radii[i] * (0.3 + e);
      final c = o + Offset(math.cos(angles[i]), math.sin(angles[i]) * 0.7) * size * 0.55 * e;
      final circle = Offset(c.dx, c.dy + size * 0.25 * e);
      canvas.drawCircle(circle, r, fill);
      canvas.drawCircle(circle, r, ink);
    }
  };
}

/// Radial spokes. The reference's impact mark: length grows, width collapses.
BmpFxPaint burstPaint({int spokes = 10, double inner = 10, double outer = 30, Color? color}) {
  final step = math.pi * 2 / spokes;
  return (canvas, box, t, p) {
    final o = box.center;
    final e = BmpEasing.out(t);
    final a1 = inner + (outer - inner) * e * 0.55;
    final a2 = inner + (outer - inner) * e;
    final w = 4.5 * (1 - t).clamp(0.0, 1.0) + 0.6;
    final paint = Paint()
      ..color = (color ?? p.accent).withValues(alpha: (1 - t).clamp(0.0, 1.0))
      ..style = PaintingStyle.stroke
      ..strokeWidth = w
      ..strokeCap = StrokeCap.round;
    for (var i = 0; i < spokes; i++) {
      final ang = step * i + step / 2;
      final d = Offset(math.cos(ang), math.sin(ang));
      canvas.drawLine(o + d * a1, o + d * a2, paint);
    }
  };
}

/// Hard-edged debris thrown outward with gravity, spinning as it goes.
BmpFxPaint shardsPaint({int count = 9, double power = 46, Color? color, int seed = 11}) {
  final rng = math.Random(seed);
  final bits = List.generate(count, (_) {
    final ang = rng.nextDouble() * math.pi * 2;
    return _Shard(
      ang: ang,
      speed: 0.55 + rng.nextDouble() * 0.75,
      size: 3.5 + rng.nextDouble() * 6,
      spin: (rng.nextDouble() - 0.5) * 9,
      sides: rng.nextBool() ? 3 : 4,
    );
  });
  return (canvas, box, t, p) {
    final o = box.center;
    final e = BmpEasing.out(t);
    final fade = (1 - t * 1.25).clamp(0.0, 1.0);
    if (fade <= 0) {
      return;
    }
    final base = color ?? p.primary;
    for (final s in bits) {
      final d = Offset(math.cos(s.ang), math.sin(s.ang)) * power * s.speed * e;
      final drop = Offset(d.dx, d.dy + 26 * t * t);
      final c = o + drop;
      final path = Path();
      for (var i = 0; i < s.sides; i++) {
        final a = (i / s.sides) * math.pi * 2 + s.spin * t;
        final pt = c + Offset(math.cos(a), math.sin(a)) * s.size;
        if (i == 0) {
          path.moveTo(pt.dx, pt.dy);
        } else {
          path.lineTo(pt.dx, pt.dy);
        }
      }
      path.close();
      canvas.drawPath(path, Paint()..color = base.withValues(alpha: fade));
      canvas.drawPath(
        path,
        Paint()
          ..color = p.line.withValues(alpha: fade)
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.6,
      );
    }
  };
}

class _Shard {
  const _Shard({required this.ang, required this.speed, required this.size, required this.spin, required this.sides});
  final double ang;
  final double speed;
  final double size;
  final double spin;
  final int sides;
}

/// One circle, growing and thinning. The quietest thing in the set.
BmpFxPaint ringPaint({double from = 8, double to = 44, Color? color}) {
  return (canvas, box, t, p) {
    final e = BmpEasing.out(t);
    final r = from + (to - from) * e;
    canvas.drawCircle(
      box.center,
      r,
      Paint()
        ..color = (color ?? p.primary).withValues(alpha: (1 - t).clamp(0.0, 1.0) * 0.9)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 3.4 * (1 - t).clamp(0.0, 1.0) + 0.5,
    );
  };
}

/// A wet splash: an arc lifting off the anchor and droplets following it.
BmpFxPaint splashPaint({double width = 60, Color? color, int seed = 5}) {
  final rng = math.Random(seed);
  final drops = List.generate(7, (i) {
    final a = math.pi + (i / 6) * math.pi + (rng.nextDouble() - 0.5) * 0.3;
    return Offset(math.cos(a), math.sin(a)) * (0.5 + rng.nextDouble() * 0.6);
  });
  return (canvas, box, t, p) {
    final o = Offset(box.center.dx, box.bottom);
    final e = BmpEasing.out(t);
    final fade = (1 - t).clamp(0.0, 1.0);
    final c = (color ?? p.good).withValues(alpha: fade);
    final arc = Path()
      ..moveTo(o.dx - width / 2, o.dy)
      ..quadraticBezierTo(o.dx, o.dy - width * 0.7 * e, o.dx + width / 2, o.dy);
    canvas.drawPath(
      arc,
      Paint()
        ..color = c
        ..style = PaintingStyle.stroke
        ..strokeWidth = 3.2
        ..strokeCap = StrokeCap.round,
    );
    for (final d in drops) {
      final pos = o + Offset(d.dx * width * 0.5 * e, d.dy * width * 0.45 * e - 10 * t * (1 - t) * 4);
      canvas.drawCircle(pos, 3.2 * fade + 0.6, Paint()..color = c);
    }
  };
}

/// A single diagonal wipe, drawn as a tapered quad.
BmpFxPaint slashPaint({Color? color, double angle = -0.42}) {
  return (canvas, box, t, p) {
    final e = BmpEasing.inn(t.clamp(0.0, 0.7) / 0.7);
    final fade = t < 0.55 ? 1.0 : (1 - (t - 0.55) / 0.45).clamp(0.0, 1.0);
    final mid = box.center;
    final dir = Offset(math.cos(angle), math.sin(angle));
    final perp = Offset(-dir.dy, dir.dx);
    final start = mid - dir * box.width * 0.62;
    final end = start + dir * box.width * 1.24 * e;
    final w = box.height * 0.16 * (1 - t * 0.5);
    final path = Path()
      ..moveTo((start - perp * w * 0.2).dx, (start - perp * w * 0.2).dy)
      ..lineTo((end + perp * w).dx, (end + perp * w).dy)
      ..lineTo((end - perp * w).dx, (end - perp * w).dy)
      ..close();
    canvas.drawPath(path, Paint()..color = (color ?? p.text).withValues(alpha: 0.9 * fade));
  };
}

/// Speed lines: dashes rushing inward from both sides of the anchor, longer near
/// the middle so the set reads as a wedge of motion rather than a comb.
BmpFxPaint linesPaint({int lines = 7, Color? color, bool vertical = false}) {
  return (canvas, box, t, p) {
    final e = BmpEasing.out(t);
    final fade = (1 - t).clamp(0.0, 1.0);
    final paint = Paint()
      ..color = (color ?? p.line).withValues(alpha: fade * 0.85)
      ..strokeWidth = 2.6
      ..strokeCap = StrokeCap.round;
    final reach = box.longestSide * 0.62;
    for (var i = 0; i < lines; i++) {
      final f = (i + 0.5) / lines;
      final offCenter = (f - 0.5).abs() * 2;
      final from = reach * (0.45 + 0.55 * (1 - offCenter)) * (1 - e * 0.4);
      final len = from * 0.3 * (1 - e * 0.5) + 4;
      final cross = (f - 0.5) * box.shortestSide;
      if (vertical) {
        final y = box.center.dy + cross;
        canvas.drawLine(Offset(box.center.dx - from, y), Offset(box.center.dx - from + len, y), paint);
        canvas.drawLine(Offset(box.center.dx + from - len, y), Offset(box.center.dx + from, y), paint);
      } else {
        final x = box.center.dx + cross;
        canvas.drawLine(Offset(x, box.center.dy - from), Offset(x, box.center.dy - from + len), paint);
        canvas.drawLine(Offset(x, box.center.dy + from - len), Offset(x, box.center.dy + from), paint);
      }
    }
  };
}

/// Tick marks around a circle, like a dial being read.
BmpFxPaint ticksPaint({int ticks = 12, double radius = 26, Color? color}) {
  return (canvas, box, t, p) {
    final o = box.center;
    final fade = (1 - t).clamp(0.0, 1.0);
    final paint = Paint()
      ..color = (color ?? p.weak).withValues(alpha: fade)
      ..strokeWidth = 2.8
      ..strokeCap = StrokeCap.round;
    for (var i = 0; i < ticks; i++) {
      final a = (i / ticks) * math.pi * 2 - math.pi / 2 + t * 0.5;
      final inner = radius * (0.62 + 0.3 * BmpEasing.out((t * ticks - i).clamp(0.0, 1.0) / 3));
      final d = Offset(math.cos(a), math.sin(a));
      canvas.drawLine(o + d * inner, o + d * (radius + 4), paint);
    }
  };
}

/// The spinner: an arc that chases its own tail, drawn with hard ends.
void paintDonut(Canvas canvas, Rect box, double t, BmpPalette p, {Color? color, double radius = 13}) {
  final sweep = math.pi * (0.25 + 1.35 * (0.5 + 0.5 * math.cos(t * math.pi * 2)));
  final start = t * math.pi * 2 * 1.6;
  final o = box.center;
  final rect = Rect.fromCircle(center: o, radius: radius);
  canvas.drawArc(
    rect,
    start + sweep,
    math.pi * 2 - sweep,
    false,
    Paint()
      ..color = (color ?? p.raised)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 4.6,
  );
  canvas.drawArc(
    rect,
    start,
    sweep,
    false,
    Paint()
      ..color = color ?? p.primary
      ..style = PaintingStyle.stroke
      ..strokeWidth = 4.6
      ..strokeCap = StrokeCap.round,
  );
}

/// A cluster of four-point sparkles. Marks a value that just became good.
BmpFxPaint kiraPaint({int stars = 4, double spread = 30, Color? color, int seed = 3}) {
  final rng = math.Random(seed);
  final spots = List.generate(stars, (_) => Offset((rng.nextDouble() - 0.5) * 2, (rng.nextDouble() - 0.5) * 2));
  final sizes = List<double>.generate(stars, (_) => 5 + rng.nextDouble() * 6);
  final delays = List<double>.generate(stars, (i) => i / stars * 0.35);
  return (canvas, box, t, p) {
    final o = box.center;
    final c = color ?? p.great;
    for (var i = 0; i < stars; i++) {
      final local = ((t - delays[i]) / (1 - delays[i])).clamp(0.0, 1.0);
      if (local <= 0) {
        continue;
      }
      final s = sizes[i] * BmpEasing.back(local) * (1 - local * 0.4);
      final pos = o + spots[i] * spread * (0.4 + BmpEasing.out(local) * 0.6);
      final path = Path()
        ..moveTo(pos.dx, pos.dy - s)
        ..quadraticBezierTo(pos.dx + s * 0.16, pos.dy - s * 0.16, pos.dx + s, pos.dy)
        ..quadraticBezierTo(pos.dx + s * 0.16, pos.dy + s * 0.16, pos.dx, pos.dy + s)
        ..quadraticBezierTo(pos.dx - s * 0.16, pos.dy - s * 0.16, pos.dx, pos.dy - s)
        ..close();
      canvas.drawPath(path, Paint()..color = c.withValues(alpha: (1 - local).clamp(0.0, 1.0)));
    }
  };
}

/// The wobble: an offset and a rotation for a plate that just changed value.
/// Returns [BmpWob.none] when motion is off, so callers can apply it blindly.
class BmpWob {
  const BmpWob({required this.dx, required this.dy, required this.angle, required this.scale});

  final double dx;
  final double dy;
  final double angle;
  final double scale;

  static const BmpWob none = BmpWob(dx: 0, dy: 0, angle: 0, scale: 1);

  Widget apply(Widget child) {
    if (dx == 0 && dy == 0 && angle == 0 && scale == 1) {
      return child;
    }
    return Transform.translate(
      offset: Offset(dx, dy),
      child: Transform.rotate(
        angle: angle,
        child: Transform.scale(scale: scale, child: child),
      ),
    );
  }
}

BmpWob bmpWob(double t, {double amount = 4, double turns = 1.6}) {
  final fade = (1 - t).clamp(0.0, 1.0);
  final wave = math.sin(t * math.pi * 2 * turns) * amount * fade;
  return BmpWob(
    dx: wave,
    dy: wave * 0.35,
    angle: wave * 0.006,
    scale: 1 + 0.03 * fade * math.cos(t * math.pi * 4),
  );
}
