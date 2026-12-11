// The drawing primitive: one flat plate with an ink outline and a hard offset
// shadow. Every surface in the design is made of this, so it lives in exactly
// one place.
//
// Deliberate limits, restated from docs/DESIGN.md: no gradients, no blurs, no
// elevation. Depth is a solid shape behind a solid shape.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:flutter/material.dart';

import '../design/palette.dart';
import '../design/tokens.dart';

/// The cel plate: shadow, fill, outline. Drawn in that order, top-left origin.
///
/// [squash] is the press channel, 1 at rest; see `BmpSquash`. [light] adds the
/// flat raised-tone band along the top, which is the only shading a resting plate
/// is ever allowed and only on the big pairing and hero surfaces.
void paintCel(
  Canvas canvas,
  Rect rect, {
  required BmpPalette p,
  Color? fill,
  Color? outline,
  Color? shadow,
  double radius = BmpTokens.radius,
  double border = BmpTokens.border,
  Offset shadowOffset = BmpTokens.shadowOffset,
  double squash = 1,
  bool light = false,
}) {
  final path = celPath(rect, radius, squash);
  if (shadowOffset != Offset.zero) {
    canvas.drawPath(
      path.shift(shadowOffset),
      Paint()..color = shadow ?? p.shadow,
    );
  }
  canvas.drawPath(path, Paint()..color = fill ?? p.surface);
  if (light) {
    canvas.save();
    canvas.clipPath(path);
    canvas.drawRect(
      Rect.fromLTWH(rect.left, rect.top, rect.width, rect.height * 0.34),
      Paint()..color = p.raised,
    );
    canvas.restore();
  }
  canvas.drawPath(
    path,
    Paint()
      ..color = outline ?? p.line
      ..style = PaintingStyle.stroke
      ..strokeWidth = border
      ..strokeJoin = StrokeJoin.round,
  );
}

/// The plate outline, squeezed toward its bottom edge and widened so the area
/// stays roughly the same. That is what makes a press read as rubber rather than
/// as a shrinking box.
Path celPath(Rect rect, double radius, double squash) {
  if (squash == 1) {
    return Path()..addRRect(RRect.fromRectAndRadius(rect, Radius.circular(radius)));
  }
  final h = rect.height * squash;
  final grow = (rect.height - h) * 0.55;
  final box = Rect.fromLTWH(
    rect.left - grow / 2,
    rect.bottom - h,
    rect.width + grow,
    h,
  );
  final r = (radius * squash).clamp(2.0, box.shortestSide / 2);
  return Path()..addRRect(RRect.fromRectAndRadius(box, Radius.circular(r)));
}

/// A pill: a plate whose radius is half its height.
void paintPill(
  Canvas canvas,
  Rect rect, {
  required BmpPalette p,
  Color? fill,
  Color? outline,
  double border = BmpTokens.border,
  Offset shadowOffset = BmpTokens.shadowOffsetSm,
  Color? shadow,
}) {
  paintCel(
    canvas,
    rect,
    p: p,
    fill: fill,
    outline: outline,
    shadow: shadow,
    border: border,
    radius: rect.height / 2,
    shadowOffset: shadowOffset,
  );
}

/// The focus ring, drawn outside the plate so a shadow cannot eat it.
///
/// Two strokes rather than one thick one: a light halo that survives both
/// backgrounds, then the ink line that matches the rest of the design.
void paintFocus(Canvas canvas, Rect rect, {required BmpPalette p, double radius = BmpTokens.radius}) {
  final ring = Rect.fromLTWH(
    rect.left - BmpTokens.focusOffset,
    rect.top - BmpTokens.focusOffset,
    rect.width + BmpTokens.focusOffset * 2,
    rect.height + BmpTokens.focusOffset * 2,
  );
  final r = radius + BmpTokens.focusOffset;
  canvas.drawRRect(
    RRect.fromRectAndRadius(ring, Radius.circular(r)),
    Paint()
      ..color = p.bg
      ..style = PaintingStyle.stroke
      ..strokeWidth = BmpTokens.focusRing + 2,
  );
  canvas.drawRRect(
    RRect.fromRectAndRadius(ring, Radius.circular(r)),
    Paint()
      ..color = p.accent
      ..style = PaintingStyle.stroke
      ..strokeWidth = BmpTokens.focusRing,
  );
}

/// A dashed rule, used on the pairing card and the manual-address field so the
/// edge reads as "cut here" rather than a wall.
void paintDashes(
  Canvas canvas,
  RRect rect, {
  required BmpPalette p,
  double dash = 7,
  double gap = 5,
  double strokeWidth = BmpTokens.border,
}) {
  final path = Path()
    ..addRRect(rect)
    ..close();
  for (final metric in path.computeMetrics()) {
    var d = 0.0;
    while (d < metric.length) {
      canvas.drawPath(
        metric.extractPath(d, d + dash),
        Paint()
          ..color = p.line
          ..style = PaintingStyle.stroke
          ..strokeWidth = strokeWidth
          ..strokeCap = StrokeCap.round,
      );
      d += dash + gap;
    }
  }
}

/// Wraps a child in a plate without writing a CustomPainter for the common case.
class BmpPlate extends StatelessWidget {
  const BmpPlate({
    super.key,
    required this.child,
    this.fill,
    this.outline,
    this.shadowOffset = BmpTokens.shadowOffset,
    this.radius = BmpTokens.radius,
    this.border = BmpTokens.border,
    this.padding = const EdgeInsets.all(BmpTokens.gap),
    this.squash = 1,
    this.light = false,
    this.onPaint,
  });

  final Widget child;
  final Color? fill;
  final Color? outline;
  final Offset shadowOffset;
  final double radius;
  final double border;
  final EdgeInsetsGeometry padding;
  final double squash;
  final bool light;
  final void Function(Canvas canvas, Rect rect, BmpPalette p)? onPaint;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return CustomPaint(
      painter: _PlatePainter(
        p: p,
        fill: fill,
        outline: outline,
        shadowOffset: shadowOffset,
        radius: radius,
        border: border,
        squash: squash,
        light: light,
        onPaint: onPaint,
      ),
      child: Padding(padding: padding, child: child),
    );
  }
}

class _PlatePainter extends CustomPainter {
  const _PlatePainter({
    required this.p,
    required this.fill,
    required this.outline,
    required this.shadowOffset,
    required this.radius,
    required this.border,
    required this.squash,
    required this.light,
    required this.onPaint,
  });

  final BmpPalette p;
  final Color? fill;
  final Color? outline;
  final Offset shadowOffset;
  final double radius;
  final double border;
  final double squash;
  final bool light;
  final void Function(Canvas canvas, Rect rect, BmpPalette p)? onPaint;

  @override
  void paint(Canvas canvas, Size size) {
    // Leave room for the shadow so the plate does not clip against its box.
    final rect = Rect.fromLTWH(
      border / 2,
      border / 2,
      size.width - border - shadowOffset.dx,
      size.height - border - shadowOffset.dy,
    );
    paintCel(
      canvas,
      rect,
      p: p,
      fill: fill,
      outline: outline,
      radius: radius,
      border: border,
      shadowOffset: shadowOffset,
      squash: squash,
      light: light,
    );
    onPaint?.call(canvas, rect, p);
  }

  @override
  bool shouldRepaint(_PlatePainter old) =>
      old.p != p ||
      old.fill != fill ||
      old.outline != outline ||
      old.shadowOffset != shadowOffset ||
      old.radius != radius ||
      old.border != border ||
      old.squash != squash ||
      old.light != light ||
      old.onPaint != onPaint;
}
