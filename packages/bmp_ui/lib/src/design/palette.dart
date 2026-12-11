// The colour tokens, exactly as specified in docs/DESIGN.md.
//
// Nothing in the package may use a `ColorScheme` field as a design decision.
// Widgets read `BmpPalette.of(context)` and get one of these names, so a colour
// change is one edit here rather than a hunt through the widget tree.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:flutter/material.dart';

/// One resolved colour set for one brightness.
@immutable
class BmpPalette {
  const BmpPalette({
    required this.brightness,
    required this.bg,
    required this.surface,
    required this.raised,
    required this.text,
    required this.muted,
    required this.line,
    required this.primary,
    required this.onPrimary,
    required this.accent,
    required this.onAccent,
    required this.great,
    required this.good,
    required this.weak,
    required this.danger,
    required this.shadow,
  });

  final Brightness brightness;

  /// Screen background.
  final Color bg;

  /// Cards, plates, sheets.
  final Color surface;

  /// The light tone of a cel-shaded fill, pressed plates, track fill.
  final Color raised;

  final Color text;

  /// Secondary lines and labels. Also the effect shadow tone.
  final Color muted;

  /// Every ink outline and rule.
  final Color line;

  final Color primary;
  final Color onPrimary;

  /// Wedges, needles, the confirm check, the impact word.
  final Color accent;
  final Color onAccent;

  /// Health and status colours. Each carries a shape as well, so none of them is
  /// the only thing saying what a row means.
  final Color great;
  final Color good;
  final Color weak;
  final Color danger;

  /// The flat hard offset under a plate. Never a blur.
  final Color shadow;

  bool get isDark => brightness == Brightness.dark;

  static const BmpPalette dark = BmpPalette(
    brightness: Brightness.dark,
    bg: Color(0xFF121021),
    surface: Color(0xFF1C1932),
    raised: Color(0xFF262243),
    text: Color(0xFFF4F1FF),
    muted: Color(0xFFB4ADD6),
    line: Color(0xFF8E82D9),
    primary: Color(0xFFA996FF),
    onPrimary: Color(0xFF16112E),
    accent: Color(0xFFFF7AB6),
    onAccent: Color(0xFF2A0A1A),
    great: Color(0xFF5BE3A8),
    good: Color(0xFF8FD3FF),
    weak: Color(0xFFFFC861),
    danger: Color(0xFFFF7A7A),
    shadow: Color(0xFF262243),
  );

  static const BmpPalette light = BmpPalette(
    brightness: Brightness.light,
    bg: Color(0xFFFBFAFF),
    surface: Color(0xFFFFFFFF),
    raised: Color(0xFFF1EEFD),
    text: Color(0xFF1B1733),
    muted: Color(0xFF575078),
    line: Color(0xFF6B5BC4),
    primary: Color(0xFF5B45D6),
    onPrimary: Color(0xFFFFFFFF),
    accent: Color(0xFFC4246F),
    onAccent: Color(0xFFFFFFFF),
    great: Color(0xFF0F7A52),
    good: Color(0xFF1668A8),
    weak: Color(0xFF8A5A00),
    danger: Color(0xFFBF2B2B),
    shadow: Color(0xFFE4DEF8),
  );

  static BmpPalette of(Brightness b) => b == Brightness.dark ? dark : light;

  static BmpPalette from(BuildContext context) =>
      of(Theme.of(context).brightness);

  /// The colour a status or health word is drawn in.
  Color toneOf(BmpTone tone) => switch (tone) {
        BmpTone.great => great,
        BmpTone.good => good,
        BmpTone.weak => weak,
        BmpTone.danger => danger,
        BmpTone.neutral => muted,
      };
}

/// The four states a status pill, banner or health glyph can report, plus a
/// neutral one for "no news yet".
enum BmpTone { great, good, weak, danger, neutral }

/// The palette for the ambient theme. Shorter than reaching through
/// `Theme.of(context).brightness` at every call site.
BmpPalette bmpPalette(BuildContext context) => BmpPalette.of(Theme.of(context).brightness);

/// The readable ink for a plate filled with [tone]. The specified palette only
/// names two on-colors, so this decides which one a given fill takes instead of
/// letting each widget guess.
Color bmpOn(BmpPalette p, Color tone) {
  if (tone == p.accent || tone == p.danger) {
    return p.onAccent;
  }
  if (tone == p.primary || tone == p.good || tone == p.great || tone == p.weak) {
    return p.onPrimary;
  }
  // Everything else is a surface: a card, a plate, a background. Neither named
  // on-color is meant for those (both are dark in the dark theme, both are white
  // in the light one), so the ink comes from the text pair, which is designed
  // against both ends of the ramp.
  final light = bmpContrast(tone, BmpPalette.light.text);
  final dark = bmpContrast(tone, BmpPalette.dark.text);
  return light >= dark ? BmpPalette.light.text : BmpPalette.dark.text;
}

/// Relative luminance, 0 to 1. Delegates to the framework so the transfer
/// function cannot drift from the one Flutter itself renders with.
double bmpLuminance(Color c) => c.computeLuminance();

/// WCAG contrast ratio between two colours, 1 to 21.
double bmpContrast(Color a, Color b) {
  final la = bmpLuminance(a);
  final lb = bmpLuminance(b);
  final hi = la > lb ? la : lb;
  final lo = la > lb ? lb : la;
  return (hi + 0.05) / (lo + 0.05);
}
