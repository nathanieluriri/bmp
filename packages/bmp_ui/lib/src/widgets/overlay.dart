// Things on top of a screen: a question that stops you (dialog), a panel that
// slides in (sheet), a short note that leaves by itself (toast), and a strip that
// stays until the problem does (banner).
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:flutter/material.dart';

import '../design/palette.dart';
import '../design/tokens.dart';
import '../design/typography.dart';
import '../motion/spring.dart';
import '../paint/cel.dart';
import '../paint/glyph.dart';
import 'button.dart';

/// A question with two answers and no way to ignore it. Closes only through its
/// buttons: tapping outside does nothing, because every BMP dialog is either a
/// consent or a refusal and an accidental dismiss must not answer for the user.
class BmpDialog extends StatelessWidget {
  const BmpDialog({
    super.key,
    required this.title,
    required this.body,
    this.primaryLabel,
    this.onPrimary,
    this.secondaryLabel,
    this.onSecondary,
    this.dismissLabel,
    this.lead,
    this.tone = BmpTone.neutral,
  });

  final String title;
  final String body;
  final String? primaryLabel;
  final VoidCallback? onPrimary;
  final String? secondaryLabel;
  final VoidCallback? onSecondary;

  /// A third way out, drawn as a text button. For "Not now".
  final String? dismissLabel;
  final Widget? lead;
  final BmpTone tone;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return PopScope(
      canPop: false,
      child: Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(BmpTokens.inset),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 460),
            child: BmpPlate(
              fill: p.surface,
              radius: BmpTokens.radiusLg,
              border: BmpTokens.borderHeavy,
              padding: const EdgeInsets.all(BmpTokens.inset),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (lead != null) ...[lead!, const SizedBox(height: BmpTokens.gap)],
                  Row(
                    children: [
                      if (tone != BmpTone.neutral) ...[
                        Container(
                          width: 10,
                          height: 10,
                          decoration: BoxDecoration(color: p.toneOf(tone), shape: BoxShape.circle),
                        ),
                        const SizedBox(width: BmpTokens.gapSm),
                      ],
                      Expanded(child: Text(title, style: BmpType.hero(p).copyWith(fontSize: 21))),
                    ],
                  ),
                  const SizedBox(height: BmpTokens.gapSm),
                  Text(body, style: BmpType.body(p).copyWith(color: p.text)),
                  const SizedBox(height: BmpTokens.gapLg),
                  if (primaryLabel != null)
                    BmpButton(
                      label: primaryLabel!,
                      onTap: onPrimary,
                      tone: tone == BmpTone.danger ? BmpButtonTone.danger : BmpButtonTone.primary,
                      size: BmpButtonSize.large,
                      expand: true,
                    ),
                  if (secondaryLabel != null) ...[
                    const SizedBox(height: BmpTokens.gapSm),
                    BmpButton(
                      label: secondaryLabel!,
                      onTap: onSecondary,
                      size: BmpButtonSize.large,
                      expand: true,
                    ),
                  ],
                  if (dismissLabel != null) ...[
                    const SizedBox(height: 4),
                    BmpTextButton(label: dismissLabel!, onTap: () => Navigator.of(context).maybePop()),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Shows [dialog] on a spring. Returns when it is closed.
Future<T?> bmpShowDialog<T>(BuildContext context, {required BmpDialog dialog}) {
  return showGeneralDialog<T>(
    context: context,
    barrierLabel: MaterialLocalizations.of(context).modalBarrierDismissLabel,
    barrierColor: Colors.black.withValues(alpha: 0.62),
    transitionDuration: bmpDuration(context, BmpTokens.enter),
    pageBuilder: (context, _, _) => dialog,
    transitionBuilder: (context, anim, _, child) => _SpringIn(
      animation: anim,
      child: child,
    ),
  );
}

class _SpringIn extends StatelessWidget {
  const _SpringIn({required this.animation, required this.child});

  final Animation<double> animation;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (!BmpMotion.enabled(context)) {
      return child;
    }
    final t = Curves.linear.transform(animation.value);
    final s = BmpSpring(0.86, k: 300, d: 12)..to = 1;
    for (var i = 0; i < (t * 40).round(); i++) {
      s.step(0.016);
    }
    final scale = animation.status == AnimationStatus.reverse
        ? 1 - BmpEasing.inn(animation.value) * 0.12
        : s.x;
    return Opacity(
      opacity: (animation.value * 3).clamp(0.0, 1.0),
      child: Transform.scale(scale: scale, child: Transform.translate(
        offset: Offset(0, (1 - animation.value) * 14),
        child: child,
      )),
    );
  }
}

/// A panel from the bottom edge, for a list of choices that needs room. Dismisses
/// on a drag down or on the barrier, because a sheet never asks for consent.
class BmpSheet extends StatelessWidget {
  const BmpSheet({super.key, required this.title, required this.children, this.leading, this.grabber = true});

  final String title;
  final List<Widget> children;
  final Widget? leading;
  final bool grabber;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Align(
      alignment: Alignment.bottomCenter,
      child: SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(BmpTokens.gapSm),
          child: BmpPlate(
            fill: p.surface,
            radius: BmpTokens.radiusLg,
            border: BmpTokens.borderHeavy,
            padding: const EdgeInsets.fromLTRB(BmpTokens.inset, 8, BmpTokens.inset, BmpTokens.inset),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (grabber)
                  Center(
                    child: Container(
                      width: 46,
                      height: 5,
                      margin: const EdgeInsets.only(bottom: BmpTokens.gapSm),
                      decoration: BoxDecoration(
                        color: p.line,
                        borderRadius: BorderRadius.circular(3),
                      ),
                    ),
                  ),
                Row(
                  children: [
                    if (leading != null) ...[leading!, const SizedBox(width: BmpTokens.gapSm)],
                    Expanded(child: Text(title, style: BmpType.title(p))),
                    BmpIconButton(
                      icon: BmpGlyph.close,
                      tooltip: 'Close',
                      onTap: () => Navigator.of(context).maybePop(),
                    ),
                  ],
                ),
                const SizedBox(height: BmpTokens.gapSm),
                for (final (i, child) in children.indexed) ...[
                  if (i > 0) const SizedBox(height: BmpTokens.gapSm),
                  child,
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }
}

Future<T?> bmpShowSheet<T>(BuildContext context, {required BmpSheet sheet}) {
  return showGeneralDialog<T>(
    context: context,
    barrierDismissible: true,
    barrierLabel: 'Sheet',
    barrierColor: Colors.black.withValues(alpha: 0.5),
    transitionDuration: bmpDuration(context, BmpTokens.enter),
    pageBuilder: (context, _, _) => sheet,
    transitionBuilder: (context, anim, _, child) {
      if (!BmpMotion.enabled(context)) {
        return child;
      }
      final t = anim.status == AnimationStatus.reverse
          ? BmpEasing.inn(anim.value)
          : BmpEasing.out(anim.value);
      return FractionalTranslation(
        translation: Offset(0, (1 - t) * 0.4),
        child: Opacity(opacity: t.clamp(0.0, 1), child: child),
      );
    },
  );
}

/// A short note that leaves by itself. For something the user did, not something
/// that needs an answer.
class BmpToast extends StatelessWidget {
  const BmpToast({super.key, required this.message, this.tone = BmpTone.good, this.actionLabel, this.onAction});

  final String message;
  final BmpTone tone;
  final String? actionLabel;
  final VoidCallback? onAction;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    return Material(
      color: Colors.transparent,
      child: SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(BmpTokens.inset),
          child: Align(
            alignment: Alignment.bottomCenter,
            child: BmpPlate(
              fill: p.raised,
              radius: BmpTokens.radiusSm,
              shadowOffset: BmpTokens.shadowOffsetSm,
              padding: const EdgeInsets.fromLTRB(BmpTokens.gap, 10, BmpTokens.gapSm, 10),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  CustomPaint(
                    size: const Size(14, 14),
                    painter: _ToastMarkPainter(tone: tone, p: p),
                  ),
                  const SizedBox(width: BmpTokens.gapSm),
                  Flexible(
                    child: Text(message, style: BmpType.body(p).copyWith(fontWeight: FontWeight.w600)),
                  ),
                  if (actionLabel != null) ...[
                    const SizedBox(width: 4),
                    BmpTextButton(label: actionLabel!, onTap: onAction),
                  ],
                  const SizedBox(width: 4),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _ToastMarkPainter extends CustomPainter {
  const _ToastMarkPainter({required this.tone, required this.p});

  final BmpTone tone;
  final BmpPalette p;

  @override
  void paint(Canvas canvas, Size size) {
    final box = Offset.zero & size;
    final color = p.toneOf(tone);
    final ink = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2.4
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    canvas.drawCircle(box.center, size.width / 2 - 1.4, ink);
    switch (tone) {
      case BmpTone.great:
        canvas.drawLine(Offset(3, size.height * 0.55), Offset(size.width * 0.42, size.height * 0.75), ink);
        canvas.drawLine(Offset(size.width * 0.42, size.height * 0.75), Offset(size.width - 3, size.height * 0.3), ink);
      case BmpTone.danger:
        canvas.drawLine(Offset(4, 4), Offset(size.width - 4, size.height - 4), ink);
        canvas.drawLine(Offset(size.width - 4, 4), Offset(4, size.height - 4), ink);
      case BmpTone.weak:
      case BmpTone.good:
        canvas.drawLine(Offset(size.width / 2, 3.5), Offset(size.width / 2, size.height * 0.6), ink);
        canvas.drawCircle(Offset(size.width / 2, size.height - 3.5), 1.2, Paint()..color = color);
      case BmpTone.neutral:
        // A lower case i. A dash through a circle reads as a refusal, and a
        // neutral note is not refusing anything.
        canvas.drawCircle(Offset(size.width / 2, 4.6), 1.4, Paint()..color = color);
        canvas.drawLine(Offset(size.width / 2, size.height * 0.34), Offset(size.width / 2, size.height - 4), ink);
    }
  }

  @override
  bool shouldRepaint(_ToastMarkPainter old) => old.tone != tone || old.p != p;
}

/// Puts a toast on the screen for [BmpTokens.dwell] and then takes it away.
void bmpShowToast(
  BuildContext context, {
  required String message,
  BmpTone tone = BmpTone.good,
  String? actionLabel,
  VoidCallback? onAction,
}) {
  final overlay = Overlay.maybeOf(context);
  if (overlay == null) {
    return;
  }
  late final OverlayEntry entry;
  var alive = true;
  entry = OverlayEntry(
    builder: (context) => _ToastIn(
      onDone: () {
        if (!alive) {
          return;
        }
        alive = false;
        entry.remove();
      },
      child: BmpToast(message: message, tone: tone, actionLabel: actionLabel, onAction: onAction),
    ),
  );
  overlay.insert(entry);
}

class _ToastIn extends StatefulWidget {
  const _ToastIn({required this.child, required this.onDone});

  final Widget child;
  final VoidCallback onDone;

  @override
  State<_ToastIn> createState() => _ToastInState();
}

class _ToastInState extends State<_ToastIn> with SingleTickerProviderStateMixin {
  late final AnimationController _in;
  bool _started = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) {
      return;
    }
    // The timing comes from the motion scale, so it has to wait until the tree is
    // mounted enough to be asked.
    _started = true;
    _in = AnimationController(
      vsync: this,
      duration: bmpDuration(context, BmpTokens.enter),
      reverseDuration: bmpDuration(context, BmpTokens.leave),
    );
    _in.forward().then((_) {
      if (!mounted) {
        return;
      }
      Future.delayed(BmpTokens.dwell, () {
        if (mounted) {
          _in.reverse().then((_) => widget.onDone());
        }
      });
    });
  }

  @override
  void dispose() {
    _in.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final live = BmpMotion.enabled(context);
    return AnimatedBuilder(
      animation: _in,
      builder: (context, child) {
        if (!live) {
          return child!;
        }
        final t = _in.status == AnimationStatus.reverse
            ? BmpEasing.inn(_in.value)
            : BmpEasing.back(_in.value);
        return FractionalTranslation(
          translation: Offset(0, (1 - t) * 0.6),
          child: Opacity(opacity: t.clamp(0.0, 1), child: child),
        );
      },
      child: widget.child,
    );
  }
}

/// A strip that stays until the problem goes away. Carries a shape and a word as
/// well as the tone, because a firewall warning that is only red is a firewall
/// warning nobody can see.
class BmpBanner extends StatelessWidget {
  const BmpBanner({
    super.key,
    required this.title,
    required this.body,
    this.tone = BmpTone.weak,
    this.actionLabel,
    this.onAction,
    this.onDismiss,
    this.trailing,
  });

  final String title;
  final String body;
  final BmpTone tone;
  final String? actionLabel;
  final VoidCallback? onAction;
  final VoidCallback? onDismiss;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    final color = p.toneOf(tone);
    return Semantics(
      label: '$title. $body',
      container: true,
      child: BmpPlate(
        fill: p.surface,
        outline: color,
        radius: BmpTokens.radiusSm,
        border: BmpTokens.borderHeavy,
        shadowOffset: BmpTokens.shadowOffsetSm,
        child: Row(
          crossAxisAlignment: tone == BmpTone.neutral ? CrossAxisAlignment.center : CrossAxisAlignment.start,
          children: [
            CustomPaint(size: const Size(20, 20), painter: _ToastMarkPainter(tone: tone, p: p)),
            const SizedBox(width: BmpTokens.gap),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    title.toUpperCase(),
                    style: BmpType.label(p).copyWith(color: color, fontSize: 11),
                  ),
                  const SizedBox(height: 3),
                  Text(body, style: BmpType.body(p).copyWith(fontSize: 14)),
                  if (actionLabel != null) ...[
                    const SizedBox(height: 4),
                    Align(
                      alignment: Alignment.centerLeft,
                      child: BmpTextButton(label: actionLabel!, onTap: onAction),
                    ),
                  ],
                ],
              ),
            ),
            ?trailing,
            if (onDismiss != null)
              BmpIconButton(icon: BmpGlyph.close, tooltip: 'Dismiss', onTap: onDismiss),
          ],
        ),
      ),
    );
  }
}
