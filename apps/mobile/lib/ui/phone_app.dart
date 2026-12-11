// The phone's shell: a theme, one bar, and which body is up. main.dart is not
// touched by this package, so the preview drives this widget directly and the
// real app can do the same when it is ready to swap its page out.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'live_screen.dart';
import 'pair_screen.dart';
import 'settings_screen.dart';
import 'view_models.dart';
import 'welcome_screen.dart';

class BmpPhoneApp extends StatelessWidget {
  const BmpPhoneApp({
    super.key,
    required this.model,
    required this.actions,
    this.mode = ThemeMode.system,
    this.motionScale,
  });

  final BmpPhoneModel model;
  final BmpPhoneActions actions;
  final ThemeMode mode;

  /// Only the screenshot runner pins this. A real phone follows the system.
  final double? motionScale;

  @override
  Widget build(BuildContext context) {
    Widget shell = BmpPhoneShell(model: model, actions: actions);
    if (motionScale != null) {
      shell = BmpMotion.pinned(scale: motionScale!, child: shell);
    }
    return MaterialApp(
      title: 'BMP',
      debugShowCheckedModeBanner: false,
      themeMode: mode,
      theme: BmpTheme.light(),
      darkTheme: BmpTheme.dark(),
      home: shell,
    );
  }
}

/// The bar and the body. No bottom navigation, because a phone running a
/// transmitter has one job and the bar is where the escape hatch lives.
class BmpPhoneShell extends StatelessWidget {
  const BmpPhoneShell({super.key, required this.model, required this.actions});

  final BmpPhoneModel model;
  final BmpPhoneActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final offHome = model.pane != BmpPane.home;
    final bridge = _bridgeErrors();
    // The gallery is a page of the design system, not of the product, and it
    // already brings its own bar.
    if (model.pane == BmpPane.gallery) {
      return Scaffold(
        backgroundColor: p.bg,
        body: BmpGalleryScreen(onBack: actions.onBack),
      );
    }
    return Scaffold(
      backgroundColor: p.bg,
      body: Column(
        children: [
          SafeArea(
            bottom: false,
            child: _PhoneBar(
              title: _title(),
              sub: _sub(),
              showBack: offHome,
              onBack: actions.onBack,
              onSettings: offHome ? null : actions.onOpenSettings,
            ),
          ),
          ...bridge,
          Expanded(child: _body()),
        ],
      ),
    );
  }

  /// A bridge that will not load leaves every pane useless, so the complaint
  /// belongs above them rather than inside one.
  List<Widget> _bridgeErrors() {
    final error = model.bridgeError;
    if (error == null) {
      return const <Widget>[];
    }
    return <Widget>[
      Padding(
        padding: const EdgeInsets.all(BmpTokens.gapSm),
        child: BmpBanner(
          key: const Key('startup-error'),
          title: 'No sender engine',
          body: error,
          tone: BmpTone.danger,
        ),
      ),
    ];
  }

  Widget _body() => switch (model.pane) {
        BmpPane.welcome => BmpWelcomeScreen(model: model, actions: actions),
        BmpPane.settings || BmpPane.advanced => BmpSettingsScreen(model: model, actions: actions),
        BmpPane.gallery => const SizedBox.shrink(),
        BmpPane.home => switch (model.phase) {
            BmpPhase.connected || BmpPhase.streaming || BmpPhase.reconnecting =>
              BmpLiveScreen(model: model, actions: actions),
            _ => BmpPairScreen(model: model, actions: actions),
          },
      };

  String _title() => switch (model.pane) {
        BmpPane.welcome => 'BMP',
        BmpPane.gallery => 'Components',
        BmpPane.settings => 'Settings',
        BmpPane.advanced => 'Advanced',
        BmpPane.home => switch (model.phase) {
            BmpPhase.idle || BmpPhase.searching => 'Find a PC',
            BmpPhase.comparingCode || BmpPhase.waitingForApproval => 'Pairing',
            BmpPhase.refused || BmpPhase.ended => 'Not sending',
            _ => 'Sending',
          },
      };

  String? _sub() {
    final live = switch (model.phase) {
      BmpPhase.connected || BmpPhase.streaming || BmpPhase.reconnecting => true,
      _ => false,
    };
    if (model.pane == BmpPane.home && live && model.hubName != null) {
      return model.hubName;
    }
    return null;
  }
}

/// The bar is a plate with a rule under it: a word on the left, a mark on the
/// right, and nothing that scrolls.
class _PhoneBar extends StatelessWidget {
  const _PhoneBar({
    required this.title,
    required this.showBack,
    required this.onBack,
    required this.onSettings,
    this.sub,
  });

  final String title;
  final String? sub;
  final bool showBack;
  final VoidCallback? onBack;
  final VoidCallback? onSettings;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Container(
      constraints: const BoxConstraints(minHeight: 56),
      padding: const EdgeInsets.symmetric(horizontal: BmpTokens.gapSm),
      decoration: BoxDecoration(
        color: p.surface,
        border: Border(bottom: BorderSide(color: p.line, width: BmpTokens.border)),
      ),
      child: Row(
        children: [
          SizedBox(
            width: 44,
            child: showBack
                ? BmpIconButton(
                    icon: BmpGlyph.back,
                    tooltip: 'Back',
                    size: 40,
                    onTap: onBack,
                  )
                : const BmpGlyphIcon(glyph: BmpGlyph.sound, size: 20),
          ),
          Expanded(
            child: Column(
              mainAxisAlignment: MainAxisAlignment.center,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(title, style: BmpType.title(p).copyWith(fontSize: 17)),
                if (sub != null)
                  Text(
                    sub!,
                    style: BmpType.meta(p).copyWith(color: p.muted),
                    overflow: TextOverflow.ellipsis,
                  ),
              ],
            ),
          ),
          SizedBox(
            width: 44,
            child: onSettings == null
                ? null
                : Align(
                    alignment: Alignment.centerRight,
                    child: BmpIconButton(
                      key: const Key('open-settings'),
                      icon: BmpGlyph.settings,
                      tooltip: 'Settings',
                      size: 40,
                      onTap: onSettings,
                    ),
                  ),
          ),
        ],
      ),
    );
  }
}
