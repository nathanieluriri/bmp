// Finding a PC and getting past its answer. One screen, because the person is in
// one moment: looking for something, comparing a number, or being told no.
// Material from the SDK is deliberate, so this builds on either side of 3.47.
// ignore_for_file: deprecated_member_use
import 'package:bmp_ui/bmp_ui.dart';
import 'package:flutter/material.dart';

import 'parts.dart';
import 'view_models.dart';

class BmpPairScreen extends StatefulWidget {
  const BmpPairScreen({super.key, required this.model, required this.actions});

  final BmpPhoneModel model;
  final BmpPhoneActions actions;

  @override
  State<BmpPairScreen> createState() => _BmpPairScreenState();
}

class _BmpPairScreenState extends State<BmpPairScreen> {
  late final TextEditingController _address = TextEditingController(text: widget.model.address);

  BmpPhoneModel get _m => widget.model;
  BmpPalette get _p => bmpPalette(context);

  @override
  void didUpdateWidget(BmpPairScreen old) {
    super.didUpdateWidget(old);
    if (old.model.address != _m.address && _address.text != _m.address) {
      _address.text = _m.address;
    }
  }

  @override
  void dispose() {
    _address.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return BmpPhoneBody(
      children: [
        BmpStepper(steps: bmpPhoneSteps, index: bmpPhoneStep(_m.phase)),
        BmpLead(
          key: const Key('hint'),
          title: _title(),
          body: _body(),
          mark: BmpGlyph.desktop,
        ),
        Row(
          children: [
            BmpPhasePill(phase: _m.phase),
            const SizedBox(width: BmpTokens.gapSm),
            if (_m.hubName != null)
              Expanded(
                child: Text(
                  _m.hubName!,
                  style: BmpType.meta(_p).copyWith(color: _p.muted),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
          ],
        ),
        ..._state(),
        if (_m.phase == BmpPhase.idle && !_m.searching) _manual(),
      ],
    );
  }

  String _title() => switch (_m.phase) {
        BmpPhase.idle => _m.pcs.isEmpty ? 'Find the PC' : 'Choose the PC',
        BmpPhase.searching => 'Looking for PCs',
        BmpPhase.connecting => 'Saying hello',
        BmpPhase.comparingCode => 'Check this code',
        BmpPhase.waitingForApproval => 'Waiting for the PC',
        BmpPhase.refused => _m.refusal?.title ?? 'The PC said no',
        BmpPhase.ended => _m.ended?.title ?? 'The session ended',
        BmpPhase.connected || BmpPhase.streaming || BmpPhase.reconnecting => 'Connected',
      };

  String _body() => switch (_m.phase) {
        BmpPhase.idle => 'BMP has to be open on the PC, on the same Wi-Fi as this phone.',
        BmpPhase.searching => 'This takes a couple of seconds. Stay on this screen.',
        BmpPhase.connecting => 'Reaching ${_m.hubName ?? "the PC"}. Nothing is playing yet.',
        BmpPhase.comparingCode => 'The same six digits should be on the PC screen.',
        BmpPhase.waitingForApproval => 'Someone has to press Allow on the PC before audio moves.',
        BmpPhase.refused => _m.refusal?.body ?? '',
        BmpPhase.ended => _m.ended?.body ?? '',
        BmpPhase.connected || BmpPhase.streaming || BmpPhase.reconnecting => '',
      };

  /// The block that changes with the state.
  List<Widget> _state() {
    final p = _p;
    switch (_m.phase) {
      case BmpPhase.searching:
        return [
          BmpCard(
            key: const Key('scanning'),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                const BmpLinkMeter(state: 'connecting', height: 84),
                const SizedBox(height: BmpTokens.gapSm),
                Text(
                  _m.pcs.isEmpty
                      ? 'Nothing yet. The PC has to be running BMP.'
                      : '${_m.pcs.length} found so far.',
                  style: BmpType.body(p).copyWith(color: p.muted),
                ),
              ],
            ),
          ),
          if (_m.pcs.isNotEmpty) _found(),
        ];
      case BmpPhase.idle:
        return [
          if (_m.lastPc != null) _lastTime(),
          if (_m.pcs.isNotEmpty)
            _found()
          else if (_m.searched)
            _noneFound(p),
          BmpButton(
            key: const Key('browse'),
            label: 'Find PCs',
            icon: BmpGlyph.search,
            tone: BmpButtonTone.primary,
            expand: true,
            size: BmpButtonSize.large,
            onTap: widget.actions.onSearch,
          ),
        ];
      case BmpPhase.connecting:
        return [
          BmpCard(
            child: Row(
              children: [
                const BmpSpinner(size: 26),
                const SizedBox(width: BmpTokens.gap),
                Expanded(
                  child: Text(
                    'Connecting to ${_m.hubName ?? _m.address}.',
                    style: BmpType.body(p),
                  ),
                ),
              ],
            ),
          ),
          BmpButton(label: 'Cancel', onTap: widget.actions.onCancel),
        ];
      case BmpPhase.comparingCode:
      case BmpPhase.waitingForApproval:
        return [
          _codeCard(p),
          if (_m.phase == BmpPhase.waitingForApproval)
            BmpBanner(
              title: 'Nothing is playing yet',
              body: 'The PC has the request. Press Allow there, or Cancel here.',
              tone: BmpTone.weak,
            ),
          BmpButton(
            label: 'Cancel',
            onTap: widget.actions.onCancel,
            tone: BmpButtonTone.quiet,
          ),
        ];
      case BmpPhase.refused:
        return [
          BmpBanner(
            key: const Key('notice'),
            title: _m.refusal?.title ?? 'The PC said no',
            body: _m.refusal?.body ?? '',
            tone: BmpTone.danger,
            actionLabel: _m.refusal?.action,
            onAction: widget.actions.onSearch,
          ),
          BmpButton(
            key: const Key('browse'),
            label: 'Find PCs',
            icon: BmpGlyph.refresh,
            expand: true,
            onTap: widget.actions.onSearch,
          ),
        ];
      case BmpPhase.ended:
        return [
          BmpBanner(
            key: const Key('notice'),
            title: _m.ended?.title ?? 'The session ended',
            body: _m.ended?.body ?? '',
            tone: BmpTone.weak,
            actionLabel: 'What happened?',
            onAction: () => bmpShowSheet(
              context,
              sheet: BmpSheet(
                title: 'About this session',
                children: [
                  BmpStat(label: 'Packets', value: '${_m.packets}'),
                  BmpStat(label: 'Sent', value: _m.bytesLabel),
                  if (_m.fingerprint != null)
                    BmpStat(label: 'PC key', value: _m.fingerprint!),
                ],
              ),
            ),
          ),
          BmpButton(
            key: const Key('connect'),
            label: _m.ended?.action ?? 'Connect again',
            icon: BmpGlyph.link,
            tone: BmpButtonTone.primary,
            size: BmpButtonSize.large,
            expand: true,
            onTap: () => _connect(null),
          ),
        ];
      case BmpPhase.connected:
      case BmpPhase.streaming:
      case BmpPhase.reconnecting:
        return const [];
    }
  }

