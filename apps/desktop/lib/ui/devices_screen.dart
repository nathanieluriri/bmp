// The phones this PC remembers, whether or not they are answering right now.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'parts.dart';
import 'view_models.dart';

class BmpDevicesScreen extends StatelessWidget {
  const BmpDevicesScreen({super.key, required this.model, required this.actions});

  final BmpPcModel model;
  final BmpPcActions actions;

  @override
  Widget build(BuildContext context) {
    final p = bmpPalette(context);
    // A phone that is here now is also on the list, so the count is of ids, not of
    // two tables added together.
    final kept = {
      for (final peer in model.phones) peer.deviceId,
      for (final phone in model.paired) phone.deviceId,
    };
    return BmpPcBody(
      children: [
        BmpPcLead(
          title: 'Phones this PC knows',
          body: 'Approving a code once is what puts a phone on this list. A '
              'forgotten phone has to be approved again, and nothing else changes.',
          mark: BmpGlyph.phone,
          trailing: BmpButton(
            label: 'Refresh',
            icon: BmpGlyph.refresh,
            size: BmpButtonSize.compact,
            onTap: actions.onRefreshDevices,
          ),
        ),
        if (model.paired.isEmpty && model.phones.isEmpty)
          BmpCard(
            child: BmpEmptyState(
              title: 'No phone has been allowed here',
              body: 'Pair the first one from the phone: open BMP, pick ${model.hubName}, '
                  'then check the code on both screens.',
              mark: BmpEmptyMark.devices,
              action: BmpButton(
                label: 'Back to the hub',
                tone: BmpButtonTone.primary,
                icon: BmpGlyph.forward,
                onTap: actions.onBack,
              ),
            ),
          )
        else
          BmpCard(
            title: 'Paired',
            lead: BmpGlyphIcon(glyph: BmpGlyph.key, size: 22, color: p.line),
            trailing: BmpStatusPill(label: '${kept.length} kept'),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final peer in model.phones) ...[
                  BmpDeviceRow(
                    key: Key('live-${peer.deviceId}'),
                    name: peer.name,
                    sub: model.features.counters ? peer.detail : peer.plainDetail,
                    icon: BmpGlyph.phone,
                    level: peer.muted ? 0 : peer.level,
                    health: peer.health,
                    trailing: BmpButton(
                      label: 'Open',
                      size: BmpButtonSize.compact,
                      onTap: actions.onBack,
                    ),
                  ),
                  const SizedBox(height: BmpTokens.gapSm),
                ],
                for (final phone in model.paired) ...[
                  BmpDeviceRow(
                    key: Key('paired-${phone.deviceId}'),
                    name: phone.name,
                    // One line of truth per row. A status pill beside a button
                    // does not fit, so the version is a sentence instead.
                    sub: phone.versionOk
                        ? (phone.lastSeen == null ? 'Never connected since' : 'Last heard ${phone.lastSeen}')
                        : 'Paired on an older version',
                    icon: BmpGlyph.phone,
                    health: phone.online ? BmpHealth.great : BmpHealth.offline,
                    trailing: BmpIconButton(
                      key: Key('forget-${phone.deviceId}'),
                      icon: BmpGlyph.trash,
                      tooltip: 'Forget ${phone.name}',
                      size: 40,
                      onTap: () => actions.onForget?.call(phone),
                    ),
                  ),
                  const SizedBox(height: BmpTokens.gapSm),
                ],
              ],
            ),
          ),
        BmpCard(
          title: 'What forgetting does',
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const BmpOneLine(
                label: 'For this PC',
                value: 'The stored key is deleted, so the next session needs a new '
                    'code.',
              ),
              const BmpOneLine(
                label: 'For the phone',
                value: 'Nothing. It still lists this PC and has to be told again '
                    'from here.',
              ),
              const BmpOneLine(
                label: 'Keys on this PC',
                value: 'One per phone, kept in the BMP folder. Deleting the file '
                    'means re-pairing every phone.',
              ),
            ],
          ),
        ),
      ],
    );
  }
}
