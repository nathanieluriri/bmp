// The bits every phone screen repeats: the scrolling column, the state pill, and
// the heading with one sentence under it.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'view_models.dart';

/// A phone page: one column, inset edges, room to scroll clear of a system bar.
class BmpPhoneBody extends StatelessWidget {
  const BmpPhoneBody({super.key, required this.children, this.bottom = 32});

  final List<Widget> children;
  final double bottom;

  @override
  Widget build(BuildContext context) {
    // A plain scrollable column rather than a list: these pages hold a dozen
    // widgets, and a screen that builds everything is a screen a test can read.
    return SingleChildScrollView(
      padding: EdgeInsets.fromLTRB(BmpTokens.inset, BmpTokens.gap, BmpTokens.inset, bottom),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final child in children) ...[child, const SizedBox(height: BmpTokens.gap)],
        ],
      ),
    );
  }
}

/// The state as a word and a shape. Health is never carried by colour alone, so
/// the pill takes the phase's own shape.
class BmpPhasePill extends StatelessWidget {
  const BmpPhasePill({super.key, required this.phase, this.onTap});

  final BmpPhase phase;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    return BmpStatusPill(
      label: phase.label,
      tone: phase.tone,
      shape: phase.shape,
      onTap: onTap,
    );
  }
}

/// A heading with one sentence under it, which is the whole information budget of
/// a phone screen: one thing to know, then one thing to do.
class BmpLead extends StatelessWidget {
  const BmpLead({
    super.key,
    required this.title,
    this.body,
    this.trailing,
    this.mark,
  });

  final String title;
  final String? body;
  final Widget? trailing;

  /// A mark that goes in front of the title, for the states that are about a
  /// device rather than a verb.
  final BmpGlyph? mark;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Row(
      children: [
        if (mark != null) ...[
          BmpGlyphIcon(glyph: mark!, size: 26, color: p.line, weight: 2.2),
          const SizedBox(width: BmpTokens.gap),
        ],
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(title, style: BmpType.hero(p).copyWith(fontSize: 24)),
              if (body != null) ...[
                const SizedBox(height: 4),
                Text(body!, style: BmpType.body(p).copyWith(color: p.muted)),
              ],
            ],
          ),
        ),
        if (trailing != null) ...[
          const SizedBox(width: BmpTokens.gapSm),
          trailing!,
        ],
      ],
    );
  }
}

/// The three steps of getting sound out of a phone, used as a stepper on the
/// pairing screens and as the names the state switcher lists.
const List<String> bmpPhoneSteps = ['Find', 'Pair', 'Sound'];

/// Which of the three steps a phase is in.
int bmpPhoneStep(BmpPhase phase) => switch (phase) {
      BmpPhase.idle || BmpPhase.searching => 0,
      BmpPhase.connecting ||
      BmpPhase.comparingCode ||
      BmpPhase.waitingForApproval ||
      BmpPhase.refused ||
      BmpPhase.ended =>
        1,
      BmpPhase.connected || BmpPhase.streaming || BmpPhase.reconnecting => 2,
    };
