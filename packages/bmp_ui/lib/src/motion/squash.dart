// The press. Every interactive plate in the design runs through here, so a
// button, a toggle and a row all squash with the same spring and stop with the
// same settle.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/physics.dart';
import 'package:flutter/services.dart';

import '../design/palette.dart';
import '../design/tokens.dart';
import '../paint/cel.dart';
import 'spring.dart';

/// A press read by the thing being pressed. The builder paints with [squash] and
/// [lean] and reads [pressed] / [focused] for its own state changes.
@immutable
class BmpPress {
  const BmpPress({
    required this.pressed,
    required this.hovered,
    required this.focused,
    required this.squash,
    required this.lean,
    required this.enabled,
  });

  final bool pressed;
  final bool hovered;
  final bool focused;
  final bool enabled;

  /// 1 at rest, [low] while held, overshoots past 1 on release.
  final double squash;

  /// -1 to 1, the lean on a fast release.
  final double lean;

  static const double low = 0.82;

  static BmpPress rest({bool enabled = true}) => BmpPress(
        pressed: false,
        hovered: false,
        focused: false,
        squash: 1,
        lean: 0,
        enabled: enabled,
      );

  /// Whether the pointer is on it, which is the only thing a hover tone needs.
  bool get active => pressed || hovered;

  /// The shadow of a plate at [rest] depth, pulled in as [squash] flattens it. A
  /// press is two things happening at once: the plate squeezes and it falls
  /// towards the ground it was floating above.
  Offset shadowAt(Offset rest) {
    final k = ((squash - low) / (1 - low)).clamp(0.0, 1.0);
    return Offset.lerp(rest * 0.32, rest, k)!;
  }

  /// Darker while held, lighter on hover, plain at rest. One place so a control
  /// cannot invent its own fourth tone.
  Color fillFor(BmpPalette p, {Color? base}) => toneFor(p, base ?? p.surface);

  /// The fill for a plate whose resting colour is [base], pulled towards the ink
  /// line as the pointer arrives and further as it presses. [depth] scales that
  /// pull: a large card wants less of it than a small button, because the same
  /// colour shift over four times the area reads as a flash.
  Color toneFor(BmpPalette p, Color base, {double depth = 1}) {
    if (!enabled) {
      // Washed towards the surface rather than made translucent: a see-through
      // plate lets its own shadow show through the middle of it.
      return Color.lerp(p.surface, base, 0.45)!;
    }
    final k = (pressed ? 0.3 : hovered ? 0.12 : 0.0) * depth;
    return k == 0 ? base : Color.lerp(base, p.line, k)!;
  }
}

/// Holds a child and reports a springy press. Draws nothing itself.
///
/// Focus is wired here rather than in each component because keyboard operation
/// is a requirement on Windows, and a control that never asks for focus is
/// invisible to it. The ring is drawn by whoever owns the plate geometry.
class BmpPressable extends StatefulWidget {
  const BmpPressable({
    super.key,
    required this.builder,
    this.onTap,
    this.onPressStart,
    this.onPressEnd,
    this.enabled = true,
    this.focusNode,
    this.autofocus = false,
    this.semanticLabel,
    this.hint,
    this.addButtonSemantics = true,
    this.low = BmpPress.low,
    this.canFocus = true,
  });

  final Widget Function(BuildContext context, BmpPress press) builder;
  final VoidCallback? onTap;

  /// Fired the moment a press lands, and again when it leaves, whether or not it
  /// became a tap. A hold button runs its timer off these and leaves [onTap] null
  /// so a quick tap does nothing.
  final VoidCallback? onPressStart;
  final VoidCallback? onPressEnd;
  final bool enabled;
  final FocusNode? focusNode;
  final bool autofocus;
  final String? semanticLabel;
  final String? hint;
  final bool addButtonSemantics;

  /// How far it squeezes. A slider thumb wants a deeper low than a wide button.
  final double low;
  final bool canFocus;

  @override
  State<BmpPressable> createState() => _BmpPressableState();
}

class _BmpPressableState extends State<BmpPressable> with TickerProviderStateMixin {
  late final AnimationController _squash = AnimationController.unbounded(vsync: this, value: 1);
  late final AnimationController _lean = AnimationController.unbounded(vsync: this);
  late FocusNode _focus = widget.focusNode ?? FocusNode();
  bool _ownsFocus = true;
  bool _down = false;
  bool _hover = false;
  bool _focusVisible = false;
  Timer? _keyRelease;

  // Cached so a gesture callback that arrives while the tree is coming down
  // never walks up to an inherited widget that is already gone.
  double _motion = BmpMotion.full;

  @override
  void initState() {
    super.initState();
    _ownsFocus = widget.focusNode == null;
  }

  @override
  void didUpdateWidget(BmpPressable old) {
    super.didUpdateWidget(old);
    if (old.focusNode != widget.focusNode) {
      if (_ownsFocus) {
        _focus.dispose();
      }
      _focus = widget.focusNode ?? FocusNode();
      _ownsFocus = widget.focusNode == null;
    }
  }

  @override
  void dispose() {
    _keyRelease?.cancel();
    if (_ownsFocus) {
      _focus.dispose();
    }
    _squash.dispose();
    _lean.dispose();
    super.dispose();
  }

