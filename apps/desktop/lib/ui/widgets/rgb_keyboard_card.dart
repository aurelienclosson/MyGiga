// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_action.dart';
import '../../models/desktop_enums.dart';
import '../../models/desktop_snapshot.dart';

/// USB-HID `LampArray` RGB Keyboard Backlight control card.
class RgbKeyboardCard extends StatelessWidget {
  const RgbKeyboardCard({
    super.key,
    required this.snapshot,
    required this.onDispatch,
  });

  final DesktopSnapshot snapshot;
  final void Function(DesktopAction action) onDispatch;

  static const List<Color> _swatches = [
    Color(0xFFE5BFA0),
    Color(0xFFFFF3E6),
    Color(0xFFD87A4A),
    Color(0xFF81B29A),
    Color(0xFF7FA6C9),
    Color(0xFFB388EB),
    Color(0xFFE07A5F),
  ];

  void _sendKb(
    KeyboardConfigDto kb, {
    int? r,
    int? g,
    int? b,
    int? brightness,
    KbEffectChoice? effect,
    bool? keepAwake,
    required bool commit,
  }) {
    onDispatch(
      DesktopAction.setKeyboardConfig(
        r: r ?? kb.r,
        g: g ?? kb.g,
        b: b ?? kb.b,
        brightness: brightness ?? kb.brightness,
        effect: effect ?? kb.effect,
        keepAwakeOnIdle: keepAwake ?? kb.keepAwakeOnIdle,
        commit: commit,
      ),
    );
  }

