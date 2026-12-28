/// What every action sets off: stars, clouds, chips, notes and letters that were
/// rendered in Blender (tool/art), moved by hand-drawn timing learnt from Sakuga VFX
/// (MIT, (c) 2026 Justin Finkelman, see THIRD_PARTY.txt).
library;

import 'dart:math' as math;

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import 'art.dart';
import 'art_atlas.g.dart';
import 'motion.dart';

const double _tau = math.pi * 2;

/// Paints one moment: [k] runs from 0 to 1 over the life, [t] is in seconds.
typedef _Draw = void Function(Canvas canvas, double k, double t);

class _Live {
  _Live(this.life, this.draw, {this.lettering = false, this.then});

  double life;
  final bool lettering;
  final _Draw draw;

  /// What it sets off when it is over.
  final VoidCallback? then;
  double age = 0;
}

double _phase(double k, double from, double length) =>
    ((k - from) / length).clamp(0.0, 1.0);

/// How a word is spoken.
enum Say {
  /// The letters jump up and overshoot.
  jump,

  /// They rush in from the side and out of the other.
  dash,

  /// They settle softly.
  hush,
}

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

  _Live _add(double life, _Draw draw, {bool lettering = false, VoidCallback? then}) {
    final e = _Live(life, draw, lettering: lettering, then: then);
    if (!calm) {
      _live.add(e);
      notifyListeners();
    }
    return e;
  }

  void _advance(double dt) {
    for (final e in _live) {
      e.age += dt;
    }
    final over = _live.where((e) => e.age >= e.life).toList();
    _live.removeWhere(over.contains);
    for (final e in over) {
      e.then?.call();
    }
  }

  void _paint(Canvas canvas) {
    for (final e in _live) {
      canvas.save();
      e.draw(canvas, e.age / e.life, e.age);
      canvas.restore();
    }
  }

  /// A star that snaps open, holds, and flies apart.
  void burst(Offset at, {double radius = 44}) {
    final turn = _rnd(-0.5, 0.5);
    final rays = [
      for (var i = 0; i < 11; i++)
        (i / 11 * _tau + _rnd(-0.18, 0.18), _rnd(0.8, 1.5), _rnd(2.4, 4.6)),
    ];
    // A small one sits on a control, which has to be seen again sooner.
    final hold = radius < 40 ? 0.2 : 0.32;
    final splinters = [
      for (var i = 0; i < 6; i++)
        (
          (i + 0.5) / 6 * _tau,
          radius * _rnd(1.0, 2.4),
          _rnd(-2.4, 2.4),
          hold + _rnd(0, 0.05),
          _rnd(0.24, 0.42),
        ),
    ];
    _add(hold + 0.48, (canvas, k, t) {
      for (final (a, reach, width) in rays) {
        final head = radius * (0.9 + reach * easeOut(_phase(t, 0.03, 0.3)));
        final tail = radius * (0.9 + reach * easeIn(_phase(t, 0.08, 0.3)));
        if (head - tail > 1) _streak(canvas, at, a, tail, head, width);
      }
      final large = radius * 2.7 * easeBack(_phase(t, 0, 0.2));
      final facing = turn - (1 - easeBack(_phase(t, 0, 0.2))) * 0.9;
      if (t < hold) {
        FxPieces.draw(canvas, 'star', at, large, turn: facing);
      } else {
        for (final (a, reach, spin, late, last) in splinters) {
          final age = _phase(t, late, last);
          if (age == 1) continue;
          final middle = Offset.fromDirection(a, radius * 0.62);
          final way = at + Offset.fromDirection(a + facing, radius * 0.62 + reach * easeOut(age));
          canvas
            ..save()
            ..translate(way.dx, way.dy + 90 * age * age)
            ..rotate(facing + spin * age)
            // It turns its edge to the viewer, so it thins to a sliver.
            ..scale(math.cos(age * math.pi / 2), 1 - age * 0.35)
            ..translate(-middle.dx, -middle.dy)
            ..clipPath(Path()
              ..addPolygon([
                Offset.zero,
                Offset.fromDirection(a - _tau / 12, radius * 2),
                Offset.fromDirection(a + _tau / 12, radius * 2),
              ], true));
          FxPieces.draw(canvas, 'star', Offset.zero, large);
          canvas.restore();
        }
      }
      final flash = easeBack(_phase(t, 0.05, 0.18)) * (1 - easeIn(_phase(t, hold - 0.1, 0.16)));
      FxPieces.draw(canvas, 'flash', at, radius * 1.7 * flash, turn: -turn + t);
    });
  }

  /// Solid chips. They leave stretched by their speed, land on [floor], bounce and
  /// burst. Every third one comes at the viewer and falls past the screen.
  void shards(
    Offset at, {
    int count = 7,
    double speed = 220,
    double size = 14,
    double direction = -math.pi / 2,
    double arc = math.pi,
    double? floor,
    List<String> of = _solids,
  }) {
    final ground = floor ?? at.dy + 40 + size * 3;
    for (var i = 0; i < count; i++) {
      final v = Offset.fromDirection(
          direction + (count == 1 ? 0 : (i / (count - 1) - 0.5) * arc) + _rnd(-0.2, 0.2),
          speed * _rnd(0.6, 1.2));
      final kind = of[_random.nextInt(of.length)];
      final near = i % 3 == 0;
      final large = size * (near ? _rnd(1.9, 2.4) : _rnd(0.9, 1.4));
      final spin = _rnd(9, 18), first = _random.nextInt(12);
      final lands = ground + _rnd(-8, 14), pull = near ? 900.0 : 560.0;
      Offset flight(double t) => at + v * _dragged(t) + Offset(0, pull * t * t);

      var hit = 0.06;
      while (hit < 1.1 && (near || flight(hit).dy < lands)) {
        hit += 0.01;
      }
      const hop = 0.24, pop = 0.16;
      final height = large * _rnd(1.0, 1.8);
      _add(near ? hit : hit + hop + pop, (canvas, k, t) {
        final frame = '${kind}_${((first + t * spin).floor() % 12).toString().padLeft(2, '0')}';
        if (t < hit) {
          final here = flight(t), before = flight(math.max(0, t - 0.035));
          final way = here - before;
          if (t < 0.2 && way.distance > 6) {
            _streak(canvas, here - way * 2.2, way.direction, 0, way.distance * 2.2, large * 0.35);
          }
          final pulled = math.min(0.5, way.distance / 34) * (1 - _phase(t, 0.1, 0.25));
          _solid(canvas, frame, here, large * math.min(1, t * 18) * (near ? 1 + t * 0.9 : 1),
              along: way.direction, stretch: 1 + pulled);
          return;
        }
        final since = t - hit, over = _phase(since, 0, hop);
        final here = flight(hit) + Offset(v.dx * 0.12 * easeOut(_phase(since, 0, hop + pop)), 0);
        final up = height * 4 * over * (1 - over);
        final flat = math.max(1 - _phase(since, 0, 0.07), over == 1 ? 1 - _phase(since, hop, 0.07) : 0);
        if (since < hop + 0.05) {
          _solid(canvas, frame, here - Offset(0, up), large, stretch: 1 + 0.45 * flat);
        }
        for (final side in const [-1.0, 1.0]) {
          FxPieces.draw(
              canvas,
              'cloud${first % 4}_0${(_phase(since, 0.02, 0.26) * 7).round()}',
              flight(hit) + Offset(side * large * (0.5 + 0.6 * easeOut(_phase(since, 0, 0.26))), large * 0.4),
              since < 0.28 ? large * 0.7 : 0);
        }
        final gone = _phase(since, hop + 0.02, pop - 0.02);
        if (gone > 0) {
          FxPieces.draw(canvas, 'spark', here, large * 1.7 * math.sin(gone * math.pi), turn: gone);
        }
      });
    }
  }

  /// A solid pulled long in the direction [along]. Its area stays the same.
  static void _solid(Canvas canvas, String piece, Offset at, double size,
      {double along = 0, double stretch = 1}) {
    canvas
      ..save()
      ..translate(at.dx, at.dy)
      ..rotate(along)
      ..scale(stretch, 1 / stretch);
    FxPieces.draw(canvas, piece, Offset.zero, size, turn: -along);
    canvas.restore();
  }

  static const _solids = ['cube', 'gem', 'ring', 'bead'];

  /// Distance covered after [t] by something thrown at speed 1 through air.
  static double _dragged(double t) => (1 - math.exp(-t * 2.6)) / 2.6;

  /// A cloud that rolls out, drifts and thins away.
  void puff(Offset at, {double size = 13, Offset drift = const Offset(0, -18)}) {
    final spread = drift.distance < 1 ? 0.0 : drift.direction;
    for (var i = 0; i < 4; i++) {
      final away = Offset.fromDirection(
          spread + (i - 1.5) * 0.75 + _rnd(-0.2, 0.2), size * _rnd(0.9, 1.7));
      final kind = 'cloud${_random.nextInt(4)}';
      final large = size * _rnd(1.5, 2.4), turn = _rnd(0, _tau), late = i * 0.025;
      final roll = _rnd(-1.6, 1.6);
      _add(0.7 + late, (canvas, k, t) {
        final age = _phase(t, late, 0.7);
        if (age == 0) return;
        final out = easeOut(age);
        FxPieces.draw(
            canvas,
            '${kind}_0${(_phase(age, 0.3, 0.7) * 7).round()}',
            at + away * out + drift * out,
            large * easeBack(_phase(age, 0, 0.3)) * (1 + 0.25 * age),
            turn: turn + roll * out);
      });
    }
  }

  /// Glints flicking off an edge.
  void ticks(Offset at, {double radius = 16, double direction = -0.9, int count = 3}) {
    for (var i = 0; i < count; i++) {
      final way = Offset.fromDirection(direction + (i - (count - 1) / 2) * 0.55);
      final large = _rnd(9, 15), late = _rnd(0, 0.06);
      _add(0.5, (canvas, k, t) {
        final age = _phase(t, late, 0.42);
        FxPieces.draw(canvas, 'spark', at + way * (radius + 20 * easeOut(age)),
            large * math.sin(age * math.pi), turn: age * 1.2);
      });
    }
  }

  /// A ring that opens and thins out.
  void ring(Offset at, {double radius = 40, double life = 0.5}) {
    _add(life, (canvas, k, t) {
      final width = math.min(9, radius * 0.16) * (1 - easeOut(k));
      if (width < 0.3) return;
      canvas.drawCircle(
          at,
          radius * (0.3 + 0.9 * easeOut(k)),
          Paint()
            ..color = _light.withValues(alpha: 1 - k * k)
            ..style = PaintingStyle.stroke
            ..strokeWidth = width);
    });
  }

  /// Strokes of speed, trailing towards [direction].
  void lines(Offset at,
      {double direction = math.pi, int count = 7, double length = 46, double spread = 26}) {
    final across = Offset.fromDirection(direction + math.pi / 2);
    for (var i = 0; i < count; i++) {
      final share = count == 1 ? 0.0 : i / (count - 1) * 2 - 1;
      final start = at + across * (share * spread + _rnd(-2, 2));
      final l = length * _rnd(0.6, 1.3), late = _rnd(0, 0.08), w = _rnd(2.5, 4.5);
      _add(0.42, (canvas, k, t) {
        final head = l * 1.7 * easeOut(_phase(t, late, 0.3));
        final tail = l * 1.7 * easeIn(_phase(t, late + 0.04, 0.3));
        if (head - tail > 1) _streak(canvas, start, direction, tail, head, w);
      });
    }
  }

  static const _light = Color(0xFFFFFFFF);

  /// Light that is thick in the middle and comes to a point at both ends.
  static void _streak(
      Canvas canvas, Offset from, double angle, double r0, double r1, double width) {
    final along = Offset.fromDirection(angle), across = Offset(-along.dy, along.dx);
    final a = from + along * r0, b = from + along * r1;
    final fat = from + along * (r0 + (r1 - r0) * 0.6);
    canvas.drawPath(
        Path()
          ..moveTo(a.dx, a.dy)
          ..quadraticBezierTo((fat + across * width / 2).dx, (fat + across * width / 2).dy,
              b.dx, b.dy)
          ..quadraticBezierTo((fat - across * width / 2).dx, (fat - across * width / 2).dy,
              a.dx, a.dy),
        Paint()..color = _light);
  }

  void sparkle(Offset at, {double size = 24, double life = 0.7}) {
    _add(life, (canvas, k, t) => FxPieces.draw(
        canvas, 'spark', at, size * math.sin(k * math.pi), turn: -0.3 + k * 0.9));
  }

  /// Notes that float up and sway.
  void notes(Offset at, {int count = 5, double spread = 60, double rise = 120}) {
    for (var i = 0; i < count; i++) {
      final x = (count == 1 ? 0 : i / (count - 1) * 2 - 1) * spread;
      final kind = i.isEven ? 'note_teal' : 'note_yellow';
      final up = rise * _rnd(0.7, 1.2), sway = _rnd(0, _tau), large = _rnd(24, 38);
      final late = i * 0.05;
      _add(1.05 + late, (canvas, k, t) {
        final age = _phase(t, late, 1.05);
        if (age == 0) return;
        final out = easeOut(age);
        FxPieces.draw(
            canvas,
            kind,
            at + Offset(x * out + math.sin(t * 6 + sway) * 7, -up * out),
            large * easeBack(_phase(age, 0, 0.25)) * (1 - easeIn(_phase(age, 0.65, 0.35))),
            turn: math.sin(t * 5 + sway) * 0.3);
      });
    }
  }

  void bolts(Rect box) {
    for (var i = 0; i < 3; i++) {
      final at = Offset(box.left + box.width * (0.3 + i * 0.2), box.center.dy + (i.isOdd ? -14 : 10));
      final late = i * 0.07;
      _add(0.55 + late, (canvas, k, t) {
        final age = _phase(t, late, 0.55);
        if (age == 0) return;
        FxPieces.draw(canvas, 'bolt', at,
            62 * easeBack(_phase(age, 0, 0.35)) * (1 - easeIn(_phase(age, 0.6, 0.4))),
            turn: (i - 1) * 0.25 + math.sin(t * 40) * 0.08 * (1 - age));
      });
    }
  }

  /// Wedges of light from the edges of the screen that point at [box].
  void focus(Rect box) {
    final reach = screen.isFinite ? screen.longestSide * 0.75 : 700.0;
    final spokes = [
      for (var i = 0; i < 40; i++)
        (i / 40 * _tau + _rnd(-0.05, 0.05), _rnd(0.95, 1.35), _rnd(0.006, 0.02), _rnd(0, 0.12)),
    ];
    _add(0.55, (canvas, k, t) {
      final paint = Paint()..color = _light.withValues(alpha: 0.55 * (1 - _phase(k, 0.4, 0.6)));
      for (final (a, far, half, late) in spokes) {
        final inner = Offset(box.width * 0.62 * math.cos(a), box.height * 0.62 * math.sin(a))
                .distance *
            far;
        final r0 = reach + (inner - reach) * easeOut(_phase(t, late, 0.3));
        if (reach - r0 < 4) continue;
        canvas.drawPath(
            Path()
              ..addPolygon([
                box.center + Offset.fromDirection(a, r0),
                box.center + Offset.fromDirection(a - half, reach),
                box.center + Offset.fromDirection(a + half, reach),
              ], true),
            paint);
      }
    });
  }

  /// A word whose letters arrive one after another. A new one sends the last away.
  /// [follow] tells it how far to move with what it belongs to.
  void word(String text, Offset at,
      {double width = 120, Say say = Say.jump, double hold = 0.7, Offset Function()? follow}) {
    for (final e in _live) {
      if (e.lettering) e.life = math.min(e.life, e.age + 0.17);
    }
    final letters = [for (final c in text.split('')) fxLetters[c]!];
    final across = letters.fold(0.0, (sum, l) => sum + l.$3);
    final cap = math.min(width / across, width * 0.42);
    final wide = across * cap;
    final half = Offset(wide / 2 + 14, cap * 0.8 + 8);
    double keep(double x, double room, double edge) =>
        edge <= room * 2 ? x : x.clamp(room, edge - room);
    final o = Offset(keep(at.dx, half.dx, screen.width), keep(at.dy, half.dy + 24, screen.height));
    final springs = [
      for (final _ in letters)
        Spring(0,
            stiffness: say == Say.hush ? 60 : 420, damping: say == Say.hush ? 15.5 : 16)
          ..to = 1,
    ];
    final gap = switch (say) { Say.jump => 0.028, Say.dash => 0.004, Say.hush => 0.07 };
    var last = 0.0;
    late final _Live me;
    me = _add(hold + letters.length * gap + _leave, lettering: true, (canvas, k, t) {
      final move = follow?.call() ?? Offset.zero;
      canvas
        ..translate(keep(o.dx + move.dx, half.dx, screen.width), o.dy + move.dy)
        ..rotate(say == Say.hush ? 0.03 : -0.09);
      final zoom = cap / fxCapital;
      var pen = -wide / 2;
      for (final (i, (cut, offset, advance)) in letters.indexed) {
        final late = i * gap;
        if (t > late) springs[i].step(math.min(t - last, t - late));
        final gone = easeIn(_phase(t, me.life - _leave + i * 0.016, 0.16));
        final x = springs[i].x, size = cut.size * zoom;
        final bow = (pen + advance * cap / 2) / wide * 2;
        final wave = math.sin(t * 9 - i * 0.7) * cap * 0.02;
        final home = Offset(pen, cap / 2) +
            offset * cap +
            Offset(size.width / 2, size.height / 2) +
            Offset(0, bow * bow * cap * 0.14 + wave);
        switch (say) {
          case Say.jump:
            FxPieces.cut(canvas, cut, home + Offset(0, ((1 - x) * 0.9 - gone * 0.7) * cap),
                size * (math.min(x, 1.04) * (1 - gone)),
                turn: bow * 0.1 + (1 - x) * (i.isEven ? -0.5 : 0.5));
          case Say.dash:
            final rush = (1 - x).abs();
            FxPieces.cut(canvas, cut, home + Offset(((x - 1) * 2.2 + gone * 3) * cap, 0),
                Size(size.width * (1 + rush * 0.3 + gone * 0.3), size.height * (1 - gone * 0.4)),
                alpha: math.min(1, x * 3) * (1 - gone));
          case Say.hush:
            FxPieces.cut(canvas, cut, home + Offset(0, ((x - 1) * 0.5 + gone * 0.25) * cap),
                size * (0.92 + 0.08 * x),
                turn: bow * 0.06, alpha: x * (1 - gone));
        }
        pen += advance * cap;
      }
      last = t;
    });
  }

  /// How long a word takes to go.
  static const _leave = 0.28;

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

  static Offset _above(Rect box, [double gap = 34]) => box.topCenter - Offset(0, gap);

  // What each kind of action looks like. [box] is the control that was used.

  void tap(Rect box) {
    ring(box.center, radius: math.min(44, box.shortestSide * 0.7));
    ticks(box.topRight + const Offset(-8, 8), radius: 8, direction: -0.8);
  }

  void play(Rect box) {
    burst(box.center, radius: 74);
    shards(box.center,
        count: 10, speed: 460, size: 22, arc: math.pi * 1.5, floor: box.bottom + 10);
    notes(box.center, count: 6, spread: box.width * 0.42, rise: 210);
    word('PLAY!', box.center, width: 230, hold: 0.28);
  }

  void listen(Rect box) {
    ring(box.center, radius: 80, life: 0.45);
    ring(box.center, radius: 140, life: 0.65);
    ring(box.center, radius: 200, life: 0.85);
    notes(box.center + const Offset(0, 20), count: 7, spread: box.width * 0.42, rise: 170);
    word('LISTEN!', box.center, width: 270, hold: 0.24);
  }

  void resume(Rect box) {
    ring(box.center, radius: box.shortestSide * 0.95);
    notes(box.topCenter, count: 4, spread: 64, rise: 100);
    shards(box.center, count: 6, size: 13, speed: 300, floor: box.bottom, of: const ['bead']);
    word('BOOM!', _above(box, 44), width: 150);
  }

  void pause(Rect box) {
    puff(box.centerLeft, drift: const Offset(-22, -10));
    puff(box.centerRight, drift: const Offset(22, -10));
    word('SHH...', _above(box, 40), width: 140, say: Say.hush, hold: 0.9);
  }

  void stop(Rect box) {
    _corners(box, 12);
    puff(box.center, size: 20, drift: const Offset(0, -30));
    word('BYE!', _above(box, 44), width: 130, hold: 0.32);
  }

  void skip(Rect box, {required bool forward}) {
    final d = forward ? 1.0 : -1.0;
    lines(box.center - Offset(d * 16, 0),
        direction: forward ? math.pi : 0, count: 6, length: 26, spread: 17);
    puff(box.bottomCenter - const Offset(0, 8), size: 8, drift: Offset(-d * 8, 10));
    shards(box.center + Offset(d * 16, 0),
        count: 6,
        size: 11,
        speed: 520,
        direction: forward ? -0.5 : math.pi + 0.5,
        arc: 2.6,
        of: const ['cube', 'gem']);
    notes(box.topCenter, count: 2, spread: 16, rise: 60);
    word('ZOOM!', _above(box, 26), width: 96, say: Say.dash, hold: 0.42);
  }

  void switched(Offset at, {required bool on}) {
    if (on) {
      ring(at, radius: 34);
      shards(at, count: 6, size: 10, speed: 230, of: const ['ring']);
      sparkle(at + const Offset(20, -20));
      sparkle(at + const Offset(-24, -14), size: 16, life: 0.55);
      word('CLICK!', at - const Offset(0, 50), width: 110, hold: 0.3);
    } else {
      puff(at, size: 9, drift: const Offset(-22, -10));
    }
  }

  void chosen(Rect box) {
    final at = Offset(box.right - 14, box.center.dy);
    ring(at, radius: 30);
    ticks(at, count: 5, direction: -math.pi / 2, radius: 14);
    shards(at, count: 5, size: 11, speed: 200, of: const ['gem']);
    word('YES!', at - const Offset(20, 46), width: 90, hold: 0.24);
  }

  void copied(Rect box) {
    burst(box.centerRight - const Offset(8, 0), radius: 22);
    word('COPIED!', _above(box, 30), width: 160);
  }

  void looked(Rect box) {
    ring(box.center, radius: 40);
    ring(box.center, radius: 72, life: 0.7);
    ticks(box.center, count: 5, radius: 26, direction: math.pi * 0.75);
  }

  void back(Rect box) {
    lines(box.centerRight, direction: 0, count: 5, spread: 13);
    puff(box.centerRight, size: 9, drift: const Offset(24, -6));
    word('WHOOSH!', box.centerRight + const Offset(150, 0),
        width: 130, say: Say.dash, hold: 0.45);
  }

  void open(Rect box) {
    ring(box.center, radius: 40);
    puff(box.bottomLeft, size: 10, drift: const Offset(-16, 12));
    puff(box.bottomRight, size: 9, drift: const Offset(12, 12));
    shards(box.center,
        count: 8, size: 12, speed: 300, arc: math.pi * 1.6, of: const ['ring', 'gem']);
    word('OPEN!', box.center + const Offset(-70, 58), width: 130, hold: 0.24);
  }

  void refused(Rect box) {
    puff(box.centerLeft, size: 13, drift: const Offset(-20, -8));
    puff(box.centerRight, size: 13, drift: const Offset(20, -8));
    word('NOPE!', _above(box, 36), width: 140);
  }

  void gone(Rect box) {
    puff(box.center, size: 17, drift: const Offset(0, -20));
    shards(box.center, count: 5, size: 9);
    word('POOF!', box.center - const Offset(16, 48), width: 130);
  }

  void picked(Rect box) {
    final at = Offset(box.right - 26, box.center.dy);
    burst(at, radius: 40);
    shards(at, count: 6, size: 13);
    word('POP!', Offset(box.right - 64, box.top - 14), width: 110);
  }

  /// A row or card that has just come in.
  void landed(Rect box) {
    puff(box.bottomLeft + const Offset(26, 2), size: 9, drift: const Offset(-10, -6));
    puff(box.bottomRight - const Offset(26, -2), size: 9, drift: const Offset(10, -6));
  }

  void joined(Rect box) {
    landed(box);
    notes(box.topCenter + const Offset(0, 30), count: 5, spread: box.width * 0.3, rise: 70);
  }

  void ask(Rect box) {
    focus(box);
    _corners(box, 15);
    word('HEY!', _above(box, 30), width: 150);
  }

  /// The sound of one device and the ears of the other rush together, and then it hits.
  void linked(Rect box) {
    final middle = box.center;
    final rays = [
      for (var i = 0; i < 14; i++) (i / 14 * _tau + _rnd(-0.15, 0.15), _rnd(110, 190), _rnd(0, 0.12)),
    ];
    _add(0.41, then: () {
      burst(middle, radius: 72);
      bolts(box);
      shards(middle, count: 14, speed: 460, size: 18, arc: math.pi * 1.6, floor: box.bottom + 60);
      notes(middle, count: 6, spread: 140, rise: 170);
      word('TADA!', _above(box, 26), width: 210);
    }, (canvas, k, t) {
      for (final (a, far, late) in rays) {
        final head = far * (1 - easeIn(_phase(t, 0.1 + late, 0.22)));
        final tail = far * (1 - easeIn(_phase(t, 0.16 + late, 0.22)));
        if (tail - head > 1) _streak(canvas, middle, a, head, tail, 4);
      }
      // Back first, then in.
      final back = math.sin(_phase(t, 0, 0.24) * math.pi) * 0.16;
      final near = easeIn(_phase(t, 0.14, 0.27));
      for (final (piece, side) in const [('note_teal', -1.0), ('note_yellow', 1.0)]) {
        final from = Offset(side * box.width * 0.36, 0);
        final here = middle + from * (1 + back - near) - Offset(0, 46 * math.sin(near * math.pi));
        _solid(canvas, piece, here, 58 * easeBack(_phase(t, 0, 0.16)), stretch: 1 + near * 0.5);
      }
    });
  }

  void snap(Offset at) {
    burst(at, radius: 56);
    shards(at, count: 9, speed: 340, size: 15, of: const ['cube', 'gem']);
    word('SNAP!', at - const Offset(0, 96), width: 180, hold: 0.28);
  }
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
                child: CustomPaint(painter: _FxPainter(_fx, _frame)),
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
  _FxPainter(this.fx, Listenable frame) : super(repaint: frame);

  final FxController fx;

  @override
  void paint(Canvas canvas, Size size) => fx._paint(canvas);

  @override
  bool shouldRepaint(_FxPainter old) => old.fx != fx;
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
