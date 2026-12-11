// Taking input: a typed field, a switch, a fader, a choice of two to five.
//
// All four are built on the same plate and the same press, and all four name
// themselves out loud to a screen reader.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../design/palette.dart';
import '../design/tokens.dart';
import '../design/typography.dart';
import '../motion/squash.dart';
import '../paint/cel.dart';

/// A labelled text field with the plate drawn by the package, so the focus state
/// matches every other control instead of Material's.
class BmpTextField extends StatefulWidget {
  const BmpTextField({
    super.key,
    required this.label,
    required this.controller,
    this.hint,
    this.helper,
    this.error,
    this.onChanged,
    this.onSubmitted,
    this.keyboardType,
    this.inputFormatters,
    this.enabled = true,
    this.autofocus = false,
    this.textInputAction,
    this.autofillHints,
    this.suffix,
    this.semanticLabel,
    this.focusNode,
  });

  final String label;
  final TextEditingController controller;
  final String? hint;
  final String? helper;

  /// Non-null puts the plate in the danger tone and says it is a problem.
  final String? error;
  final ValueChanged<String>? onChanged;
  final ValueChanged<String>? onSubmitted;
  final TextInputType? keyboardType;
  final List<TextInputFormatter>? inputFormatters;
  final bool enabled;
  final bool autofocus;
  final TextInputAction? textInputAction;
  final Iterable<String>? autofillHints;

  /// A control inside the field's right edge, for a paste or a clear.
  final Widget? suffix;
  final String? semanticLabel;
  final FocusNode? focusNode;

  @override
  State<BmpTextField> createState() => _BmpTextFieldState();
}

class _BmpTextFieldState extends State<BmpTextField> {
  late FocusNode _node = widget.focusNode ?? FocusNode();
  bool _owns = true;
  bool _focused = false;

  @override
  void initState() {
    super.initState();
    _owns = widget.focusNode == null;
    _node.addListener(_onFocus);
  }

  @override
  void didUpdateWidget(BmpTextField old) {
    super.didUpdateWidget(old);
    if (old.focusNode != widget.focusNode) {
      _node.removeListener(_onFocus);
      if (_owns) {
        _node.dispose();
      }
      _node = widget.focusNode ?? FocusNode();
      _owns = widget.focusNode == null;
      _node.addListener(_onFocus);
    }
  }

  void _onFocus() => setState(() => _focused = _node.hasFocus);

  @override
  void dispose() {
    _node.removeListener(_onFocus);
    if (_owns) {
      _node.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final bad = widget.error != null;
    return Semantics(
      label: widget.semanticLabel ?? widget.label,
      textField: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            widget.label.toUpperCase(),
            style: BmpType.label(p).copyWith(color: bad ? p.danger : p.muted, fontSize: 11),
          ),
          const SizedBox(height: 6),
          BmpPlate(
            fill: p.surface,
            outline: bad ? p.danger : (_focused ? p.accent : null),
            radius: BmpTokens.radiusSm,
            shadowOffset: _focused ? BmpTokens.shadowOffsetPressed : BmpTokens.shadowOffsetSm,
            child: Row(
              children: [
                Expanded(
                  child: TextField(
                    controller: widget.controller,
                    focusNode: _node,
                    enabled: widget.enabled,
                    autofocus: widget.autofocus,
                    keyboardType: widget.keyboardType,
                    textInputAction: widget.textInputAction,
                    autofillHints: widget.autofillHints,
                    inputFormatters: widget.inputFormatters,
                    onChanged: widget.onChanged,
                    onSubmitted: widget.onSubmitted,
                    style: BmpType.body(p).copyWith(
                      color: widget.enabled ? p.text : p.muted,
                      fontSize: 16,
                    ),
                    decoration: InputDecoration(
                      isDense: true,
                      // The plate behind this field is drawn by BmpPlate. Without
                      // this the theme's own fill shows through as a second box.
                      filled: false,
                      border: InputBorder.none,
                      enabledBorder: InputBorder.none,
                      focusedBorder: InputBorder.none,
                      errorBorder: InputBorder.none,
                      disabledBorder: InputBorder.none,
                      contentPadding: EdgeInsets.zero,
                      hintText: widget.hint,
                      hintStyle: BmpType.body(p).copyWith(color: p.muted, fontSize: 16),
                    ),
                  ),
                ),
                if (widget.suffix != null) ...[const SizedBox(width: 4), widget.suffix!],
              ],
            ),
          ),
          if (bad || widget.helper != null) ...[
            const SizedBox(height: 6),
            Text(
              bad ? widget.error! : widget.helper!,
              style: BmpType.meta(p).copyWith(color: bad ? p.danger : p.muted, fontSize: 12),
            ),
          ],
        ],
      ),
    );
  }
}

