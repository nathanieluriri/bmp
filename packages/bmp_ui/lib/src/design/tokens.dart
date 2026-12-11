// Geometry, spacing and timing. The numbers and where each came from are in
// docs/DESIGN.md section 2.
import 'package:flutter/rendering.dart';

/// Fixed design values. Everything here is a physical dp, not a scaled one: the
/// language is meant to look the same on a phone and a desktop window, and only
/// type scales with the user's setting.
abstract final class BmpTokens {
  /// Plate corner radius. The reference draws at 15 px on a 1x page.
  static const double radius = 14;

  /// Inner plates, pills, chips, code digits.
  static const double radiusSm = 9;

  /// A pairing card or a hero plate, the two places the reference goes heavier.
  static const double radiusLg = 18;

  /// Ink outline width for ordinary controls.
  static const double border = 2.4;

  /// Ink outline width for the pairing card and full-screen states.
  static const double borderHeavy = 3.2;

  /// Depth at rest. A solid shape offset down and right, never a blur.
  static const Offset shadowOffset = Offset(5, 6);

  /// Depth for a small control: an icon button, a pill, a code digit.
  static const Offset shadowOffsetSm = Offset(3, 4);

  /// Depth while pressed. The plate falls toward its shadow, which is the part
  /// of a press that reads as contact.
  static const Offset shadowOffsetPressed = Offset(2, 2);

  static const double gap = 12;
  static const double gapSm = 8;
  static const double gapLg = 20;
  static const double inset = 16;

  /// Floor for every interactive bound, whether or not the ink is that big.
  static const double tapTarget = 48;

  /// The widest a screen's content column gets on a desktop window.
  static const double maxColumn = 680;

  /// Focus ring: 2.5 dp at 3 dp offset, outside the plate so the shadow cannot
  /// eat it. Matches the reference's `:focus-visible`.
  static const double focusRing = 2.5;
  static const double focusOffset = 3;

  // Durations. The four names are the four beats of a reaction.
  static const Duration press = Duration(milliseconds: 90);
  static const Duration hit = Duration(milliseconds: 130);
  static const Duration settle = Duration(milliseconds: 320);
  static const Duration enter = Duration(milliseconds: 260);
  static const Duration leave = Duration(milliseconds: 180);

  /// How long a toast, banner or effect word stays up.
  static const Duration dwell = Duration(milliseconds: 2400);

  /// The meter needs about ten reads a second, not the hundred a callback fires.
  static const Duration meterTick = Duration(milliseconds: 90);
}
