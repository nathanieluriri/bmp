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
        art: Art.heroPlay,
        fx: (fx, box) => fx.play(box),
        onTap: onSend,
      ),
      _Choice(
        key: const Key('go-play'),
        title: 'Listen',
        detail: 'Hear another device on this $here',
        color: Look.listen,
        art: Art.heroListen,
        fx: (fx, box) => fx.listen(box),
        onTap: onPlay,
      ),
    ];
    return Stage(
      width: 860,
      align: MediaQuery.sizeOf(context).width < 700 ? null : MainAxisAlignment.center,
      leading: Row(
        children: [
          const ArtImage(Art.rings, size: 40),
          const SizedBox(width: 8),
          Text('BMP', style: Look.title),
        ],
      ),
      actions: [
        RoundButton(
          key: const Key('settings'),
          icon: Art.gear,
          label: 'Settings',
          color: Look.card,
          beat: true, turn: 1.6, fx: (fx, box) => fx.open(box),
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
                child: Coin(plays: true, yellow: false, size: 48),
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

class _Choice extends StatefulWidget {
  const _Choice({
    super.key,
    required this.title,
    required this.detail,
    required this.color,
    required this.art,
    required this.fx,
    required this.onTap,
  });

  final String title;
  final String detail;
  final Color color;
  final Art art;
  final Fx fx;
  final VoidCallback onTap;

  @override
  State<_Choice> createState() => _ChoiceState();
}

class _ChoiceState extends State<_Choice> {
  /// Where the pointer is across the card, from -1 to 1.
  double? _lean;

  @override
  Widget build(BuildContext context) => MouseRegion(
        onHover: (e) => setState(
            () => _lean = (e.localPosition.dx / context.size!.width * 2 - 1).clamp(-1, 1)),
        onExit: (_) => setState(() => _lean = null),
        child: Pressable(
        onTap: widget.onTap,
        radius: 32,
        fx: widget.fx,
        beat: true,
        child: Container(
          constraints: const BoxConstraints(minHeight: 208),
          padding: const EdgeInsets.fromLTRB(24, 16, 14, 16),
          decoration:
              BoxDecoration(color: widget.color, borderRadius: BorderRadius.circular(32)),
          child: Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(widget.title,
                        style: Look.display.copyWith(fontSize: 46, color: Look.onAccent)),
                    const SizedBox(height: 6),
                    ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 170),
                      child: Text(widget.detail,
                          style: Look.body.copyWith(color: Look.onAccent)),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 8),
              Hero3d(widget.art,
                  size: 150, lean: _lean, phase: widget.art == Art.heroPlay ? 0 : 0.35),
            ],
          ),
        ),
      ));
}
