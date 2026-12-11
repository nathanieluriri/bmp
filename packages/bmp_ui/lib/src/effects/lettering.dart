// BMP's own sound-effect lettering: a stroke alphabet drawn on a 6 x 8 grid,
// inked in three flat passes.
//
// The reference traces real katakana as artwork. BMP does not copy that art; it
// borrows the idea and builds a geometric alphabet out of lines and arcs. That
// keeps the ported code small, keeps the goldens independent of whether a runner
// has a CJK font, and gives the words a shape that matches the plate language.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../design/palette.dart';
import '../motion/spring.dart';
import 'primitives.dart';

/// Grid units. x runs 0 to 6, y runs 0 to 8 with the cap top at 0 and the
/// baseline at 8.
const double _gw = 6;
const double _gh = 8;

/// A stroke in a glyph, in grid units, lifted into pixels by [BmpLettering].
sealed class _Stroke {
  void addTo(Path path, Offset origin, double scale);

  static _Stroke poly(List<Offset> pts) => _Poly(pts);
  static _Stroke arc(double l, double t, double r, double b, double start, double sweep) =>
      _ArcStroke(Rect.fromLTRB(l, t, r, b), start, sweep);
}

final class _Poly implements _Stroke {
  const _Poly(this.pts);
  final List<Offset> pts;

  Offset _lift(Offset o, Offset origin, double s) => Offset(origin.dx + o.dx * s, origin.dy + o.dy * s);

  @override
  void addTo(Path path, Offset origin, double scale) {
    if (pts.isEmpty) {
      return;
    }
    final first = _lift(pts.first, origin, scale);
    path.moveTo(first.dx, first.dy);
    for (var i = 1; i < pts.length - 1; i++) {
      final corner = _lift(pts[i], origin, scale);
      final next = _lift(pts[i + 1], origin, scale);
      final mid = Offset.lerp(corner, next, 0.34)!;
      path.quadraticBezierTo(corner.dx, corner.dy, mid.dx, mid.dy);
    }
    if (pts.length > 1) {
      final last = _lift(pts.last, origin, scale);
      path.lineTo(last.dx, last.dy);
    }
  }
}

final class _ArcStroke implements _Stroke {
  const _ArcStroke(this.rect, this.start, this.sweep);
  final Rect rect;
  final double start;
  final double sweep;

  @override
  void addTo(Path path, Offset origin, double scale) {
    final lifted = Rect.fromLTRB(
      origin.dx + rect.left * scale,
      origin.dy + rect.top * scale,
      origin.dx + rect.right * scale,
      origin.dy + rect.bottom * scale,
    );
    path.addArc(lifted, start, sweep);
  }
}

Offset _p(double x, double y) => Offset(x, y);

