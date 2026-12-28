/// The 3D pieces, rendered in Blender by tool/art, and the one drawing that explains
/// the app: sound going from one device to another.
library;

import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'art_atlas.g.dart';
import 'motion.dart';
import 'theme.dart';

enum Art {
  rings,
  phoneTeal('phone_teal'),
  laptopTeal('laptop_teal'),
  phoneYellow('phone_yellow'),
  laptopYellow('laptop_yellow'),
  stop,
  next,
  previous,
  speaker,
  muted,
  gear,
  refresh,
  back,
  forward,
  close,
  copy,
  expand,
  more,
  check,
  alert,
  coinTeal('coin_teal'),
  coinYellow('coin_yellow'),
  heroPlay('hero_play'),
  heroListen('hero_listen');

  const Art([this._file]);

  final String? _file;

  String get asset => 'assets/art/${_file ?? name}.webp';

  /// Teal while it plays, yellow while it listens.
  static Art device({required bool isPhone, required bool plays}) => plays
      ? (isPhone ? phoneTeal : laptopTeal)
      : (isPhone ? phoneYellow : laptopYellow);

  ImageProvider get image => AssetImage(asset, package: 'bmp_ui');

  /// Decodes everything ahead, so that nothing pops in late.
  static void warmUp(BuildContext context) {
    unawaited(FxPieces.load());
    for (final a in values) {
      unawaited(precacheImage(a.image, context, onError: (_, _) {}));
    }
  }
}

class ArtImage extends StatelessWidget {
  const ArtImage(this.art, {super.key, required this.size});

  final Art art;
  final double size;

  @override
  Widget build(BuildContext context) => Image(
        image: art.image,
        width: size,
        height: size,
        filterQuality: FilterQuality.medium,
        gaplessPlayback: true,
        excludeFromSemantics: true,
      );
}

/// The small pieces that effects are made of, all in one picture.
abstract final class FxPieces {
  static ui.Image? sheet;
  static Future<void>? _loading;

  static Future<void> load() => _loading ??= _load();

  static Future<void> _load() async {
    final data = await rootBundle.loadBuffer('packages/bmp_ui/assets/art/fx.webp');
    final codec = await ui.instantiateImageCodecFromBuffer(data);
    sheet = (await codec.getNextFrame()).image;
    codec.dispose();
  }

  static final _paint = Paint()..filterQuality = FilterQuality.medium;

  /// [name] with its middle at [at], [size] large.
  static void draw(Canvas canvas, String name, Offset at, double size,
          {double turn = 0, double alpha = 1, double squash = 1}) =>
      cut(canvas, fxPieces[name]!, at, Size(size * squash, size), turn: turn, alpha: alpha);

  static void cut(Canvas canvas, Rect from, Offset at, Size size,
      {double turn = 0, double alpha = 1}) {
    final image = sheet;
    if (image == null || size.width.abs() < 0.5 || size.height < 0.5 || alpha <= 0) return;
    _paint.color = Color.fromRGBO(0, 0, 0, alpha.clamp(0, 1));
    canvas
      ..save()
      ..translate(at.dx, at.dy)
      ..rotate(turn)
      ..drawImageRect(image, from,
          Rect.fromCenter(center: Offset.zero, width: size.width, height: size.height), _paint)
      ..restore();
  }
}

/// The white ball that switches and sliders are moved by.
class Knob extends StatelessWidget {
  const Knob({super.key, required this.size});

  final double size;

  @override
  Widget build(BuildContext context) => FutureBuilder(
        future: FxPieces.load(),
        builder: (context, _) =>
            CustomPaint(size: Size.square(size), painter: const _KnobPainter()),
      );
}

class _KnobPainter extends CustomPainter {
  const _KnobPainter();

