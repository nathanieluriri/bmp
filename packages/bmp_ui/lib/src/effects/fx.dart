// The effects layer: a transparent overlay a control can throw marks at, and a
// declarative wrapper that fires one mark when a value changes.
//
// Nothing here repeats on its own. A mark exists because something happened, runs
// once, and is gone. With reduced motion on, the layer draws nothing at all and
// the state change it was punctuating still happens in the same frame.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:flutter/material.dart';

import '../design/palette.dart';
import '../motion/spring.dart';
import 'lettering.dart';
import 'primitives.dart';

/// Which mark to throw. The name says what just happened, not how it looks.
enum BmpFxKind {
  don,
  kach,
  pon,
  shu,
  zuza,
  go,
  puff,
  burst,
  shards,
  ring,
  splash,
  slash,
  lines,
  ticks,
  kira,
}

/// How long a mark is on screen, chosen so the word lands and leaves while the
/// plate under it is still settling.
Duration bmpFxDuration(BmpFxKind kind) => switch (kind) {
      BmpFxKind.don => const Duration(milliseconds: 520),
      BmpFxKind.kach => const Duration(milliseconds: 380),
      BmpFxKind.pon => const Duration(milliseconds: 460),
      BmpFxKind.shu => const Duration(milliseconds: 360),
      BmpFxKind.zuza => const Duration(milliseconds: 620),
      BmpFxKind.go => const Duration(milliseconds: 900),
      BmpFxKind.puff => const Duration(milliseconds: 420),
      BmpFxKind.burst => const Duration(milliseconds: 480),
      BmpFxKind.shards => const Duration(milliseconds: 640),
      BmpFxKind.ring => const Duration(milliseconds: 420),
      BmpFxKind.splash => const Duration(milliseconds: 520),
      BmpFxKind.slash => const Duration(milliseconds: 300),
      BmpFxKind.lines => const Duration(milliseconds: 420),
      BmpFxKind.ticks => const Duration(milliseconds: 460),
      BmpFxKind.kira => const Duration(milliseconds: 700),
    };

BmpFxPaint _paintFor(BmpFxKind kind) => switch (kind) {
      BmpFxKind.don => sfxPaint(BmpSfx.don, capHeight: 30),
      BmpFxKind.kach => sfxPaint(BmpSfx.kach, capHeight: 20),
      BmpFxKind.pon => sfxPaint(BmpSfx.pon, capHeight: 22),
      BmpFxKind.shu => sfxPaint(BmpSfx.shu, capHeight: 20),
      BmpFxKind.zuza => sfxPaint(BmpSfx.zuza),
      BmpFxKind.go => sfxPaint(BmpSfx.go, capHeight: 18),
      BmpFxKind.puff => puffPaint(),
      BmpFxKind.burst => burstPaint(),
      BmpFxKind.shards => shardsPaint(),
      BmpFxKind.ring => ringPaint(),
      BmpFxKind.splash => splashPaint(),
      BmpFxKind.slash => slashPaint(),
      BmpFxKind.lines => linesPaint(),
      BmpFxKind.ticks => ticksPaint(),
      BmpFxKind.kira => kiraPaint(),
    };

/// Fires marks over its child. Reach it with [BmpFxLayer.of] or use [BmpFx] when
/// one mark tied to one value is all a control needs.
class BmpFxLayer extends StatefulWidget {
  const BmpFxLayer({super.key, required this.child, this.clip = false});

  final Widget child;

  /// Off by default: a mark is meant to be able to hang off the edge of a plate,
  /// which is what makes it read as thrown rather than pasted.
  final bool clip;

  @override
  State<BmpFxLayer> createState() => BmpFxLayerState();

  static BmpFxLayerState? maybeOf(BuildContext context) =>
      context.findAncestorStateOfType<BmpFxLayerState>();
}

class BmpFxLayerState extends State<BmpFxLayer> with TickerProviderStateMixin {
  final List<_Playing> _live = [];

