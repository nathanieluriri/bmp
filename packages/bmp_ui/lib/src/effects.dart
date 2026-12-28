/// The hand-drawn effects every action has. Ported from Sakuga VFX (MIT, (c) 2026
/// Justin Finkelman, see THIRD_PARTY.txt).
library;

import 'dart:math' as math;

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import 'motion.dart';
import 'words.dart';

const double _tau = math.pi * 2;

/// Flat tones and an outline, which is what makes the effects look drawn.
class FxInk {
  const FxInk._();

  static const dark = FxInk._();

  Color get fill => const Color(0xFFFFFFFF);
  Color get shade => const Color(0xFF7FE3DD);
  Color get deep => const Color(0xFF128C88);
  Color get line => const Color(0xFF07211F);
  Color get ink => const Color(0xFF07211F);
  Color get spark => const Color(0xFFFFC94D);
}

typedef _Draw = void Function(Canvas canvas, FxInk sk, double k, double t);

class _Live {
  _Live(this.life, this.draw, {this.lettering = false});

  final double life;
  final bool lettering;
  final _Draw draw;
  double age = 0;
}

double _phase(double k, double from, double length) =>
    ((k - from) / length).clamp(0.0, 1.0);

/// Plays effects over whatever [FxLayer] wraps. Positions are global.
class FxController extends ChangeNotifier {
  final _random = math.Random();
  final List<_Live> _live = [];

  /// Set while the system asks for reduced motion: effects are skipped entirely.
  bool calm = false;

  /// The lettering is kept inside this.
  Size screen = Size.infinite;

  bool get active => _live.isNotEmpty;

  double _rnd(double a, double b) => a + _random.nextDouble() * (b - a);

  void _add(double life, _Draw draw, {bool lettering = false}) {
    if (calm) {
      return;
    }
    _live.add(_Live(life, draw, lettering: lettering));
    notifyListeners();
  }

  void _advance(double dt) {
    for (final e in _live) {
      e.age += dt;
    }
    _live.removeWhere((e) => e.age >= e.life);
  }

  void _paint(Canvas canvas, FxInk sk) {
    for (final e in _live) {
      canvas.save();
      e.draw(canvas, sk, e.age / e.life, e.age);
      canvas.restore();
    }
  }

  /// A star that snaps open and hollows out.
  void burst(Offset at, {double radius = 44, int spikes = 13}) {
    final lengths = [
      for (var i = 0; i < spikes * 2; i++)
        i.isOdd ? _rnd(0.34, 0.5) : _rnd(0.75, 1.15),
    ];
    final turn = _rnd(0, _tau);
    final pins = [
      for (var i = 0; i < 8; i++)
        (i / 8 * _tau + _rnd(0, 0.5), _rnd(1.25, 1.75), _rnd(0.03, 0.055)),
    ];
    Path star(double r, double spin, double inner) {
      final p = Path();
      for (var i = 0; i < lengths.length; i++) {
        final a = turn + spin + i / lengths.length * _tau;
        final l = r * lengths[i] * (i.isOdd ? inner : 1);
        final o = at + Offset(math.cos(a), math.sin(a)) * l;
        i == 0 ? p.moveTo(o.dx, o.dy) : p.lineTo(o.dx, o.dy);
      }
      return p..close();
    }

    _add(0.34, (canvas, sk, k, t) {
      final r = radius * easeOut(_phase(k, 0, 0.3));
      final hollow = 1 + easeIn(_phase(k, 0.35, 0.65)) * 1.3;
      final hole = Path()
        ..addOval(Rect.fromCircle(
            center: at, radius: r * 0.75 * easeIn(_phase(k, 0.35, 0.65))));
      Path cut(Path p) => Path.combine(PathOperation.difference, p, hole);
      final start = r * 0.6 * math.min(1.9, hollow);
      final needles = Path();
      for (final (a, length, width) in pins) {
        final end = r * length;
        if (end <= start) continue;
        Offset on(double angle, double d) =>
            at + Offset(math.cos(angle), math.sin(angle)) * d;
        needles.addPolygon(
            [on(a - width, start), on(a, end), on(a + width, start)], true);
      }
      canvas.drawPath(needles, Paint()..color = sk.spark);
      for (final (shape, color) in [
        (star(r * 1.16, 0.19, hollow), sk.shade),
        (star(r * 0.84, 0, hollow), sk.fill),
      ]) {
        final p = cut(shape);
        canvas.drawPath(p, Paint()..color = color);
        canvas.drawPath(p, _stroke(sk.line, 1.4));
      }
    });
  }

