// Drawn marks. A stock icon font is not ours to ship and it is not loaded in a
// golden test, so every glyph the design uses is drawn here with the same ink as
// every plate outline: round caps, round joins, one stroke weight.
//
// Shapes are authored on a 24 unit grid and scaled into the box, so a glyph keeps
// its proportions at 16 dp on a chip and 40 dp on a device tile.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../design/palette.dart';

/// The whole alphabet of marks in the design. Add to it rather than reaching for
/// an `Icons.*` constant, because an icon font renders as a box in a capture.
enum BmpGlyph {
  phone,
  laptop,
  desktop,
  headphones,
  speaker,
  mic,
  sound,
  mute,
  link,
  wifi,
  search,
  refresh,
  close,
  check,
  back,
  forward,
  play,
  stop,
  pause,
  settings,
  lock,
  copy,
  trash,
  warning,
  plus,
  minus,
  key,
  clock,
}

/// Draws [glyph] inside [box] in [color]. [weight] is in device pixels at the
/// 24 dp reference size, so it thickens with the mark the way a pen stroke does.
void paintGlyph(
  Canvas canvas,
  Rect box, {
  required BmpGlyph glyph,
  required Color color,
  double weight = 2,
}) {
  final k = box.shortestSide / 24;
  if (k <= 0) {
    return;
  }
  canvas.save();
  canvas.translate(box.center.dx, box.center.dy);
  canvas.scale(k);
  canvas.translate(-12, -12);
  final ink = Paint()
    ..color = color
    ..style = PaintingStyle.stroke
    ..strokeWidth = weight
    ..strokeCap = StrokeCap.round
    ..strokeJoin = StrokeJoin.round;
  final solid = Paint()..color = color;

  void line(double x1, double y1, double x2, double y2) =>
      canvas.drawLine(Offset(x1, y1), Offset(x2, y2), ink);

  void round(double x, double y, double w, double h, double r) => canvas.drawRRect(
        RRect.fromRectAndRadius(Rect.fromLTWH(x, y, w, h), Radius.circular(r)),
        ink,
      );

  void arc(double cx, double cy, double r, double from, double sweep) => canvas.drawArc(
        Rect.fromLTWH(cx - r, cy - r, r * 2, r * 2),
        from,
        sweep,
        false,
        ink,
      );

  void dot(double cx, double cy, double r) => canvas.drawCircle(Offset(cx, cy), r, solid);

  switch (glyph) {
    case BmpGlyph.phone:
      round(6.5, 2, 11, 20, 2.5);
      line(9.5, 18.5, 14.5, 18.5);
    case BmpGlyph.laptop:
      round(5, 4, 14, 10, 1.5);
      canvas.drawPath(
        Path()
          ..moveTo(2.5, 19.5)
          ..lineTo(21.5, 19.5)
          ..lineTo(19.5, 15.5)
          ..lineTo(4.5, 15.5)
          ..close(),
        ink,
      );
    case BmpGlyph.desktop:
      round(3, 4, 18, 12, 1.5);
      line(12, 16, 12, 19.5);
      line(7.5, 20.5, 16.5, 20.5);
    case BmpGlyph.headphones:
      arc(12, 14, 8, math.pi, math.pi);
      round(2.5, 13, 4.5, 7.5, 2);
      round(17, 13, 4.5, 7.5, 2);
    case BmpGlyph.speaker:
      round(4, 3, 16, 18, 2);
      canvas.drawCircle(const Offset(12, 15), 4, ink);
      canvas.drawCircle(const Offset(12, 7), 1.6, ink);
    case BmpGlyph.mic:
      round(9, 2.5, 6, 11, 3);
      arc(12, 12.5, 7, 0, math.pi);
      line(12, 19.5, 12, 21.5);
      line(8, 21.5, 16, 21.5);
    case BmpGlyph.sound:
      canvas.drawPath(
        Path()
          ..moveTo(3, 9)
          ..lineTo(7.5, 9)
          ..lineTo(12, 4.5)
          ..lineTo(12, 19.5)
          ..lineTo(7.5, 15)
          ..lineTo(3, 15)
          ..close(),
        ink,
      );
      arc(14, 12, 4.5, -math.pi / 3, math.pi * 2 / 3);
      arc(14, 12, 8, -math.pi / 3, math.pi * 2 / 3);
    case BmpGlyph.mute:
      canvas.drawPath(
        Path()
          ..moveTo(3, 9)
          ..lineTo(7.5, 9)
          ..lineTo(12, 4.5)
          ..lineTo(12, 19.5)
          ..lineTo(7.5, 15)
          ..lineTo(3, 15)
          ..close(),
        ink,
      );
      line(15.5, 9.5, 21, 15);
      line(21, 9.5, 15.5, 15);
    case BmpGlyph.link:
      canvas.save();
      canvas.translate(12, 12);
      canvas.rotate(math.pi / 4);
      canvas.translate(-12, -12);
      round(2.5, 8.5, 9.5, 7, 3.5);
      round(12, 8.5, 9.5, 7, 3.5);
      canvas.restore();
    case BmpGlyph.wifi:
      arc(12, 18.5, 3, math.pi, math.pi);
      arc(12, 18.5, 7, math.pi, math.pi);
      arc(12, 18.5, 11, math.pi, math.pi);
      dot(12, 18.5, 1.4);
    case BmpGlyph.search:
      canvas.drawCircle(const Offset(10.5, 10.5), 6, ink);
      line(15, 15, 20, 20);
    case BmpGlyph.refresh:
      arc(12, 12, 8, -math.pi * 0.35, math.pi * 1.55);
      canvas.drawPath(
        Path()
          ..moveTo(19.5, 2)
          ..lineTo(20.5, 7.5)
          ..lineTo(15, 6),
        ink,
      );
    case BmpGlyph.close:
      line(5.5, 5.5, 18.5, 18.5);
      line(18.5, 5.5, 5.5, 18.5);
    case BmpGlyph.check:
      canvas.drawPath(
        Path()
          ..moveTo(4.5, 12.5)
          ..lineTo(9.5, 18)
          ..lineTo(19.5, 6),
        ink,
      );
    case BmpGlyph.back:
      canvas.drawPath(Path()..moveTo(15, 4)..lineTo(7, 12)..lineTo(15, 20), ink);
    case BmpGlyph.forward:
      canvas.drawPath(Path()..moveTo(9, 4)..lineTo(17, 12)..lineTo(9, 20), ink);
    case BmpGlyph.play:
      canvas.drawPath(
        Path()
          ..moveTo(7.5, 4.5)
          ..lineTo(19.5, 12)
          ..lineTo(7.5, 19.5)
          ..close(),
        ink,
      );
    case BmpGlyph.stop:
      round(5, 5, 14, 14, 2);
    case BmpGlyph.pause:
      round(6, 4, 4, 16, 1.5);
      round(14, 4, 4, 16, 1.5);
    case BmpGlyph.settings:
      canvas.drawCircle(const Offset(12, 12), 4.5, ink);
      for (var i = 0; i < 8; i++) {
        final a = i * math.pi / 4;
        line(
          12 + math.cos(a) * 6.5,
          12 + math.sin(a) * 6.5,
          12 + math.cos(a) * 9.5,
          12 + math.sin(a) * 9.5,
        );
      }
    case BmpGlyph.lock:
      round(5, 10, 14, 10.5, 2);
      arc(12, 10, 4, math.pi, math.pi);
      line(12, 14, 12, 17);
    case BmpGlyph.copy:
      round(4, 4, 11, 11, 2);
      round(9, 9, 11, 11, 2);
    case BmpGlyph.trash:
      line(4, 7, 20, 7);
      canvas.drawPath(
        Path()
          ..moveTo(10, 7)
          ..lineTo(10, 4)
          ..lineTo(14, 4)
          ..lineTo(14, 7),
        ink,
      );
      canvas.drawPath(
        Path()
          ..moveTo(6, 7)
          ..lineTo(7.2, 21)
          ..lineTo(16.8, 21)
          ..lineTo(18, 7),
        ink,
      );
      line(10, 11, 10, 18);
      line(14, 11, 14, 18);
    case BmpGlyph.warning:
      canvas.drawPath(
        Path()
          ..moveTo(12, 3)
          ..lineTo(21.5, 20)
          ..lineTo(2.5, 20)
          ..close(),
        ink,
      );
      line(12, 9.5, 12, 14.5);
      dot(12, 17.5, 1.1);
    case BmpGlyph.plus:
      line(12, 5, 12, 19);
      line(5, 12, 19, 12);
    case BmpGlyph.minus:
      line(5, 12, 19, 12);
    case BmpGlyph.key:
      canvas.drawCircle(const Offset(8, 16), 4.5, ink);
      line(11.2, 12.8, 20, 4);
      line(15.5, 8.5, 18, 11);
      line(17.8, 6.2, 20.3, 8.7);
    case BmpGlyph.clock:
      canvas.drawCircle(const Offset(12, 12), 9, ink);
      line(12, 12, 12, 7);
      line(12, 12, 16, 12);
  }
  canvas.restore();
}

/// [BmpGlyph] as a widget, so a screen can drop it where it would have used an
/// `Icon`. Give it a [color] only when the mark carries a status.
class BmpGlyphIcon extends StatelessWidget {
  const BmpGlyphIcon({
    super.key,
    required this.glyph,
    this.size = 20,
    this.color,
    this.weight = 2,
  });

  final BmpGlyph glyph;
  final double size;
  final Color? color;
  final double weight;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return CustomPaint(
      size: Size.square(size),
      painter: BmpGlyphPainter(glyph: glyph, color: color ?? p.line, weight: weight),
    );
  }
}

class BmpGlyphPainter extends CustomPainter {
  const BmpGlyphPainter({required this.glyph, required this.color, this.weight = 2});

  final BmpGlyph glyph;
  final Color color;
  final double weight;

  @override
  void paint(Canvas canvas, Size size) {
    paintGlyph(
      canvas,
      Offset.zero & size,
      glyph: glyph,
      color: color,
      weight: weight,
    );
  }

  @override
  bool shouldRepaint(BmpGlyphPainter old) =>
      old.glyph != glyph || old.color != color || old.weight != weight;
}
