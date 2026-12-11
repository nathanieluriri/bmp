// The type scale, built on the bundled BmpSans family.
//
// A family alias is used rather than "Roboto" so the theme states which faces it
// is depending on: the package owns four weights of one file each, and nothing
// falls back to whatever the host happens to have installed. The alias is
// registered from the files by `loadBmpFonts` rather than only by the merged font
// manifest, because the path a dependency package's font lands on differs between
// an app build and this package's own tests.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:flutter/material.dart';

import 'palette.dart';

abstract final class BmpType {
  static const String family = 'BmpSans';

  /// Display: the six-digit pairing code, and nothing else.
  static TextStyle display(BmpPalette p) => base(p).copyWith(
        fontSize: 44,
        fontWeight: FontWeight.w900,
        letterSpacing: 2,
        height: 1.05,
        color: p.text,
      );

  /// A screen's one big line.
  static TextStyle hero(BmpPalette p) => base(p).copyWith(
        fontSize: 26,
        fontWeight: FontWeight.w800,
        letterSpacing: -0.2,
        height: 1.2,
        color: p.text,
      );

  static TextStyle title(BmpPalette p) => base(p).copyWith(
        fontSize: 18,
        fontWeight: FontWeight.w700,
        height: 1.25,
        color: p.text,
      );

  /// Section labels and status words. Always uppercase at the call site, which is
  /// what makes a status read as a status.
  static TextStyle label(BmpPalette p) => base(p).copyWith(
        fontSize: 12,
        fontWeight: FontWeight.w800,
        letterSpacing: 1.4,
        height: 1.1,
        color: p.muted,
      );

  static TextStyle body(BmpPalette p) => base(p).copyWith(
        fontSize: 15,
        fontWeight: FontWeight.w400,
        height: 1.45,
        color: p.text,
      );

  static TextStyle meta(BmpPalette p) => base(p).copyWith(
        fontSize: 13,
        fontWeight: FontWeight.w500,
        height: 1.35,
        color: p.muted,
      );

  /// Addresses, fingerprints, counters. Tabular so a climbing packet count does
  /// not shove the line beside it around.
  static TextStyle mono(BmpPalette p) => base(p).copyWith(
        fontSize: 13,
        fontWeight: FontWeight.w400,
        letterSpacing: 0.2,
        height: 1.35,
        color: p.muted,
        fontFeatures: const [FontFeature.tabularFigures()],
      );

  static TextStyle base(BmpPalette p) => TextStyle(
        fontFamily: family,
        fontFamilyFallback: const ['sans-serif', 'Segoe UI', 'Helvetica'],
        color: p.text,
      );

  /// The full Material text theme, so anything the framework still draws itself
  /// (a menu, a snackbar) inherits this scale instead of Material's.
  static TextTheme textTheme(BmpPalette p) => TextTheme(
        displayLarge: display(p),
        displayMedium: display(p).copyWith(fontSize: 34),
        displaySmall: hero(p),
        headlineLarge: hero(p),
        headlineMedium: hero(p).copyWith(fontSize: 22),
        headlineSmall: title(p),
        titleLarge: title(p),
        titleMedium: title(p).copyWith(fontSize: 16),
        titleSmall: label(p),
        bodyLarge: body(p).copyWith(fontSize: 16),
        bodyMedium: body(p),
        bodySmall: meta(p),
        labelLarge: label(p).copyWith(color: p.text),
        labelMedium: label(p),
        labelSmall: label(p).copyWith(fontSize: 11),
      );
}