  static const _cube = (
    [
      [-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0],
      [-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0],
    ],
    [
      [0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1],
      [2, 6, 7, 3], [0, 3, 7, 4], [1, 5, 6, 2],
    ],
  );
  static const _pyramid = (
    [
      [0.06, -1.25, 0.04], [-0.98, 0.72, -0.92], [0.96, 0.72, -0.92],
      [0.96, 0.72, 0.94], [-0.98, 0.72, 0.94],
    ],
    [
      [1, 4, 3, 2], [0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 1],
    ],
  );

  /// Tumbling cel-shaded chips.
  void shards(
    Offset at, {
    int count = 7,
    double speed = 190,
    double size = 5,
    double direction = -math.pi / 2,
    double arc = math.pi,
  }) {
    for (var i = 0; i < count; i++) {
      final angle = direction + _rnd(-arc, arc) / 2;
      final velocity =
          Offset(math.cos(angle), math.sin(angle)) * speed * _rnd(0.5, 1.15);
      final (vertices, faces) = _random.nextBool() ? _cube : _pyramid;
      final scale = size * _rnd(0.85, 1.38);
      final turn = [for (var j = 0; j < 3; j++) _rnd(0, _tau)];
      final spin = [for (var j = 0; j < 3; j++) _rnd(-6, 6)];
      _add(0.75 * _rnd(0.8, 1.1), (canvas, sk, k, t) {
        final centre = at + velocity * t + Offset(0, 210 * t * t);
        final s = scale * (1 - easeIn(_phase(k, 0.6, 0.4)));
        if (s < 0.4) return;
        final v = [
          for (final p in vertices)
            _turn(p, [for (var j = 0; j < 3; j++) turn[j] + spin[j] * t]),
        ];
        final visible = <(double, Path)>[];
        for (final f in faces) {
          final a = v[f[0]], b = v[f[1]], c = v[f[2]];
          final nx = (b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1]);
          final ny = (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]);
          final nz = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
          // The meshes are not wound consistently, so orient by the centre.
          final outward = nx * a[0] + ny * a[1] + nz * a[2] > 0 ? 1.0 : -1.0;
          if (nz * outward <= 0) continue;
          final length = math.sqrt(nx * nx + ny * ny + nz * nz);
          final light = outward * (-0.4 * nx - 0.8 * ny + 0.45 * nz) / length;
          visible.add((
            light,
            Path()
              ..addPolygon(
                  [for (final j in f) centre + Offset(v[j][0], v[j][1]) * s], true),
          ));
        }
        visible.sort((a, b) => b.$1.compareTo(a.$1));
        for (final (i, (_, path)) in visible.indexed) {
          canvas.drawPath(
              path, Paint()..color = [sk.fill, sk.shade, sk.deep][math.min(i, 2)]);
          canvas.drawPath(path, _stroke(sk.ink, 1.4));
        }
      });
    }
  }

  /// A cloud that grows, drifts and shrinks away.
  void puff(Offset at, {double size = 13, Offset drift = const Offset(0, -18)}) {
    final lobes = [
      (0.0, 0.0, size, 1.0),
      for (var i = 0; i < 5; i++)
        (
          i / 5 * _tau + _rnd(0, 0.6),
          _rnd(0.25, 0.9) * size,
          _rnd(0.55, 1) * size,
          _rnd(0.6, 1.3),
        ),
    ];
    _add(0.8, (canvas, sk, k, t) {
      final grow = easeBack((t / 0.22).clamp(0, 1));
      final die = 1 - easeIn(_phase(k, 0.55, 0.45));
      final centre = at + drift * easeOut(k) * 0.8;
      final circles = [
        for (final (a, d, r, speed) in lobes)
          (
            centre +
                Offset(math.cos(a + t * 0.9 * speed), math.sin(a + t * 0.9 * speed)) *
                    d *
                    (0.5 + easeOut(k) * 0.9),
            math.max(0.0, r * grow * die),
          ),
      ];
      for (final (o, r) in circles) {
        canvas.drawCircle(o, r + 1.5, Paint()..color = sk.line);
      }
      for (final (o, r) in circles) {
        canvas.drawCircle(o, r, Paint()..color = sk.shade);
      }
      for (final (o, r) in circles) {
        canvas.drawCircle(
            o - Offset(r * 0.12, r * 0.22), r * 0.74, Paint()..color = sk.fill);
      }
    });
  }

  /// Short strokes flicking off an edge.
  void ticks(Offset at, {double radius = 16, double direction = -0.9, int count = 3}) {
    _add(0.4, (canvas, sk, k, t) {
      final far = easeOut(_phase(k, 0, 0.5)), near = easeIn(_phase(k, 0.4, 0.6));
      final strokes = Path();
      for (var i = 0; i < count; i++) {
        final a = direction + (i - (count - 1) / 2) * 0.42;
        final r0 = radius + 11 * near, r1 = radius + 11 * far;
        if (r1 - r0 < 0.6) continue;
        Offset on(double angle, double d) =>
            at + Offset(math.cos(angle), math.sin(angle)) * d;
        final half = 0.07 + 2.2 / (r1 + 8);
        strokes.addPolygon([on(a, r0), on(a - half, r1), on(a + half, r1)], true);
      }
      canvas.drawPath(strokes, Paint()..color = sk.spark);
    });
  }

  /// A flat ring that opens and thins out.
  void ring(Offset at, {double radius = 40, double squash = 1, double life = 0.5}) {
    _add(life, (canvas, sk, k, t) {
      final width = 5 * (1 - easeIn(_phase(k, 0.25, 0.75)));
      if (width < 0.3) return;
      final r = radius * (0.28 + easeOut(k));
      final oval = Rect.fromCenter(center: at, width: r * 2, height: r * 2 * squash);
      canvas.drawOval(oval, _stroke(sk.ink, width + 3.2));
      canvas.drawOval(oval, _stroke(sk.fill, width));
    });
  }

  /// Strokes of speed, trailing towards [direction].
  void lines(Offset at,
      {double direction = math.pi, int count = 7, double length = 46, double spread = 26}) {
    final along = Offset(math.cos(direction), math.sin(direction));
    final across = Offset(-along.dy, along.dx);
    for (var i = 0; i < count; i++) {
      final start = at + across * _rnd(-spread, spread);
      final l = length * _rnd(0.5, 1.3), late = _rnd(0, 0.25), w = _rnd(1.6, 3.2);
      _add(0.32, (canvas, sk, k, t) {
        final kk = _phase(k, late, 1 - late);
        final width = w * (1 - easeIn(kk));
        if (kk <= 0 || width < 0.2) return;
        final from = start + along * l * easeIn(kk) * 1.4;
        final to = start + along * l * (0.2 + easeOut(kk) * 1.2);
        canvas.drawLine(from, to, _stroke(sk.ink, width + 2));
        canvas.drawLine(from, to, _stroke(sk.fill, width));
      });
    }
  }

  /// A crescent cut through [at].
  void slash(Offset at, {double length = 110, double angle = -0.5, double thickness = 15}) {
    final r = length * 0.9;
    final side = angle - math.pi / 2;
    final centre = at - Offset(math.cos(side), math.sin(side)) * r * 0.86;
    Path crescent(double tail, double head, double thick) => Path()
      ..addPolygon([
        for (var i = 0; i <= 28; i++)
          centre +
              Offset.fromDirection(side - 0.66 + 1.32 * (tail + (head - tail) * i / 28), r),
        for (var i = 28; i >= 0; i--)
          centre +
              Offset.fromDirection(side - 0.66 + 1.32 * (tail + (head - tail) * i / 28),
                  r - thick * math.pow(math.sin(i / 28 * math.pi).abs(), 0.7)),
      ], true);
    _add(0.42, (canvas, sk, k, t) {
      final head = easeOut(_phase(k, 0, 0.42)), tail = easeIn(_phase(k, 0.22, 0.78));
      if (head - tail < 0.01) return;
      final outer = crescent(tail, head, thickness);
      canvas.drawPath(outer, Paint()..color = sk.spark);
      canvas.drawPath(crescent(tail, head, thickness * 0.44), Paint()..color = sk.fill);
      canvas.drawPath(outer, _stroke(sk.ink, 1.8));
    });
  }

  /// Two arcs shaking off one side of something that just stopped.
  void wobble(Offset at, {double radius = 16, bool right = true}) {
    _add(0.45, (canvas, sk, k, t) {
      final width = 2.4 * (1 - k);
      if (width < 0.2) return;
      for (final d in const [0.0, 7.0]) {
        canvas.drawArc(
            Rect.fromCircle(center: at, radius: radius + d + easeOut(k) * 8),
            (right ? 0 : math.pi) - 0.45,
            0.9,
            false,
            _stroke(sk.fill, width));
      }
    });
  }

  /// A four-pointed glint.
  void sparkle(Offset at, {double size = 10, double life = 0.6}) {
    _add(life, (canvas, sk, k, t) {
      final s = size * math.pow(math.sin(k * math.pi).abs(), 0.6), q = s * 0.16;
      if (s < 0.4) return;
      canvas
        ..translate(at.dx, at.dy)
        ..rotate(math.sin(t * 3) * 0.18);
      final p = Path()
        ..moveTo(0, -s)
        ..quadraticBezierTo(q, -q, s * 0.72, 0)
        ..quadraticBezierTo(q, q, 0, s)
        ..quadraticBezierTo(-q, q, -s * 0.72, 0)
        ..quadraticBezierTo(-q, -q, 0, -s);
      canvas.drawPath(p, _stroke(sk.ink, 2.4));
      canvas.drawPath(p, Paint()..color = sk.spark);
    });
  }

  /// Something dropped into water: a crown, and drops that fall back.
  void splash(Offset at, {double width = 34, double height = 26}) {
    const n = 7;
    final tongues = [
      for (var i = 0; i < n; i++)
        (
          u: i / (n - 1) - 0.5,
          h: height * _rnd(0.55, 1.1) * (1 - (i / (n - 1) - 0.5).abs() * 0.7),
          lean: _rnd(-0.4, 0.4),
          late: _rnd(0, 0.14),
        ),
    ];
    _add(0.7, (canvas, sk, k, t) {
      final p = Path()..moveTo(at.dx - width * 0.62, at.dy);
      for (final s in tongues) {
        final kk = _phase(k, s.late, 0.8);
        final up = math.sin(kk * math.pi) * s.h * (1 - kk * 0.25);
        final x = at.dx + s.u * width, half = width / n * 0.62;
        final tip = x + (s.u * 1.6 + s.lean) * up * 0.5;
        p
          ..quadraticBezierTo(x - half, at.dy - up * 0.25, tip, at.dy - up)
          ..quadraticBezierTo(x + half * 0.5, at.dy - up * 0.3, x + half, at.dy);
      }
      p
        ..lineTo(at.dx + width * 0.62, at.dy)
        ..close();
      canvas.drawPath(p, _stroke(sk.ink, 2.8));
      canvas.drawPath(p, Paint()..color = sk.shade);
    });
    for (var i = 0; i < 7; i++) {
      final v = Offset.fromDirection(-math.pi / 2 + _rnd(-1.1, 1.1), _rnd(100, 210));
      final size = _rnd(2, 4);
      _add(0.7 * _rnd(0.8, 1.15), (canvas, sk, k, t) {
        final r = size * (1 - easeIn(_phase(k, 0.6, 0.4)));
        final o = at + v * t + Offset(0, 520 * t * t - 6);
        canvas.drawCircle(o, r + 1.4, Paint()..color = sk.ink);
        canvas.drawCircle(o, r, Paint()..color = sk.fill);
      });
    }
  }

  /// A jagged bolt from [a] to [b] that redraws itself twelve times a second.
  void bolt(Offset a, Offset b, {double width = 9, double jag = 20}) {
    var step = -1;
    var points = <Offset>[];
    final along = b - a;
    if (along.distance < 1) return;
    final across = Offset(-along.dy, along.dx) / along.distance;
    _add(0.5, (canvas, sk, k, t) {
      if ((t * 12).floor() != step) {
        step = (t * 12).floor();
        points = [
          a,
          for (var i = 1; i < 7; i++)
            a +
                along * (i / 7) +
                across * (i.isOdd ? 1.0 : -1.0) * _rnd(0.35, 1) * jag *
                    math.sin(i / 7 * math.pi),
          b,
        ];
      }
      final w = width * easeBack((t / 0.06).clamp(0, 1)) * (1 - easeIn(_phase(k, 0.35, 0.65)));
      if (w < 0.4) return;
      Offset edge(int i, double sign) =>
          points[i] +
          across * sign * w * (i == 0 || i == 7 ? 0.05 : 0.2 + 0.8 * math.sin(i / 7 * math.pi));
      final p = Path()
        ..addPolygon([
          for (var i = 0; i < 8; i++) edge(i, 1),
          for (var i = 7; i >= 0; i--) edge(i, -1),
        ], true);
      canvas.drawPath(p, _stroke(sk.ink, 5));
      canvas.drawPath(p, Paint()..color = sk.spark);
    });
  }

  /// Wedges from the edges of the screen that point at [box].
  void focus(Rect box) {
    final reach = screen.isFinite ? screen.longestSide * 0.75 : 700.0;
    var step = -1;
    var spokes = <(double, double, double, bool)>[];
    _add(0.5, (canvas, sk, k, t) {
      if ((t * 12).floor() != step) {
        step = (t * 12).floor();
        spokes = [
          for (var i = 0; i < 44; i++)
            (i / 44 * _tau + _rnd(-0.04, 0.04), _rnd(0.9, 1.25), _rnd(0.008, 0.024),
                _random.nextDouble() < 0.12),
        ];
      }
      final enter = easeOut(_phase(k, 0, 0.22)), exit = easeIn(_phase(k, 0.42, 0.58));
      for (final (a, far, half, bright) in spokes) {
        final inner = Offset(box.width * 0.62 * math.cos(a), box.height * 0.62 * math.sin(a))
                .distance *
            far;
        final r0 = reach * 0.85 + (inner - reach * 0.85) * enter + (reach - inner) * exit;
        if (reach - r0 < 4) continue;
        final w = half * (1 - exit * 0.7);
        canvas.drawPath(
            Path()
              ..addPolygon([
                box.center + Offset.fromDirection(a, r0),
                box.center + Offset.fromDirection(a - w, reach),
                box.center + Offset.fromDirection(a + w, reach),
              ], true),
            Paint()..color = bright ? sk.spark : sk.fill);
      }
    });
  }

  /// A lettered sound effect. A new one takes the place of the last.
  void word((double, String) lettering, Offset at, {double width = 120}) {
    _live.removeWhere((e) => e.lettering);
    final path = _parse(lettering.$2);
    final scale = Spring(0.2, stiffness: 520, damping: 17)..to = 1;
    final half = Offset(width / 2 + 10, width * lettering.$1 / 1040 + 34);
    double keep(double x, double room, double edge) =>
        edge <= room * 2 ? x : x.clamp(room, edge - room);
    final o = Offset(keep(at.dx, half.dx, screen.width), keep(at.dy, half.dy, screen.height));
    var last = 0.0;
    _add(0.95, lettering: true, (canvas, sk, k, t) {
      final s = scale.step(t - last) *
          (1 - easeIn(_phase(k, 0.85, 0.15))) *
          width /
          520;
      last = t;
      if (s <= 0.001) return;
      canvas
        ..translate(o.dx + math.sin(t * 31) * 0.8, o.dy + math.cos(t * 27) * 0.8)
        ..rotate(-0.12 + math.sin(t * 6) * 0.03)
        ..scale(s)
        ..translate(-260, -lettering.$1 / 2);
      canvas.drawPath(path, _stroke(sk.ink, 44));
      canvas.drawPath(path, Paint()..color = sk.spark);
    });
  }

  void _corners(Rect box, double size) {
    for (final (o, side) in [
      (box.topLeft, const Offset(-18, -14)),
      (box.topRight, const Offset(18, -14)),
      (box.bottomLeft, const Offset(-18, 12)),
      (box.bottomRight, const Offset(18, 12)),
    ]) {
      puff(o, size: size, drift: side);
    }
  }

  // What each kind of action looks like. [box] is the control that was used.

  void tap(Rect box) {
    ring(box.center, radius: math.min(44, box.shortestSide * 0.7));
    ticks(box.topRight + const Offset(-8, 8), radius: 8, direction: -0.8);
  }

  void play(Rect box) {
    slash(box.center, length: math.min(190, box.width * 0.6), thickness: 24);
    burst(box.center, radius: 62);
    shards(box.center, count: 9, speed: 260, size: 7);
    lines(box.centerLeft, count: 9, length: 80, spread: box.height * 0.4, direction: 0);
    word(playWord, box.center, width: 210);
  }

  void listen(Rect box) {
    ring(box.center, radius: 60, life: 0.45);
    ring(box.center, radius: 110, life: 0.6);
    ring(box.center, radius: 170, life: 0.75);
    splash(box.center, width: 130, height: 70);
    word(listenWord, box.center, width: 230);
  }

  void resume(Rect box) {
    burst(box.center, radius: box.shortestSide * 0.9);
    ring(box.center, radius: box.shortestSide);
    shards(box.center, count: 5);
    word(boomWord, box.topCenter - const Offset(0, 34), width: 130);
  }

  void pause(Rect box) {
    puff(box.centerLeft, drift: const Offset(-20, -12));
    puff(box.centerRight, drift: const Offset(20, -12));
    word(shhWord, box.topCenter - const Offset(0, 30), width: 120);
  }

  void stop(Rect box) {
    _corners(box, 12);
    puff(box.center, size: 24);
    word(byeWord, box.topCenter - const Offset(0, 40), width: 120);
  }

  void skip(Rect box, {required bool forward}) {
    final d = forward ? 1.0 : -1.0;
    lines(box.center - Offset(d * 20, 0),
        direction: forward ? math.pi : 0, count: 8, length: 60, spread: 20);
    puff(box.center - Offset(d * 26, -8), size: 9, drift: Offset(-d * 24, -8));
    word(zoomWord, box.topCenter + Offset(d * 10, -28), width: 110);
  }

  void switched(Offset at, {required bool on}) {
    if (on) {
      splash(at + const Offset(0, 6), width: 44, height: 34);
      sparkle(at + const Offset(20, -18));
      sparkle(at + const Offset(-22, -12), size: 7);
      word(clickWord, at - const Offset(0, 44), width: 110);
    } else {
      puff(at, size: 9, drift: const Offset(-22, -10));
      wobble(at, right: false);
    }
  }

  void chosen(Rect box) {
    final at = Offset(box.right - 14, box.center.dy);
    ring(at, radius: 30, squash: 0.6);
    ticks(at, count: 5, direction: -math.pi / 2, radius: 14);
    lines(box.centerLeft, direction: 0, count: 5, spread: 12, length: 60);
    sparkle(at + const Offset(8, -14));
  }

  void copied(Rect box) {
    slash(box.center, length: 100, thickness: 12);
    burst(box.center, radius: 34, spikes: 11);
    word(copiedWord, box.topCenter - const Offset(0, 30), width: 140);
  }

  void looked(Rect box) {
    ring(box.center, radius: 34);
    ring(box.center, radius: 60, life: 0.7);
    splash(box.center + const Offset(0, 8), width: 40);
  }

  void back(Rect box) {
    lines(box.centerRight, direction: 0, count: 6, spread: 14);
    puff(box.centerRight, size: 9, drift: const Offset(24, -6));
    word(whooshWord, box.bottomRight + const Offset(60, 18), width: 120);
  }

  void open(Rect box) {
    burst(box.center, radius: 30, spikes: 9);
    ticks(box.center, count: 5, direction: math.pi * 0.75, radius: 24);
  }

  void refused(Rect box) {
    slash(box.center, angle: 0.5, length: 90);
    puff(box.center, size: 15);
    word(nopeWord, box.topCenter - const Offset(0, 30), width: 130);
  }

  void gone(Rect box) {
    puff(box.center, size: 15);
    shards(box.center, count: 6, size: 4);
    word(poofWord, box.center - const Offset(20, 44), width: 120);
  }

  void picked(Rect box) {
    lines(box.centerLeft, direction: 0, count: 8, length: 90, spread: 20);
    burst(Offset(box.right - 20, box.center.dy), radius: 36);
    word(popWord, Offset(box.right - 50, box.top - 10), width: 110);
  }

  /// A row or card that has just come in.
  void landed(Rect box) {
    puff(box.bottomLeft + const Offset(8, 0), size: 9, drift: const Offset(-16, -6));
    puff(box.bottomRight - const Offset(8, 0), size: 9, drift: const Offset(16, -6));
    ticks(box.topRight, radius: 6);
  }

  void joined(Rect box) {
    landed(box);
    word(heyWord, box.topRight + const Offset(-50, 0), width: 100);
  }

  void ask(Rect box) {
    focus(box);
    _corners(box, 14);
    word(heyWord, box.topCenter, width: 150);
  }

  void linked(Rect box) {
    bolt(box.centerLeft + const Offset(50, 0), box.centerRight - const Offset(50, 0));
    burst(box.center, radius: 58);
    shards(box.center, count: 10, speed: 240);
    sparkle(box.topLeft + const Offset(30, 0), size: 14);
    sparkle(box.topRight - const Offset(30, -10), size: 12, life: 0.8);
    word(tadaWord, box.topCenter - const Offset(0, 24), width: 190);
  }

  void snap(Offset at) {
    burst(at, radius: 52);
    shards(at);
    word(snapWord, at - const Offset(0, 84), width: 190);
  }
}

