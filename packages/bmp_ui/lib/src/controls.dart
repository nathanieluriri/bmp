// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The controls both apps are made of.
library;

import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'art.dart';
import 'effects.dart';
import 'glass.dart';
import 'motion.dart';
import 'theme.dart';

/// Gives way a little under the finger. Works with keyboard and screen readers.
class Pressable extends StatefulWidget {
  const Pressable({
    super.key,
    required this.onTap,
    required this.child,
    this.semanticLabel,
    this.toggled,
    this.selected,
    this.radius = Look.radius,
    this.give = 0.05,
  });

  final VoidCallback? onTap;
  final Widget child;
  final String? semanticLabel;
  final bool? toggled;
  final bool? selected;
  final double radius;
  final double give;

  @override
  State<Pressable> createState() => _PressableState();
}

class _PressableState extends State<Pressable> {
  bool _down = false;
  bool _focused = false;

  void _press(bool on) {
    if (mounted && _down != on) {
      setState(() => _down = on);
    }
  }

  @override
  Widget build(BuildContext context) {
    final enabled = widget.onTap != null;
    return Semantics(
      button: widget.toggled == null,
      toggled: widget.toggled,
      selected: widget.selected,
      enabled: enabled,
      label: widget.semanticLabel,
      excludeSemantics: widget.semanticLabel != null,
      onTap: widget.onTap,
      child: FocusableActionDetector(
        enabled: enabled,
        mouseCursor: enabled ? SystemMouseCursors.click : MouseCursor.defer,
        onShowFocusHighlight: (on) => setState(() => _focused = on),
        actions: {
          ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) => widget.onTap?.call()),
        },
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTapDown: enabled ? (_) => _press(true) : null,
          onTapUp: enabled ? (_) => _press(false) : null,
          onTapCancel: enabled ? () => _press(false) : null,
          onTap: widget.onTap,
          child: SpringValue(
            target: _down ? 1 - widget.give : 1,
            stiffness: 480,
            damping: 26,
            builder: (context, s, child) => Transform.scale(scale: s, child: child),
            child: DecoratedBox(
              position: DecorationPosition.foreground,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(widget.radius + 3),
                border: _focused
                    ? Border.all(
                        color: Look.accent,
                        width: 2,
                        strokeAlign: BorderSide.strokeAlignOutside)
                    : null,
              ),
              child: widget.child,
            ),
          ),
        ),
      ),
    );
  }
}

class PillButton extends StatelessWidget {
  const PillButton({
    super.key,
    required this.label,
    required this.onTap,
    this.icon,
    this.primary = false,
    this.busy = false,
  });

  final String label;
  final VoidCallback? onTap;
  final IconData? icon;
  final bool primary;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    final enabled = onTap != null && !busy;
    final ink = !enabled
        ? Look.dim
        : primary
            ? Look.onPaper
            : Look.ink;
    return Pressable(
      onTap: enabled ? onTap : null,
      radius: 24,
      child: Container(
        constraints: const BoxConstraints(minHeight: 48, minWidth: 48),
        padding: const EdgeInsets.symmetric(horizontal: 22, vertical: 10),
        decoration: BoxDecoration(
          color: primary && enabled ? Look.paper : const Color(0x24FFFFFF),
          borderRadius: BorderRadius.circular(24),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            if (busy)
              const SizedBox.square(
                dimension: 16,
                child: CircularProgressIndicator(strokeWidth: 2.2, color: Look.dim),
              )
            else if (icon != null)
              Icon(icon, size: 20, color: ink),
            if (icon != null || busy) const SizedBox(width: 8),
            Flexible(
              child: Text(label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Look.heading.copyWith(color: ink)),
            ),
          ],
        ),
      ),
    );
  }
}

/// [primary] is the white one, of which a card has at most one.
class RoundButton extends StatelessWidget {
  const RoundButton({
    super.key,
    required this.icon,
    required this.label,
    required this.onTap,
    this.primary = false,
    this.active = false,
    this.size = 48,
  });

  final IconData icon;

  /// What it does, for screen readers and the tooltip.
  final String label;
  final VoidCallback? onTap;
  final bool primary;
  final bool active;
  final double size;

  @override
  Widget build(BuildContext context) => Tooltip(
        message: label,
        excludeFromSemantics: true,
        child: Pressable(
          onTap: onTap,
          semanticLabel: label,
          radius: size / 2,
          give: 0.08,
          child: Container(
            width: size,
            height: size,
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              color: primary ? Look.paper : const Color(0x00000000),
              boxShadow: primary
                  ? const [
                      BoxShadow(
                          color: Color(0x59000000), blurRadius: 16, offset: Offset(0, 6)),
                    ]
                  : null,
            ),
            child: Icon(
              icon,
              size: size * (primary ? 0.56 : 0.54),
              color: active ? Look.accent : (primary ? Look.onPaper : Look.ink),
            ),
          ),
        ),
      );
}

