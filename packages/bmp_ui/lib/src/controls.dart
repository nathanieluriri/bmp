// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The controls: plain at rest, two flat tones and an outline, and squashy when
/// touched. Behaviour after Sakuga VFX (MIT, see THIRD_PARTY.txt).
library;

import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'effects.dart';
import 'motion.dart';
import 'theme.dart';

/// Squashes while pressed and springs back past its size. Handles touch, mouse,
/// keyboard and screen readers in one place.
class Squashy extends StatefulWidget {
  const Squashy({
    super.key,
    required this.onTap,
    required this.child,
    this.semanticLabel,
    this.toggled,
    this.selected,
    this.radius = Sk.radius,
  });

  final VoidCallback? onTap;
  final Widget child;
  final String? semanticLabel;
  final bool? toggled;
  final bool? selected;
  final double radius;

  @override
  State<Squashy> createState() => _SquashyState();
}

class _SquashyState extends State<Squashy> {
  bool _down = false;
  bool _focused = false;

  void _press(bool on) {
    if (mounted && _down != on) {
      setState(() => _down = on);
    }
  }

  @override
  Widget build(BuildContext context) {
    final enabled = widget.onTap != null;
    return Semantics(
      button: widget.toggled == null,
      toggled: widget.toggled,
      selected: widget.selected,
      enabled: enabled,
      label: widget.semanticLabel,
      excludeSemantics: widget.semanticLabel != null,
      onTap: widget.onTap,
      child: FocusableActionDetector(
        enabled: enabled,
        mouseCursor: enabled ? SystemMouseCursors.click : MouseCursor.defer,
        onShowFocusHighlight: (on) => setState(() => _focused = on),
        actions: {
          ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) => widget.onTap?.call()),
        },
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTapDown: enabled ? (_) => _press(true) : null,
          onTapUp: enabled ? (_) => _press(false) : null,
          onTapCancel: enabled ? () => _press(false) : null,
          onTap: widget.onTap,
          child: SpringValue(
            target: _down ? 0.86 : 1,
            stiffness: 520,
            damping: 15,
            builder: (context, y, child) => Transform.scale(
              scaleX: 1 + (1 - y) * 0.35,
              scaleY: y,
              child: child,
            ),
            child: DecoratedBox(
              position: DecorationPosition.foreground,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(widget.radius + 4),
                border: _focused
                    ? Border.all(
                        color: Sk.of(context).accent,
                        width: 2.5,
                        strokeAlign: BorderSide.strokeAlignOutside)
                    : null,
              ),
              child: widget.child,
            ),
          ),
        ),
      ),
    );
  }
}

enum SkButtonKind { primary, plain, danger }

class SkButton extends StatelessWidget {
  const SkButton({
    super.key,
    required this.label,
    required this.onTap,
    this.icon,
    this.kind = SkButtonKind.plain,
    this.big = false,
    this.busy = false,
  });