Paint _stroke(Color color, double width) => Paint()
  ..color = color
  ..style = PaintingStyle.stroke
  ..strokeWidth = width
  ..strokeJoin = StrokeJoin.round;

List<double> _turn(List<double> v, List<double> r) {
  var [x, y, z] = v;
  double c = math.cos(r[0]), s = math.sin(r[0]);
  (y, z) = (y * c - z * s, y * s + z * c);
  c = math.cos(r[1]);
  s = math.sin(r[1]);
  (x, z) = (x * c + z * s, -x * s + z * c);
  c = math.cos(r[2]);
  s = math.sin(r[2]);
  (x, y) = (x * c - y * s, x * s + y * c);
  return [x, y, z];
}

/// Absolute M, L, C and Z only, which is all the lettering uses.
Path _parse(String data) {
  final path = Path()..fillType = PathFillType.evenOdd;
  for (final m in RegExp(r'([MLCZ])([^MLCZ]*)').allMatches(data)) {
    final n = [
      for (final d in RegExp(r'-?\d+(\.\d+)?').allMatches(m[2]!)) double.parse(d[0]!),
    ];
    switch (m[1]) {
      case 'M':
        path.moveTo(n[0], n[1]);
      case 'L':
        for (var i = 0; i + 1 < n.length; i += 2) {
          path.lineTo(n[i], n[i + 1]);
        }
      case 'C':
        for (var i = 0; i + 5 < n.length; i += 6) {
          path.cubicTo(n[i], n[i + 1], n[i + 2], n[i + 3], n[i + 4], n[i + 5]);
        }
      default:
        path.close();
    }
  }
  return path;
}