class GlassButton extends StatelessWidget {
  const GlassButton({
    super.key,
    required this.icon,
    required this.label,
    required this.onTap,
    this.busy = false,
  });

  final IconData icon;
  final String label;
  final VoidCallback? onTap;
  final bool busy;

  @override
  Widget build(BuildContext context) => LiquidGlass(
        radius: 24,
        tint: const Color(0x4D3A4243),
        frost: 2,
        child: busy
            ? const SizedBox.square(
                dimension: 48,
                child: Padding(
                  padding: EdgeInsets.all(15),
                  child: CircularProgressIndicator(strokeWidth: 2.2, color: Look.ink),
                ),
              )
            : RoundButton(icon: icon, label: label, onTap: onTap),
      );
}

class SwitchRow extends StatelessWidget {
  const SwitchRow({
    super.key,
    required this.value,
    required this.onChanged,
    required this.title,
    this.subtitle,
  });

  final bool value;
  final ValueChanged<bool>? onChanged;
  final String title;
  final String? subtitle;

  @override
  Widget build(BuildContext context) => Pressable(
        toggled: value,
        give: 0.02,
        onTap: onChanged == null ? null : () => onChanged!(!value),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(title, style: Look.heading),
                  if (subtitle != null) ...[
                    const SizedBox(height: 2),
                    Text(subtitle!, style: Look.small),
                  ],
                ],
              ),
            ),
            const SizedBox(width: 16),
            SpringValue(
              target: value ? 1 : 0,
              stiffness: 420,
              damping: 26,
              builder: (context, x, _) {
                final on = x.clamp(0.0, 1.0);
                return Container(
                  width: 52,
                  height: 32,
                  padding: const EdgeInsets.all(3),
                  alignment: Alignment(on * 2 - 1, 0),
                  decoration: BoxDecoration(
                    color: Color.lerp(const Color(0x33FFFFFF), Look.accent, on),
                    borderRadius: BorderRadius.circular(16),
                  ),
                  child: Container(
                    width: 26 + (on - (value ? 1 : 0)).abs() * 7,
                    height: 26,
                    decoration: BoxDecoration(
                      color: Look.paper,
                      borderRadius: BorderRadius.circular(13),
                      boxShadow: const [
                        BoxShadow(
                            color: Color(0x40000000), blurRadius: 5, offset: Offset(0, 2)),
                      ],
                    ),
                  ),
                );
              },
            ),
          ],
        ),
      );
}

class VolumeSlider extends StatelessWidget {
  const VolumeSlider({
    super.key,
    required this.value,
    required this.onChanged,
    this.max = 1,
    this.label,
  });

  final double value;
  final double max;
  final ValueChanged<double>? onChanged;
  final String? label;

  @override
  Widget build(BuildContext context) => SliderTheme(
        data: SliderThemeData(
          trackHeight: 4,
          activeTrackColor: Look.ink,
          inactiveTrackColor: const Color(0x33FFFFFF),
          activeTickMarkColor: const Color(0x00000000),
          inactiveTickMarkColor: const Color(0x00000000),
          thumbColor: Look.paper,
          overlayShape: SliderComponentShape.noOverlay,
          thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 7, elevation: 2),
          valueIndicatorColor: Look.raised,
          valueIndicatorTextStyle: Look.small.copyWith(color: Look.ink),
        ),
        child: Slider(
          value: value.clamp(0, max),
          max: max,
          label: label,
          divisions: (max * 20).round(),
          onChanged: onChanged,
          semanticFormatterCallback: (v) => '${(v * 100).round()} percent',
        ),
      );
}

/// The last few seconds of sound, newest on the right. Takes a reading each time it
/// is rebuilt, which is once per poll.
class Waveform extends StatefulWidget {
  const Waveform({super.key, required this.level, this.height = 44, this.color = Look.ink});

  final double level;
  final double height;
  final Color color;

  @override
  State<Waveform> createState() => _WaveformState();
}

class _WaveformState extends State<Waveform> with SingleTickerProviderStateMixin {
  static const _count = 160;
  final _heard = List<double>.filled(_count, 0, growable: true);
  late final _slide = AnimationController(
      vsync: this, duration: const Duration(milliseconds: 250), value: 1);

  static double _loudness(double level) {
    final db = level <= 0 ? -60.0 : 20 * math.log(level) / math.ln10;
    return ((db + 42) / 42).clamp(0, 1);
  }