  @override
  void paint(Canvas canvas, Size size) {
    final middle = size.center(Offset.zero);
    if (FxPieces.sheet == null) {
      canvas.drawCircle(middle, size.width / 2, Paint()..color = Look.ink);
      return;
    }
    canvas.drawOval(
        Rect.fromCenter(
            center: middle + Offset(0, size.height * 0.1),
            width: size.width * 0.98,
            height: size.height * 0.98),
        Paint()
          ..color = const Color(0x55000000)
          ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 3));
    // The ball fills 83 percent of its cell.
    FxPieces.draw(canvas, 'knob', middle, size.width / 0.83);
  }

  @override
  bool shouldRepaint(_KnobPainter old) => true;
}

/// One frame out of a sheet of rendered frames.
class SheetFrame extends StatefulWidget {
  const SheetFrame(this.art,
      {super.key, required this.columns, required this.rows, required this.frame, required this.size});

  final Art art;
  final int columns;
  final int rows;
  final int frame;
  final double size;

  @override
  State<SheetFrame> createState() => _SheetFrameState();
}

class _SheetFrameState extends State<SheetFrame> {
  ImageStream? _stream;
  ImageInfo? _info;
  late final _listener = ImageStreamListener((info, _) {
    if (mounted) {
      setState(() {
        _info?.dispose();
        _info = info;
      });
    }
  }, onError: (_, _) {});

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final stream = widget.art.image.resolve(createLocalImageConfiguration(context));
    if (stream.key != _stream?.key) {
      _stream?.removeListener(_listener);
      _stream = stream..addListener(_listener);
    }
  }

  @override
  void dispose() {
    _stream?.removeListener(_listener);
    _info?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CustomPaint(
        size: Size.square(widget.size),
        painter: _SheetPainter(_info?.image, widget.columns, widget.rows, widget.frame),
      );
}

class _SheetPainter extends CustomPainter {
  const _SheetPainter(this.image, this.columns, this.rows, this.frame);

  final ui.Image? image;
  final int columns;
  final int rows;
  final int frame;

  @override
  void paint(Canvas canvas, Size size) {
    final sheet = image;
    if (sheet == null) return;
    final w = sheet.width / columns, h = sheet.height / rows;
    canvas.drawImageRect(
        sheet,
        Rect.fromLTWH(frame % columns * w, frame ~/ columns * h, w, h),
        Offset.zero & size,
        Paint()..filterQuality = FilterQuality.medium);
  }

  @override
  bool shouldRepaint(_SheetPainter old) => old.frame != frame || old.image != image;
}

/// A coin with play on one side and pause on the other, that flips when they change.
class Coin extends StatefulWidget {
  const Coin({super.key, required this.plays, required this.yellow, required this.size});

  /// Shows the side that says play.
  final bool plays;
  final bool yellow;
  final double size;

  @override
  State<Coin> createState() => _CoinState();
}

class _CoinState extends State<Coin> {
  static const _frames = 24;
  late int _sides = widget.plays ? 0 : 1;

  @override
  void didUpdateWidget(Coin old) {
    super.didUpdateWidget(old);
    if (old.plays != widget.plays) _sides++;
  }

  @override
  Widget build(BuildContext context) => SpringValue(
        target: _sides.toDouble(),
        stiffness: 110,
        damping: 11,
        builder: (context, x, _) {
          final hop = math.sin((x % 1) * math.pi).abs();
          return Transform.translate(
            offset: Offset(0, -hop * widget.size * 0.16),
            child: SheetFrame(
              widget.yellow ? Art.coinYellow : Art.coinTeal,
              columns: 6,
              rows: 4,
              frame: (x * _frames / 2).round() % _frames,
              size: widget.size,
            ),
          );
        },
      );
}

/// A large piece that looks around by itself and towards the pointer.
class Hero3d extends StatefulWidget {
  const Hero3d(this.art, {super.key, required this.size, this.lean, this.phase = 0});

  final Art art;
  final double size;

  /// Where to look, from -1 to 1, or null to look around.
  final double? lean;
  final double phase;

  @override
  State<Hero3d> createState() => _Hero3dState();
}