  /// The reference's `squashy`: hold at k 520 d 15, release overshoots at k 300
  /// d 12, lean at k 260 d 10. Same equation, handed to Flutter's own
  /// [SpringSimulation] so the ticker drives it with the rest of the frame.
  void _drive(double to, {required bool release, double velocity = 0}) {
    if (!mounted || _motion <= 0) {
      _squash.value = to;
      return;
    }
    final desc = release ? BmpSpringDesc.pop : BmpSpringDesc.press;
    _squash
        .animateWith(SpringSimulation(desc, _squash.value, to, velocity))
        .whenComplete(() {
      if (mounted) {
        _squash.value = to;
      }
    });
  }

  void _onDown(TapDownDetails _) {
    if (!mounted || !widget.enabled) {
      return;
    }
    setState(() => _down = true);
    if (!_focusVisible) {
      _focus.requestFocus();
    }
    _drive(widget.low, release: false);
    widget.onPressStart?.call();
  }

  void _onUp(TapUpDetails _) {
    if (!mounted || !_down) {
      return;
    }
    setState(() => _down = false);
    _drive(1, release: true, velocity: -1.4);
    _lean.animateWith(SpringSimulation(BmpSpringDesc.tilt, _lean.value, 0, -6));
    widget.onPressEnd?.call();
    widget.onTap?.call();
  }

  void _onCancel() {
    if (!mounted || !_down) {
      return;
    }
    setState(() => _down = false);
    _drive(1, release: true);
    widget.onPressEnd?.call();
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (!widget.enabled || (widget.onTap == null && widget.onPressStart == null)) {
      return KeyEventResult.ignored;
    }
    final isActivate = event.logicalKey == LogicalKeyboardKey.enter ||
        event.logicalKey == LogicalKeyboardKey.numpadEnter ||
        event.logicalKey == LogicalKeyboardKey.space;
    if (!isActivate) {
      return KeyEventResult.ignored;
    }
    if (event is KeyUpEvent) {
      widget.onPressEnd?.call();
      return KeyEventResult.handled;
    }
    if (event is KeyRepeatEvent) {
      return KeyEventResult.handled;
    }
    _drive(widget.low, release: false);
    widget.onPressStart?.call();
    widget.onTap?.call();
    _keyRelease?.cancel();
    _keyRelease = Timer(BmpTokens.press, () {
      if (!mounted) {
        return;
      }
      _drive(1, release: true, velocity: -1.4);
    });
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    _motion = BmpMotion.of(context);
    return Focus(
      focusNode: _focus,
      canRequestFocus: widget.canFocus && widget.enabled,
      skipTraversal: !(widget.canFocus && widget.enabled),
      autofocus: widget.autofocus,
      onFocusChange: (v) {
        if (_focusVisible != v) {
          setState(() => _focusVisible = v);
        }
      },
      onKeyEvent: _onKey,
      child: MouseRegion(
        cursor: widget.enabled ? SystemMouseCursors.click : MouseCursor.defer,
        onEnter: (_) => setState(() => _hover = true),
        onExit: (_) => setState(() => _hover = false),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTapDown: _onDown,
          onTapUp: _onUp,
          onTapCancel: _onCancel,
          child: Semantics(
            button: widget.addButtonSemantics,
            enabled: widget.enabled,
            label: widget.semanticLabel,
            hint: widget.hint,
            child: AnimatedBuilder(
              animation: Listenable.merge([_squash, _lean]),
              builder: (context, _) {
                return widget.builder(
                  context,
                  BmpPress(
                    pressed: _down,
                    hovered: _hover,
                    focused: _focusVisible,
                    enabled: widget.enabled,
                    squash: _squash.value,
                    lean: _lean.value,
                  ),
                );
              },
            ),
          ),
        ),
      ),
    );
  }
}

/// The lean as a rotation. Only worth applying to something wide enough that a
/// few degrees reads instead of jitters.
Widget bmpLean(BuildContext context, double lean, Widget child, {double max = 0.045}) {
  if (lean == 0 || !BmpMotion.enabled(context)) {
    return child;
  }
  return Transform.rotate(angle: lean * max, child: child);
}

/// A focus ring drawn outside a plate, at the plate's own radius.
class BmpFocusRing extends StatelessWidget {
  const BmpFocusRing({
    super.key,
    required this.visible,
    required this.child,
    this.radius = BmpTokens.radius,
  });

  final bool visible;
  final Widget child;
  final double radius;

  @override
  Widget build(BuildContext context) {
    if (!visible) {
      return child;
    }
    final p = bmpPalette(context);
    return CustomPaint(
      foregroundPainter: _RingPainter(p: p, radius: radius),
      child: child,
    );
  }
}

class _RingPainter extends CustomPainter {
  const _RingPainter({required this.p, required this.radius});

  final BmpPalette p;
  final double radius;

  @override
  void paint(Canvas canvas, Size size) {
    paintFocus(canvas, Rect.fromLTWH(0, 0, size.width, size.height), p: p, radius: radius);
  }

  @override
  bool shouldRepaint(_RingPainter old) => old.p != p || old.radius != radius;
}
