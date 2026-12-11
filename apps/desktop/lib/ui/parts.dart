// The bits every PC screen repeats: the capped column, the state pill, the lead
// with one sentence under it, and the numbers block.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'view_models.dart';

/// A desktop page: one centered column that stops getting wider past a readable
/// measure, and scrolls instead. A window can be anything from 900 to 2560 dp.
class BmpPcBody extends StatelessWidget {
  const BmpPcBody({super.key, required this.children, this.maxWidth = 760});

  final List<Widget> children;
  final double maxWidth;

  @override
  Widget build(BuildContext context) {
    // Built eagerly, like the phone pages: a screen that constructs everything is
    // a screen a test and a screenshot can both read.
    return Center(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: maxWidth),
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(BmpTokens.inset),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final child in children) ...[child, const SizedBox(height: BmpTokens.gap)],
            ],
          ),
        ),
      ),
    );
  }
}

/// A heading plus the one sentence that explains it, and whatever the user has to
/// press on the right.
class BmpPcLead extends StatelessWidget {
  const BmpPcLead({
    super.key,
    required this.title,
    this.body,
    this.trailing,
    this.mark,
  });

  final String title;
  final String? body;
  final Widget? trailing;
  final BmpGlyph? mark;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Row(
      children: [
        if (mark != null) ...[
          BmpGlyphIcon(glyph: mark!, size: 28, color: p.line, weight: 2.2),
          const SizedBox(width: BmpTokens.gap),
        ],
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(title, style: BmpType.hero(p).copyWith(fontSize: 26)),
              if (body != null) ...[
                const SizedBox(height: 4),
                Text(body!, style: BmpType.body(p).copyWith(color: p.muted)),
              ],
            ],
          ),
        ),
        ?trailing,
      ],
    );
  }
}

/// A peer's state as a word and a shape, never as a colour alone.
class BmpPeerPill extends StatelessWidget {
  const BmpPeerPill({super.key, required this.phase, this.onTap});

  final BmpPeerPhase phase;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    return BmpStatusPill(label: phase.label, tone: phase.tone, shape: phase.shape, onTap: onTap);
  }
}

/// The three things that have to happen on a PC, as words a stepper can draw.
const List<String> bmpPcSteps = ['Start', 'Approve', 'Play'];

/// Which of the three a state of this hub is in.
int bmpPcStep(BmpPcModel m) {
  if (!m.running) {
    return 0;
  }
  if (m.requests.isNotEmpty) {
    return 1;
  }
  return 2;
}

/// A block of counters: label above, number below, wrapped so a narrow window
/// gets two columns instead of an overflow.
class BmpStatGrid extends StatelessWidget {
  const BmpStatGrid({super.key, required this.items, this.perRow = 4});

  final Map<String, String> items;

  /// Roughly how many across at full width; the wrap does what it can with less.
  final int perRow;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return LayoutBuilder(
      builder: (context, bounds) {
        final width = ((bounds.maxWidth - BmpTokens.gapSm * (perRow - 1)) / perRow)
            .clamp(120.0, double.infinity);
        return Wrap(
          spacing: BmpTokens.gapSm,
          runSpacing: BmpTokens.gap,
          children: [
            for (final entry in items.entries)
              SizedBox(
                width: width,
                child: BmpStat(
                  label: entry.key,
                  value: entry.value,
                  hint: '${entry.key} ${entry.value}',
                ),
              ),
            // A hairline under the block, so a card of numbers reads as one
            // group rather than four floating labels.
            SizedBox(width: bounds.maxWidth, child: Divider(color: p.line, height: 1, thickness: 1)),
          ],
        );
      },
    );
  }
}

/// Two words and a rule: the plain-language version of "the engine is fine".
class BmpOneLine extends StatelessWidget {
  const BmpOneLine({super.key, required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 5),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 150,
            child: Text(label, style: BmpType.label(p).copyWith(fontSize: 11, color: p.muted)),
          ),
          Expanded(child: Text(value, style: BmpType.mono(p).copyWith(fontSize: 14))),
        ],
      ),
    );
  }
}
