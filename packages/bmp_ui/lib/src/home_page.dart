// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The first question: where should the sound play?
library;

import 'package:flutter/material.dart';

import 'art.dart';
import 'controls.dart';
import 'settings.dart';
import 'theme.dart';

class HomePage extends StatelessWidget {
  const HomePage({
    super.key,
    required this.isPhone,
    required this.onSend,
    required this.onPlay,
    required this.onSettings,
    this.last,
    this.onLast,
    this.problem,
  });

  final bool isPhone;
  final VoidCallback onSend;
  final VoidCallback onPlay;
  final VoidCallback onSettings;

  /// Where the sound went last time.
  final KnownHub? last;
  final VoidCallback? onLast;
  final String? problem;

  @override
  Widget build(BuildContext context) {
    final here = isPhone ? 'phone' : 'PC';
    final cards = [
      _Choice(
        key: const Key('go-send'),
        title: 'On another device',
        detail: 'Send this $here\'s sound to it.',
        color: Look.teal,
        art: Art.device(!isPhone),
        onTap: onSend,
      ),
      _Choice(
        key: const Key('go-play'),
        title: 'On this $here',
        detail: 'Play what other devices send.',
        color: Look.ember,
        art: Art.device(isPhone),
        onTap: onPlay,
      ),
    ];
    return Stage(
      color: Look.teal,
      width: 920,
      align: MediaQuery.sizeOf(context).width < 700 ? null : MainAxisAlignment.center,
      leading: Row(
        children: [
          const ArtImage(Art.rings, size: 44),
          const SizedBox(width: 8),
          Text('BMP', style: Look.title),
        ],
      ),
      actions: [
        GlassButton(
          key: const Key('settings'),
          icon: Icons.settings_rounded,
          label: 'Settings',
          onTap: onSettings,
        ),
      ],
      dock: last == null
          ? null
          : DeviceRow(
              key: const Key('last'),
              name: last!.name,
              detail: 'Play there again',
              art: Art.device(!isPhone),
              onTap: onLast,
              trailing: const Padding(
                padding: EdgeInsets.only(right: 6),
                child: Icon(Icons.play_arrow_rounded, size: 32, color: Look.ink),
              ),
            ),
      children: [
        const SizedBox(height: 16),
        Text('Where should\nthe sound play?', style: Look.display),
        const SizedBox(height: 24),
        if (problem != null) Note(problem!, key: const Key('startup-error')),
        LayoutBuilder(
          builder: (context, box) => box.maxWidth < 640
              ? Column(children: [cards[0], const SizedBox(height: 16), cards[1]])
              : Row(children: [
                  Expanded(child: cards[0]),
                  const SizedBox(width: 20),
                  Expanded(child: cards[1]),
                ]),
        ),
      ],
    );
  }
}

class _Choice extends StatelessWidget {
  const _Choice({
    super.key,
    required this.title,
    required this.detail,
    required this.color,
    required this.art,
    required this.onTap,
  });

  final String title;
  final String detail;
  final Color color;
  final Art art;
  final VoidCallback onTap;

  bool get _wide => art == Art.laptop;

  @override
  Widget build(BuildContext context) => Tilt(
        builder: (context, lean) => Pressable(
          onTap: onTap,
          radius: 24,
          give: 0.03,
          child: SizedBox(
            height: 208,
            child: Stack(
              clipBehavior: Clip.none,
              children: [
                Positioned.fill(
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      borderRadius: BorderRadius.circular(24),
                      gradient: RadialGradient(
                        center: const Alignment(0.65, -0.3),
                        radius: 1.3,
                        colors: [Color.lerp(color, Look.paper, 0.14)!, color,
                            Color.lerp(color, Look.page, 0.35)!],
                        stops: const [0, 0.45, 1],
                      ),
                      border: Border.all(color: const Color(0x1FFFFFFF)),
                      boxShadow: const [
                        BoxShadow(
                            color: Color(0x73000000),
                            blurRadius: 30,
                            offset: Offset(0, 16)),
                      ],
                    ),
                  ),
                ),
                Positioned(
                  right: (_wide ? 4 : -6) + lean.dx * -9,
                  top: (_wide ? -34 : -26) + lean.dy * 9,
                  child: Floating(
                    shift: art == Art.phone ? 0.4 : 0,
                    child: ArtImage(art, size: _wide ? 196 : 212),
                  ),
                ),
                Positioned(
                  left: 20,
                  bottom: 18,
                  right: 130,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(title, style: Look.title),
                      const SizedBox(height: 4),
                      Text(detail,
                          style: Look.body.copyWith(color: const Color(0xD9FFFFFF))),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      );
}