  /// The PC from last time, which is the one thing a returning user wants pushed.
  Widget _lastTime() => BmpCard(
        key: const Key('last-pc'),
        emphasis: true,
        title: 'Last time',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            BmpDeviceRow(
              name: _m.lastPc!.name,
              sub: _m.lastPc!.detail,
              icon: BmpGlyph.desktop,
              health: BmpHealth.good,
              status: 'Paired',
              statusTone: BmpTone.good,
              onTap: widget.actions.onSearch,
            ),
            const SizedBox(height: BmpTokens.gapSm),
            BmpButton(
              key: const Key('connect'),
              label: 'Connect to ${_m.lastPc!.name}',
              icon: BmpGlyph.link,
              tone: BmpButtonTone.primary,
              size: BmpButtonSize.large,
              expand: true,
              onTap: () => _connect(_m.lastPc),
            ),
          ],
        ),
      );

  Widget _found() => BmpSection(
        label: 'On this network',
        children: [
          for (final pc in _m.pcs)
            BmpCard(
              key: Key('hub-${pc.address}:${pc.port}'),
              padding: EdgeInsets.zero,
              child: BmpDeviceRow(
                name: pc.name,
                sub: pc.detail,
                icon: BmpGlyph.desktop,
                status: pc.compatible ? null : 'Old version',
                statusTone: BmpTone.weak,
                health: pc.compatible ? BmpHealth.good : BmpHealth.offline,
                onTap: pc.compatible ? () => _connect(pc) : null,
                trailing: const BmpGlyphIcon(glyph: BmpGlyph.forward, size: 18),
              ),
            ),
        ],
      );

  Widget _noneFound(BmpPalette p) => BmpEmptyState(
        key: const Key('empty-hubs'),
        title: 'No PC found',
        body: 'BMP has to be open on the PC, on this Wi-Fi. If it is, type its '
            'address below.',
        mark: BmpEmptyMark.devices,
        action: BmpButton(
          label: 'Search again',
          icon: BmpGlyph.refresh,
          onTap: widget.actions.onSearch,
        ),
      );

  Widget _codeCard(BmpPalette p) => BmpCard(
        emphasis: true,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text('Compare with the PC', style: BmpType.label(p), key: const Key('sas-label')),
            const SizedBox(height: BmpTokens.gapSm),
            BmpPairingCode(
              key: const Key('sas'),
              code: _m.sas ?? '',
              tone: _m.phase == BmpPhase.comparingCode ? BmpTone.weak : BmpTone.good,
              note: _m.fingerprint == null ? null : 'PC key ${_m.fingerprint}',
            ),
            const SizedBox(height: BmpTokens.gapSm),
            BmpTextButton(
              label: 'Copy the code',
              onTap: widget.actions.onCopyCode,
              tone: BmpTextButtonTone.muted,
            ),
          ],
        ),
      );

  /// The typed address, which is the fallback every network needs.
  Widget _manual() => BmpCard(
        title: 'Or type the PC address',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            BmpTextField(
              key: const Key('address'),
              label: 'PC address',
              controller: _address,
              hint: '192.168.1.10',
              helper: 'From the PC screen, or your router.',
              error: _m.addressError,
              keyboardType: TextInputType.url,
              textInputAction: TextInputAction.done,
              onSubmitted: (_) => _connect(null),
            ),
            const SizedBox(height: BmpTokens.gapSm),
            BmpButton(
              key: const Key('connect-typed'),
              label: 'Connect',
              icon: BmpGlyph.link,
              onTap: () => _connect(null),
            ),
          ],
        ),
      );

  void _connect(BmpFoundPc? pc) {
    if (pc != null) {
      widget.actions.onPickPc?.call(pc);
      return;
    }
    widget.actions.onConnectAddress?.call(_address.text);
  }
}
