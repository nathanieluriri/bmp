/// The hand-drawn effects: a burst when something lands, shards when something
/// breaks off, a puff when something stops. Ported from Sakuga VFX (MIT, (c) 2026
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
  _Live(this.life, this.draw);

  final double life;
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

  bool get active => _live.isNotEmpty;

  double _rnd(double a, double b) => a + _random.nextDouble() * (b - a);

  void _add(double life, _Draw draw) {
    if (calm) {
      return;
    }
    _live.add(_Live(life, draw));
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

  /// A lettered sound effect.
  void word((double, String) lettering, Offset at, {double width = 120}) {
    final path = _parse(lettering.$2);
    final scale = Spring(0.2, stiffness: 520, damping: 17)..to = 1;
    var last = 0.0;
    _add(0.95, (canvas, sk, k, t) {
      final s = scale.step(t - last) *
          (1 - easeIn(_phase(k, 0.85, 0.15))) *
          width /
          520;
      last = t;
      if (s <= 0.001) return;
      canvas
        ..translate(at.dx + math.sin(t * 31) * 0.8, at.dy + math.cos(t * 27) * 0.8)
        ..rotate(-0.12 + math.sin(t * 6) * 0.03)
        ..scale(s)
        ..translate(-260, -lettering.$1 / 2);
      canvas.drawPath(path, _stroke(sk.ink, 44));
      canvas.drawPath(path, Paint()..color = sk.spark);
    });
  }

  void snap(Offset at) {
    burst(at, radius: 52);
    shards(at);
    word(snapWord, at - const Offset(0, 84), width: 190);
  }

  void pop(Offset at) {
    burst(at);
    word(popWord, at - const Offset(0, 74), width: 120);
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
    _fx.calm = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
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
  /// The middle of this widget on screen, or [x], [y] as fractions of it.
  Offset anchor([double x = 0.5, double y = 0.5]) {
    final box = findRenderObject() as RenderBox?;
    if (box == null || !box.hasSize) {
      return Offset.zero;
    }
    return box.localToGlobal(Offset(box.size.width * x, box.size.height * y));
  }
}
