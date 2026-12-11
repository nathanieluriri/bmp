// Reading things: how good the link is, how loud the audio is, where a wizard is,
// what a pairing code says. Every one of them carries a word and a shape as well
// as a colour, because colour alone is not allowed to be the only signal.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';

import '../design/palette.dart';
import '../design/tokens.dart';
import '../design/typography.dart';
import '../effects/primitives.dart';
import '../motion/spring.dart';
import '../motion/squash.dart';
import '../paint/cel.dart';

/// The four links a phone or a hub can report. `offline` is deliberately not the
/// same as `weak`: one means "nothing is coming", the other means "poorly".
enum BmpHealth { great, good, weak, offline }

extension BmpHealthLabel on BmpHealth {
  /// The word under the glyph. Always shown; the glyph is never the only signal.
  String get word => switch (this) {
        BmpHealth.great => 'Strong',
        BmpHealth.good => 'Fair',
        BmpHealth.weak => 'Weak',
        BmpHealth.offline => 'No link',
      };

  String get uppercase => word.toUpperCase();

  BmpTone get tone => switch (this) {
        BmpHealth.great => BmpTone.great,
        BmpHealth.good => BmpTone.good,
        BmpHealth.weak => BmpTone.weak,
        BmpHealth.offline => BmpTone.danger,
      };

  /// How many of the three bars are lit. A shape, so a colour-blind reader gets
  /// the same sentence.
  int get bars => switch (this) {
        BmpHealth.great => 3,
        BmpHealth.good => 2,
        BmpHealth.weak => 1,
        BmpHealth.offline => 0,
      };

  Color colorOf(BmpPalette p) => p.toneOf(tone);
}

/// Three rising bars, or a slashed circle for no link. Drawn, not an icon font,
/// so it takes the same ink width and the same colours as everything else.
class BmpHealthGlyph extends StatelessWidget {
  const BmpHealthGlyph({super.key, required this.health, this.size = 22, this.showWord = false});

  final BmpHealth health;
  final double size;
  final bool showWord;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final glyph = CustomPaint(
      size: Size(size, size * 0.78),
      painter: _HealthPainter(health: health, p: p),
    );
    if (!showWord) {
      return Semantics(
        label: health.word,
        child: SizedBox(height: size, child: Center(child: glyph)),
      );
    }
    return Semantics(
      label: health.word,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          glyph,
          const SizedBox(width: BmpTokens.gapSm),
          Flexible(
            child: Text(
              health.uppercase,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: BmpType.label(p).copyWith(color: health.colorOf(p), fontSize: 11),
            ),
          ),
        ],
      ),
    );
  }
}

class _HealthPainter extends CustomPainter {
  const _HealthPainter({required this.health, required this.p});

  final BmpHealth health;
  final BmpPalette p;

  @override
  void paint(Canvas canvas, Size size) {
    final ink = Paint()
      ..color = p.line
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.8;
    if (health == BmpHealth.offline) {
      final r = size.height / 2;
      final c = Offset(size.width / 2, size.height / 2);
      canvas.drawCircle(c, r * 0.9, Paint()..color = p.danger.withValues(alpha: 0.22));
      ink.color = p.danger;
      canvas.drawCircle(c, r * 0.9, ink);
      final slash = Paint()
        ..color = p.danger
        ..strokeWidth = 2.4
        ..strokeCap = StrokeCap.round;
      canvas.drawLine(c + Offset(-r * 0.62, r * 0.62), c + Offset(r * 0.62, -r * 0.62), slash);
      return;
    }
    final lit = health.bars;
    final w = size.width / 3.6;
    final gap = (size.width - w * 3) / 2;
    for (var i = 0; i < 3; i++) {
      final h = size.height * (0.42 + i * 0.29);
      final rect = Rect.fromLTWH(i * (w + gap), size.height - h, w, h);
      final on = i < lit;
      canvas.drawRRect(
        RRect.fromRectAndRadius(rect, const Radius.circular(2)),
        Paint()..color = on ? health.colorOf(p) : p.raised,
      );
      ink.color = on ? p.line : p.line.withValues(alpha: 0.45);
      canvas.drawRRect(
        RRect.fromRectAndRadius(rect, const Radius.circular(2)),
        ink,
      );
    }
  }