  @override
  void didUpdateWidget(Waveform old) {
    super.didUpdateWidget(old);
    _heard
      ..removeAt(0)
      ..add(_loudness(widget.level));
    if (_heard.every((h) => h == 0) ||
        (MediaQuery.maybeDisableAnimationsOf(context) ?? false)) {
      _slide.value = 1;
    } else {
      _slide.forward(from: 0);
    }
  }

  @override
  void dispose() {
    _slide.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
        child: RepaintBoundary(
          child: CustomPaint(
            size: Size(double.infinity, widget.height),
            painter: _WaveformPainter(_heard, _slide, widget.color),
          ),
        ),
      );
}

class _WaveformPainter extends CustomPainter {
  _WaveformPainter(this.heard, this.slide, this.color) : super(repaint: slide);

  final List<double> heard;
  final Animation<double> slide;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    const step = 7.0, width = 3.0;
    final shown = math.min(heard.length, (size.width / step).floor());
    canvas.clipRect(Offset.zero & size);
    for (var i = 0; i < shown; i++) {
      final h = math.max(width, heard[heard.length - 1 - i] * size.height);
      final x = size.width - width - (i - 1 + slide.value) * step;
      final age = i / shown;
      canvas.drawRRect(
        RRect.fromRectAndRadius(
            Rect.fromLTWH(x, (size.height - h) / 2, width, h),
            const Radius.circular(width / 2)),
        Paint()..color = color.withValues(alpha: 1 - age * 0.85),
      );
    }
  }

  @override
  bool shouldRepaint(_WaveformPainter old) => true;
}

/// A raised surface, lit from above.
class Panel extends StatelessWidget {
  const Panel({
    super.key,
    required this.child,
    this.color = Look.card,
    this.padding = const EdgeInsets.all(18),
  });

  final Widget child;
  final Color color;
  final EdgeInsets padding;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(bottom: 14),
        child: DecoratedBox(
          decoration: raised(color),
          child: Padding(padding: padding, child: child),
        ),
      );

  static BoxDecoration raised(Color color, [double radius = 20]) => BoxDecoration(
        borderRadius: BorderRadius.circular(radius),
        gradient: LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [Color.lerp(color, Look.paper, 0.05)!, color],
          stops: const [0, 0.5],
        ),
        border: Border.all(color: Look.line),
        boxShadow: const [
          BoxShadow(color: Color(0x4D000000), blurRadius: 22, offset: Offset(0, 10)),
        ],
      );
}

/// The six digits to compare.
class SasDigits extends StatelessWidget {
  const SasDigits(this.code, {super.key});

  final String code;

  @override
  Widget build(BuildContext context) => Semantics(
        label: 'Code ${code.split('').join(' ')}',
        excludeSemantics: true,
        child: FittedBox(
          fit: BoxFit.scaleDown,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              for (final (i, digit) in code.split('').indexed) ...[
                if (i == 3) const SizedBox(width: 14),
                SpringValue(
                  key: ValueKey('$code-$i'),
                  from: -i * 0.3,
                  target: 1,
                  stiffness: 220,
                  damping: 22,
                  builder: (context, y, child) => Transform.translate(
                    offset: Offset(0, (1 - y.clamp(0.0, 1.2)) * 22),
                    child: Opacity(opacity: y.clamp(0.0, 1.0), child: child),
                  ),
                  child: Container(
                    width: 48,
                    height: 62,
                    margin: const EdgeInsets.symmetric(horizontal: 3),
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: const Color(0x24FFFFFF),
                      borderRadius: BorderRadius.circular(Look.radius),
                      border: Border.all(color: Look.line),
                    ),
                    child: Text(digit, style: Look.digits),
                  ),
                ),
              ],
            ],
          ),
        ),
      );
}

/// Text that copies itself when tapped.
class CopyText extends StatefulWidget {
  const CopyText(this.text, {super.key});

  final String text;

  @override
  State<CopyText> createState() => _CopyTextState();
}

class _CopyTextState extends State<CopyText> {
  bool _copied = false;

  Future<void> _copy() async {
    await Clipboard.setData(ClipboardData(text: widget.text));
    if (!mounted) return;
    setState(() => _copied = true);
    await Future<void>.delayed(const Duration(milliseconds: 1400));
    if (mounted) setState(() => _copied = false);
  }

  @override
  Widget build(BuildContext context) => Pressable(
        onTap: _copy,
        semanticLabel: 'Copy ${widget.text}',
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(
              child: Text(widget.text,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Look.small.copyWith(color: Look.ink)),
            ),
            const SizedBox(width: 6),
            Icon(_copied ? Icons.check_rounded : Icons.copy_rounded,
                size: 14, color: _copied ? Look.accent : Look.dim),
          ],
        ),
      );
}

