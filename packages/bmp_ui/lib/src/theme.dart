// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// Colours and type, after the Sakuga VFX palette: two flat tones and an outline,
/// no gradients, and pink only where something needs attention.
library;

import 'package:flutter/material.dart';

class Sk {
  const Sk._({
    required this.page,
    required this.fill,
    required this.shade,
    required this.deep,
    required this.line,
    required this.ink,
    required this.dim,
    required this.track,
    required this.accent,
    required this.onDeep,
  });

  final Color page;
  final Color fill;
  final Color shade;
  final Color deep;
  final Color line;
  final Color ink;
  final Color dim;
  final Color track;
  final Color accent;
  final Color onDeep;

  static const light = Sk._(
    page: Color(0xFFF1EFFF),
    fill: Color(0xFFFFFFFF),
    shade: Color(0xFFB8B3FF),
    deep: Color(0xFF8F8DF7),
    line: Color(0xFF5A4FD8),
    ink: Color(0xFF1D1A4A),
    dim: Color(0xFF625D8C),
    track: Color(0xFFDDDCEF),
    accent: Color(0xFFD92B78),
    onDeep: Color(0xFF1D1A4A),
  );

  static const dark = Sk._(
    page: Color(0xFF15132F),
    fill: Color(0xFF242150),
    shade: Color(0xFF4A44A6),
    deep: Color(0xFF8F8DF7),
    line: Color(0xFF8F8DF7),
    ink: Color(0xFFF3F1FF),
    dim: Color(0xFFB3AEDB),
    track: Color(0xFF3A3670),
    accent: Color(0xFFFF7DB8),
    onDeep: Color(0xFF1D1A4A),
  );

  static const double radius = 15;
  static const double border = 2.4;

  static Sk of(BuildContext context) =>
      Theme.of(context).brightness == Brightness.dark ? dark : light;

  static ThemeData theme(Brightness brightness) {
    final sk = brightness == Brightness.dark ? dark : light;
    final scheme = ColorScheme.fromSeed(
      seedColor: sk.deep,
      brightness: brightness,
    ).copyWith(
      primary: sk.line,
      secondary: sk.deep,
      surface: sk.fill,
      onSurface: sk.ink,
      onSurfaceVariant: sk.dim,
      error: sk.accent,
      outline: sk.line,
    );
    final base = ThemeData(colorScheme: scheme, useMaterial3: true);
    final outline = OutlineInputBorder(
      borderRadius: BorderRadius.circular(radius),
      borderSide: BorderSide(color: sk.track, width: border),
    );
    return base.copyWith(
      scaffoldBackgroundColor: sk.page,
      splashFactory: NoSplash.splashFactory,
      textTheme: base.textTheme.apply(bodyColor: sk.ink, displayColor: sk.ink),
      popupMenuTheme: PopupMenuThemeData(
        color: sk.fill,
        elevation: 0,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(radius),
          side: BorderSide(color: sk.ink, width: border),
        ),
      ),
      inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: sk.fill,
        hintStyle: TextStyle(color: sk.dim),
        labelStyle: TextStyle(color: sk.dim),
        contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
        border: outline,
        enabledBorder: outline,
        focusedBorder: outline.copyWith(
          borderSide: BorderSide(color: sk.line, width: border),
        ),
      ),
    );
  }

  TextStyle get title =>
      TextStyle(fontSize: 22, height: 1.2, fontWeight: FontWeight.w900, color: ink);

  TextStyle get heading =>
      TextStyle(fontSize: 16, height: 1.3, fontWeight: FontWeight.w800, color: ink);

  TextStyle get body =>
      TextStyle(fontSize: 14, height: 1.4, fontWeight: FontWeight.w500, color: ink);

  TextStyle get small =>
      TextStyle(fontSize: 12.5, height: 1.4, fontWeight: FontWeight.w500, color: dim);

  TextStyle get digits => TextStyle(
        fontSize: 26,
        height: 1.1,
        fontWeight: FontWeight.w900,
        color: ink,
        fontFeatures: const [FontFeature.tabularFigures()],
      );
}
