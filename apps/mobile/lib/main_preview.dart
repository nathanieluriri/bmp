// The preview entry point: every phone state, a theme switch, and nothing else.
// Run it with `flutter run -t lib/main_preview.dart`. `--dart-define=STAGE=12`
// opens on one state and `--dart-define=SHOT=1` hides the switcher, which is how
// a screenshot of a single screen gets taken without a finger in the picture.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'ui/phone_app.dart';
import 'ui/preview_data.dart';
import 'ui/view_models.dart';

void main() => runApp(const BmpPhonePreview());

const List<String> _themes = ['System', 'Dark', 'Light'];

class BmpPhonePreview extends StatefulWidget {
  const BmpPhonePreview({super.key});

  @override
  State<BmpPhonePreview> createState() => _BmpPreviewState();
}

class _BmpPreviewState extends State<BmpPhonePreview> {
  late int _stage;
  late int _theme;
  late BmpPhoneModel _model;
  final bool _chrome = const String.fromEnvironment('SHOT').isEmpty;

  @override
  void initState() {
    super.initState();
    final wanted = int.tryParse(const String.fromEnvironment('STAGE')) ?? 0;
    _stage = wanted.clamp(0, bmpPhoneStages.length - 1);
    final theme = const String.fromEnvironment('THEME').toLowerCase();
    _theme = switch (theme) {
      'light' => 2,
      'system' => 0,
      _ => 1,
    };
    _model = bmpPhoneStages[_stage].model;
  }

  ThemeMode get _mode => switch (_theme) {
        0 => ThemeMode.system,
        1 => ThemeMode.dark,
        _ => ThemeMode.light,
      };

  void _open(int index) {
    setState(() {
      _stage = index.clamp(0, bmpPhoneStages.length - 1);
      _model = bmpPhoneStages[_stage].model;
    });
  }

  void _set(BmpPhoneModel next) => setState(() => _model = next);

  @override
  Widget build(BuildContext context) {
    final shell = BmpPhoneShell(
      key: ValueKey('${_model.pane.name}-${_model.phase.name}'),
      model: _model,
      actions: bmpPreviewActions(_model, _set),
    );
    if (!_chrome) {
      return MaterialApp(
        title: 'BMP preview',
        debugShowCheckedModeBanner: false,
        themeMode: _mode,
        theme: BmpTheme.light(),
        darkTheme: BmpTheme.dark(),
        home: shell,
      );
    }
    return MaterialApp(
      title: 'BMP preview',
      debugShowCheckedModeBanner: false,
      themeMode: _mode,
      theme: BmpTheme.light(),
      darkTheme: BmpTheme.dark(),
      home: LayoutBuilder(
        builder: (context, bounds) {
          final wide = bounds.maxWidth >= 900;
          return Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(child: shell),
              if (wide)
                SizedBox(
                  width: 330,
                  child: _Switcher(
                    stage: _stage,
                    theme: _theme,
                    onStage: _open,
                    onTheme: (i) => setState(() => _theme = i),
                  ),
                )
              else
                _NarrowSwitcher(
                  stage: _stage,
                  theme: _theme,
                  onStage: _open,
                  onTheme: (i) => setState(() => _theme = i),
                ),
            ],
          );
        },
      ),
    );
  }
}

/// The rail on a wide window: the list, and what each entry is meant to prove.
class _Switcher extends StatelessWidget {
  const _Switcher({
    required this.stage,
    required this.theme,
    required this.onStage,
    required this.onTheme,
  });

  final int stage;
  final int theme;
  final ValueChanged<int> onStage;
  final ValueChanged<int> onTheme;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Container(
      decoration: BoxDecoration(
        color: p.surface,
        border: Border(left: BorderSide(color: p.line, width: BmpTokens.border)),
      ),
      padding: const EdgeInsets.all(BmpTokens.gap),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text('PHONE STATES', style: BmpType.label(p).copyWith(fontSize: 11)),
          const SizedBox(height: BmpTokens.gapSm),
          BmpPicker(
            label: 'Theme',
            options: _themes,
            index: theme,
            onChanged: onTheme,
          ),
          const SizedBox(height: BmpTokens.gap),
          Expanded(
            child: ListView.builder(
              itemCount: bmpPhoneStages.length,
              itemBuilder: (context, i) => Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: _StageTile(
                  index: i,
                  selected: i == stage,
                  onTap: () => onStage(i),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _StageTile extends StatelessWidget {
  const _StageTile({
    required this.index,
    required this.selected,
    required this.onTap,
  });

  final int index;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final stage = bmpPhoneStages[index];
    return BmpPressable(
      onTap: onTap,
      semanticLabel: stage.name,
      low: 0.98,
      builder: (context, press) => BmpPlate(
        fill: press.toneFor(p, selected ? p.raised : p.surface, depth: 0.4),
        outline: selected ? p.primary : null,
        radius: BmpTokens.radiusSm,
        border: selected ? BmpTokens.borderHeavy : BmpTokens.border,
        shadowOffset: Offset.zero,
        padding: const EdgeInsets.symmetric(
          horizontal: BmpTokens.gapSm,
          vertical: BmpTokens.gapSm,
        ),
        squash: press.squash,
        child: Row(
          children: [
            BmpGlyphIcon(glyph: bmpStageGlyph(stage), size: 18, color: p.muted),
            const SizedBox(width: BmpTokens.gapSm),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(stage.name, style: BmpType.body(p)),
                  if (stage.note != null)
                    Text(
                      stage.note!,
                      style: BmpType.meta(p).copyWith(color: p.muted),
                    ),
                ],
              ),
            ),
            Text(
              '$index',
              style: BmpType.mono(p).copyWith(fontSize: 11, color: p.muted),
            ),
          ],
        ),
      ),
    );
  }
}

/// On a phone the rail cannot fit, so the switcher is a strip with two arrows and
/// a sheet that holds the list.
class _NarrowSwitcher extends StatelessWidget {
  const _NarrowSwitcher({
    required this.stage,
    required this.theme,
    required this.onStage,
    required this.onTheme,
  });

  final int stage;
  final int theme;
  final ValueChanged<int> onStage;
  final ValueChanged<int> onTheme;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Container(
      width: 190,
      decoration: BoxDecoration(
        color: p.surface,
        border: Border(left: BorderSide(color: p.line, width: BmpTokens.border)),
      ),
      padding: const EdgeInsets.all(BmpTokens.gapSm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  bmpPhoneStages[stage].name,
                  style: BmpType.label(p),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              BmpIconButton(
                icon: BmpGlyph.back,
                tooltip: 'Previous state',
                size: 40,
                onTap: () => onStage(stage - 1),
              ),
              BmpIconButton(
                icon: BmpGlyph.forward,
                tooltip: 'Next state',
                size: 40,
                onTap: () => onStage(stage + 1),
              ),
            ],
          ),
          const SizedBox(height: BmpTokens.gapSm),
          BmpPicker(
            label: 'Theme',
            options: _themes,
            index: theme,
            onChanged: onTheme,
          ),
          const SizedBox(height: BmpTokens.gapSm),
          Expanded(
            child: ListView.builder(
              itemCount: bmpPhoneStages.length,
              itemBuilder: (context, i) => Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: _StageTile(
                  index: i,
                  selected: i == stage,
                  onTap: () => onStage(i),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