  @override
  bool shouldRepaint(_HealthPainter old) => old.health != health || old.p != p;
}

/// A status word in a pill: STREAMING, WAITING, REFUSED. The tone decides the
/// ink, and a small shape inside decides it again without colour.
class BmpStatusPill extends StatelessWidget {
  const BmpStatusPill({
    super.key,
    required this.label,
    this.tone = BmpTone.neutral,
    this.shape = BmpPillShape.dot,
    this.onTap,
  });

  final String label;
  final BmpTone tone;
  final BmpPillShape shape;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final color = p.toneOf(tone);
    Widget pill(BmpPress press) => BmpPlate(
          fill: press.toneFor(p, p.surface, depth: 0.35),
          outline: color,
          radius: 999,
          shadowOffset: press.shadowAt(BmpTokens.shadowOffsetSm),
          squash: press.squash,
          padding: const EdgeInsets.symmetric(horizontal: BmpTokens.gap, vertical: 6),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.center,
            children: [
              CustomPaint(
                size: const Size(11, 11),
                painter: _PillShapePainter(shape: shape, color: color, p: p),
              ),
              const SizedBox(width: 7),
              Flexible(
                child: Text(
                  label.toUpperCase(),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  // A line box taller than the mark next to it puts the extra
                  // leading under the baseline, which reads as the word sitting
                  // high in the plate.
                  style: BmpType.label(p).copyWith(
                    color: color,
                    fontSize: 11,
                    letterSpacing: 1.2,
                    height: 1.0,
                    leadingDistribution: TextLeadingDistribution.even,
                  ),
                ),
              ),
            ],
          ),
        );
    return Semantics(
      label: '$label, status',
      child: onTap == null
          ? pill(BmpPress.rest())
          : BmpPressable(
              onTap: onTap,
              semanticLabel: label,
              low: 0.94,
              builder: (context, press) => pill(press),
            ),
    );
  }
}

enum BmpPillShape { dot, ring, wedge, cross, dash }

class _PillShapePainter extends CustomPainter {
  const _PillShapePainter({required this.shape, required this.color, required this.p});

  final BmpPillShape shape;
  final Color color;
  final BmpPalette p;

  @override
  void paint(Canvas canvas, Size size) {
    final box = Offset.zero & size;
    final c = box.center;
    final fill = Paint()..color = color;
    final stroke = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2;
    switch (shape) {
      case BmpPillShape.dot:
        canvas.drawCircle(c, size.width * 0.34, fill);
      case BmpPillShape.ring:
        canvas.drawCircle(c, size.width * 0.34, stroke);
      case BmpPillShape.wedge:
        final path = Path()
          ..moveTo(c.dx - size.width * 0.4, c.dy + size.height * 0.3)
          ..lineTo(c.dx, c.dy - size.height * 0.36)
          ..lineTo(c.dx + size.width * 0.4, c.dy + size.height * 0.3)
          ..close();
        canvas.drawPath(path, fill);
        canvas.drawPath(path, stroke..style = PaintingStyle.stroke..strokeWidth = 1.6);
      case BmpPillShape.cross:
        canvas.drawLine(Offset(box.left + 2, box.top + 2), Offset(box.right - 2, box.bottom - 2), stroke);
        canvas.drawLine(Offset(box.right - 2, box.top + 2), Offset(box.left + 2, box.bottom - 2), stroke);
      case BmpPillShape.dash:
        canvas.drawLine(
          Offset(box.left + 1.5, c.dy),
          Offset(box.right - 1.5, c.dy),
          stroke..strokeCap = StrokeCap.round,
        );
    }
  }

  @override
  bool shouldRepaint(_PillShapePainter old) =>
      old.shape != shape || old.color != color || old.p != p;
}

/// Waiting work that has no number attached to it. Three wedges chase each other
/// around a ring; with reduced motion it is a static three-quarter donut.
class BmpSpinner extends StatefulWidget {
  const BmpSpinner({super.key, this.size = 22, this.color});

