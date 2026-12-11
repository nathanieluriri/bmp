// Buttons. One press, one plate, four tones, three label sizes.
//
// A button never animates by itself. It squashes when a finger or a click lands
// on it, it shows a ring when the keyboard is on it, and otherwise it sits still.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:flutter/material.dart';

import '../design/palette.dart';
import '../design/tokens.dart';
import '../design/typography.dart';
import '../effects/fx.dart';
import '../motion/squash.dart';
import '../paint/cel.dart';
import '../paint/glyph.dart';
import 'status.dart';

/// What a button is for. `primary` is the one thing to do on a screen, so a
/// screen should hold at most one of them.
enum BmpButtonTone { primary, secondary, quiet, danger }

/// Label size and padding. Every tone is at least [BmpTokens.tapTarget] tall;
/// `compact` is narrower, never shorter.
enum BmpButtonSize { compact, regular, large }

class BmpButton extends StatefulWidget {
  const BmpButton({
    super.key,
    required this.label,
    this.onTap,
    this.tone = BmpButtonTone.secondary,
    this.size = BmpButtonSize.regular,
    this.icon,
    this.busy = false,
    this.expand = false,
    this.enabled = true,
    this.fx,
    this.semanticLabel,
    this.focusNode,
    this.autofocus = false,
  });

  final String label;
  final VoidCallback? onTap;
  final BmpButtonTone tone;
  final BmpButtonSize size;
  final BmpGlyph? icon;

  /// Draws a spinner in place of the icon and refuses the tap.
  final bool busy;
  final bool expand;
  final bool enabled;

  /// A mark thrown on the frame the button actually fires. Null for most
  /// buttons; a confirm or an allow is where one belongs.
  final BmpFxKind? fx;
  final String? semanticLabel;
  final FocusNode? focusNode;
  final bool autofocus;

  static const double heightCompact = 48;
  static const double heightRegular = 52;
  static const double heightLarge = 60;

  double get _height => switch (size) {
        BmpButtonSize.compact => heightCompact,
        BmpButtonSize.regular => heightRegular,
        BmpButtonSize.large => heightLarge,
      };

  EdgeInsets get _padding => switch (size) {
        BmpButtonSize.compact => const EdgeInsets.symmetric(horizontal: 14),
        BmpButtonSize.regular => const EdgeInsets.symmetric(horizontal: 20),
        BmpButtonSize.large => const EdgeInsets.symmetric(horizontal: 26),
      };

  /// The resting fill for a tone. `quiet` has none on purpose.
  static Color restingTone(BmpPalette p, BmpButtonTone tone) => switch (tone) {
        BmpButtonTone.primary => p.primary,
        BmpButtonTone.danger => p.danger,
        BmpButtonTone.secondary => p.surface,
        BmpButtonTone.quiet => Colors.transparent,
      };

  @override
  State<BmpButton> createState() => _BmpButtonState();
}

class _BmpButtonState extends State<BmpButton> {
  final GlobalKey<BmpFxLayerState> _fx = GlobalKey<BmpFxLayerState>();

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final live = widget.enabled && widget.onTap != null && !widget.busy;
    Widget core = BmpPressable(
      enabled: live,
      onTap: _fire,
      focusNode: widget.focusNode,
      autofocus: widget.autofocus,
      semanticLabel: widget.semanticLabel ?? widget.label,
      low: widget.size == BmpButtonSize.large ? 0.87 : BmpPress.low,
      builder: (context, press) => _plate(p, press),
    );
    if (widget.fx != null) {
      core = BmpFxLayer(key: _fx, child: core);
    }
    return widget.expand ? SizedBox(width: double.infinity, child: core) : core;
  }

  void _fire() {
    if (widget.fx != null) {
      _fx.currentState?.fire(widget.fx!, align: const Alignment(-0.55, -0.75));
    }
    widget.onTap?.call();
  }

  Widget _plate(BmpPalette p, BmpPress press) {
    final rest = BmpButton.restingTone(p, widget.tone);
    final quiet = rest == Colors.transparent;
    final fill = quiet ? rest : press.toneFor(p, rest);
    // The label colour is tied to the resting plate, not the pressed one: a
    // pressed plate only moves a little, and an ink that chased it would flicker.
    final ink = !widget.enabled ? p.muted : (quiet ? p.text : bmpOn(p, rest));
    return SizedBox(
      height: widget._height,
      child: BmpPlate(
        fill: fill,
        outline: quiet ? Colors.transparent : null,
        shadowOffset: quiet ? Offset.zero : press.shadowAt(BmpTokens.shadowOffsetSm),
        padding: widget._padding,
        squash: press.squash,
        child: _content(p, ink),
      ),
    );
  }

  Widget _content(BmpPalette p, Color ink) {
    final text = Text(
      widget.label,
      textAlign: TextAlign.center,
      overflow: TextOverflow.ellipsis,
      style: _labelStyle(p, ink),
    );
    if (widget.busy) {
      return Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          BmpSpinner(size: 18, color: ink),
          const SizedBox(width: BmpTokens.gapSm),
          Flexible(child: text),
        ],
      );
    }
    if (widget.icon == null) {
      return text;
    }
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        BmpGlyphIcon(
          glyph: widget.icon!,
          size: widget.size == BmpButtonSize.compact ? 16 : 19,
          color: ink,
          weight: 2.2,
        ),
        const SizedBox(width: BmpTokens.gapSm),
        Flexible(child: text),
      ],
    );
  }

  TextStyle _labelStyle(BmpPalette p, Color ink) =>
      (widget.size == BmpButtonSize.large ? BmpType.title(p) : BmpType.body(p)).copyWith(
        fontSize: switch (widget.size) {
          BmpButtonSize.compact => 14,
          BmpButtonSize.regular => 15,
          BmpButtonSize.large => 18,
        },
        fontWeight: FontWeight.w800,
        letterSpacing: 0.2,
        height: 1.1,
        color: ink,
      );
}

