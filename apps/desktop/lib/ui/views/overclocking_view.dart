// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_action.dart';
import '../../models/desktop_enums.dart';
import '../../models/desktop_snapshot.dart';

/// GPU & CPU Overclocking Studio view: RTX 5060 clock offsets, Intel Core boost/cap/EPP, and crash guard.
class OverclockingView extends StatelessWidget {
  const OverclockingView({
    super.key,
    required this.snapshot,
    required this.onDispatch,
  });

  final DesktopSnapshot snapshot;
  final void Function(DesktopAction action) onDispatch;

  @override
  Widget build(BuildContext context) {
    final lang = snapshot.language;
    final scheme = Theme.of(context).colorScheme;
    final oc = snapshot.config.overclock;
    final meta = snapshot.overclock;
    final gpu = snapshot.telemetry.gpu;
    final onAc = snapshot.telemetry.onAc;

    final cpuCapSliderVal = oc.cpuMaxFreqMhz == 0
        ? 4850.0
        : oc.cpuMaxFreqMhz.toDouble().clamp(2000.0, 4800.0);
    final cpuCapLabel = oc.cpuMaxFreqMhz == 0 || oc.cpuMaxFreqMhz > 4800
        ? AppStrings.tr(lang, 'Unlimited', 'Illimité')
        : '${oc.cpuMaxFreqMhz} MHz';

    final gpuSleepingChip = gpu.isSleeping
        ? AppStrings.tr(lang, 'D3cold Eco Sleep (0 W)', 'Veille Eco D3cold (0 W)')
        : '${gpu.pstate ?? 'NVML'} • ${gpu.powerLimitWatts?.round() ?? 85} W TGP';

    return SingleChildScrollView(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Card(
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          'NVIDIA GeForce RTX 5060',
                          style: Theme.of(context).textTheme.titleMedium,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                      Chip(
                        visualDensity: VisualDensity.compact,
                        backgroundColor: gpu.isSleeping
                            ? scheme.tertiaryContainer
                            : scheme.secondaryContainer,
                        label: Text(gpuSleepingChip),
                      ),
                    ],
                  ),
                  const SizedBox(height: 8),
                  _SliderRow(
                    label: AppStrings.tr(
                        lang, 'GPU Core Offset', 'Offset Cœur GPU'),
                    valueText: _signedMhz(oc.gpuCoreOffsetMhz),
                    value: oc.gpuCoreOffsetMhz.toDouble().clamp(
                          meta.gpuCoreMinMhz.toDouble(),
                          meta.gpuCoreMaxMhz.toDouble(),
                        ),
                    min: meta.gpuCoreMinMhz.toDouble(),
                    max: meta.gpuCoreMaxMhz.toDouble(),
                    divisions:
                        ((meta.gpuCoreMaxMhz - meta.gpuCoreMinMhz) / 5).round(),
                    onChanged: (v) {
                      final stepped = (v / 5).round() * 5;
                      onDispatch(DesktopAction.setGpuCoreOffset(stepped));
                    },
                  ),
                  _SliderRow(
                    label: AppStrings.tr(
                        lang, 'VRAM Memory Offset', 'Offset Mémoire VRAM'),
                    valueText: _signedMhz(oc.gpuMemOffsetMhz),
                    value: oc.gpuMemOffsetMhz.toDouble().clamp(
                          meta.gpuMemMinMhz.toDouble(),
                          meta.gpuMemMaxMhz.toDouble(),
                        ),
                    min: meta.gpuMemMinMhz.toDouble(),
                    max: meta.gpuMemMaxMhz.toDouble(),
                    divisions:
                        ((meta.gpuMemMaxMhz - meta.gpuMemMinMhz) / 25).round(),
                    onChanged: (v) {
                      final stepped = (v / 25).round() * 25;
                      onDispatch(DesktopAction.setGpuMemOffset(stepped));
                    },
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 10),
          Card(
            child: Padding(
              padding: const EdgeInsets.all(14),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          'Intel Core CPU (${snapshot.cpuShortName})',
                          style: Theme.of(context).textTheme.titleMedium,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                      Chip(
                        visualDensity: VisualDensity.compact,
                        label: Text(
                          '${onAc ? AppStrings.tr(lang, 'AC', 'Secteur') : AppStrings.tr(lang, 'Battery', 'Batterie')} • EPP ${snapshot.activeEpp}%',
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 8),
                  Text(
                    AppStrings.tr(lang, 'CPU Turbo Boost', 'Turbo Boost CPU'),
                    style: Theme.of(context).textTheme.labelLarge,
                  ),
                  const SizedBox(height: 6),
                  SizedBox(
                    width: double.infinity,
                    child: SegmentedButton<CpuBoostChoice>(
                      segments: CpuBoostChoice.values
                          .map(
                            (b) => ButtonSegment<CpuBoostChoice>(
                              value: b,
                              label: Text(AppStrings.cpuBoostLabel(lang, b)),
                            ),
                          )
                          .toList(),
                      selected: {snapshot.activeCpuBoost},
                      onSelectionChanged: (sel) {
                        if (sel.isNotEmpty) {
                          onDispatch(DesktopAction.setCpuBoost(sel.first));
                        }
                      },
                    ),
                  ),
                  const SizedBox(height: 8),
                  _SliderRow(
                    label: AppStrings.tr(
                        lang, 'CPU Frequency Cap', 'Plafond Fréquence CPU'),
                    valueText: cpuCapLabel,
                    value: cpuCapSliderVal,
                    min: 2000,
                    max: 4850,
                    divisions: 57,
                    onChanged: (v) {
                      final stepped = (v / 50).round() * 50;
                      onDispatch(DesktopAction.setCpuMaxFreq(
                          stepped > 4800 ? 0 : stepped));
                    },
                  ),
                  _SliderRow(
                    label: AppStrings.tr(
                      lang,
                      'Energy Performance Preference (EPP)',
                      'Préférence Efficacité Énergétique (EPP)',
                    ),
                    valueText: '${snapshot.activeEpp}%',
                    value: snapshot.activeEpp.toDouble().clamp(0, 100),
                    min: 0,
                    max: 100,
                    divisions: 20,
                    onChanged: (v) {
                      final stepped = (v / 5).round() * 5;
                      onDispatch(DesktopAction.setCpuEpp(stepped));
                    },
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 10),
          Card(
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
              child: Wrap(
                spacing: 12,
                runSpacing: 10,
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Chip(
                    visualDensity: VisualDensity.compact,
                    backgroundColor: meta.ocUncleanRecovery
                        ? scheme.errorContainer
                        : scheme.surfaceContainerHigh,
                    avatar: Icon(
                      meta.ocUncleanRecovery
                          ? Icons.restore_rounded
                          : Icons.shield_outlined,
                      size: 16,
                      color: meta.ocUncleanRecovery
                          ? scheme.onErrorContainer
                          : scheme.primary,
                    ),
                    label: Text(
                      meta.ocUncleanRecovery
                          ? AppStrings.tr(
                              lang,
                              'oc_guard.lock: stock clocks restored after crash',
                              'oc_guard.lock : fréquences stock restaurées',
                            )
                          : AppStrings.tr(
                              lang,
                              'oc_guard.lock crash protection armed',
                              'Protection crash oc_guard.lock active',
                            ),
                    ),
                  ),
                  Wrap(
                    spacing: 10,
                    runSpacing: 8,
                    children: [
                      OutlinedButton(
                        onPressed: () =>
                            onDispatch(DesktopAction.resetOverclockStock()),
                        child: Text(
                          AppStrings.tr(
                            lang,
                            'Factory Defaults (Stock)',
                            'Valeurs d\'usine (Stock)',
                          ),
                        ),
                      ),
                      FilledButton(
                        onPressed: () =>
                            onDispatch(DesktopAction.applyOverclock()),
                        child: Text(AppStrings.tr(lang, 'Apply', 'Appliquer')),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  static String _signedMhz(int mhz) => mhz >= 0 ? '+$mhz MHz' : '$mhz MHz';
}

class _SliderRow extends StatelessWidget {
  const _SliderRow({
    required this.label,
    required this.valueText,
    required this.value,
    required this.min,
    required this.max,
    required this.divisions,
    required this.onChanged,
  });

  final String label;
  final String valueText;
  final double value;
  final double min;
  final double max;
  final int divisions;
  final ValueChanged<double> onChanged;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                label,
                style: Theme.of(context).textTheme.bodyMedium,
              ),
            ),
            Text(
              valueText,
              style: Theme.of(context).textTheme.labelLarge?.copyWith(
                    color: scheme.primary,
                  ),
            ),
          ],
        ),
        SliderTheme(
          data: SliderTheme.of(context).copyWith(
            trackHeight: 3,
            overlayShape: const RoundSliderOverlayShape(overlayRadius: 14),
          ),
          child: Slider(
            value: value.clamp(min, max),
            min: min,
            max: max,
            divisions: divisions,
            label: valueText,
            onChanged: onChanged,
          ),
        ),
      ],
    );
  }
}
