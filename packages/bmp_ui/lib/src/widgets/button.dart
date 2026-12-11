// Buttons. One press, one plate, four tones, three label sizes.
//
// A button never animates by itself. It squashes when a finger or a click lands
// on it, it shows a ring when the keyboard is on it, and otherwise it sits still.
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
