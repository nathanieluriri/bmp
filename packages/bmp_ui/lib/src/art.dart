/// The rendered 3D pieces, and the ways they and the cards move.
library;

import 'dart:math' as math;

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import 'motion.dart';
import 'theme.dart';

enum Art {
  phone,
  laptop,
  rings;

  static Art device(bool isPhone) => isPhone ? phone : laptop;

  String get asset => 'assets/art/$name.webp';
}

class ArtImage extends StatelessWidget {
  const ArtImage(this.art, {super.key, required this.size});

  final Art art;
  final double size;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
        child: Image.asset(art.asset,
            package: 'bmp_ui',
            width: size,
            height: size,
            filterQuality: FilterQuality.medium,
            gaplessPlayback: true),
      );
}

/// One colour at the top of the page that is gone before the content starts.
class Wash extends StatelessWidget {
  const Wash(this.color, {super.key, this.reach = 0.36});

  final Color color;

  /// How far down it goes, as a fraction of the page.
  final double reach;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder(
        tween: ColorTween(end: color),
        duration: const Duration(milliseconds: 600),
        builder: (context, c, _) => DecoratedBox(
          decoration: BoxDecoration(
            gradient: LinearGradient(
              begin: Alignment.topCenter,
              end: Alignment.bottomCenter,
              stops: [0, reach * 0.55, reach],
              colors: [
                Color.lerp(Look.page, c, 0.46)!,
                Color.lerp(Look.page, c, 0.13)!,
                Look.page,
              ],
            ),
          ),
          child: const SizedBox.expand(),
        ),
      );
}

/// Bobs and turns a little, like something held up by air.
class Floating extends StatefulWidget {
  const Floating({super.key, required this.child, this.shift = 0, this.moving = true});

  final Widget child;

  /// Where in the cycle to start, so that two of these do not move together.
  final double shift;
  final bool moving;

  @override
  State<Floating> createState() => _FloatingState();
}

class _FloatingState extends State<Floating> with SingleTickerProviderStateMixin {
  late final _time =
      AnimationController(vsync: this, duration: const Duration(seconds: 6));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _aim();
  }

  @override
  void didUpdateWidget(Floating old) {
    super.didUpdateWidget(old);
    _aim();
  }

  void _aim() {
    final calm = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    if (widget.moving && !calm) {
      if (!_time.isAnimating) _time.repeat();
    } else {
      _time.stop();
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
        builder: (context, child) {
          final a = (_time.value + widget.shift) * math.pi * 2;
          return Transform(
            alignment: Alignment.center,
            transform: _perspective()
              ..translateByDouble(0, math.sin(a) * 5, 0, 1)
              ..rotateY(math.cos(a) * 0.07)
              ..rotateX(math.sin(a) * 0.04),
            child: child,
          );
        },
        child: widget.child,
      );
}

Matrix4 _perspective() => Matrix4.identity()..setEntry(3, 2, 0.0014);

/// Leans towards the finger or the pointer. [builder] gets the lean, from -1 to 1
/// each way, so that what lies on top can move further than what lies below.
class Tilt extends StatefulWidget {
  const Tilt({super.key, required this.builder});

  final Widget Function(BuildContext context, Offset lean) builder;

  @override
  State<Tilt> createState() => _TiltState();
}

class _TiltState extends State<Tilt> with SingleTickerProviderStateMixin {
  final _x = Spring(0, stiffness: 210, damping: 18);
  final _y = Spring(0, stiffness: 210, damping: 18);
  late final Ticker _ticker = createTicker(_tick);
  Duration _last = Duration.zero;

  void _aim(Offset? at) {
    if (MediaQuery.maybeDisableAnimationsOf(context) ?? false) {
      return;
    }
    final size = context.size;
    if (at == null || size == null || size.isEmpty) {
      _x.to = _y.to = 0;
    } else {
      _x.to = (at.dx / size.width * 2 - 1).clamp(-1, 1);
      _y.to = (at.dy / size.height * 2 - 1).clamp(-1, 1);
    }
    if (!_ticker.isActive) {
      _last = Duration.zero;
      _ticker.start();
    }
  }

  void _tick(Duration now) {
    final dt = (now - _last).inMicroseconds / 1e6;
    _last = now;
    setState(() {
      _x.step(dt);
      _y.step(dt);
    });
    if (_x.still && _y.still) {
      _ticker.stop();
    }
  }

  @override
  void dispose() {
    _ticker.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MouseRegion(
        onHover: (e) => _aim(e.localPosition),
        onExit: (_) => _aim(null),
        child: Listener(
          onPointerDown: (e) => _aim(e.localPosition),
          onPointerMove: (e) => _aim(e.localPosition),
          onPointerUp: (_) => _aim(null),
          onPointerCancel: (_) => _aim(null),
          child: Transform(
            alignment: Alignment.center,
            transform: _perspective()
              ..rotateY(_x.x * 0.11)
              ..rotateX(-_y.x * 0.11),
            child: widget.builder(context, Offset(_x.x, _y.x)),
          ),
        ),
      );
}