  final String label;
  final VoidCallback? onTap;
  final IconData? icon;
  final SkButtonKind kind;
  final bool big;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    final enabled = onTap != null && !busy;
    final (fill, ink) = switch (kind) {
      SkButtonKind.primary => (sk.deep, sk.onDeep),
      SkButtonKind.plain => (sk.fill, sk.ink),
      SkButtonKind.danger => (sk.fill, sk.accent),
    };
    return Squashy(
      onTap: enabled ? onTap : null,
      child: Container(
        constraints: BoxConstraints(minHeight: big ? 58 : 46, minWidth: 46),
        padding: EdgeInsets.symmetric(horizontal: big ? 24 : 16, vertical: 8),
        decoration: ShapeDecoration(
          color: enabled ? fill : sk.track,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(Sk.radius),
            side: BorderSide(
              color: !enabled
                  ? sk.track
                  : kind == SkButtonKind.danger
                      ? sk.accent
                      : sk.ink,
              width: Sk.border,
            ),
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            if (busy)
              SizedBox.square(
                dimension: 18,
                child: CircularProgressIndicator(strokeWidth: 3, color: sk.line),
              )
            else if (icon != null)
              Icon(icon, size: big ? 26 : 20, color: enabled ? ink : sk.dim),
            if ((icon != null || busy) && label.isNotEmpty) const SizedBox(width: 8),
            Flexible(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: (big ? sk.heading.copyWith(fontSize: 18) : sk.heading)
                    .copyWith(color: enabled ? ink : sk.dim),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// A round button for transport controls.
class SkIconButton extends StatelessWidget {
  const SkIconButton({
    super.key,
    required this.icon,
    required this.label,
    required this.onTap,
    this.primary = false,
    this.active = false,
    this.size = 48,
  });

  final IconData icon;

  /// Read out by screen readers and shown on hover.
  final String label;
  final VoidCallback? onTap;
  final bool primary;
  final bool active;
  final double size;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return Tooltip(
      message: label,
      excludeFromSemantics: true,
      child: Squashy(
        onTap: onTap,
        semanticLabel: label,
        radius: size / 2,
        child: Container(
          width: size,
          height: size,
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            color: active ? sk.accent : (primary ? sk.deep : sk.fill),
            border: Border.all(color: sk.ink, width: Sk.border),
          ),
          child: Icon(
            icon,
            size: size * 0.52,
            color: active ? sk.page : (primary ? sk.onDeep : sk.ink),
          ),
        ),
      ),
    );
  }
}

class SkToggle extends StatelessWidget {
  const SkToggle({
    super.key,
    required this.value,
    required this.onChanged,
    required this.title,
    this.subtitle,
  });

  final bool value;
  final ValueChanged<bool>? onChanged;
  final String title;
  final String? subtitle;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return Squashy(
      toggled: value,
      onTap: onChanged == null
          ? null
          : () {
              if (!value) {
                FxLayer.of(context).ticks(context.anchor(0.97), direction: -0.7);
              }
              onChanged!(!value);
            },
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 6),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(title, style: sk.heading),
                  if (subtitle != null) Text(subtitle!, style: sk.small),
                ],
              ),
            ),
            const SizedBox(width: 16),
            SpringValue(
              target: value ? 1 : 0,
              stiffness: 420,
              damping: 18,
              builder: (context, x, _) => Container(
                width: 56,
                height: 32,
                decoration: BoxDecoration(
                  color: value ? sk.deep : sk.track,
                  borderRadius: BorderRadius.circular(16),
                  border: Border.all(color: sk.ink, width: Sk.border),
                ),
                child: Align(
                  alignment: Alignment((x * 2 - 1).clamp(-1.2, 1.2), 0),
                  child: Padding(
                    padding: const EdgeInsets.all(2),
                    child: Container(
                      width: 22 + (x - (value ? 1 : 0)).abs() * 8,
                      height: 22,
                      decoration: BoxDecoration(
                        color: Sk.light.fill,
                        borderRadius: BorderRadius.circular(11),
                        border: Border.all(color: Sk.light.ink, width: 2),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Pick one of a few. The pill springs to the choice.
class SkSegmented<T> extends StatelessWidget {
  const SkSegmented({
    super.key,
    required this.options,
    required this.value,
    required this.onChanged,
    this.keyPrefix = 'segment',
  });

  final List<(T, String, IconData)> options;
  final T value;
  final ValueChanged<T>? onChanged;
  final String keyPrefix;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    final index = math.max(0, options.indexWhere((o) => o.$1 == value));
    return Container(
      height: 52,
      decoration: BoxDecoration(
        color: sk.fill,
        borderRadius: BorderRadius.circular(26),
        border: Border.all(color: sk.ink, width: Sk.border),
      ),
      child: LayoutBuilder(builder: (context, box) {
        final width = box.maxWidth / options.length;
        return Stack(
          clipBehavior: Clip.none,
          children: [
            SpringValue(
              target: index.toDouble(),
              stiffness: 380,
              damping: 24,
              builder: (context, x, _) => Positioned(
                left: x * width + 3,
                top: 3,
                bottom: 3,
                width: width - 6,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: sk.deep,
                    borderRadius: BorderRadius.circular(23),
                    border: Border.all(color: sk.ink, width: 2),
                  ),
                ),
              ),
            ),
            Row(
              children: [
                for (final (option, label, icon) in options)
                  Expanded(
                    child: Squashy(
                      key: Key('$keyPrefix-$option'),
                      radius: 22,
                      selected: option == value,
                      onTap: onChanged == null || option == value
                          ? null
                          : () => onChanged!(option),
                      child: SizedBox.expand(
                        child: Row(
                          mainAxisAlignment: MainAxisAlignment.center,
                          children: [
                            if (width >= 112) ...[
                              Icon(icon,
                                  size: 18,
                                  color: option == value ? sk.onDeep : sk.dim),
                              const SizedBox(width: 6),
                            ],
                            Flexible(
                              child: Text(
                                label,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: sk.body.copyWith(
                                  fontWeight: FontWeight.w800,
                                  color: option == value ? sk.onDeep : sk.dim,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ],
        );
      }),
    );
  }
}

/// Material's slider, for its keyboard and screen reader support, drawn our way.
class SkSlider extends StatelessWidget {
  const SkSlider({
    super.key,
    required this.value,
    required this.onChanged,
    this.max = 1,
    this.label,
  });

  final double value;
  final double max;
  final ValueChanged<double>? onChanged;
  final String? label;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return SliderTheme(
      data: SliderThemeData(
        trackHeight: 10,
        activeTrackColor: sk.deep,
        inactiveTrackColor: sk.track,
        overlayShape: SliderComponentShape.noOverlay,
        thumbShape: _Thumb(Sk.light.fill, sk.line),
        valueIndicatorColor: sk.ink,
        valueIndicatorTextStyle: sk.heading.copyWith(color: sk.fill),
      ),
      child: Slider(
        value: value.clamp(0, max),
        max: max,
        label: label,
        divisions: (max * 20).round(),
        onChanged: onChanged,
        semanticFormatterCallback: (v) => '${(v * 100).round()} percent',
      ),
    );
  }
}

class _Thumb extends SliderComponentShape {
  const _Thumb(this.fill, this.line);

  final Color fill;
  final Color line;

  @override
  Size getPreferredSize(bool isEnabled, bool isDiscrete) => const Size(26, 40);

  @override
  void paint(
    PaintingContext context,
    Offset center, {
    required Animation<double> activationAnimation,
    required Animation<double> enableAnimation,
    required bool isDiscrete,
    required TextPainter labelPainter,
    required RenderBox parentBox,
    required SliderThemeData sliderTheme,
    required TextDirection textDirection,
    required double value,
    required double textScaleFactor,
    required Size sizeWithOverflow,
  }) {
    final pressed = activationAnimation.value;
    final oval = Rect.fromCenter(
        center: center, width: 22 + pressed * 5, height: 22 - pressed * 3);
    context.canvas
      ..drawOval(oval, Paint()..color = fill)
      ..drawOval(
          oval,
          Paint()
            ..color = line
            ..style = PaintingStyle.stroke
            ..strokeWidth = 3);
  }
}

/// Loudness as a row of blocks. The value is a linear peak or RMS, 0 to 1.
class SkMeter extends StatelessWidget {
  const SkMeter({super.key, required this.level, this.bars = 24, this.height = 18});

  final double level;
  final int bars;
  final double height;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    final db = level <= 0 ? -60.0 : 20 * math.log(level) / math.ln10;
    return ExcludeSemantics(
      child: SpringValue(
        target: ((db + 48) / 48).clamp(0, 1),
        stiffness: 160,
        damping: 18,
        builder: (context, x, _) => CustomPaint(
          size: Size(double.infinity, height),
          painter: _MeterPainter(x, bars, sk),
        ),
      ),
    );
  }
}

class _MeterPainter extends CustomPainter {
  _MeterPainter(this.x, this.bars, this.sk);

  final double x;
  final int bars;
  final Sk sk;

  @override
  void paint(Canvas canvas, Size size) {
    final step = size.width / bars;
    for (var i = 0; i < bars; i++) {
      final lit = x * bars > i + 0.2;
      final height = lit ? size.height : size.height * 0.45;
      final r = RRect.fromRectAndRadius(
        Rect.fromLTWH(
            i * step + 1.5, (size.height - height) / 2, step - 3, height),
        const Radius.circular(3),
      );
      canvas.drawRRect(
          r,
          Paint()
            ..color = !lit
                ? sk.track
                : i > bars * 0.88
                    ? sk.accent
                    : (i.isEven ? sk.deep : sk.shade));
    }
  }

  @override
  bool shouldRepaint(_MeterPainter old) => old.x != x || old.sk != sk;
}

enum SkCardTone { plain, tinted, alert }

class SkCard extends StatelessWidget {
  const SkCard({super.key, required this.child, this.tone = SkCardTone.plain});

  final Widget child;
  final SkCardTone tone;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 18, right: 6),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: sk.fill,
          borderRadius: BorderRadius.circular(20),
          border: Border.all(
            color: tone == SkCardTone.alert ? sk.accent : sk.ink,
            width: Sk.border,
          ),
          boxShadow: [
            BoxShadow(
              color: switch (tone) {
                SkCardTone.plain => sk.track,
                SkCardTone.tinted => sk.shade,
                SkCardTone.alert => sk.accent.withValues(alpha: 0.35),
              },
              offset: const Offset(6, 7),
            ),
          ],
        ),
        child: Padding(padding: const EdgeInsets.all(18), child: child),
      ),
    );
  }
}

/// The pairing code. The digits drop in one after another, and it reads as one
/// number to a screen reader.
class SasDigits extends StatelessWidget {
  const SasDigits(this.code, {super.key});

  final String code;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return Semantics(
      label: 'Code ${code.split('').join(' ')}',
      excludeSemantics: true,
      child: FittedBox(
        fit: BoxFit.scaleDown,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            for (final (i, digit) in code.split('').indexed) ...[
              if (i == 3) const SizedBox(width: 14),
              SpringValue(
                key: ValueKey('$code-$i'),
                from: -i * 0.35,
                target: 1,
                stiffness: 240,
                damping: 17,
                builder: (context, y, child) => Transform.scale(
                  scale: y.clamp(0.0, 1.3),
                  child: child,
                ),
                child: Container(
                  width: 46,
                  height: 58,
                  margin: const EdgeInsets.symmetric(horizontal: 3),
                  alignment: Alignment.center,
                  decoration: BoxDecoration(
                    color: sk.page,
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: sk.line, width: Sk.border),
                  ),
                  child: Text(digit, style: sk.digits.copyWith(fontSize: 32)),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// Text worth copying. Tapping it copies.
class CopyPill extends StatefulWidget {
  const CopyPill(this.text, {super.key});

  final String text;

  @override
  State<CopyPill> createState() => _CopyPillState();
}

class _CopyPillState extends State<CopyPill> {
  bool _copied = false;

  Future<void> _copy() async {
    FxLayer.of(context).ticks(context.anchor(0.92, 0.3));
    await Clipboard.setData(ClipboardData(text: widget.text));
    if (!mounted) return;
    setState(() => _copied = true);
    await Future<void>.delayed(const Duration(milliseconds: 1400));
    if (mounted) setState(() => _copied = false);
  }

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return Squashy(
      onTap: _copy,
      semanticLabel: 'Copy ${widget.text}',
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
        decoration: BoxDecoration(
          color: sk.page,
          borderRadius: BorderRadius.circular(Sk.radius),
          border: Border.all(color: sk.line, width: Sk.border),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(
              child: FittedBox(
                fit: BoxFit.scaleDown,
                child: Text(widget.text, style: sk.digits),
              ),
            ),
            const SizedBox(width: 12),
            Icon(_copied ? Icons.check_rounded : Icons.copy_rounded,
                size: 20, color: _copied ? sk.accent : sk.line),
          ],
        ),
      ),
    );
  }
}

class SkChip extends StatelessWidget {
  const SkChip(this.label, {super.key, this.lit = false});

  final String label;
  final bool lit;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
      decoration: BoxDecoration(
        color: lit ? sk.deep : sk.page,
        borderRadius: BorderRadius.circular(20),
        border: Border.all(color: lit ? sk.ink : sk.track, width: 1.8),
      ),
      child: Text(
        label,
        style: sk.small.copyWith(
          fontWeight: FontWeight.w800,
          color: lit ? sk.onDeep : sk.dim,
        ),
      ),
    );
  }
}

/// Something the user has to know about, with an optional way out.
class SkNote extends StatelessWidget {
  const SkNote(this.text, {super.key, this.onDismiss});

  final String text;
  final VoidCallback? onDismiss;

  @override
  Widget build(BuildContext context) {
    final sk = Sk.of(context);
    return Semantics(
      liveRegion: true,
      child: SkCard(
        tone: SkCardTone.alert,
        child: Row(
          children: [
            Icon(Icons.error_outline_rounded, color: sk.accent),
            const SizedBox(width: 12),
            Expanded(child: Text(text, style: sk.body)),
            if (onDismiss != null)
              SkIconButton(
                icon: Icons.close_rounded,
                label: 'Dismiss',
                size: 36,
                onTap: onDismiss,
              ),
          ],
        ),
      ),
    );
  }
}
