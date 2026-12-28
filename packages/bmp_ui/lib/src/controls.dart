// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The controls both apps are made of.
library;

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import 'art.dart';
import 'effects.dart';
import 'motion.dart';
import 'theme.dart';

/// What a control sets off when it is used, given where it is on the screen.
typedef Fx = void Function(FxController fx, Rect box);

/// Squashes under the finger, springs back, and sets off its effect. Works with
/// keyboard and screen readers.
class Pressable extends StatefulWidget {
  const Pressable({
    super.key,
    required this.onTap,
    required this.child,
    this.semanticLabel,
    this.toggled,
    this.selected,
    this.radius = Look.radius,
    this.give = 0.08,
    this.fx,
    this.beat = false,
    this.lunge = 0,
    this.turn = 0,
  });

  final VoidCallback? onTap;

  /// How far it leaps sideways when pressed.
  final double lunge;

  /// How far it turns when pressed, in radians.
  final double turn;

  /// Lets the effect hit before [onTap], for what takes the control off the screen.
  final bool beat;

  /// [FxController.tap] if null.
  final Fx? fx;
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

  /// A quick tap is held down long enough to be seen.
  void _press(bool on) {
    _lift?.cancel();
    if (on) {
      setState(() => _down = true);
    } else {
      _lift = Timer(const Duration(milliseconds: 90), () => setState(() => _down = false));
    }
  }

  void _use() {
    if (_waiting?.isActive ?? false) return;
    final fx = FxLayer.of(context);
    (widget.fx ?? (fx, box) => fx.tap(box))(fx, context.box);
    if (!widget.beat || fx.calm) {
      widget.onTap!();
      return;
    }
    _waiting = Timer(const Duration(milliseconds: 260), () {
      if (mounted) widget.onTap?.call();
    });
  }

  Timer? _waiting, _lift;

  @override
  void dispose() {
    _waiting?.cancel();
    _lift?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final enabled = widget.onTap != null;
    final use = enabled ? _use : null;
    return Semantics(
      button: widget.toggled == null,
      toggled: widget.toggled,
      selected: widget.selected,
      enabled: enabled,
      label: widget.semanticLabel,
      excludeSemantics: widget.semanticLabel != null,
      onTap: use,
      child: FocusableActionDetector(
        enabled: enabled,
        mouseCursor: enabled ? SystemMouseCursors.click : MouseCursor.defer,
        onShowFocusHighlight: (on) => setState(() => _focused = on),
        actions: {
          ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) => use?.call()),
        },
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTapDown: enabled ? (_) => _press(true) : null,
          onTapUp: enabled ? (_) => _press(false) : null,
          onTapCancel: enabled ? () => _press(false) : null,
          onTap: use,
          child: SpringValue(
            target: _down ? 1 : 0,
            stiffness: 520,
            damping: 15,
            builder: (context, x, child) => Transform(
              alignment: Alignment.center,
              transform: Matrix4.translationValues(widget.lunge * x, 0, 0)
                ..rotateZ(widget.turn * x)
                ..scaleByDouble(
                    1 + widget.give * 0.5 * x, 1 - widget.give * x, 1, 1),
              child: child,
            ),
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
    this.color,
    this.busy = false,
    this.fx,
    this.beat = false,
  });

  /// See [Pressable.beat].
  final bool beat;
  final String label;
  final VoidCallback? onTap;
  final Art? icon;

  /// Set on the one button of a page that matters most.
  final Color? color;
  final bool busy;
  final Fx? fx;

