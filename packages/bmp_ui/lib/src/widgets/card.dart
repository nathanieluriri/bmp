// Putting things on a plate: the card, the row that names a device, the section
// label, and the small stat pairs the hub screen is made of.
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

/// A surface that holds content. [emphasis] is the one place the design allows
/// the heavier outline and the top light band, which is why the pairing card
/// looks like the hero of the screen and a settings group does not.
class BmpCard extends StatelessWidget {
  const BmpCard({
    super.key,
    required this.child,
    this.title,
    this.lead,
    this.trailing,
    this.emphasis = false,
    this.fill,
    this.padding = const EdgeInsets.all(BmpTokens.inset),
    this.onTap,
    this.fx,
    this.semanticLabel,
  });

  final Widget child;
  final String? title;
  final Widget? lead;
  final Widget? trailing;
  final bool emphasis;
  final Color? fill;
  final EdgeInsetsGeometry padding;
  final VoidCallback? onTap;

  /// A mark thrown when the pointer arrives. Cards on a picker are where this
  /// belongs; a card on a settings screen is not.
  final BmpFxKind? fx;
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    Widget plate(BmpPress press) => BmpPlate(
          fill: press.toneFor(p, fill ?? p.surface, depth: 0.5),
          radius: emphasis ? BmpTokens.radiusLg : BmpTokens.radius,
          border: emphasis ? BmpTokens.borderHeavy : BmpTokens.border,
          shadowOffset: press.shadowAt(emphasis ? BmpTokens.shadowOffset : BmpTokens.shadowOffsetSm),
          padding: padding,
          light: emphasis,
          squash: press.squash,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (title != null || lead != null || trailing != null)
                Padding(
                  padding: const EdgeInsets.only(bottom: BmpTokens.gapSm),
                  child: Row(
                    children: [
                      if (lead != null) ...[lead!, const SizedBox(width: BmpTokens.gapSm)],
                      if (title != null) Expanded(child: Text(title!, style: BmpType.title(p))),
                      ?trailing,
                    ],
                  ),
                ),
              child,
            ],
          ),
        );
    Widget card = onTap == null
        ? plate(BmpPress.rest())
        : BmpPressable(
            onTap: onTap,
            semanticLabel: semanticLabel ?? title,
            low: 0.965,
            builder: (context, press) => plate(press),
          );
    if (fx != null) {
      card = BmpFxLayer(child: _HoverMark(kind: fx!, onTap: onTap, child: card));
    }
    return Semantics(label: semanticLabel, child: card);
  }
}

/// Throws [kind] the frame the pointer enters, and not on every rebuild.
class _HoverMark extends StatefulWidget {
  const _HoverMark({required this.kind, required this.onTap, required this.child});

  final BmpFxKind kind;
  final VoidCallback? onTap;
  final Widget child;

  @override
  State<_HoverMark> createState() => _HoverMarkState();
}

class _HoverMarkState extends State<_HoverMark> {
  int _seen = 0;

  @override
  Widget build(BuildContext context) {
    final live = widget.onTap != null;
    return MouseRegion(
      onEnter: (_) => setState(() => _seen++),
      child: BmpFx(trigger: live ? _seen : 0, kind: widget.kind, child: widget.child),
    );
  }
}

/// A group under a small caps label. The rule is the ink line, not a shadow.
class BmpSection extends StatelessWidget {
  const BmpSection({super.key, required this.label, required this.children, this.trailing});

  final String label;
  final List<Widget> children;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(label.toUpperCase(), style: BmpType.label(p).copyWith(fontSize: 11)),
            ),
            ?trailing,
          ],
        ),
        const SizedBox(height: BmpTokens.gapSm),
        for (final (i, child) in children.indexed) ...[
          if (i > 0) const SizedBox(height: BmpTokens.gapSm),
          child,
        ],
      ],
    );
  }
}

/// One thing on the network: what it is, what state it is in, and what you can do
/// to it. Left glyph, name, sub-line, then the status, then the action.
class BmpDeviceRow extends StatelessWidget {
  const BmpDeviceRow({
    super.key,
    required this.name,
    this.sub,
    this.icon,
    this.lead,
    this.status,
    this.statusTone = BmpTone.neutral,
    this.health,
    this.level,
    this.selected = false,
    this.onTap,
    this.trailing,
    this.semanticLabel,
  });

  final String name;

