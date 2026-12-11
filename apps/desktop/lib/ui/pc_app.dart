// The PC shell: a rail, a bar, and whichever pane is up. main.dart is untouched,
// so the preview drives this directly and the app can do the same later.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'devices_screen.dart';
import 'hub_screen.dart';
import 'settings_screen.dart';
import 'view_models.dart';
import 'welcome_screen.dart';

class BmpPcApp extends StatelessWidget {
  const BmpPcApp({
    super.key,
    required this.model,
    required this.actions,
    this.mode = ThemeMode.system,
    this.motionScale,
  });

  final BmpPcModel model;
  final BmpPcActions actions;
  final ThemeMode mode;

  /// Only the screenshot runner pins this. A real PC follows the system.
  final double? motionScale;

  @override
  Widget build(BuildContext context) {
    Widget shell = BmpPcShell(model: model, actions: actions);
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

/// The rail and the body. A window can be narrow, so the rail is a column at
/// 900 dp and above and a strip of icons below that.
class BmpPcShell extends StatelessWidget {
  const BmpPcShell({super.key, required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  static const double railBreakpoint = 900;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    if (model.pane == BmpPane.gallery) {
      return Scaffold(
        backgroundColor: p.bg,
        body: BmpGalleryScreen(onBack: actions.onBack),
      );
    }
    return Scaffold(
      backgroundColor: p.bg,
      body: LayoutBuilder(
        builder: (context, bounds) {
          final wide = bounds.maxWidth >= railBreakpoint;
          return Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (wide)
                _Rail(model: model, actions: actions)
              else
                _TopStrip(model: model, actions: actions),
              Expanded(
                child: Column(
                  children: [
                    if (!wide) const SizedBox(height: BmpTokens.gapSm),
                    // Every pane, because a missing engine stops all of them.
                    if (model.bridgeError != null)
                      Padding(
                        padding: const EdgeInsets.fromLTRB(BmpTokens.gap, 0, BmpTokens.gap, BmpTokens.gapSm),
                        child: BmpBanner(
                          key: const Key('startup-error'),
                          title: 'No audio engine',
                          body: model.bridgeError!,
                          tone: BmpTone.danger,
                          actionLabel: 'Try again',
                          onAction: actions.onStart,
                        ),
                      ),
                    Expanded(child: _body()),
                  ],
                ),
              ),
            ],
          );
        },
      ),
    );
  }

  Widget _body() => switch (model.pane) {
        BmpPane.welcome => BmpWelcomeScreen(model: model, actions: actions),
        BmpPane.devices => BmpDevicesScreen(model: model, actions: actions),
        BmpPane.settings || BmpPane.advanced => BmpSettingsScreen(model: model, actions: actions),
        _ => BmpHubScreen(model: model, actions: actions),
      };
}

/// Where a PC app spends its width: the rail says what exists, the badge says
/// when something needs an answer.
class _Rail extends StatelessWidget {
  const _Rail({required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Container(
      width: 210,
      decoration: BoxDecoration(
        color: p.surface,
        border: Border(right: BorderSide(color: p.line, width: BmpTokens.border)),
      ),
      padding: const EdgeInsets.all(BmpTokens.gapSm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Padding(
            padding: EdgeInsets.fromLTRB(6, 6, 6, BmpTokens.gap),
            child: Row(
              children: [
                BmpGlyphIcon(glyph: BmpGlyph.sound, size: 22),
                SizedBox(width: BmpTokens.gapSm),
                Text('BMP', style: TextStyle(fontWeight: FontWeight.w900, fontSize: 18)),
              ],
            ),
          ),
          for (final entry in _entries())
            _RailButton(
              key: Key('nav-${entry.$3.name}'),
              glyph: entry.$1,
              label: entry.$2,
              pane: entry.$3,
              up: model.pane == entry.$3 ||
                  (entry.$3 == BmpPane.settings && model.pane == BmpPane.advanced),
              badge: entry.$4,
              onTap: entry.$5,
            ),
          const Spacer(),
          if (model.running)
            Padding(
              padding: const EdgeInsets.fromLTRB(6, 0, 6, BmpTokens.gapSm),
              child: BmpStatusPill(
                label: model.streamingCount > 0 ? '${model.streamingCount} playing' : 'Listening',
                tone: model.streamingCount > 0 ? BmpTone.great : BmpTone.good,
                shape: BmpPillShape.ring,
              ),
            ),
        ],
      ),
    );
  }