  @override
  Widget build(BuildContext context) {
    final enabled = onTap != null && !busy;
    final ink = !enabled
        ? Look.dim
        : color != null
            ? Look.onAccent
            : Look.ink;
    return Pressable(
      onTap: enabled ? onTap : null,
      radius: 28,
      fx: fx,
      beat: beat,
      child: Container(
        constraints: const BoxConstraints(minHeight: 56, minWidth: 56),
        padding: const EdgeInsets.symmetric(horizontal: 26, vertical: 12),
        decoration: BoxDecoration(
          color: enabled ? color ?? Look.track : Look.raised,
          borderRadius: BorderRadius.circular(28),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            if (busy)
              const SizedBox.square(
                dimension: 18,
                child: CircularProgressIndicator(strokeWidth: 2.4, color: Look.dim),
              )
            else if (icon != null)
              ArtImage(icon!, size: 26),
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

class RoundButton extends StatelessWidget {
  const RoundButton({
    super.key,
    required this.icon,
    required this.label,
    required this.onTap,
    this.color,
    this.active = false,
    this.busy = false,
    this.size = 48,
    this.fx,
    this.beat = false,
    this.lunge = 0,
    this.turn = 0,
  }) : plays = null;

  /// A coin that flips between play and pause. Yellow if [color] is [Look.listen].
  const RoundButton.coin({
    super.key,
    required bool this.plays,
    required this.label,
    required this.onTap,
    this.color,
    this.size = 72,
    this.fx,
  })  : beat = false,
        lunge = 0,
        turn = 0,
        icon = null,
        active = false,
        busy = false;

  /// See [Pressable.beat].
  final bool beat;

  /// See [Pressable.lunge] and [Pressable.turn].
  final double lunge, turn;
  final Art? icon;

  /// Which side a coin shows.
  final bool? plays;

  /// What it does, for screen readers and the tooltip.
  final String label;
  final VoidCallback? onTap;

  /// Filled with this, or with nothing.
  final Color? color;
  final bool active;

  /// Turns the icon until it is done.
  final bool busy;
  final double size;
  final Fx? fx;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: label,
      excludeFromSemantics: true,
      child: Pressable(
        onTap: onTap,
        semanticLabel: label,
        radius: size / 2,
        give: 0.14,
        fx: fx,
        beat: beat,
        lunge: lunge,
        turn: turn,
        child: icon == null
            ? Coin(plays: plays!, yellow: color == Look.listen, size: size)
            : Container(
          width: size,
          height: size,
          alignment: Alignment.center,
          decoration: BoxDecoration(
              shape: BoxShape.circle, color: active ? Look.deep : color),
          child: Turning(
            turning: busy,
            child: AnimatedSwitcher(
              duration: const Duration(milliseconds: 260),
              switchInCurve: Curves.easeOutBack,
              transitionBuilder: (child, a) => ScaleTransition(
                scale: a,
                child: RotationTransition(
                    turns: Tween(begin: -0.25, end: 0.0).animate(a), child: child),
              ),
              child: ArtImage(icon!, key: ValueKey(icon), size: size * 0.6),
            ),
          ),
        ),
      ),
    );
  }
}

/// Turns [child] round and round while [turning], and lets the last turn finish.
class Turning extends StatefulWidget {
  const Turning({super.key, required this.turning, required this.child});

  final bool turning;
  final Widget child;

  @override
  State<Turning> createState() => _TurningState();
}

class _TurningState extends State<Turning> with SingleTickerProviderStateMixin {
  late final _turn =
      AnimationController(vsync: this, duration: const Duration(milliseconds: 800));

  void _aim() {
    if (MediaQuery.maybeDisableAnimationsOf(context) ?? false) {
      _turn.value = 0;
    } else if (widget.turning) {
      if (!_turn.isAnimating) _turn.repeat();
    } else if (_turn.isAnimating) {
      _turn.forward();
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _aim();
  }

  @override
  void didUpdateWidget(Turning old) {
    super.didUpdateWidget(old);
    _aim();
  }

  @override
  void dispose() {
    _turn.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => RotationTransition(turns: _turn, child: widget.child);
}

/// Springs in from [from] when it first appears, and sets off [fx] as it lands.
class Arrive extends StatefulWidget {
  const Arrive({
    super.key,
    required this.child,
    this.fx,
    this.wait = 0,
    this.from = const Offset(0, 36),
  });

  final Widget child;
  final Fx? fx;

  /// Milliseconds to hold back, so that several arrive one after another.
  final int wait;
  final Offset from;

  @override
  State<Arrive> createState() => _ArriveState();
}

class _ArriveState extends State<Arrive> with SingleTickerProviderStateMixin {
  late final _time = AnimationController(
      vsync: this, duration: Duration(milliseconds: widget.wait + 380));
  bool _landed = false;

  double get _t => ((_time.value * (widget.wait + 380) - widget.wait) / 380).clamp(0, 1);

  @override
  void initState() {
    super.initState();
    _time.addListener(() {
      if (!_landed && _t > 0.45) {
        _landed = true;
        widget.fx?.call(FxLayer.of(context), context.box);
      }
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.maybeDisableAnimationsOf(context) ?? false) {
      _time.value = 1;
    } else if (!_time.isAnimating && _time.value == 0) {
      _time.forward();
    }
  }

  @override
  void dispose() {
    _time.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
        animation: _time,
        builder: (context, child) => Transform.translate(
          offset: widget.from * (1 - easeBack(_t)),
          child: Opacity(opacity: (_t * 2.5).clamp(0, 1), child: child),
        ),
        child: widget.child,
      );
}

/// Replaces one page with another. The hit knocks the old one out before the new one
/// comes up, so that two pages can never be read at once.
/// [child] needs a key that says which page it is.
class Swap extends StatelessWidget {
  const Swap({super.key, required this.child});

  final Widget child;

  /// How long the old page takes to go, and the new one waits, in milliseconds.
  static const out = 100;
  static const _in = 360;

  @override
  Widget build(BuildContext context) {
    final calm = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    return AnimatedSwitcher(
      duration: Duration(milliseconds: calm ? 0 : _in),
      reverseDuration: Duration(milliseconds: calm ? 0 : out),
      layoutBuilder: (now, before) =>
          Stack(fit: StackFit.expand, children: [...before, ?now]),
      transitionBuilder: (child, a) => AnimatedBuilder(
        animation: a,
        child: child,
        builder: (context, child) {
          final leaving = a.status == AnimationStatus.reverse;
          final t = leaving ? a.value : (a.value * _in - out) / (_in - out);
          final come = t.clamp(0.0, 1.0);
          return IgnorePointer(
            ignoring: leaving,
            child: ExcludeSemantics(
              excluding: leaving,
              child: Opacity(
                opacity: leaving ? t : (t > 0 ? 1 : 0),
                child: Transform.translate(
                  offset: Offset(0, leaving ? 0 : 64 * (1 - easeBack(come))),
                  child: Transform.scale(
                    scale: leaving ? 0.8 + 0.2 * t : 0.94 + 0.06 * easeBack(come),
                    alignment: Alignment.bottomCenter,
                    child: child,
                  ),
                ),
              ),
            ),
          );
        },
      ),
      child: child,
    );
  }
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
        fx: (fx, box) =>
            fx.switched(Offset(box.right - (value ? 42 : 18), box.center.dy), on: !value),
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
              damping: 20,
              builder: (context, x, _) {
                final on = x.clamp(0.0, 1.0);
                return Container(
                  width: 60,
                  height: 36,
                  padding: const EdgeInsets.all(4),
                  alignment: Alignment(on * 2 - 1, 0),
                  decoration: BoxDecoration(
                    color: Color.lerp(Look.track, Look.accent, on),
                    borderRadius: BorderRadius.circular(18),
                  ),
                  child: Transform.scale(
                    scaleX: 1 + (x - (value ? 1 : 0)).abs() * 0.4,
                    child: const Knob(size: 28),
                  ),
                );
              },
            ),
          ],
        ),
      );
}

/// The thumb is a spring that stretches with speed, leaves clouds behind it and
/// lands with a slash. Material's own slider lies on top, unseen, for touch, keys
/// and screen readers.
class VolumeSlider extends StatefulWidget {
  const VolumeSlider({
    super.key,
    required this.value,
    required this.onChanged,
    this.max = 1,
    this.color = Look.accent,
  });

  final double value;
  final double max;
  final ValueChanged<double>? onChanged;
  final Color color;

  @override
  State<VolumeSlider> createState() => _VolumeSliderState();
}

class _VolumeSliderState extends State<VolumeSlider> with SingleTickerProviderStateMixin {
  static const _thumb = 14.0;

  late final _x = Spring(_fraction, stiffness: 900, damping: 44);
  late final Ticker _ticker = createTicker(_tick);
  Duration _last = Duration.zero;
  bool _held = false;
  double _now = 0, _trail = 0, _word = -9, _settle = 0, _peak = 0;

  double get _fraction => (widget.value / widget.max).clamp(0, 1);

  Offset get _at {
    final box = context.box;
    return Offset(box.left + _thumb + _x.x * (box.width - _thumb * 2), box.center.dy);
  }

  /// Where the thumb is going to stop.
  Offset get _rest {
    final box = context.box;
    return Offset(box.left + _thumb + _x.to * (box.width - _thumb * 2), box.center.dy);
  }

  @override
  void didUpdateWidget(VolumeSlider old) {
    super.didUpdateWidget(old);
    _x.to = _fraction;
    if (MediaQuery.maybeDisableAnimationsOf(context) ?? false) {
      _x.jump();
    } else if (!_x.still) {
      _wake();
    }
  }

  void _wake() {
    if (!_ticker.isActive) {
      _last = Duration.zero;
      _ticker.start();
    }
  }

  void _tick(Duration now) {
    final dt = (now - _last).inMicroseconds / 1e6;
    _last = now;
    _now += dt;
    setState(() => _x.step(dt));
    final v = _x.velocity;
    if (_held) {
      _peak = math.max(_peak * 0.96, v.abs());
      final behind = v > 0 ? -1.0 : 1.0;
      if (v.abs() > 0.35 && _now - _trail > 0.045) {
        _trail = _now;
        FxLayer.of(context)
          ..puff(_at + Offset(behind * 14, 4), size: 8, drift: Offset(behind * 22, -8))
          ..lines(_at + Offset(behind * 14, 0),
              direction: v > 0 ? math.pi : 0, count: 2, spread: 10, length: 36);
      }
      if (v.abs() > 1.5 && _now - _word > 1.1) {
        _word = _now;
        final from = _at;
        FxLayer.of(context).word('ZOOM!', from + const Offset(0, 58),
            width: 112, say: Say.dash, follow: () => mounted ? _at - from : Offset.zero);
      }
    }
    if (_settle > 0 && _now >= _settle) {
      _settle = 0;
      FxLayer.of(context)
        ..puff(_at + const Offset(-14, 8), size: 7, drift: const Offset(-16, -4))
        ..puff(_at + const Offset(14, 8), size: 7, drift: const Offset(16, -4));
    }
    if (_x.still && _settle == 0) {
      _ticker.stop();
    }
  }

  void _change(double value) {
    if (value != widget.value && (value == 0 || value == widget.max)) {
      FxLayer.of(context)
        ..shards(_at, count: 5, size: 11, direction: value == 0 ? 0 : math.pi)
        ..ticks(_at, count: 4);
    }
    widget.onChanged!(value);
  }

  void _grab(double _) {
    setState(() => _held = true);
    _peak = 0;
    FxLayer.of(context).ring(_at, radius: 26, life: 0.35);
  }

  void _drop(double value) {
    // The last move and the release can come in one frame, before a rebuild.
    _x.to = (value / widget.max).clamp(0, 1);
    setState(() => _held = false);
    final fx = FxLayer.of(context);
    if (_peak > 0.8 && !fx.calm) {
      fx
        ..burst(_rest, radius: 26)
        ..shards(_rest, count: 5, size: 11)
        ..ticks(_at);
      _settle = _now + 0.5;
      _wake();
    } else {
      fx.ticks(_at, count: 4, direction: -math.pi / 2, radius: 18);
    }
  }

  @override
  void dispose() {
    _ticker.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => SizedBox(
        height: 48,
        child: LayoutBuilder(builder: (context, room) {
          final v = _x.velocity;
          final x = _x.x.clamp(0.0, 1.0).toDouble() * (room.maxWidth - _thumb * 2);
          final double stretch = 1 + math.min(1.5, v.abs() * 0.3);
          return Stack(
            clipBehavior: Clip.none,
            alignment: Alignment.centerLeft,
            children: [
              Container(
                height: 12,
                margin: const EdgeInsets.symmetric(horizontal: _thumb - 6),
                decoration: BoxDecoration(
                    color: Look.track, borderRadius: BorderRadius.circular(6)),
              ),
              Container(
                height: 12,
                width: x + 12,
                margin: const EdgeInsets.only(left: _thumb - 6),
                decoration: BoxDecoration(
                    color: widget.color, borderRadius: BorderRadius.circular(6)),
              ),
              if (widget.max > 1)
                Positioned(
                  left: _thumb + (room.maxWidth - _thumb * 2) / widget.max - 1.5,
                  child: Container(
                    width: 3,
                    height: 22,
                    decoration: BoxDecoration(
                        color: Look.dim, borderRadius: BorderRadius.circular(2)),
                  ),
                ),
              Positioned(
                left: x,
                child: Transform(
                  alignment: v > 0 ? Alignment.centerRight : Alignment.centerLeft,
                  transform:
                      Matrix4.diagonal3Values(stretch, 1 / math.sqrt(stretch), 1),
                  child: const Knob(size: _thumb * 2),
                ),
              ),
              Positioned(
                left: x + _thumb - 32,
                top: -34,
                width: 64,
                child: ExcludeSemantics(
                  child: SpringValue(
                    target: _held ? 1 : 0,
                    stiffness: 480,
                    damping: 18,
                    builder: (context, s, child) => Transform(
                      alignment: Alignment.bottomCenter,
                      transform: Matrix4.rotationZ((-v * 0.09).clamp(-0.25, 0.25))
                        ..scaleByDouble(math.max(0, s), math.max(0, s), 1, 1),
                      child: child,
                    ),
                    child: Container(
                      padding: const EdgeInsets.symmetric(vertical: 6),
                      alignment: Alignment.center,
                      decoration: BoxDecoration(
                          color: Look.ink, borderRadius: BorderRadius.circular(12)),
                      child: Text('${(widget.value * 100).round()}%',
                          style: Look.small.copyWith(
                              color: Look.onAccent, fontWeight: FontWeight.w700)),
                    ),
                  ),
                ),
              ),
              Opacity(
                opacity: 0,
                alwaysIncludeSemantics: true,
                child: SliderTheme(
                  data: SliderThemeData(
                    overlayShape: SliderComponentShape.noOverlay,
                    thumbShape: const RoundSliderThumbShape(enabledThumbRadius: _thumb),
                  ),
                  child: Slider(
                    value: widget.value.clamp(0, widget.max),
                    max: widget.max,
                    divisions: (widget.max * 20).round(),
                    onChangeStart: _grab,
                    onChangeEnd: _drop,
                    onChanged: widget.onChanged == null ? null : _change,
                    semanticFormatterCallback: (v) => '${(v * 100).round()} percent',
                  ),
                ),
              ),
            ],
          );
        }),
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

/// A flat surface that groups what belongs together.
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
          decoration:
              BoxDecoration(color: color, borderRadius: BorderRadius.circular(24)),
          child: Padding(padding: padding, child: child),
        ),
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
                Arrive(
                  key: ValueKey('$code-$i'),
                  wait: 160 + i * 110,
                  from: const Offset(0, -44),
                  fx: (fx, box) => i.isEven
                      ? fx.puff(box.bottomCenter, size: 9, drift: const Offset(0, 10))
                      : fx.ticks(box.topCenter,
                          count: 5, direction: -math.pi / 2, radius: 4),
                  child: Container(
                    width: 48,
                    height: 62,
                    margin: const EdgeInsets.symmetric(horizontal: 3),
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: Look.track,
                      borderRadius: BorderRadius.circular(Look.radius),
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
  const CopyText(this.text, {super.key, this.label = ''});

  final String text;

  /// Stands in front of [text] and is not copied.
  final String label;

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
        fx: (fx, box) => fx.copied(box),
        semanticLabel: 'Copy ${widget.text}',
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(
              child: Text.rich(
                  TextSpan(
                    text: widget.label.isEmpty ? '' : '${widget.label} ',
                    children: [
                      TextSpan(text: widget.text, style: const TextStyle(color: Look.ink)),
                    ],
                  ),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Look.small),
            ),
            const SizedBox(width: 6),
            ArtImage(_copied ? Art.check : Art.copy, size: 20),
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
        child: Arrive(
          from: const Offset(-60, 0),
          fx: (fx, box) => fx.lines(box.centerLeft, direction: 0, count: 6, spread: 18),
          child: Panel(
          color: const Color(0xFF3A221C),
          padding: const EdgeInsets.fromLTRB(16, 10, 8, 10),
          child: Row(
            children: [
              const ArtImage(Art.alert, size: 34),
              const SizedBox(width: 12),
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.symmetric(vertical: 8),
                  child: Text(text, style: Look.body),
                ),
              ),
              if (onDismiss != null)
                RoundButton(
                    icon: Art.close,
                    label: 'Dismiss',
                    size: 40,
                    fx: (fx, box) => fx.gone(box),
                    onTap: onDismiss),
            ],
          ),
        )),
      );
}

/// What to do, one thing at a time.
class Steps extends StatelessWidget {
  const Steps(this.steps, {super.key});

  final List<String> steps;

  @override
  Widget build(BuildContext context) => Panel(
        child: Column(
          children: [
            for (final (i, step) in steps.indexed)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 7),
                child: Row(
                  children: [
                    Container(
                      width: 34,
                      height: 34,
                      alignment: Alignment.center,
                      decoration:
                          const BoxDecoration(color: Look.track, shape: BoxShape.circle),
                      child: Text('${i + 1}', style: Look.heading),
                    ),
                    const SizedBox(width: 14),
                    Expanded(child: Text(step, style: Look.body)),
                  ],
                ),
              ),
          ],
        ),
      );
}