  final double size;
  final Color? color;

  @override
  State<BmpSpinner> createState() => _BmpSpinnerState();
}

class _BmpSpinnerState extends State<BmpSpinner> with SingleTickerProviderStateMixin {
  AnimationController? _turn;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final spin = BmpMotion.enabled(context);
    if (spin && _turn == null) {
      _turn = AnimationController(vsync: this, duration: const Duration(milliseconds: 1100))
        ..repeat();
    } else if (!spin && _turn != null) {
      _turn!.dispose();
      _turn = null;
    }
  }

  @override
  void dispose() {
    _turn?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return AnimatedBuilder(
      animation: _turn ?? const AlwaysStoppedAnimation(0),
      builder: (context, _) => CustomPaint(
        size: Size(widget.size, widget.size),
        painter: _SpinnerPainter(t: _turn?.value ?? 0.12, color: widget.color, p: p),
      ),
    );
  }
}

class _SpinnerPainter extends CustomPainter {
  const _SpinnerPainter({required this.t, required this.color, required this.p});

  final double t;
  final Color? color;
  final BmpPalette p;

  @override
  void paint(Canvas canvas, Size size) {
    final box = Offset.zero & size;
    final ink = color ?? p.accent;
    canvas.drawCircle(
      box.center,
      size.shortestSide / 2 - 2,
      Paint()
        ..color = ink.withValues(alpha: 0.25)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 3,
    );
    for (var i = 0; i < 3; i++) {
      final a = (t + i / 3) * 2 * math.pi;
      final r = size.shortestSide / 2 - 2;
      final c = box.center + Offset(math.cos(a), math.sin(a)) * r;
      canvas.drawCircle(c, 2.6, Paint()..color = ink);
    }
  }

  @override
  bool shouldRepaint(_SpinnerPainter old) => old.t != t || old.color != color || old.p != p;
}

/// An audio level. Segmented blocks rather than a smooth bar, so a quiet signal
/// still reads as a count of lit blocks.
class BmpAudioLevel extends StatefulWidget {
  const BmpAudioLevel({
    super.key,
    required this.level,
    this.label,
    this.muted = false,
    this.height = 14,
    this.blocks = 14,
    this.peak,
  });

  /// 0 to 1.
  final double level;
  final String? label;
  final bool muted;
  final double height;
  final int blocks;

  /// 0 to 1, drawn as a hard mark on the track.
  final double? peak;

  @override
  State<BmpAudioLevel> createState() => _BmpAudioLevelState();
}

class _BmpAudioLevelState extends State<BmpAudioLevel> with SingleTickerProviderStateMixin {
  late final BmpSpring _spring = BmpSpring(widget.level.clamp(0.0, 1.0), k: 260, d: 10);
  Ticker? _ticker;
  double _shown = 0;