  /// Address, last seen, or what it is doing. One line, muted.
  final String? sub;
  final BmpGlyph? icon;
  final Widget? lead;
  final String? status;
  final BmpTone statusTone;
  final BmpHealth? health;

  /// 0 to 1. Only set it for a device that is actually sending audio.
  final double? level;
  final bool selected;
  final VoidCallback? onTap;
  final Widget? trailing;
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final mark = lead ??
        CustomPaint(
          size: const Size(40, 40),
          painter: _DeviceGlyphPainter(
            icon: icon,
            p: p,
            hot: selected || statusTone != BmpTone.neutral,
          ),
        );
    return BmpPressable(
      enabled: onTap != null,
      onTap: onTap,
      low: 0.985,
      semanticLabel: semanticLabel ?? name,
      builder: (context, press) {
        final rest = selected ? p.raised : p.surface;
        return BmpPlate(
          fill: press.toneFor(p, rest, depth: 0.6),
          outline: selected ? p.accent : null,
          radius: BmpTokens.radiusSm,
          shadowOffset: press.shadowAt(BmpTokens.shadowOffsetSm),
          padding: const EdgeInsets.symmetric(horizontal: BmpTokens.gap, vertical: 10),
          squash: press.squash,
          child: Row(
            children: [
              mark,
              const SizedBox(width: BmpTokens.gap),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      name,
                      style: BmpType.body(p).copyWith(fontWeight: FontWeight.w700, fontSize: 16),
                      overflow: TextOverflow.ellipsis,
                    ),
                    if (sub != null)
                      Text(sub!, style: BmpType.meta(p).copyWith(fontSize: 12), overflow: TextOverflow.ellipsis),
                    if (level != null) ...[
                      const SizedBox(height: 6),
                      BmpAudioLevel(level: level!, height: 8, blocks: 18),
                    ],
                  ],
                ),
              ),
              // The tail keeps its natural size and the name gives way first, so
              // a row cannot ask for a long status word beside an action. The pill
              // is capped and truncates instead of pushing the row apart.
              if (health != null) ...[
                const SizedBox(width: BmpTokens.gapSm),
                BmpHealthGlyph(health: health!, showWord: sub == null && status == null),
              ],
              if (status != null) ...[
                const SizedBox(width: BmpTokens.gapSm),
                ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 120),
                  child: BmpStatusPill(label: status!, tone: statusTone),
                ),
              ],
              if (trailing != null) ...[const SizedBox(width: BmpTokens.gapSm), trailing!],
            ],
          ),
        );
      },
    );
  }
}

/// The little drawn device: a phone, a headphone, a speaker. Same ink width as
/// every other outline in the design, and an icon font is never required.
class _DeviceGlyphPainter extends CustomPainter {
  const _DeviceGlyphPainter({required this.icon, required this.p, required this.hot});

  final BmpGlyph? icon;
  final BmpPalette p;
  final bool hot;

  @override
  void paint(Canvas canvas, Size size) {
    final box = Rect.fromLTWH(2, 2, size.width - 5, size.height - 5);
    paintCel(
      canvas,
      box,
      p: p,
      fill: hot ? p.raised : p.bg,
      radius: BmpTokens.radiusSm,
      border: 2.2,
      shadowOffset: const Offset(2, 3),
    );
    final side = box.height * 0.62;
    paintGlyph(
      canvas,
      Rect.fromCenter(center: box.center, width: side, height: side),
      glyph: icon ?? BmpGlyph.phone,
      color: p.line,
    );
  }

  @override
  bool shouldRepaint(_DeviceGlyphPainter old) => old.icon != icon || old.p != p || old.hot != hot;
}

/// A number and what it is, in the mono style. The hub's stats strip is these.
class BmpStat extends StatelessWidget {
  const BmpStat({super.key, required this.label, required this.value, this.tone = BmpTone.neutral, this.hint});

  final String label;
  final String value;
  final BmpTone tone;
  final String? hint;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Semantics(
      label: hint == null ? '$label $value' : '$label $value, $hint',
      excludeSemantics: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(label.toUpperCase(), style: BmpType.label(p).copyWith(fontSize: 10)),
          const SizedBox(height: 2),
          Text(
            value,
            style: BmpType.mono(p).copyWith(
              color: tone == BmpTone.neutral ? p.text : p.toneOf(tone),
              fontSize: 15,
              fontWeight: FontWeight.w700,
            ),
          ),
        ],
      ),
    );
  }
}