/// An on/off switch with the word beside it. Not a checkbox: BMP's choices all
/// change what the stream does, so they deserve a label and a description.
class BmpToggle extends StatelessWidget {
  const BmpToggle({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
    this.description,
    this.enabled = true,
    this.focusNode,
  });

  final String label;
  final bool value;
  final ValueChanged<bool>? onChanged;
  final String? description;
  final bool enabled;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return BmpPressable(
      enabled: enabled && onChanged != null,
      onTap: onChanged == null ? null : () => onChanged!(!value),
      focusNode: focusNode,
      addButtonSemantics: false,
      semanticLabel: label,
      hint: value ? 'On' : 'Off',
      low: 0.98,
      builder: (context, press) {
        final fill = press.toneFor(p, p.surface, depth: 0.5);
        return Semantics(
          toggled: value,
          child: BmpPlate(
            fill: fill,
            outline: enabled ? null : p.muted,
            shadowOffset: press.shadowAt(BmpTokens.shadowOffsetSm),
            radius: BmpTokens.radiusSm,
            squash: press.squash,
            child: Row(
              children: [
                SizedBox(
                  width: 58,
                  height: 30,
                  child: CustomPaint(painter: _SwitchPainter(on: value, enabled: enabled, p: p)),
                ),
                const SizedBox(width: BmpTokens.gap),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        label,
                        style: BmpType.body(p).copyWith(
                          color: enabled ? p.text : p.muted,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                      if (description != null)
                        Text(description!, style: BmpType.meta(p).copyWith(fontSize: 12)),
                    ],
                  ),
                ),
                Text(
                  value ? 'ON' : 'OFF',
                  style: BmpType.label(p).copyWith(
                    color: !enabled ? p.muted : (value ? p.great : p.muted),
                    fontSize: 11,
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

class _SwitchPainter extends CustomPainter {
  const _SwitchPainter({required this.on, required this.enabled, required this.p});

  final bool on;
  final bool enabled;
  final BmpPalette p;

  @override
  void paint(Canvas canvas, Size size) {
    final box = Rect.fromLTWH(1, 3, size.width - 6, size.height - 6);
    paintPill(
      canvas,
      box,
      p: p,
      fill: on ? p.great : p.raised,
      outline: enabled ? p.line : p.muted,
      shadowOffset: const Offset(2, 2),
    );
    final r = box.height - 6;
    final x = on ? box.right - r - 3 : box.left + 3;
    final c = Offset(x + r / 2, box.center.dy);
    final inkColor = on ? bmpOn(p, p.great) : p.muted;
    canvas.drawCircle(c, r / 2, Paint()..color = on ? bmpOn(p, p.great) : p.surface);
    canvas.drawCircle(
      c,
      r / 2,
      Paint()
        ..color = enabled ? p.line : p.muted
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2.2,
    );
    // A wedge for on, a dash for off, so the switch is not colour-only either.
    final ink = Paint()
      ..color = inkColor
      ..strokeWidth = 2.4
      ..strokeCap = StrokeCap.round
      ..style = PaintingStyle.stroke;
    if (on) {
      canvas.drawLine(c + Offset(-r * 0.22, 0), c + Offset(-r * 0.05, r * 0.18), ink);
      canvas.drawLine(c + Offset(-r * 0.05, r * 0.18), c + Offset(r * 0.24, -r * 0.2), ink);
    } else {
      canvas.drawLine(c + Offset(-r * 0.22, 0), c + Offset(r * 0.22, 0), ink);
    }
  }

  @override
  bool shouldRepaint(_SwitchPainter old) => old.on != on || old.enabled != enabled || old.p != p;
}

/// A gain fader. Square thumb, hard track, and the number above it is read from
/// the same position the knob is drawn at, so they cannot disagree.
class BmpSlider extends StatelessWidget {
  const BmpSlider({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
    this.min = 0,
    this.max = 1,
    this.divisions,
    this.suffixText,
    this.enabled = true,
    this.focusNode,
    this.semanticLabel,
  });

  final String label;

  /// Raw value between [min] and [max].
  final double value;
  final ValueChanged<double>? onChanged;
  final double min;
  final double max;

  /// When set, the knob snaps and the track shows that many notches.
  final int? divisions;
  final String? suffixText;
  final bool enabled;
  final FocusNode? focusNode;
  final String? semanticLabel;

  double get _t => max == min ? 0 : ((value - min) / (max - min)).clamp(0.0, 1.0);

  double _snap(double u) {
    final d = divisions;
    if (d == null || d <= 0) {
      return u.clamp(0.0, 1.0);
    }
    return (u * d).roundToDouble() / d;
  }

  void _step(int dirs) {
    if (onChanged == null || !enabled) {
      return;
    }
    final d = divisions;
    final size = d == null || d <= 0 ? 0.05 : 1 / d;
    onChanged!(min + _snap(_t + dirs * size) * (max - min));
  }

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Semantics(
      value: suffixText ?? '${(_t * 100).round()}%',
      label: semanticLabel ?? label,
      slider: true,
      increasedValue: 'step up',
      decreasedValue: 'step down',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(label.toUpperCase(), style: BmpType.label(p).copyWith(fontSize: 11)),
              ),
              Text(
                suffixText ?? '${(_t * 100).round()}%',
                style: BmpType.mono(p).copyWith(color: p.text),
              ),
            ],
          ),
          const SizedBox(height: 6),
          _FaderTrack(
            t: _t,
            enabled: enabled,
            divisions: divisions ?? 0,
            onDrag: onChanged == null || !enabled
                ? null
                : (u) => onChanged!(min + _snap(u) * (max - min)),
            onStep: _step,
            focusNode: focusNode,
          ),
        ],
      ),
    );
  }
}

class _FaderTrack extends StatelessWidget {
  const _FaderTrack({
    required this.t,
    required this.enabled,
    required this.divisions,
    required this.onDrag,
    required this.onStep,
    required this.focusNode,
  });