  Future<void> _openRgbPicker(
    BuildContext context,
    Language lang,
    KeyboardConfigDto kb,
  ) async {
    var r = kb.r;
    var g = kb.g;
    var b = kb.b;

    final picked = await showDialog<(int, int, int)>(
      context: context,
      builder: (ctx) {
        return StatefulBuilder(
          builder: (ctx, setState) {
            final preview = Color.fromARGB(255, r, g, b);
            final hex =
                '#${r.toRadixString(16).padLeft(2, '0').toUpperCase()}'
                '${g.toRadixString(16).padLeft(2, '0').toUpperCase()}'
                '${b.toRadixString(16).padLeft(2, '0').toUpperCase()}';
            return AlertDialog(
              title: Text(
                AppStrings.tr(
                    lang, 'Custom RGB Color', 'Couleur RGB sur mesure'),
              ),
              content: SizedBox(
                width: 340,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Row(
                      children: [
                        Container(
                          width: 48,
                          height: 48,
                          decoration: BoxDecoration(
                            color: preview,
                            borderRadius: BorderRadius.circular(10),
                            border: Border.all(
                              color: Theme.of(ctx).colorScheme.outlineVariant,
                            ),
                          ),
                        ),
                        const SizedBox(width: 12),
                        Text(
                          hex,
                          style: Theme.of(ctx).textTheme.titleMedium,
                        ),
                      ],
                    ),
                    const SizedBox(height: 12),
                    _ColorChannelSlider(
                      label: 'R',
                      value: r,
                      color: Colors.redAccent,
                      onChanged: (v) => setState(() => r = v),
                    ),
                    _ColorChannelSlider(
                      label: 'G',
                      value: g,
                      color: Colors.green,
                      onChanged: (v) => setState(() => g = v),
                    ),
                    _ColorChannelSlider(
                      label: 'B',
                      value: b,
                      color: Colors.blueAccent,
                      onChanged: (v) => setState(() => b = v),
                    ),
                  ],
                ),
              ),
              actions: [
                TextButton(
                  onPressed: () => Navigator.of(ctx).pop(),
                  child: Text(AppStrings.tr(lang, 'Cancel', 'Annuler')),
                ),
                FilledButton(
                  onPressed: () => Navigator.of(ctx).pop((r, g, b)),
                  child: Text(AppStrings.tr(lang, 'Apply', 'Appliquer')),
                ),
              ],
            );
          },
        );
      },
    );

    if (picked != null) {
      _sendKb(
        kb,
        r: picked.$1,
        g: picked.$2,
        b: picked.$3,
        commit: true,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final lang = snapshot.language;
    final scheme = Theme.of(context).colorScheme;
    final kb = snapshot.config.keyboard;
    final activeColor = Color.fromARGB(255, kb.r, kb.g, kb.b);

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    AppStrings.tr(
                      lang,
                      'RGB Keyboard (LampArray)',
                      'Clavier RGB (LampArray)',
                    ),
                    style: Theme.of(context).textTheme.titleMedium,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                Chip(
                  visualDensity: VisualDensity.compact,
                  label: Text(
                    kb.effect == KbEffectChoice.off
                        ? AppStrings.tr(lang, 'Off', 'Éteint')
                        : '${kb.brightness}%',
                  ),
                ),
              ],
            ),
            const SizedBox(height: 12),
            SizedBox(
              width: double.infinity,
              child: SegmentedButton<KbEffectChoice>(
                showSelectedIcon: false,
                segments: KbEffectChoice.values
                    .map(
                      (eff) => ButtonSegment<KbEffectChoice>(
                        value: eff,
                        label: Text(
                          AppStrings.kbEffectLabel(lang, eff),
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    )
                    .toList(),
                selected: {kb.effect},
                onSelectionChanged: (sel) {
                  if (sel.isNotEmpty) {
                    _sendKb(kb, effect: sel.first, commit: true);
                  }
                },
              ),
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                for (final c in _swatches)
                  InkWell(
                    borderRadius: BorderRadius.circular(14),
                    onTap: () => _sendKb(
                      kb,
                      r: (c.r * 255).round(),
                      g: (c.g * 255).round(),
                      b: (c.b * 255).round(),
                      commit: true,
                    ),
                    child: Container(
                      width: 26,
                      height: 26,
                      decoration: BoxDecoration(
                        color: c,
                        shape: BoxShape.circle,
                        border: Border.all(
                          color: activeColor.toARGB32() == c.toARGB32()
                              ? scheme.primary
                              : scheme.outlineVariant,
                          width:
                              activeColor.toARGB32() == c.toARGB32() ? 2.5 : 1,
                        ),
                      ),
                    ),
                  ),
                ActionChip(
                  visualDensity: VisualDensity.compact,
                  avatar: Container(
                    width: 14,
                    height: 14,
                    decoration: BoxDecoration(
                      color: activeColor,
                      shape: BoxShape.circle,
                    ),
                  ),
                  label: Text(AppStrings.tr(lang, 'Custom…', 'Perso…')),
                  onPressed: () => _openRgbPicker(context, lang, kb),
                ),
              ],
            ),
            const SizedBox(height: 10),
            Row(
              children: [
                Text(
                  AppStrings.tr(lang, 'Brightness', 'Luminosité'),
                  style: Theme.of(context).textTheme.bodyMedium,
                ),
                Expanded(
                  child: Slider(
                    value: kb.brightness.toDouble().clamp(0, 100),
                    min: 0,
                    max: 100,
                    divisions: 20,
                    label: '${kb.brightness}%',
                    onChanged: (v) {
                      final stepped = (v / 5).round() * 5;
                      _sendKb(kb, brightness: stepped, commit: false);
                    },
                    onChangeEnd: (v) {
                      final stepped = (v / 5).round() * 5;
                      _sendKb(kb, brightness: stepped, commit: true);
                    },
                  ),
                ),
              ],
            ),
            Row(
              children: [
                Expanded(
                  child: Text(
                    AppStrings.tr(
                      lang,
                      'Keep backlit while idle',
                      'Maintenir le rétroéclairage',
                    ),
                    style: Theme.of(context).textTheme.bodyMedium,
                  ),
                ),
                Switch(
                  value: kb.keepAwakeOnIdle,
                  onChanged: (v) => _sendKb(kb, keepAwake: v, commit: true),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

class _ColorChannelSlider extends StatelessWidget {
  const _ColorChannelSlider({
    required this.label,
    required this.value,
    required this.color,
    required this.onChanged,
  });

  final String label;
  final int value;
  final Color color;
  final ValueChanged<int> onChanged;

  @override
  Widget build(BuildContext context) {
    return Row(
      children: [
        SizedBox(width: 20, child: Text(label)),
        Expanded(
          child: Slider(
            value: value.toDouble(),
            min: 0,
            max: 255,
            activeColor: color,
            onChanged: (v) => onChanged(v.round()),
          ),
        ),
        SizedBox(width: 34, child: Text('$value', textAlign: TextAlign.end)),
      ],
    );
  }
}