/// Something the user needs to know, with an optional way to put it away.
class Note extends StatelessWidget {
  const Note(this.text, {super.key, this.onDismiss});

  final String text;
  final VoidCallback? onDismiss;

  @override
  Widget build(BuildContext context) => Semantics(
        liveRegion: true,
        child: Panel(
          color: const Color(0xFF3A221C),
          padding: const EdgeInsets.fromLTRB(16, 10, 8, 10),
          child: Row(
            children: [
              const Icon(Icons.error_outline_rounded, color: Look.warn),
              const SizedBox(width: 12),
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.symmetric(vertical: 8),
                  child: Text(text, style: Look.body),
                ),
              ),
              if (onDismiss != null)
                RoundButton(
                    icon: Icons.close_rounded,
                    label: 'Dismiss',
                    size: 40,
                    onTap: onDismiss),
            ],
          ),
        ),
      );
}

/// The coloured square that stands for a device, like the cover of a record.
class DeviceTile extends StatelessWidget {
  const DeviceTile(this.name, {super.key, required this.art, this.size = 52});

  final String name;
  final Art art;
  final double size;

  @override
  Widget build(BuildContext context) => Container(
        width: size,
        height: size,
        decoration: Panel.raised(Look.of(name), size * 0.22),
        child: ArtImage(art, size: size),
      );
}

class DeviceRow extends StatelessWidget {
  const DeviceRow({
    super.key,
    required this.name,
    required this.detail,
    this.art = Art.laptop,
    this.onTap,
    this.trailing = const Icon(Icons.chevron_right_rounded, color: Look.dim),
  });

  final String name;
  final String detail;
  final Art art;
  final VoidCallback? onTap;
  final Widget trailing;

  @override
  Widget build(BuildContext context) => Pressable(
        onTap: onTap,
        give: 0.02,
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Row(
            children: [
              DeviceTile(name, art: art),
              const SizedBox(width: 14),
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(name,
                        maxLines: 1, overflow: TextOverflow.ellipsis, style: Look.heading),
                    const SizedBox(height: 2),
                    Text(detail, style: Look.small),
                  ],
                ),
              ),
              trailing,
            ],
          ),
        ),
      );
}

/// A page: the wash of colour, what scrolls, and the glass that floats over it.
class Stage extends StatelessWidget {
  const Stage({
    super.key,
    required this.color,
    required this.children,
    this.leading,
    this.actions = const [],
    this.dock,
    this.width = 620,
    this.align,
  });

  final Color color;
  final List<Widget> children;
  final Widget? leading;
  final List<Widget> actions;
  final Widget? dock;
  final double width;

  /// Where short content sits when it does not fill the page. At the top if null.
  final MainAxisAlignment? align;

  @override
  Widget build(BuildContext context) => Scaffold(
        extendBody: true,
        extendBodyBehindAppBar: true,
        appBar: PreferredSize(
          preferredSize: const Size.fromHeight(68),
          child: SafeArea(
            child: Padding(
              padding: const EdgeInsets.fromLTRB(16, 10, 16, 10),
              child: Row(
                children: [
                  ?leading,
                  const Spacer(),
                  for (final a in actions) ...[const SizedBox(width: 10), a],
                ],
              ),
            ),
          ),
        ),
        bottomNavigationBar: dock == null
            ? null
            : SafeArea(
                minimum: const EdgeInsets.only(bottom: 14),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 14),
                  child: Center(
                    heightFactor: 1,
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 560),
                      child: LiquidGlass(
                        radius: 30,
                        child: Padding(padding: const EdgeInsets.all(12), child: dock),
                      ),
                    ),
                  ),
                ),
              ),
        body: Stack(
          children: [
            Positioned.fill(child: Wash(color)),
            Builder(builder: (context) {
              final room = MediaQuery.paddingOf(context);
              return LayoutBuilder(builder: (context, box) {
                final side = math.max(20.0, (box.maxWidth - width) / 2);
                final inset =
                    EdgeInsets.fromLTRB(side, room.top + 8, side, room.bottom + 24);
                return SingleChildScrollView(
                  padding: inset,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(
                        minHeight: math.max(0, box.maxHeight - inset.vertical)),
                    child: Column(
                      mainAxisAlignment: align ?? MainAxisAlignment.start,
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: children,
                    ),
                  ),
                );
              });
            }),
          ],
        ),
      );
}

/// Gives [builder] the effects, and where its own middle is once it is laid out.
class FromHere extends StatelessWidget {
  const FromHere({super.key, required this.builder});

  final Widget Function(BuildContext context, FxController fx, Offset Function() at)
      builder;

  @override
  Widget build(BuildContext context) => Builder(
        builder: (context) => builder(context, FxLayer.of(context), context.anchor),
      );
}