  @override
  void initState() {
    super.initState();
    _spring.to = widget.muted ? 0 : widget.level.clamp(0.0, 1.0);
    _shown = widget.level.clamp(0.0, 1.0);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!BmpMotion.enabled(context)) {
      _spring.land();
      _shown = _spring.x;
      _ticker?.stop();
      return;
    }
    _ticker ??= createTicker(_tick);
    if (_spring.x != _spring.to) {
      _ticker!.start();
    }
  }

  @override
  void didUpdateWidget(BmpAudioLevel old) {
    super.didUpdateWidget(old);
    _spring.to = widget.muted ? 0 : widget.level.clamp(0.0, 1.0);
    if (!BmpMotion.enabled(context)) {
      _spring.land();
      _shown = _spring.x;
      return;
    }
    if (!_ticker!.isActive) {
      _ticker!.start();
    }
  }

  void _tick(Duration elapsed) {
    final dt = _last == null ? 0.0 : (elapsed - _last!).inMicroseconds / 1e6;
    _last = elapsed;
    _spring.step(dt > 0.1 ? 0.1 : dt);
    if (_spring.settled) {
      _spring.land();
      _shown = _spring.x;
      _ticker?.stop();
      setState(() {});
      return;
    }
    setState(() => _shown = _spring.x);
  }

  Duration? _last;

  @override
  void dispose() {
    _ticker?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final tone = widget.muted ? p.muted : (widget.level > 0.85 ? p.weak : p.accent);
    return Semantics(
      label: widget.label == null
          ? 'Level ${(widget.muted ? 0 : widget.level * 100).round()} percent'
          : null,
      child: Row(
        children: [
          if (widget.label != null)
            Text(widget.label!, style: BmpType.meta(p), textAlign: TextAlign.end),
          if (widget.label != null) const SizedBox(width: BmpTokens.gapSm),
          Expanded(
            child: CustomPaint(
              size: Size.fromHeight(widget.height),
              painter: _LevelPainter(
                level: widget.muted ? 0 : _shown,
                peak: widget.muted ? null : widget.peak,
                blocks: widget.blocks,
                tone: tone,
                p: p,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _LevelPainter extends CustomPainter {
  const _LevelPainter({
    required this.level,
    required this.peak,
    required this.blocks,
    required this.tone,
    required this.p,
  });

  final double level;

  /// 0 to 1, or null for no mark. Drawn as a hard tick above the blocks.
  final double? peak;
  final int blocks;
  final Color tone;
  final BmpPalette p;

  @override
  void paint(Canvas canvas, Size size) {
    final gap = 3.0;
    final w = (size.width - gap * (blocks - 1)) / blocks;
    final lit = (level * blocks).round();
    for (var i = 0; i < blocks; i++) {
      final x = i * (w + gap);
      final rect = Rect.fromLTWH(x, 0, w, size.height);
      final on = i < lit;
      canvas.drawRRect(
        RRect.fromRectAndRadius(rect, const Radius.circular(3)),
        Paint()..color = on ? tone : p.raised,
      );
      canvas.drawRRect(
        RRect.fromRectAndRadius(rect, const Radius.circular(3)),
        Paint()
          ..color = p.line.withValues(alpha: on ? 1 : 0.5)
          ..style = PaintingStyle.stroke
          ..strokeWidth = on ? 1.8 : 1.4,
      );
    }
    final peak = this.peak;
    if (peak != null && peak > 0.02) {
      final x = (peak * blocks).round() * (w + gap);
      canvas.drawRect(
        Rect.fromLTWH(x.clamp(0.0, size.width - 3), -2, 3, size.height + 4),
        Paint()..color = p.danger,
      );
    }
  }

  @override
  bool shouldRepaint(_LevelPainter old) =>
      old.level != level || old.peak != peak || old.blocks != blocks || old.tone != tone || old.p != p;
}

/// The phone-to-PC link, drawn. A phone plate, a computer plate, and ink between
/// them that only travels when something is actually streaming.
class BmpLinkMeter extends StatefulWidget {
  const BmpLinkMeter({
    super.key,
    required this.state,
    this.health,
    this.level = 0,
    this.vertical = false,
    this.height = 96,
  });

  /// The screen's own state name; it decides what the link looks like.
  final String state;
  final BmpHealth? health;

  /// 0 to 1. Packets riding the line bounce by this much.
  final double level;
  final bool vertical;
  final double height;

  @override
  State<BmpLinkMeter> createState() => _BmpLinkMeterState();
}

class _BmpLinkMeterState extends State<BmpLinkMeter> with SingleTickerProviderStateMixin {
  AnimationController? _flow;

  bool get _moving =>
      widget.state == 'streaming' || widget.state == 'connecting' || widget.state == 'reconnecting';

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  void _sync() {
    final run = _moving && BmpMotion.enabled(context);
    if (run && _flow == null) {
      _flow = AnimationController(
        vsync: this,
        duration: Duration(milliseconds: widget.state == 'streaming' ? 900 : 1500),
      )..repeat();
    } else if (!run && _flow != null) {
      _flow!.dispose();
      _flow = null;
    } else if (_flow != null && _flow!.duration != null) {
      _flow!.duration = Duration(milliseconds: widget.state == 'streaming' ? 900 : 1500);
    }
  }

  @override
  void didUpdateWidget(BmpLinkMeter old) {
    super.didUpdateWidget(old);
    if (old.state != widget.state) {
      _sync();
    }
  }

  @override
  void dispose() {
    _flow?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final health = widget.health ??
        switch (widget.state) {
          'streaming' => widget.level > 0.02 ? BmpHealth.great : BmpHealth.good,
          'connected' => BmpHealth.good,
          'reconnecting' => BmpHealth.weak,
          'refused' || 'ended' => BmpHealth.offline,
          _ => null,
        };
    return SizedBox(
      height: widget.vertical ? null : widget.height,
      child: AnimatedBuilder(
        animation: _flow ?? const AlwaysStoppedAnimation(0),
        builder: (context, _) => CustomPaint(
          painter: _LinkPainter(
            t: _flow?.value ?? 0,
            state: widget.state,
            health: health,
            level: widget.level,
            p: p,
          ),
          size: Size.infinite,
        ),
      ),
    );
  }
}

class _LinkPainter extends CustomPainter {
  const _LinkPainter({
    required this.t,
    required this.state,
    required this.health,
    required this.level,
    required this.p,
  });

  final double t;
  final String state;
  final BmpHealth? health;
  final double level;
  final BmpPalette p;

  @override
  void paint(Canvas canvas, Size size) {
    final mid = size.height / 2;
    final phone = Rect.fromLTWH(0, mid - 24, 34, 48);
    final pc = Rect.fromLTWH(size.width - 58, mid - 20, 58, 40);
    final live = state == 'streaming';
    final dead = state == 'refused' || state == 'ended';

    paintCel(canvas, phone, p: p, radius: 8, border: 2.2, shadowOffset: const Offset(3, 3));
    canvas.drawRRect(
      RRect.fromRectAndRadius(phone.deflate(6), const Radius.circular(4)),
      Paint()..color = live ? p.raised : p.bg,
    );
    paintCel(canvas, pc, p: p, radius: 8, border: 2.2, shadowOffset: const Offset(3, 3));
    canvas.drawRect(
      Rect.fromLTWH(pc.left + 10, pc.top + 8, pc.width - 20, pc.height - 20),
      Paint()..color = live ? p.accent : p.bg,
    );

    final from = Offset(phone.right + 6, mid);
    final to = Offset(pc.left - 6, mid);
    final ink = health == null ? p.line : health!.colorOf(p);
    if (dead) {
      // A broken link is two short stubs and a cross, not a line: the gap says it.
      final broken = Paint()
        ..color = p.danger
        ..strokeWidth = 3
        ..strokeCap = StrokeCap.round;
      canvas.drawLine(from, Offset(from.dx + (to.dx - from.dx) * 0.3, from.dy), broken);
      canvas.drawLine(Offset(to.dx - (to.dx - from.dx) * 0.3, to.dy), to, broken);
      final x = (from.dx + to.dx) / 2;
      canvas.drawLine(Offset(x - 7, mid - 7), Offset(x + 7, mid + 7), broken);
      canvas.drawLine(Offset(x + 7, mid - 7), Offset(x - 7, mid + 7), broken);
      return;
    }
    final line = Path()
      ..moveTo(from.dx, from.dy)
      ..lineTo(to.dx, to.dy);
    if (!live) {
      canvas.drawPath(
        line,
        Paint()
          ..color = ink
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2.6,
      );
      return;
    }
    canvas.drawPath(
      line,
      Paint()
        ..color = ink.withValues(alpha: 0.4)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2.6,
    );
    // Packets: three wedges riding the line, spaced by the ticker.
    final span = to.dx - from.dx;
    for (var i = 0; i < 3; i++) {
      final u = (t + i / 3) % 1;
      final x = from.dx + u * span;
      final bounce = level * 6 * math.sin(u * math.pi * 3);
      final c = Offset(x, mid - bounce);
      final wedge = Path()
        ..moveTo(c.dx - 7, c.dy - 5)
        ..lineTo(c.dx + 3, c.dy)
        ..lineTo(c.dx - 7, c.dy + 5)
        ..close();
      canvas.drawPath(wedge, Paint()..color = ink);
      canvas.drawPath(
        wedge,
        Paint()
          ..color = p.line
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.8,
      );
    }
  }

  @override
  bool shouldRepaint(_LinkPainter old) =>
      old.t != t || old.state != state || old.health != health || old.level != level || old.p != p;
}

/// A pairing code, one digit per plate. The only thing on screen that uses
/// [BmpType.display], and the reason the type scale has it.
class BmpPairingCode extends StatelessWidget {
  const BmpPairingCode({
    super.key,
    required this.code,
    this.tone = BmpTone.neutral,
    this.digit = 44,
    this.note,
  });

  final String code;
  final BmpTone tone;

  /// The side of one digit plate. 44 plus its shadow keeps the row honest at
  /// 48 dp, and the pairing card is the one place a big target is worth it.
  final double digit;
  final String? note;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final digits = code.split('');
    final color = p.toneOf(tone);
    final split = digits.length == 6 ? BmpTokens.gap : 0.0;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Semantics(
          label: 'Pairing code ${digits.join(' ')}',
          excludeSemantics: true,
          // Six plates have to fit the smallest phone, so a plate shrinks before
          // the row clips. It never goes below a target a thumb can still hit.
          child: LayoutBuilder(
            builder: (context, bounds) {
              final room = bounds.maxWidth;
              final double side = room.isInfinite || digits.isEmpty
                  ? digit
                  : ((room - split) / digits.length).clamp(28.0, digit);
              return Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  for (var i = 0; i < digits.length; i++) ...[
                    if (i == 3 && digits.length == 6) SizedBox(width: split),
                    CustomPaint(
                      size: Size(side, side),
                      painter: _DigitPainter(digit: digits[i], color: color, p: p, side: side),
                    ),
                  ],
                ],
              );
            },
          ),
        ),
        if (note != null) ...[
          const SizedBox(height: BmpTokens.gapSm),
          Text(note!, style: BmpType.meta(p), textAlign: TextAlign.center),
        ],
      ],
    );
  }
}

class _DigitPainter extends CustomPainter {
  const _DigitPainter({
    required this.digit,
    required this.color,
    required this.p,
    required this.side,
  });

  final String digit;
  final Color color;
  final BmpPalette p;

  /// The edge of one digit plate, so the glyph can be sized off the design value
  /// rather than off the box the painter happens to be given.
  final double side;

  @override
  void paint(Canvas canvas, Size size) {
    final box = Rect.fromLTWH(2, 2, size.width - 5, size.height - 5);
    paintCel(
      canvas,
      box,
      p: p,
      fill: p.raised,
      radius: BmpTokens.radiusSm,
      shadowOffset: const Offset(3, 3),
    );
    final tp = TextPainter(
      text: TextSpan(text: digit, style: BmpType.display(p).copyWith(fontSize: side * 0.56, color: color, letterSpacing: 0)),
      textDirection: TextDirection.ltr,
    )..layout();
    tp.paint(canvas, Offset((size.width - tp.width) / 2 - 1.5, (size.height - tp.height) / 2 - 1));
  }

  @override
  bool shouldRepaint(_DigitPainter old) =>
      old.digit != digit || old.color != color || old.p != p || old.side != side;
}

/// Where a multi-step screen is. Numbers and words, never a bare progress bar,
/// so "step 2 of 3" survives a screen reader.
class BmpStepper extends StatelessWidget {
  const BmpStepper({
    super.key,
    required this.steps,
    required this.index,
    this.compact = false,
    this.onTap,
  });

  final List<String> steps;
  final int index;
  final bool compact;

  /// Lets someone go back to a step they already passed. Forward jumps are not
  /// offered, because a setup step exists to be read.
  final ValueChanged<int>? onTap;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final here = index >= 0 && index < steps.length ? index : 0;
    return Semantics(
      label: 'Step ${here + 1} of ${steps.length}: ${steps[here]}',
      excludeSemantics: true,
      // Narrow screens lose the words rather than the numbers, and the current
      // word is written out underneath so the sentence is never cut in half.
      child: LayoutBuilder(
        builder: (context, bounds) {
          final room = bounds.maxWidth;
          final showWords = !compact && (room.isInfinite || room >= _wordsWidth(context, p));
          return Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  for (var i = 0; i < steps.length; i++) ...[
                    if (i > 0)
                      Container(
                        width: showWords ? 26 : 14,
                        height: 2.4,
                        color: i <= here ? p.line : p.raised,
                      ),
                    _StepBubble(
                      done: i < here,
                      current: i == here,
                      n: i + 1,
                      label: steps[i],
                      compact: !showWords,
                      onTap: onTap != null && i <= here ? () => onTap!(i) : null,
                    ),
                  ],
                ],
              ),
              if (!showWords)
                Padding(
                  padding: const EdgeInsets.only(top: 2),
                  child: Text(
                    '${here + 1} / ${steps.length}  ${steps[here]}',
                    style: BmpType.meta(p).copyWith(color: p.text),
                  ),
                ),
            ],
          );
        },
      ),
    );
  }

  /// Natural width with every label drawn, measured so the choice above matches
  /// the real font instead of a guess.
  double _wordsWidth(BuildContext context, BmpPalette p) {
    final direction = Directionality.of(context);
    var total = 0.0;
    for (final step in steps) {
      final tp = TextPainter(
        text: TextSpan(text: step, style: BmpType.title(p).copyWith(fontSize: 13)),
        textDirection: direction,
      )..layout();
      total += 30 + 7 + tp.width + BmpTokens.gapSm;
      tp.dispose();
    }
    return total + 26 * (steps.length - 1);
  }
}