class _Hero3dState extends State<Hero3d> with SingleTickerProviderStateMixin {
  static const _frames = 17;
  late final _time =
      AnimationController(vsync: this, duration: const Duration(milliseconds: 5200));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.maybeDisableAnimationsOf(context) ?? false) {
      _time.stop();
    } else if (!_time.isAnimating) {
      _time.repeat();
    }
  }

  @override
  void dispose() {
    _time.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => SpringValue(
        target: widget.lean ?? 0,
        stiffness: 90,
        damping: 12,
        builder: (context, lean, _) => SpringValue(
          target: widget.lean == null ? 1 : 0,
          stiffness: 60,
          damping: 16,
          builder: (context, idle, _) => AnimatedBuilder(
            animation: _time,
            builder: (context, _) {
              final a = (_time.value + widget.phase) * math.pi * 2;
              final look = (math.sin(a) * 0.62 * idle + lean).clamp(-1.0, 1.0);
              return Transform.translate(
                offset: Offset(0, math.sin(a * 2) * 4),
                child: SheetFrame(
                  widget.art,
                  columns: 5,
                  rows: 4,
                  frame: ((look + 1) / 2 * (_frames - 1)).round(),
                  size: widget.size,
                ),
              );
            },
          ),
        ),
      );
}

enum SoundPathMode {
  /// Nothing moves.
  still,

  /// A ball bounces between the two while they get to know each other.
  meeting,

  /// Notes jump from the one that plays to the one that listens.
  flowing,

  /// Only one device is known, and rings spread out from it.
  calling,
}

class SoundPath extends StatefulWidget {
  const SoundPath({
    super.key,
    this.fromPhone,
    this.toPhone,
    required this.mode,
    this.level = 1,
  });

  /// Whether the one that plays is a phone. Null if it is not known yet.
  final bool? fromPhone;

  /// Whether the one that listens is a phone. Null if it is not known yet.
  final bool? toPhone;
  final SoundPathMode mode;

  /// How loud it is, from 0 to 1.
  final double level;

  @override
  State<SoundPath> createState() => _SoundPathState();
}

class _SoundPathState extends State<SoundPath> with SingleTickerProviderStateMixin {
  final _seconds = ValueNotifier(0.0);
  final _level = Spring(0, stiffness: 60, damping: 14);
  late final Ticker _ticker = createTicker(_tick);
  Duration _last = Duration.zero;

  void _tick(Duration now) {
    final dt = (now - _last).inMicroseconds / 1e6;
    _last = now;
    _level.step(dt);
    _seconds.value += math.min(dt, 0.1);
  }

  void _aim() {
    _level.to = math.sqrt(widget.level.clamp(0, 1));
    final calm = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    if (widget.mode != SoundPathMode.still && !calm) {
      if (!_ticker.isActive) {
        _last = Duration.zero;
        _ticker.start();
      }
    } else {
      _ticker.stop();
    }
  }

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

  @override
  void dispose() {
    _ticker.dispose();
    _seconds.dispose();
    super.dispose();
  }

  /// How hard a device is squashed right now by what leaves or lands on it.
  double _hit(double t, {required bool lands}) {
    final (beat, at) = switch (widget.mode) {
      SoundPathMode.flowing => (_PathPainter.flow / _PathPainter.notes, lands ? 0.94 : 0.04),
      SoundPathMode.meeting => (_PathPainter.bounce, lands ? 0.5 : 0.0),
      _ => (0.0, 0.0),
    };
    if (beat == 0) return 0;
    final since = ((t / beat - at) % 1) * beat;
    return math.exp(-since * 9) * math.sin(since * 26) * 0.09;
  }

  Widget _device(bool isPhone, {required bool plays}) => ValueListenableBuilder(
        valueListenable: _seconds,
        builder: (context, t, child) {
          final hit = _hit(t, lands: !plays);
          return Transform.scale(
              scaleX: 1 + hit,
              scaleY: 1 - hit,
              alignment: Alignment.bottomCenter,
              child: child);
        },
        child: ArtImage(Art.device(isPhone: isPhone, plays: plays), size: 136),
      );