/// The alphabet. Only the letters the six words need, plus the rest of the
/// capitals so a new word is a data edit rather than a redesign.
final Map<String, List<_Stroke>> _glyphs = {
  'A': [
    _Stroke.poly([_p(0, 8), _p(3, 0), _p(6, 8)]),
    _Stroke.poly([_p(1.2, 5.4), _p(4.8, 5.4)]),
  ],
  'B': [
    _Stroke.poly([_p(0, 8), _p(0, 0), _p(3.4, 0)]),
    _Stroke.arc(0, 0, 6.6, 4.4, -math.pi / 2, math.pi),
    _Stroke.poly([_p(0, 4.4), _p(3.4, 4.4)]),
    _Stroke.poly([_p(0, 4.4), _p(3.6, 4.4)]),
    _Stroke.arc(0, 4.4, 6.8, 8.4, -math.pi / 2, math.pi),
  ],
  'C': [_Stroke.arc(0, 0, 6, 8, math.pi / 5, math.pi * 1.6)],
  'D': [
    _Stroke.poly([_p(0, 8), _p(0, 0), _p(2.6, 0)]),
    _Stroke.arc(-0.6, 0, 7, 8, -math.pi / 2, math.pi),
    _Stroke.poly([_p(2.6, 8), _p(0, 8)]),
  ],
  'E': [
    _Stroke.poly([_p(6, 0), _p(0, 0), _p(0, 8), _p(6, 8)]),
    _Stroke.poly([_p(0, 4), _p(4.4, 4)]),
  ],
  'F': [
    _Stroke.poly([_p(6, 0), _p(0, 0), _p(0, 8)]),
    _Stroke.poly([_p(0, 4), _p(4.4, 4)]),
  ],
  'G': [
    _Stroke.arc(0, 0, 6, 8, math.pi / 4, math.pi * 1.5),
    _Stroke.poly([_p(6, 4.2), _p(3.4, 4.2), _p(3.4, 6.4)]),
  ],
  'H': [
    _Stroke.poly([_p(0, 0), _p(0, 8)]),
    _Stroke.poly([_p(6, 0), _p(6, 8)]),
    _Stroke.poly([_p(0, 4), _p(6, 4)]),
  ],
  'I': [
    _Stroke.poly([_p(3, 0), _p(3, 8)]),
    _Stroke.poly([_p(1.4, 0), _p(4.6, 0)]),
    _Stroke.poly([_p(1.4, 8), _p(4.6, 8)]),
  ],
  'J': [
    _Stroke.poly([_p(5, 0), _p(5, 6)]),
    _Stroke.arc(1, 5, 6.4, 8.4, 0, math.pi * 0.9),
  ],
  'K': [
    _Stroke.poly([_p(0, 0), _p(0, 8)]),
    _Stroke.poly([_p(6, 0), _p(0.4, 4.3), _p(6, 8)]),
  ],
  'L': [_Stroke.poly([_p(0, 0), _p(0, 8), _p(5.6, 8)])],
  'M': [_Stroke.poly([_p(0, 8), _p(0, 0), _p(3.4, 4.4), _p(6.8, 0), _p(6.8, 8)])],
  'N': [_Stroke.poly([_p(0, 8), _p(0, 0), _p(6, 8), _p(6, 0)])],
  'O': [_Stroke.arc(0, 0, 6, 8, 0, math.pi * 2)],
  'P': [
    _Stroke.poly([_p(0, 8), _p(0, 0), _p(3.6, 0)]),
    _Stroke.arc(-0.4, 0, 7, 5, -math.pi / 2, math.pi),
    _Stroke.poly([_p(3.6, 4.8), _p(0, 4.8)]),
  ],
  'Q': [
    _Stroke.arc(0, 0, 6, 8, 0, math.pi * 2),
    _Stroke.poly([_p(3.6, 5.4), _p(6.6, 8.6)]),
  ],
  'R': [
    _Stroke.poly([_p(0, 8), _p(0, 0), _p(3.6, 0)]),
    _Stroke.arc(-0.4, 0, 7, 5, -math.pi / 2, math.pi),
    _Stroke.poly([_p(3.6, 4.8), _p(0, 4.8)]),
    _Stroke.poly([_p(2.8, 4.8), _p(6.4, 8)]),
  ],
  'S': [
    _Stroke.poly([
      _p(5.8, 1.1),
      _p(3.6, 0),
      _p(1.4, 0.7),
      _p(1.5, 3.1),
      _p(4.6, 4.5),
      _p(5.2, 6.6),
      _p(3.2, 8),
      _p(0.8, 7.1),
    ]),
  ],
  'T': [
    _Stroke.poly([_p(0, 0), _p(6, 0)]),
    _Stroke.poly([_p(3, 0), _p(3, 8)]),
  ],
  'U': [
    _Stroke.poly([_p(0, 0), _p(0, 5.2)]),
    _Stroke.arc(0, 4.8, 6, 9.4, math.pi / 8, math.pi * 0.75),
    _Stroke.poly([_p(6, 5.2), _p(6, 0)]),
  ],
  'V': [_Stroke.poly([_p(0, 0), _p(3, 8), _p(6, 0)])],
  'W': [_Stroke.poly([_p(0, 0), _p(1.4, 8), _p(3.4, 3), _p(5.4, 8), _p(6.8, 0)])],
  'X': [
    _Stroke.poly([_p(0, 0), _p(6, 8)]),
    _Stroke.poly([_p(6, 0), _p(0, 8)]),
  ],
  'Y': [
    _Stroke.poly([_p(0, 0), _p(3, 4.2), _p(6, 0)]),
    _Stroke.poly([_p(3, 4.2), _p(3, 8)]),
  ],
  'Z': [_Stroke.poly([_p(0, 0), _p(6, 0), _p(0, 8), _p(6, 8)])],
  '!': [
    _Stroke.poly([_p(1.7, 0), _p(1.7, 5)]),
    _Stroke.poly([_p(1.7, 7.1), _p(1.7, 7.5)]),
  ],
  '?': [
    _Stroke.poly([_p(0.6, 1.6), _p(2.6, 0.4), _p(4.6, 1.5), _p(3.6, 3.2), _p(2.6, 4.2), _p(2.6, 5.2)]),
    _Stroke.poly([_p(2.6, 7.1), _p(2.6, 7.5)]),
  ],
  ' ': const [],
};