class _StepBubble extends StatelessWidget {
  const _StepBubble({
    required this.done,
    required this.current,
    required this.n,
    required this.label,
    required this.compact,
    this.onTap,
  });

  final bool done;
  final bool current;
  final int n;
  final String label;
  final bool compact;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final fill = done ? p.great : (current ? p.accent : p.surface);
    final ink = done || current ? bmpOn(p, fill) : p.muted;
    Widget bubble(BmpPress press) => Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            CustomPaint(
              size: Size(compact ? 24 : 30, compact ? 24 : 30),
              painter: _BubblePainter(
                fill: press.toneFor(p, fill, depth: 0.5),
                p: p,
                done: done,
                ink: ink,
                n: n,
              ),
            ),
            if (!compact) ...[
              const SizedBox(width: 7),
              Text(
                label,
                style: (current ? BmpType.title(p) : BmpType.meta(p)).copyWith(
                  color: current ? p.text : p.muted,
                  fontSize: 13,
                ),
              ),
            ],
          ],
        );
    return SizedBox(
      height: BmpTokens.tapTarget,
      child: onTap == null
          ? bubble(BmpPress.rest())
          : BmpPressable(
              onTap: onTap,
              semanticLabel: 'Back to $label',
              low: 0.9,
              builder: (context, press) => bubble(press),
            ),
    );
  }
}