/// A confirm that needs a held press rather than a tap. The plate floods from the
/// left while the finger stays down and drains back when it leaves, and the label
/// inverts as the flood passes under it, so a quick tap cannot do the thing.
/// BMP uses it once, for stopping the hub.
class BmpHoldButton extends StatefulWidget {
  const BmpHoldButton({
    super.key,
    required this.label,
    required this.onConfirm,
    this.hold = const Duration(milliseconds: 900),
    this.expand = false,
    this.enabled = true,
    this.semanticLabel,
  });

  final String label;
  final VoidCallback? onConfirm;
  final Duration hold;
  final bool expand;
  final bool enabled;
  final String? semanticLabel;

  @override
  State<BmpHoldButton> createState() => _BmpHoldButtonState();
}

class _BmpHoldButtonState extends State<BmpHoldButton> with SingleTickerProviderStateMixin {
  late final AnimationController _fill = AnimationController(
    vsync: this,
    duration: widget.hold,
  );
  final GlobalKey<BmpFxLayerState> _fx = GlobalKey<BmpFxLayerState>();
  bool _cracked = false;

  @override
  void initState() {
    super.initState();
    _fill.addListener(_onValue);
    _fill.addStatusListener(_onStatus);
  }

  @override
  void didUpdateWidget(BmpHoldButton old) {
    super.didUpdateWidget(old);
    if (old.hold != widget.hold) {
      _fill.duration = widget.hold;
    }
  }

  @override
  void dispose() {
    _fill.dispose();
    super.dispose();
  }

  void _onValue() {
    if (_fill.value <= 0) {
      _cracked = false;
    } else if (!_cracked && _fill.value > 0.72) {
      _cracked = true;
      _fx.currentState?.fire(BmpFxKind.shards, align: const Alignment(0.75, -0.7));
    }
  }

  void _onStatus(AnimationStatus status) {
    if (status != AnimationStatus.completed) {
      return;
    }
    _fx.currentState?.fire(BmpFxKind.burst);
    _fx.currentState?.fire(BmpFxKind.zuza, align: const Alignment(-0.45, -0.8));
    _fill.value = 0;
    widget.onConfirm?.call();
  }

  void _start() {
    if (!widget.enabled || widget.onConfirm == null) {
      return;
    }
    _fill.forward(from: 0);
    _fx.currentState?.fire(BmpFxKind.lines);
  }