/// The six words BMP uses, and what each one means. An effect never carries
/// information on its own, so these are punctuation, not labels.
abstract final class BmpSfx {
  /// ドン. Something happened and cannot be taken back: Allow, Deny, Start, Stop.
  static const String don = 'DON';

  /// カチッ. A detent. A toggle reached a stop, a picker snapped to a row.
  static const String kach = 'KACH';

  /// ポン. A thing arrived: a device showed up, a pairing completed.
  static const String pon = 'PON';

  /// シュッ. A thing left: forgotten, dismissed, removed.
  static const String shu = 'SHU';

  /// ズザッ. Arrival with weight. A refusal, a lost output.
  static const String zuza = 'ZUZA';

  /// ゴゴゴゴ. Load. The link is carrying audio right now.
  static const String go = 'GO';
}

/// The advance between letter origins, in grid units: the glyph plus its gap.
const double _advance = 8;

/// Draws a word in the stroke alphabet, sized so the caps are [capHeight] tall.
class BmpLettering {
  const BmpLettering(this.word, {this.capHeight = 26, this.tracking = 0.12});

  final String word;
  final double capHeight;
  final double tracking;

  bool get isSpellable =>
      word.isNotEmpty && word.toUpperCase().split('').every((c) => _glyphs.containsKey(c));

  double get _scale => capHeight / _gh;

  /// The width the word occupies, so a caller can centre or inset it exactly.
  double get width {
    if (word.isEmpty) {
      return 0;
    }
    final s = _scale;
    return (_advance * (1 + tracking)) * (word.length - 1) * s + _gw * s;
  }

  double get height => capHeight;

  /// Three flat passes plus an offset drop shadow: shadow, ink, colour, highlight.
  /// [t] is progress 0..1; the word pops in past 1 and shrinks away.
  void paint(Canvas canvas, Offset center, double t, BmpPalette p, {Color? fill, bool inkShadow = true}) {
    if (!isSpellable) {
      return;
    }
    final entrance = t < 0.34 ? BmpEasing.back(t / 0.34) : 1.0;
    final exit = t < 0.58 ? 1.0 : (1 - (t - 0.58) / 0.42).clamp(0.0, 1.0);
    final k = ((0.4 + entrance * 0.6) * exit).clamp(0.0, 1.35);
    if (k <= 0.02) {
      return;
    }
    final cap = capHeight * k;
    final s = cap / _gh;
    final total = width * k;
    final left = center.dx - total / 2;
    final top = center.dy - cap / 2;
    final body = cap * 0.2;

    for (var i = 0; i < word.length; i++) {
      final strokes = _glyphs[word[i].toUpperCase()]!;
      if (strokes.isEmpty) {
        continue;
      }
      final origin = Offset(left + _advance * (1 + tracking) * s * i, top);
      final path = Path();
      for (final stroke in strokes) {
        stroke.addTo(path, origin, s);
      }
      if (inkShadow) {
        canvas.drawPath(path, _stroke(p.shadow, body * 2.5, exit));
      }
      canvas.drawPath(path, _stroke(p.line, body * 2.1, exit));
      canvas.drawPath(path, _stroke(fill ?? p.accent, body, exit));
      canvas.drawPath(
        path.shift(Offset(-cap * 0.05, -cap * 0.07)),
        _stroke(p.raised, body * 0.34, 0.9 * exit),
      );
    }
  }

  static Paint _stroke(Color color, double width, double alpha) => Paint()
    ..color = color.withValues(alpha: alpha.clamp(0.0, 1.0))
    ..style = PaintingStyle.stroke
    ..strokeWidth = width
    ..strokeCap = StrokeCap.round
    ..strokeJoin = StrokeJoin.round;
}

/// An effect paint that throws a word, clipped so a long word cannot bleed across
/// the screen from a small control.
BmpFxPaint sfxPaint(
  String word, {
  double capHeight = 26,
  Color? fill,
  bool inkShadow = true,
}) {
  final lettering = BmpLettering(word, capHeight: capHeight);
  return (canvas, box, t, p) {
    canvas.save();
    canvas.clipRect(box.inflate(capHeight * 0.8));
    lettering.paint(canvas, box.center, t, p, fill: fill, inkShadow: inkShadow);
    canvas.restore();
  };
}
