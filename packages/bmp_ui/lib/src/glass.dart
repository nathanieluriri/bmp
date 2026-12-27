/// Glass that bends what is behind it. The controls that float over the page are
/// made of it, and nothing else is.
library;

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

ui.FragmentProgram? _program;
Future<void>? _loading;
final _ready = ValueNotifier(false);

/// Called once at startup. Until it is done, and on renderers without shader
/// filters, the glass is a plain blur with the same edge.
Future<void> loadGlass() => _loading ??= () async {
      if (!ui.ImageFilter.isShaderFilterSupported) {
        return;
      }
      try {
        _program = await ui.FragmentProgram.fromAsset(
            'packages/bmp_ui/shaders/liquid_glass.frag');
        _ready.value = true;
      } on Exception catch (e) {
        debugPrint('bmp: no refraction, $e');
      }
    }();

class LiquidGlass extends StatelessWidget {
  const LiquidGlass({
    super.key,
    required this.child,
    this.radius = 28,
    this.tint = const Color(0x73303738),
    this.frost = 5,
  });

  final Widget child;
  final double radius;
  final Color tint;

  /// How far the view behind is spread out, for glass with text to read on it.
  final double frost;

  @override
  Widget build(BuildContext context) => DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(radius),
          boxShadow: const [
            BoxShadow(
              color: Color(0x66000000),
              blurRadius: 28,
              offset: Offset(0, 12),
              blurStyle: BlurStyle.outer,
            ),
          ],
        ),
        child: ValueListenableBuilder(
          valueListenable: _ready,
          builder: (context, _, child) => _Glass(
            shader: _program?.fragmentShader(),
            radius: radius,
            tint: tint,
            frost: frost,
            ratio: MediaQuery.devicePixelRatioOf(context),
            child: child,
          ),
          child: child,
        ),
      );
}

class _Glass extends SingleChildRenderObjectWidget {
  const _Glass({
    required this.shader,
    required this.radius,
    required this.tint,
    required this.frost,
    required this.ratio,
    super.child,
  });

  final ui.FragmentShader? shader;
  final double radius;
  final Color tint;
  final double frost;
  final double ratio;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderGlass(shader, radius, tint, frost, ratio);

  @override
  void updateRenderObject(BuildContext context, _RenderGlass renderObject) =>
      renderObject.update(shader, radius, tint, frost, ratio);
}

class _RenderGlass extends RenderProxyBox {
  _RenderGlass(this._shader, this._radius, this._tint, this._frost, this._ratio);

  ui.FragmentShader? _shader;
  double _radius;
  Color _tint;
  double _frost;
  double _ratio;
  final _clip = LayerHandle<ClipRRectLayer>();

  void update(ui.FragmentShader? shader, double radius, Color tint, double frost,
      double ratio) {
    _shader = shader;
    _radius = radius;
    _tint = tint;
    _frost = frost;
    _ratio = ratio;
    markNeedsPaint();
  }

  @override
  bool get alwaysNeedsCompositing => true;

  /// The filter works in pixels of the whole screen, so it has to know where the
  /// pane is.
  ui.ImageFilter _filter(ui.FragmentShader shader, double corner) {
    final to = getTransformTo(null);
    final box = MatrixUtils.transformRect(to, Offset.zero & size);
    final scale = _ratio * (size.width == 0 ? 1 : box.width / size.width);
    final bevel = math.min(size.shortestSide * 0.42, 22.0);
    final values = [
      box.left * _ratio, box.top * _ratio, box.width * _ratio, box.height * _ratio,
      corner * scale,
      bevel * scale,
      bevel * 2.1 * scale,
      _tint.r, _tint.g, _tint.b, _tint.a,
      scale,
      _frost * scale,
    ];
    // The first two floats are the size of the backdrop, which the engine sets.
    for (final (i, v) in values.indexed) {
      shader.setFloat(i + 2, v);
    }
    return ui.ImageFilter.shader(shader);
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    final corner = math.min(_radius, size.shortestSide / 2);
    final shape = RRect.fromRectAndRadius(Offset.zero & size, Radius.circular(corner));
    final shader = _shader;
    _clip.layer = context.pushClipRRect(true, offset, Offset.zero & size, shape,
        (context, offset) {
      final filter = shader == null
          ? ui.ImageFilter.blur(sigmaX: 18, sigmaY: 18, tileMode: TileMode.mirror)
          : _filter(shader, corner);
      context.pushLayer(BackdropFilterLayer(filter: filter), (context, offset) {
        if (shader == null) {
          _plain(context.canvas, shape.shift(offset));
        }
        super.paint(context, offset);
      }, offset);
    }, oldLayer: _clip.layer);
  }

  void _plain(Canvas canvas, RRect shape) {
    final box = shape.outerRect;
    canvas
      ..drawRRect(shape, Paint()..color = _tint)
      ..drawRRect(
          shape.deflate(0.6),
          Paint()
            ..style = PaintingStyle.stroke
            ..strokeWidth = 1.2
            ..shader = ui.Gradient.linear(box.topLeft, box.bottomRight, const [
              Color(0x99FFFFFF), Color(0x1FFFFFFF), Color(0x14FFFFFF), Color(0x59FFFFFF),
            ], const [0, 0.35, 0.7, 1]));
  }

  @override
  void dispose() {
    _clip.layer = null;
    super.dispose();
  }
}