  void _end() {
    if (_fill.isAnimating) {
      _fill.reverse();
    }
  }

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final live = widget.enabled && widget.onConfirm != null;
    Widget core = BmpPressable(
      enabled: live,
      onPressStart: _start,
      onPressEnd: _end,
      low: 0.9,
      semanticLabel: widget.semanticLabel ?? widget.label,
      hint: 'Press and hold',
      builder: (context, press) => AnimatedBuilder(
        animation: _fill,
        builder: (context, _) => _plate(p, press, _fill.value, live),
      ),
    );
    core = BmpFxLayer(key: _fx, child: core);
    return widget.expand ? SizedBox(width: double.infinity, child: core) : core;
  }

  Widget _plate(BmpPalette p, BmpPress press, double v, bool live) {
    final flood = p.danger;
    return SizedBox(
      height: BmpButton.heightLarge,
      child: BmpPlate(
        fill: press.toneFor(p, p.surface),
        outline: live ? flood : null,
        border: BmpTokens.borderHeavy,
        shadowOffset: press.shadowAt(BmpTokens.shadowOffsetSm),
        padding: const EdgeInsets.symmetric(horizontal: 22),
        squash: press.squash,
        child: LayoutBuilder(
          builder: (context, box) {
            final w = box.maxWidth;
            final h = box.maxHeight.isFinite ? box.maxHeight : 44.0;
            Widget label(Color ink) => SizedBox(
                  width: w,
                  height: h,
                  child: Text(
                    widget.label,
                    textAlign: TextAlign.center,
                    overflow: TextOverflow.ellipsis,
                    style: BmpType.title(p).copyWith(
                      fontSize: 18,
                      fontWeight: FontWeight.w800,
                      letterSpacing: 0.2,
                      height: 1.1,
                      color: ink,
                    ),
                  ),
                );
            return Stack(
              children: [
                if (v > 0)
                  Positioned(
                    left: 0,
                    top: 0,
                    height: h,
                    width: w * v,
                    child: ClipRRect(
                      borderRadius: BorderRadius.circular(BmpTokens.radiusSm),
                      child: ColoredBox(color: flood),
                    ),
                  ),
                label(p.text),
                if (v > 0)
                  ClipRect(
                    child: SizedBox(
                      width: w * v,
                      height: h,
                      child: Align(
                        alignment: Alignment.centerLeft,
                        child: label(bmpOn(p, flood)),
                      ),
                    ),
                  ),
              ],
            );
          },
        ),
      ),
    );
  }
}

/// A square plate carrying only an icon. Always labelled, because an unlabelled
/// icon is invisible to a screen reader.
class BmpIconButton extends StatelessWidget {
  const BmpIconButton({
    super.key,
    required this.icon,
    required this.tooltip,
    this.onTap,
    this.size = BmpTokens.tapTarget,
    this.selected = false,
    this.enabled = true,
    this.focusNode,
  });

  final BmpGlyph icon;
  final String tooltip;
  final VoidCallback? onTap;
  final double size;
  final bool selected;
  final bool enabled;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Tooltip(
      message: tooltip,
      child: BmpPressable(
        enabled: enabled && onTap != null,
        onTap: onTap,
        focusNode: focusNode,
        semanticLabel: tooltip,
        low: 0.78,
        builder: (context, press) {
          final rest = selected ? p.accent : p.surface;
          final fill = press.toneFor(p, rest, depth: 0.7);
          final ink = !enabled ? p.muted : bmpOn(p, fill);
          return SizedBox(
            width: size,
            height: size,
            child: BmpPlate(
              fill: fill,
              outline: enabled ? null : p.muted,
              shadowOffset: press.shadowAt(BmpTokens.shadowOffsetSm),
              radius: BmpTokens.radiusSm,
              padding: EdgeInsets.zero,
              squash: press.squash,
              child: Center(
                child: BmpGlyphIcon(glyph: icon, size: size * 0.46, color: ink, weight: 2.2),
              ),
            ),
          );
        },
      ),
    );
  }
}

/// A sentence with a link in it: no plate, no shadow, an underline that only
/// appears on hover or focus. For the least important action on a screen.
class BmpTextButton extends StatelessWidget {
  const BmpTextButton({
    super.key,
    required this.label,
    required this.onTap,
    this.tone = BmpTextButtonTone.link,
    this.enabled = true,
    this.focusNode,
  });

  final String label;
  final VoidCallback? onTap;
  final BmpTextButtonTone tone;
  final bool enabled;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return BmpPressable(
      enabled: enabled && onTap != null,
      onTap: onTap,
      focusNode: focusNode,
      semanticLabel: label,
      low: 0.97,
      builder: (context, press) {
        final Color ink;
        if (!enabled) {
          ink = p.muted;
        } else if (press.focused) {
          ink = p.accent;
        } else {
          ink = tone == BmpTextButtonTone.muted ? p.muted : p.line;
        }
        return Padding(
          // Keeps the tap box at 48 dp even though the ink is one line of text.
          padding: const EdgeInsets.symmetric(vertical: 12, horizontal: 2),
          child: DefaultTextStyle(
            style: BmpType.body(p).copyWith(
              color: ink,
              fontWeight: FontWeight.w700,
              decoration: press.focused || press.hovered ? TextDecoration.underline : null,
              decorationColor: ink,
            ),
            child: Text(label, textAlign: TextAlign.center),
          ),
        );
      },
    );
  }
}

enum BmpTextButtonTone { link, muted }