class DeviceRow extends StatelessWidget {
  const DeviceRow({
    super.key,
    required this.name,
    required this.detail,
    this.isPhone = false,
    this.onTap,
    this.fx,
    this.plays = false,
    this.trailing = const SizedBox(),
  });

  final String name;
  final String detail;
  final bool isPhone;

  /// Whether it is the one that plays, not the one that listens.
  final bool plays;
  final VoidCallback? onTap;
  final Fx? fx;
  final Widget trailing;

  @override
  Widget build(BuildContext context) => Pressable(
        onTap: onTap,
        give: 0.05,
        fx: fx,
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Row(
            children: [
              ArtImage(Art.device(isPhone: isPhone, plays: plays), size: 64),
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

/// A page: a bar at the top, what scrolls, and a dock at the bottom.
class Stage extends StatelessWidget {
  const Stage({
    super.key,
    required this.children,
    this.leading,
    this.actions = const [],
    this.dock,
    this.dockSurface = true,
    this.width = 620,
    this.align,
  });

  final List<Widget> children;
  final Widget? leading;
  final List<Widget> actions;
  final Widget? dock;

  /// Off when the dock is a single button.
  final bool dockSurface;
  final double width;

  /// Where short content sits when it does not fill the page. At the top if null.
  final MainAxisAlignment? align;

  @override
  Widget build(BuildContext context) => Scaffold(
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
                  padding: const EdgeInsets.symmetric(horizontal: 20),
                  child: Center(
                    heightFactor: 1,
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 560),
                      child: DecoratedBox(
                        decoration: BoxDecoration(
                            color: dockSurface ? Look.card : null,
                            borderRadius: BorderRadius.circular(30)),
                        child: Padding(
                            padding: EdgeInsets.symmetric(
                                vertical: 12, horizontal: dockSurface ? 12 : 0),
                            child: dock),
                      ),
                    ),
                  ),
                ),
              ),
        body: LayoutBuilder(builder: (context, box) {
          final side = math.max(20.0, (box.maxWidth - width) / 2);
          final inset = EdgeInsets.fromLTRB(side, 8, side, 24);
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
        }),
      );
}
