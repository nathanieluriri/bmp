// ThemeData assembled from the tokens, so the framework's own plumbing (menus,
// scrollbars, text selection) wears this design rather than Material's.
//
// The widgets in this package never read `colorScheme`: they read `BmpPalette`.
// A scheme is still filled in because framework widgets do read it, and leaving
// it default would put Material purple on a BMP screen.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'palette.dart';
import 'tokens.dart';
import 'typography.dart';

abstract final class BmpTheme {
  static ThemeData dark() => build(Brightness.dark);
  static ThemeData light() => build(Brightness.light);

  static ThemeData build(Brightness brightness) {
    final p = BmpPalette.of(brightness);
    final text = BmpType.textTheme(p);
    return ThemeData(
      useMaterial3: true,
      brightness: brightness,
      canvasColor: p.bg,
      scaffoldBackgroundColor: p.bg,
      textTheme: text,
      primaryTextTheme: text,
      colorScheme: ColorScheme(
        brightness: brightness,
        primary: p.primary,
        onPrimary: p.onPrimary,
        secondary: p.accent,
        onSecondary: p.onAccent,
        error: p.danger,
        onError: p.surface,
        surface: p.surface,
        onSurface: p.text,
        outline: p.line,
        shadow: p.shadow,
        primaryContainer: p.raised,
        onPrimaryContainer: p.text,
        surfaceContainerHighest: p.raised,
        onSurfaceVariant: p.muted,
      ),
      // No ripple, no glow, no state layer. A press is drawn by the plate.
      splashFactory: NoSplash.splashFactory,
      highlightColor: Colors.transparent,
      splashColor: Colors.transparent,
      hoverColor: Colors.transparent,
      focusColor: Colors.transparent,
      materialTapTargetSize: MaterialTapTargetSize.padded,
      visualDensity: VisualDensity.standard,
      iconTheme: IconThemeData(size: 20, color: p.text),
      primaryIconTheme: IconThemeData(size: 20, color: p.onPrimary),
      scrollbarTheme: ScrollbarThemeData(
        radius: Radius.zero,
        thickness: WidgetStatePropertyAll(BmpTokens.gapSm),
        thumbColor: WidgetStatePropertyAll(p.line.withValues(alpha: 0.7)),
        trackColor: WidgetStatePropertyAll(Colors.transparent),
        interactive: true,
      ),
      tooltipTheme: TooltipThemeData(
        decoration: BoxDecoration(
          color: p.raised,
          border: Border.all(color: p.line, width: BmpTokens.border),
          borderRadius: BorderRadius.circular(BmpTokens.radiusSm),
        ),
        textStyle: BmpType.meta(p).copyWith(color: p.text),
        waitDuration: const Duration(milliseconds: 500),
      ),
      dialogTheme: DialogThemeData(
        backgroundColor: p.surface,
        surfaceTintColor: Colors.transparent,
        elevation: 0,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(BmpTokens.radius),
          side: BorderSide(color: p.line, width: BmpTokens.borderHeavy),
        ),
        titleTextStyle: BmpType.title(p),
        contentTextStyle: BmpType.body(p),
      ),
      cardTheme: CardThemeData(
        color: p.surface,
        surfaceTintColor: Colors.transparent,
        elevation: 0,
        shadowColor: p.shadow,
        margin: EdgeInsets.zero,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(BmpTokens.radius),
          side: BorderSide(color: p.line, width: BmpTokens.border),
        ),
      ),
      listTileTheme: ListTileThemeData(
        iconColor: p.muted,
        textColor: p.text,
        minVerticalPadding: BmpTokens.gap,
        contentPadding: const EdgeInsets.symmetric(horizontal: BmpTokens.inset),
      ),
      sliderTheme: SliderThemeData(
        trackHeight: BmpTokens.gapSm,
        activeTrackColor: p.primary,
        inactiveTrackColor: p.raised,
        thumbColor: p.surface,
        overlayColor: Colors.transparent,
        trackShape: const RectangularSliderTrackShape(),
      ),
      switchTheme: SwitchThemeData(
        thumbColor: WidgetStatePropertyAll(p.surface),
        trackColor: WidgetStatePropertyAll(p.raised),
        trackOutlineColor: WidgetStatePropertyAll(p.line),
      ),
      inputDecorationTheme: InputDecorationThemeData(
        filled: true,
        fillColor: p.raised,
        isDense: true,
        contentPadding: const EdgeInsets.symmetric(
          horizontal: BmpTokens.gap,
          vertical: BmpTokens.gap,
        ),
        hintStyle: BmpType.body(p).copyWith(color: p.muted),
        labelStyle: BmpType.label(p),
        enabledBorder: _fieldBorder(p.line),
        focusedBorder: _fieldBorder(p.primary, BmpTokens.borderHeavy),
        errorBorder: _fieldBorder(p.danger),
        focusedErrorBorder: _fieldBorder(p.danger, BmpTokens.borderHeavy),
        disabledBorder: _fieldBorder(p.muted.withValues(alpha: 0.5)),
        border: _fieldBorder(p.line),
      ),
      progressIndicatorTheme: ProgressIndicatorThemeData(
        color: p.primary,
        linearTrackColor: p.raised,
        circularTrackColor: p.raised,
      ),
      textSelectionTheme: TextSelectionThemeData(
        cursorColor: p.accent,
        selectionColor: p.primary.withValues(alpha: 0.34),
        selectionHandleColor: p.primary,
      ),
    );
  }

  static OutlineInputBorder _fieldBorder(Color color, [double width = BmpTokens.border]) {
    return OutlineInputBorder(
      borderRadius: BorderRadius.circular(BmpTokens.radiusSm),
      borderSide: BorderSide(color: color, width: width),
    );
  }
}

/// Registers the bundled faces directly from the asset bundle.
///
/// The font manifest is the primary mechanism and is declared in both app
/// pubspecs. This is the second door: a dependency package's family alias lands
/// on a `packages/bmp_ui/` prefixed name once merged, so an app that forgot the
/// re-declaration would silently render the test font. Returns the files it
/// actually loaded so a test can assert rather than hope.
Future<List<String>> loadBmpFonts() async {
  const candidates = [
    'assets/fonts',
    'packages/bmp_ui/assets/fonts',
  ];
  const faces = [
    'roboto-regular.ttf',
    'roboto-medium.ttf',
    'roboto-bold.ttf',
    'roboto-black.ttf',
  ];
  final loaded = <String>[];
  for (final dir in candidates) {
    var hit = 0;
    for (final face in faces) {
      final path = '$dir/$face';
      try {
        final data = await rootBundle.load(path);
        await ui.loadFontFromList(data.buffer.asUint8List(), fontFamily: BmpType.family);
        loaded.add(path);
        hit++;
      } on FlutterError {
        continue;
      } catch (_) {
        continue;
      }
    }
    if (hit == faces.length) {
      break;
    }
  }
  return loaded;
}
