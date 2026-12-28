// The in-SDK Material library is deliberate, see AGENTS.md.
// ignore_for_file: deprecated_member_use

/// The first question: play, or listen?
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
        title: 'Play',
        detail: 'Send this $here\'s sound to another device',
        color: Look.play,
        icon: Icons.play_arrow_rounded,
        fx: (fx, box) => fx.play(box),
        onTap: onSend,
      ),
      _Choice(
        key: const Key('go-play'),
        title: 'Listen',
        detail: 'Hear another device on this $here',
        color: Look.listen,
        icon: Icons.headphones_rounded,
        fx: (fx, box) => fx.listen(box),
        onTap: onPlay,
      ),
    ];
    return Stage(
      width: 860,
      align: MediaQuery.sizeOf(context).width < 700 ? null : MainAxisAlignment.center,
      leading: Row(
        children: [
          const Logo(size: 40),
          const SizedBox(width: 8),
          Text('BMP', style: Look.title),
        ],
      ),
      actions: [
        RoundButton(
          key: const Key('settings'),
          icon: Icons.settings_rounded,
          label: 'Settings',
          color: Look.card,
          fx: (fx, box) => fx.open(box),
          onTap: onSettings,
        ),
      ],
      dock: last == null
          ? null
          : DeviceRow(
              key: const Key('last'),
              name: last!.name,
              detail: 'Play there again',
              isPhone: !isPhone,
              fx: (fx, box) => fx.picked(box),
              onTap: onLast,
              trailing: const Padding(
                padding: EdgeInsets.only(right: 6),
                child: Icon(Icons.play_circle_rounded, size: 40, color: Look.play),
              ),
            ),
      children: [
        const SizedBox(height: 12),
        Text('Play or listen?', style: Look.display),
        const SizedBox(height: 8),
        Text('Tap Play on one device and Listen on the other.',
            style: Look.body.copyWith(color: Look.dim)),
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
    required this.icon,
    required this.fx,
    required this.onTap,
  });

  final String title;
  final String detail;
  final Color color;
  final IconData icon;
  final Fx fx;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Pressable(
        onTap: onTap,
        radius: 32,
        fx: fx,
        child: Container(
          constraints: const BoxConstraints(minHeight: 208),
          padding: const EdgeInsets.all(24),
          decoration:
              BoxDecoration(color: color, borderRadius: BorderRadius.circular(32)),
          child: Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(title,
                        style: Look.display.copyWith(fontSize: 46, color: Look.onAccent)),
                    const SizedBox(height: 6),
                    Text(detail, style: Look.body.copyWith(color: Look.onAccent)),
                  ],
                ),
              ),
              const SizedBox(width: 16),
              Container(
                width: 92,
                height: 92,
                decoration:
                    const BoxDecoration(color: Look.onAccent, shape: BoxShape.circle),
                child: Icon(icon, size: 52, color: color),
              ),
            ],
          ),
        ),
      );
}