/// Draws the effects over [child] and never takes a touch.
class FxLayer extends StatefulWidget {
  const FxLayer({super.key, required this.child});

  final Widget child;

  static FxController of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_FxScope>()?.controller ??
      (FxController()..calm = true);

  @override
  State<FxLayer> createState() => _FxLayerState();
}

class _FxLayerState extends State<FxLayer> with SingleTickerProviderStateMixin {
  final _fx = FxController();
  final _frame = ValueNotifier(0);
  late final Ticker _ticker = createTicker(_tick);
  Duration _last = Duration.zero;

  @override
  void initState() {
    super.initState();
    _fx.addListener(_wake);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _fx
      ..calm = MediaQuery.maybeDisableAnimationsOf(context) ?? false
      ..screen = MediaQuery.maybeSizeOf(context) ?? Size.infinite;
  }

  void _wake() {
    if (!_ticker.isActive) {
      _last = Duration.zero;
      _ticker.start();
    }
  }

  void _tick(Duration now) {
    _fx._advance((now - _last).inMicroseconds / 1e6);
    _last = now;
    _frame.value++;
    if (!_fx.active) {
      _ticker.stop();
    }
  }

  @override
  void dispose() {
    _ticker.dispose();
    _frame.dispose();
    _fx.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _FxScope(
        controller: _fx,
        child: Stack(
          fit: StackFit.expand,
          children: [
            widget.child,
            IgnorePointer(
              child: RepaintBoundary(
                child: CustomPaint(painter: _FxPainter(_fx, FxInk.dark, _frame)),
              ),
            ),
          ],
        ),
      );
}

class _FxScope extends InheritedWidget {
  const _FxScope({required this.controller, required super.child});

  final FxController controller;

  @override
  bool updateShouldNotify(_FxScope old) => controller != old.controller;
}

class _FxPainter extends CustomPainter {
  _FxPainter(this.fx, this.sk, Listenable frame) : super(repaint: frame);

  final FxController fx;
  final FxInk sk;

  @override
  void paint(Canvas canvas, Size size) => fx._paint(canvas, sk);

  @override
  bool shouldRepaint(_FxPainter old) => old.sk != sk;
}

extension FxAnchor on BuildContext {
  /// Where this widget is on the screen.
  Rect get box {
    final box = findRenderObject() as RenderBox?;
    return box == null || !box.hasSize
        ? Rect.zero
        : box.localToGlobal(Offset.zero) & box.size;
  }
}
