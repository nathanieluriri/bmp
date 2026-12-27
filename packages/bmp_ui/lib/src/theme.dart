// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// Colours and type. Near-black surfaces and white controls; colour comes from the
/// device in use, and fades out at the top of the page.
library;

import 'package:flutter/material.dart';

abstract final class Look {
  static const page = Color(0xFF0F1112);
  static const card = Color(0xFF191C1D);
  static const raised = Color(0xFF272B2C);
  static const line = Color(0x14FFFFFF);
  static const ink = Color(0xFFF6F7F7);
  static const dim = Color(0xFFA9B0B1);
  static const paper = Color(0xFFFFFFFF);
  static const onPaper = Color(0xFF0F1112);
  static const accent = Color(0xFF63D9D4);
  static const onAccent = Color(0xFF06201F);
  static const warn = Color(0xFFFF9B85);

  static const teal = Color(0xFF0E7C7B);
  static const ember = Color(0xFFA3482F);

  static const _device = [
    teal,
    Color(0xFF8A3B5C),
    Color(0xFF2F5FA0),
    Color(0xFF9A5A1C),
    Color(0xFF5B4A9C),
    Color(0xFF3B7A45),
  ];

  /// The same device always gets the same colour.
  static Color of(String device) =>
      _device[device.codeUnits.fold(0, (n, c) => (n * 31 + c) & 0xFFFF) % _device.length];

  static const double radius = 14;

  static const _font = 'packages/bmp_ui/Figtree';

  static TextStyle _text(double size, double height, int weight, Color color,
          [double spacing = 0]) =>
      TextStyle(
        fontFamily: _font,
        fontSize: size,
        height: height,
        letterSpacing: spacing,
        fontWeight: FontWeight.values[weight ~/ 100 - 1],
        fontVariations: [FontVariation.weight(weight.toDouble())],
        color: color,
      );

  static final display = _text(32, 1.12, 800, ink, -0.8);
  static final title = _text(24, 1.2, 700, ink, -0.4);
  static final heading = _text(16, 1.3, 600, ink);
  static final body = _text(15, 1.45, 400, ink);
  static final small = _text(13, 1.4, 400, dim);
  static final digits = _text(34, 1.1, 700, ink)
      .copyWith(fontFeatures: const [FontFeature.tabularFigures()]);

  static ThemeData theme() {
    final base = ThemeData(
      useMaterial3: true,
      fontFamily: _font,
      colorScheme: ColorScheme.fromSeed(
        seedColor: teal,
        brightness: Brightness.dark,
      ).copyWith(
        primary: accent,
        onPrimary: onAccent,
        surface: page,
        onSurface: ink,
        onSurfaceVariant: dim,
        error: warn,
      ),
    );
    final outline = OutlineInputBorder(
      borderRadius: BorderRadius.circular(radius),
      borderSide: const BorderSide(color: line),
    );
    return base.copyWith(
      scaffoldBackgroundColor: page,
      splashFactory: NoSplash.splashFactory,
      popupMenuTheme: PopupMenuThemeData(
        color: raised,
        textStyle: body,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(radius)),
      ),
      inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: raised,
        hintStyle: body.copyWith(color: dim),
        contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 15),
        border: outline,
        enabledBorder: outline,
        focusedBorder:
            outline.copyWith(borderSide: const BorderSide(color: accent, width: 1.5)),
      ),
    );
  }
}