  final double t;
  final bool enabled;
  final int divisions;
  final ValueChanged<double>? onDrag;
  final ValueChanged<int> onStep;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Focus(
      focusNode: focusNode,
      canRequestFocus: enabled && onDrag != null,
      skipTraversal: !(enabled && onDrag != null),
      onKeyEvent: (node, event) {
        final key = event.logicalKey;
        if (event is KeyUpEvent) {
          return KeyEventResult.ignored;
        }
        if (key == LogicalKeyboardKey.arrowLeft || key == LogicalKeyboardKey.arrowDown) {
          onStep(-1);
          return KeyEventResult.handled;
        }
        if (key == LogicalKeyboardKey.arrowRight || key == LogicalKeyboardKey.arrowUp) {
          onStep(1);
          return KeyEventResult.handled;
        }
        if (key == LogicalKeyboardKey.home) {
          onDrag?.call(0);
          return KeyEventResult.handled;
        }
        if (key == LogicalKeyboardKey.end) {
          onDrag?.call(1);
          return KeyEventResult.handled;
        }
        return KeyEventResult.ignored;
      },
      child: Builder(
        builder: (context) {
          final focused = Focus.of(context).hasFocus;
          return SizedBox(
            height: BmpTokens.tapTarget,
            child: LayoutBuilder(
              builder: (context, box) {
                const knob = 26.0;
                final span = (box.maxWidth - knob).clamp(1.0, double.infinity);
                void drag(double dx) => onDrag?.call((dx - knob / 2) / span);
                return GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onHorizontalDragStart: onDrag == null ? null : (d) => drag(d.localPosition.dx),
                  onHorizontalDragUpdate: onDrag == null ? null : (d) => drag(d.localPosition.dx),
                  onTapDown: onDrag == null ? null : (d) => drag(d.localPosition.dx),
                  child: CustomPaint(
                    size: Size(box.maxWidth, BmpTokens.tapTarget),
                    painter: _FaderPainter(
                      t: t,
                      span: span,
                      divisions: divisions,
                      enabled: enabled,
                      focused: focused,
                      p: p,
                    ),
                  ),
                );
              },
            ),
          );
        },
      ),
    );
  }
}

class _FaderPainter extends CustomPainter {
  const _FaderPainter({
    required this.t,
    required this.span,
    required this.divisions,
    required this.enabled,
    required this.focused,
    required this.p,
  });

  final double t;
  final double span;
  final int divisions;
  final bool enabled;
  final bool focused;
  final BmpPalette p;

  static const double _knob = 26;