class _BubblePainter extends CustomPainter {
  const _BubblePainter({
    required this.fill,
    required this.p,
    required this.done,
    required this.ink,
    required this.n,
  });

  final Color fill;
  final BmpPalette p;
  final bool done;
  final Color ink;
  final int n;

  @override
  void paint(Canvas canvas, Size size) {
    final box = Rect.fromLTWH(1, 1, size.width - 4, size.height - 4);
    paintCel(canvas, box, p: p, fill: fill, radius: size.width / 2, border: 2.2, shadowOffset: const Offset(2, 3));
    if (done) {
      canvas.drawPath(
        Path()
          ..moveTo(box.left + box.width * 0.26, box.center.dy)
          ..lineTo(box.left + box.width * 0.44, box.bottom - box.height * 0.28)
          ..lineTo(box.right - box.width * 0.24, box.top + box.height * 0.28),
        Paint()
          ..color = ink
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2.6
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round,
      );
      return;
    }
    final tp = TextPainter(
      text: TextSpan(text: '$n', style: BmpType.label(p).copyWith(color: ink, fontSize: size.width * 0.44)),
      textDirection: TextDirection.ltr,
    )..layout();
    tp.paint(canvas, Offset((size.width - tp.width) / 2 - 1, (size.height - tp.height) / 2 - 1.5));
  }