  @override
  Widget build(BuildContext context) {
    final calling = widget.mode == SoundPathMode.calling;
    final from = widget.fromPhone, to = widget.toPhone;
    return ExcludeSemantics(
      child: FittedBox(
        fit: BoxFit.scaleDown,
        child: SizedBox(
          width: 350,
          height: calling ? 270 : 190,
          child: CustomPaint(
            painter: calling
                ? _CallPainter(_seconds, from != null ? Look.play : Look.listen)
                : null,
            foregroundPainter: calling ? null : _PathPainter(_seconds, widget.mode, _level),
            child: calling
                ? Center(child: _device((from ?? to)!, plays: from != null))
                : Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    crossAxisAlignment: CrossAxisAlignment.end,
                    children: [_device(from!, plays: true), _device(to!, plays: false)],
                  ),
          ),
        ),
      ),
    );
  }
}

class _CallPainter extends CustomPainter {
  _CallPainter(this.seconds, this.color) : super(repaint: seconds);

  final ValueNotifier<double> seconds;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final middle = size.center(Offset.zero);
    for (var i = 0; i < 3; i++) {
      final k = (seconds.value / 2.6 + i / 3) % 1;
      canvas.drawCircle(
          middle,
          58 + easeOut(k) * 76,
          Paint()
            ..color = color.withValues(alpha: 0.16 * (1 - k) * math.min(1, k * 6)));
    }
  }

  @override
  bool shouldRepaint(_CallPainter old) => old.color != color;
}

class _PathPainter extends CustomPainter {
  _PathPainter(this.seconds, this.mode, this.level) : super(repaint: seconds);

  static const flow = 1.8, bounce = 1.3;
  static const notes = 3;

  final ValueNotifier<double> seconds;
  final SoundPathMode mode;
  final Spring level;

  @override
  void paint(Canvas canvas, Size size) {
    final t = seconds.value;
    final from = Offset(size.width * 0.27, size.height * 0.5);
    final to = Offset(size.width * 0.73, size.height * 0.5);
    Offset along(double k, double height) =>
        Offset.lerp(from, to, k)! - Offset(0, math.sin(k * math.pi) * height);
    switch (mode) {
      case SoundPathMode.flowing:
        final height = 44 + 34 * level.x;
        for (var i = 0; i < notes; i++) {
          final k = (t / flow + i / notes) % 1;
          final grown = easeBack((k / 0.22).clamp(0, 1)) * (1 - easeIn(((k - 0.8) / 0.2).clamp(0, 1)));
          final size = (30 + 14 * level.x) * grown;
          final at = along(k, height), turn = math.sin(k * 7 + i) * 0.35;
          final mix = ((k - 0.4) / 0.2).clamp(0.0, 1.0);
          FxPieces.draw(canvas, 'note_teal', at, size, turn: turn, alpha: 1 - mix);
          FxPieces.draw(canvas, 'note_yellow', at, size, turn: turn, alpha: mix);
        }
      case SoundPathMode.meeting:
        for (var i = 4; i >= 0; i--) {
          final q = (t / bounce - i * 0.028) % 1;
          final kk = q < 0.5 ? q * 2 : 2 - q * 2;
          FxPieces.draw(canvas, 'knob', along(kk, 74), i == 0 ? 26 : 17 - i * 2.5,
              alpha: i == 0 ? 1 : 0.35 - i * 0.06);
        }
      default:
        for (var i = 0; i < 3; i++) {
          canvas.drawCircle(
              Offset(size.width / 2 + (i - 1) * 18, size.height * 0.62), 4, Paint()..color = Look.track);
        }
    }
  }

  @override
  bool shouldRepaint(_PathPainter old) => old.mode != mode;
}
