/// The pictures: the logo, and the one drawing that explains the app, sound going
/// from one device to another.
library;

import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'theme.dart';

class Logo extends StatelessWidget {
  const Logo({super.key, required this.size});

  final double size;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
        child: Image.asset('assets/art/rings.webp',
            package: 'bmp_ui',
            width: size,
            height: size,
            filterQuality: FilterQuality.medium,
            gaplessPlayback: true),
      );
}

enum SoundPathMode {
  /// Nothing moves.
  still,

  /// Dots go back and forth between the two while they get to know each other.
  meeting,

  /// Dots run from [SoundPath.from] to [SoundPath.to].
  flowing,

  /// Only one device is known, and rings spread out from it.
  calling,
}

class SoundPath extends StatefulWidget {
  const SoundPath({
    super.key,
    this.from,
    this.to,
    required this.mode,
    this.level = 1,
  });

  /// The one that plays, in teal.
  final IconData? from;

  /// The one that listens, in yellow.
  final IconData? to;
  final SoundPathMode mode;

  /// How loud it is, from 0 to 1.
  final double level;

  @override
  State<SoundPath> createState() => _SoundPathState();
}

class _SoundPathState extends State<SoundPath> with SingleTickerProviderStateMixin {
  late final _time =
      AnimationController(vsync: this, duration: const Duration(milliseconds: 2400));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _aim();
  }

  @override
  void didUpdateWidget(SoundPath old) {
    super.didUpdateWidget(old);
    _aim();
  }

  void _aim() {
    final calm = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    if (widget.mode != SoundPathMode.still && !calm) {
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

  Widget _device(IconData icon, Color color, double shift) => AnimatedBuilder(
        animation: _time,
        builder: (context, child) {
          final beat = widget.mode == SoundPathMode.still
              ? 0.0
              : math.sin((_time.value * 4 + shift) * math.pi * 2) * 0.03;
          return Transform.scale(scaleX: 1 - beat, scaleY: 1 + beat, child: child);
        },
        child: Container(
          width: 108,
          height: 108,
          decoration:
              BoxDecoration(color: color, borderRadius: BorderRadius.circular(34)),
          child: Icon(icon, size: 58, color: Look.onAccent),
        ),
      );

  @override
  Widget build(BuildContext context) {
    final calling = widget.mode == SoundPathMode.calling;
    return ExcludeSemantics(
      child: FittedBox(
        fit: BoxFit.scaleDown,
        child: SizedBox(
          width: 340,
          height: calling ? 250 : 130,
          child: CustomPaint(
            painter: _PathPainter(_time, widget.mode, widget.level),
            child: calling
                ? Center(
                    child: widget.from != null
                        ? _device(widget.from!, Look.play, 0)
                        : _device(widget.to!, Look.listen, 0))
                : Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      _device(widget.from!, Look.play, 0),
                      _device(widget.to!, Look.listen, 0.5),
                    ],
                  ),
          ),
        ),
      ),
    );
  }
}

class _PathPainter extends CustomPainter {
  _PathPainter(this.time, this.mode, this.level) : super(repaint: time);

  final Animation<double> time;
  final SoundPathMode mode;
  final double level;

  @override
  void paint(Canvas canvas, Size size) {
    final middle = size.center(Offset.zero);
    final t = time.value;
    if (mode == SoundPathMode.calling) {
      for (var i = 0; i < 3; i++) {
        final k = (t + i / 3) % 1;
        canvas.drawCircle(
            middle,
            50 + k * 74,
            Paint()
              ..style = PaintingStyle.stroke
              ..strokeWidth = 6 * (1 - k)
              ..color = Look.track);
      }
      return;
    }
    const dots = 5, gap = 124.0;
    for (var i = 0; i < dots; i++) {
      final (at, r) = switch (mode) {
        SoundPathMode.flowing => () {
            final k = (t * 2 + i / dots) % 1;
            return (k, 4 + 6 * math.sin(k * math.pi) * (0.35 + 0.65 * level));
          }(),
        SoundPathMode.meeting => (
            (i + 0.5) / dots,
            4 + 6 * math.pow(math.max(0, math.cos((t * 4 * math.pi) - i * 0.9)), 3),
          ),
        _ => ((i + 0.5) / dots, 4.0),
      };
      final live = mode != SoundPathMode.still;
      canvas.drawCircle(
          Offset(middle.dx + (at - 0.5) * gap, middle.dy),
          r.toDouble(),
          Paint()
            ..color = live ? Color.lerp(Look.play, Look.listen, at)! : Look.track);
    }
  }

  @override
  bool shouldRepaint(_PathPainter old) => old.mode != mode || old.level != level;
}