  @override
  bool shouldRepaint(_BubblePainter old) =>
      old.fill != fill || old.done != done || old.ink != ink || old.n != n || old.p != p;
}

/// Nothing here yet, and what would put something here. The illustration is the
/// same drawn puff the effects layer uses, so an empty screen and a fired mark
/// are visibly the same hand.
class BmpEmptyState extends StatelessWidget {
  const BmpEmptyState({
    super.key,
    required this.title,
    required this.body,
    this.mark = BmpEmptyMark.search,
    this.action,
  });

  final String title;
  final String body;
  final BmpEmptyMark mark;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(BmpTokens.inset),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            CustomPaint(size: const Size(104, 84), painter: _EmptyPainter(mark: mark, p: p)),
            const SizedBox(height: BmpTokens.gapLg),
            Text(title, style: BmpType.title(p), textAlign: TextAlign.center),
            const SizedBox(height: BmpTokens.gapSm),
            Text(body, style: BmpType.body(p).copyWith(color: p.muted), textAlign: TextAlign.center),
            if (action != null) ...[
              const SizedBox(height: BmpTokens.gapLg),
              action!,
            ],
          ],
        ),
      ),
    );
  }
}

enum BmpEmptyMark { search, devices, audio, silence }

class _EmptyPainter extends CustomPainter {
  const _EmptyPainter({required this.mark, required this.p});