  /// How many marks are on screen right now. Only a test reads this.
  int get debugLiveMarks => _live.length;

  void fire(BmpFxKind kind, {Alignment align = Alignment.center, double sizeFactor = 1}) {
    if (!mounted || !BmpMotion.enabled(context)) {
      return;
    }
    _trim();
    final controller = AnimationController(vsync: this, duration: bmpFxDuration(kind));
    _live.add(_Playing(kind, align, sizeFactor, controller));
    controller.forward().whenComplete(() {
      if (mounted) {
        setState(() => _live.removeWhere((e) => e.controller == controller));
      }
      controller.dispose();
    });
    setState(() {});
  }

  /// Marks are short and rare, but a stalled frame could pile them up.
  void _trim() {
    while (_live.length >= 6) {
      final oldest = _live.removeAt(0);
      oldest.controller.dispose();
    }
  }

  @override
  void dispose() {
    for (final e in _live) {
      e.controller.dispose();
    }
    _live.clear();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Stack(
      clipBehavior: widget.clip ? Clip.hardEdge : Clip.none,
      children: [
        widget.child,
        for (final e in _live)
          Positioned.fill(
            child: IgnorePointer(
              child: AnimatedBuilder(
                animation: e.controller,
                builder: (context, _) => CustomPaint(
                  painter: _FxPainter(
                    p: p,
                    fx: _paintFor(e.kind),
                    t: e.controller.value,
                    align: e.align,
                    sizeFactor: e.sizeFactor,
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}

class _Playing {
  _Playing(this.kind, this.align, this.sizeFactor, this.controller);
  final BmpFxKind kind;
  final Alignment align;
  final double sizeFactor;
  final AnimationController controller;
}

class _FxPainter extends CustomPainter {
  const _FxPainter({
    required this.p,
    required this.fx,
    required this.t,
    required this.align,
    required this.sizeFactor,
  });

  final BmpPalette p;
  final BmpFxPaint fx;
  final double t;
  final Alignment align;
  final double sizeFactor;

  @override
  void paint(Canvas canvas, Size size) {
    final box = Rect.fromLTWH(0, 0, size.width, size.height);
    final center = Offset(
      box.center.dx + align.x * box.width * 0.18,
      box.center.dy + align.y * box.height * 0.18,
    );
    final spot = Rect.fromCircle(center: center, radius: size.shortestSide * 0.5 * sizeFactor);
    fx(canvas, spot, t.clamp(0.0, 1), p);
  }

  @override
  bool shouldRepaint(_FxPainter old) =>
      old.t != t || old.p != p || old.align != align || old.sizeFactor != sizeFactor;
}

/// Wraps a child and throws [kind] every time [trigger] changes, including on the
/// first build if [fireOnBuild] is set.
class BmpFx extends StatefulWidget {
  const BmpFx({
    super.key,
    required this.trigger,
    required this.kind,
    required this.child,
    this.align = Alignment.center,
    this.fireOnBuild = false,
  });

  final int trigger;
  final BmpFxKind kind;
  final Widget child;
  final Alignment align;
  final bool fireOnBuild;

  @override
  State<BmpFx> createState() => _BmpFxState();
}

class _BmpFxState extends State<BmpFx> {
  final GlobalKey<BmpFxLayerState> _layer = GlobalKey<BmpFxLayerState>();

  @override
  void initState() {
    super.initState();
    if (widget.fireOnBuild) {
      _fire();
    }
  }

  @override
  void didUpdateWidget(BmpFx old) {
    super.didUpdateWidget(old);
    if (old.trigger != widget.trigger || old.kind != widget.kind) {
      _fire();
    }
  }

  void _fire() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _layer.currentState?.fire(widget.kind, align: widget.align);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    return BmpFxLayer(key: _layer, child: widget.child);
  }
}

/// Reports whether a mark would be drawn at all, so a caller can skip the work of
/// deciding which one.
bool bmpFxEnabled(BuildContext context) => BmpMotion.enabled(context);