  @override
  void paint(Canvas canvas, Size size) {
    final mid = size.height / 2;
    final track = Rect.fromLTWH(0, mid - 7, size.width, 14);
    paintPill(
      canvas,
      track,
      p: p,
      fill: p.surface,
      outline: enabled ? p.line : p.muted,
      shadowOffset: const Offset(2, 3),
    );
    final fill = Rect.fromLTWH(3, mid - 3, (_knob / 2 + span * t).clamp(0.0, size.width - 6), 6);
    if (fill.width > 1) {
      canvas.drawRRect(
        RRect.fromRectAndRadius(fill, const Radius.circular(3)),
        Paint()..color = enabled ? p.accent : Color.lerp(p.surface, p.accent, 0.35)!,
      );
    }
    for (var i = 0; i < divisions - 1; i++) {
      final x = _knob / 2 + span * (i + 1) / divisions;
      canvas.drawLine(
        Offset(x, mid - 3),
        Offset(x, mid + 3),
        Paint()
          ..color = p.line.withValues(alpha: 0.7)
          ..strokeWidth = 1.8,
      );
    }
    canvas.save();
    canvas.translate(_knob / 2 + span * t, 0);
    paintCel(
      canvas,
      Rect.fromLTWH(-_knob / 2, mid - _knob / 2, _knob, _knob),
      p: p,
      fill: enabled ? p.raised : p.surface,
      outline: focused ? p.accent : null,
      radius: 8,
      shadowOffset: const Offset(3, 3),
    );
    final grip = Paint()
      ..color = enabled ? p.line : p.muted
      ..strokeWidth = 2
      ..strokeCap = StrokeCap.round;
    canvas.drawLine(Offset(-3, mid - 6), Offset(-3, mid + 6), grip);
    canvas.drawLine(Offset(3, mid - 6), Offset(3, mid + 6), grip);
    canvas.restore();
  }

  @override
  bool shouldRepaint(_FaderPainter old) =>
      old.t != t ||
      old.enabled != enabled ||
      old.focused != focused ||
      old.divisions != divisions ||
      old.p != p;
}

/// Two to five named choices, all visible. BMP's pickers are small fixed sets (a
/// codec, a quality, a theme), so a menu that hides the alternatives is worse
/// than a row of plates.
class BmpPicker extends StatelessWidget {
  const BmpPicker({
    super.key,
    required this.options,
    required this.index,
    required this.onChanged,
    this.label = '',
    this.enabled = true,
    this.descriptions,
  });

  final List<String> options;
  final int index;
  final ValueChanged<int>? onChanged;
  final String label;
  final bool enabled;
  final List<String>? descriptions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final chosen = index >= 0 && index < options.length ? options[index] : 'nothing';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (label.isNotEmpty) ...[
          Text(label.toUpperCase(), style: BmpType.label(p).copyWith(fontSize: 11)),
          const SizedBox(height: 6),
        ],
        Semantics(
          label: label.isEmpty ? chosen : '$label, $chosen',
          child: Wrap(
            spacing: BmpTokens.gapSm,
            runSpacing: BmpTokens.gapSm,
            children: [
              for (var i = 0; i < options.length; i++)
                BmpPressable(
                  enabled: enabled && onChanged != null,
                  onTap: onChanged == null ? null : () => onChanged!(i),
                  addButtonSemantics: false,
                  semanticLabel: options[i],
                  low: 0.9,
                  builder: (context, press) {
                    final on = i == index;
                    final rest = on ? p.primary : p.surface;
                    return Semantics(
                      selected: on,
                      child: BmpPlate(
                        fill: press.toneFor(p, rest, depth: on ? 0.4 : 1),
                        shadowOffset: press.shadowAt(BmpTokens.shadowOffsetSm),
                        radius: BmpTokens.radiusSm,
                        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                        squash: press.squash,
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              options[i],
                              style: BmpType.body(p).copyWith(
                                fontWeight: FontWeight.w700,
                                color: !enabled ? p.muted : (on ? bmpOn(p, rest) : p.text),
                              ),
                            ),
                            if (descriptions != null && i < descriptions!.length)
                              Text(
                                descriptions![i],
                                style: BmpType.meta(p).copyWith(
                                  fontSize: 12,
                                  color: on ? bmpOn(p, rest) : p.muted,
                                ),
                              ),
                          ],
                        ),
                      ),
                    );
                  },
                ),
            ],
          ),
        ),
      ],
    );
  }
}