  final BmpEmptyMark mark;
  final BmpPalette p;

  @override
  void paint(Canvas canvas, Size size) {
    final box = Rect.fromLTWH(0, 0, size.width, size.height);
    switch (mark) {
      case BmpEmptyMark.search:
        canvas.drawCircle(
          Offset(size.width * 0.42, size.height * 0.42),
          size.height * 0.26,
          Paint()
            ..color = p.line
            ..style = PaintingStyle.stroke
            ..strokeWidth = 3.4,
        );
        canvas.drawLine(
          Offset(size.width * 0.6, size.height * 0.6),
          Offset(size.width * 0.78, size.height * 0.78),
          Paint()
            ..color = p.line
            ..strokeWidth = 5
            ..strokeCap = StrokeCap.round,
        );
        burstPaint(spokes: 6, inner: 6, outer: 13, color: p.accent)(
          canvas,
          Rect.fromCircle(center: Offset(size.width * 0.24, size.height * 0.26), radius: 14),
          0.45,
          p,
        );
      case BmpEmptyMark.devices:
        paintCel(
          canvas,
          Rect.fromLTWH(size.width * 0.18, size.height * 0.2, size.width * 0.26, size.height * 0.56),
          p: p,
          radius: 7,
          shadowOffset: const Offset(3, 4),
        );
        paintCel(
          canvas,
          Rect.fromLTWH(size.width * 0.58, size.height * 0.3, size.width * 0.3, size.height * 0.36),
          p: p,
          radius: 7,
          shadowOffset: const Offset(3, 4),
        );
        paintDashes(
          canvas,
          RRect.fromRectAndRadius(box.deflate(4), const Radius.circular(12)),
          p: p,
          dash: 8,
          gap: 7,
        );
      case BmpEmptyMark.audio:
      case BmpEmptyMark.silence:
        paintCel(
          canvas,
          Rect.fromLTWH(size.width * 0.3, size.height * 0.16, size.width * 0.4, size.height * 0.68),
          p: p,
          radius: 16,
          border: 2.6,
          shadowOffset: const Offset(4, 5),
        );
        if (mark == BmpEmptyMark.silence) {
          canvas.drawLine(
            Offset(size.width * 0.2, size.height * 0.12),
            Offset(size.width * 0.8, size.height * 0.88),
            Paint()
              ..color = p.danger
              ..strokeWidth = 4
              ..strokeCap = StrokeCap.round,
          );
        } else {
          ticksPaint(ticks: 6, radius: size.height * 0.44, color: p.accent)(
            canvas,
            Rect.fromCircle(center: box.center, radius: size.height * 0.44),
            0.5,
            p,
          );
        }
    }
  }

  @override
  bool shouldRepaint(_EmptyPainter old) => old.mark != mark || old.p != p;
}