  /// The label, the mark, the pane it opens, and what to badge it with.
  List<(BmpGlyph, String, BmpPane, int, VoidCallback?)> _entries() {
    return [
      (BmpGlyph.desktop, 'Hub', BmpPane.hub, model.requests.length, actions.onBack ?? actions.onStart),
      (BmpGlyph.phone, 'Phones', BmpPane.devices, 0, actions.onOpenDevices),
      (BmpGlyph.settings, 'Settings', BmpPane.settings, 0, actions.onOpenSettings),
      if (model.features.gallery)
        (BmpGlyph.check, 'Components', BmpPane.gallery, 0, actions.onOpenGallery),
    ];
  }
}

class _RailButton extends StatelessWidget {
  const _RailButton({
    super.key,
    required this.glyph,
    required this.label,
    required this.pane,
    required this.up,
    required this.badge,
    required this.onTap,
  });

  final BmpGlyph glyph;
  final String label;
  final BmpPane pane;
  final bool up;
  final int badge;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: BmpPressable(
        onTap: onTap,
        semanticLabel: label,
        low: 0.98,
        builder: (context, press) => BmpPlate(
          fill: up ? p.raised : press.toneFor(p, p.surface, depth: 0.3),
          outline: up ? p.primary : null,
          radius: BmpTokens.radiusSm,
          border: up ? BmpTokens.borderHeavy : BmpTokens.border,
          shadowOffset: press.shadowAt(BmpTokens.shadowOffsetSm),
          squash: press.squash,
          padding: const EdgeInsets.symmetric(horizontal: BmpTokens.gapSm, vertical: 10),
          child: Row(
            children: [
              BmpGlyphIcon(glyph: glyph, size: 20, color: up ? p.primary : p.muted),
              const SizedBox(width: BmpTokens.gapSm),
              Expanded(
                child: Text(
                  label,
                  style: BmpType.body(p).copyWith(color: up ? p.text : p.muted),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              if (badge > 0)
                Semantics(
                  label: '$badge waiting',
                  child: BmpPlate(
                    key: Key('badge-${pane.name}'),
                    fill: p.toneOf(BmpTone.weak),
                    radius: 999,
                    border: 0,
                    shadowOffset: Offset.zero,
                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
                    child: Text(
                      '$badge',
                      // Same rule as the strip: a filled tone carries the page
                      // colour, not the ink.
                      style: BmpType.label(p).copyWith(fontSize: 11, color: p.bg),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Below the breakpoint the rail lies down. Same buttons, same badges.
class _TopStrip extends StatelessWidget {
  const _TopStrip({required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    Widget cell(BmpGlyph glyph, String tooltip, VoidCallback? onTap, {bool up = false, int badge = 0}) {
      return Stack(
        children: [
          BmpIconButton(icon: glyph, tooltip: tooltip, onTap: onTap, selected: up, size: 44),
          if (badge > 0)
            Positioned(
              right: 2,
              top: 2,
              child: BmpPlate(
                fill: p.toneOf(BmpTone.weak),
                radius: 999,
                padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                child: Text(
                  '$badge',
                  // The badge is a filled tone, so its text is the page colour:
                  // dark ink on the light theme's amber, near-white on the dark
                  // theme's.
                  style: BmpType.label(p).copyWith(fontSize: 10, color: p.bg),
                ),
              ),
            ),
        ],
      );
    }

    return Container(
      decoration: BoxDecoration(
        color: p.surface,
        border: Border(bottom: BorderSide(color: p.line, width: BmpTokens.border)),
      ),
      padding: const EdgeInsets.symmetric(horizontal: BmpTokens.gapSm, vertical: 6),
      child: Row(
        children: [
          const BmpGlyphIcon(glyph: BmpGlyph.sound, size: 20),
          const SizedBox(width: BmpTokens.gapSm),
          cell(BmpGlyph.desktop, 'Hub', actions.onBack, up: model.pane == BmpPane.hub, badge: model.requests.length),
          cell(BmpGlyph.phone, 'Phones', actions.onOpenDevices, up: model.pane == BmpPane.devices),
          cell(
            BmpGlyph.settings,
            'Settings',
            actions.onOpenSettings,
            up: model.pane == BmpPane.settings || model.pane == BmpPane.advanced,
          ),
          if (model.features.gallery)
            cell(BmpGlyph.check, 'Components', actions.onOpenGallery, up: model.pane == BmpPane.gallery),
        ],
      ),
    );
  }
}
