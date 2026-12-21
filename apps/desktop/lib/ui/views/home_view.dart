// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_action.dart';
import '../../models/desktop_enums.dart';
import '../../models/desktop_snapshot.dart';

/// Home Dashboard view: 4 telemetry hero cards, Performance Mode switcher, Display Hz & Battery Health.
class HomeView extends StatelessWidget {
  const HomeView({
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
    final hw = snapshot.telemetry.hw;
    final gpu = snapshot.telemetry.gpu;
    final disp = snapshot.telemetry.display;
    final onAc = snapshot.telemetry.onAc;

    final cpuTemp = hw.cpuTempC;
    final cpuValue = cpuTemp != null ? '${cpuTemp.round()} °C' : '-- °C';
    final cpuProgress = cpuTemp != null ? (cpuTemp / 100.0).clamp(0.0, 1.0) : 0.0;

    final gpuTitle = gpu.isSleeping
        ? AppStrings.tr(lang, 'Eco Sleep', 'Veille Eco')
        : (gpu.temperatureC != null ? '${gpu.temperatureC} °C' : '-- °C');
    final gpuSub = gpu.isSleeping
        ? 'RTX 5060 • 0 W (D3cold)'
        : '${_shortGpu(gpu.name)} • ${gpu.powerDrawWatts != null ? '${gpu.powerDrawWatts!.toStringAsFixed(0)} W' : '-- W'}';
    final gpuProgress = gpu.isSleeping
        ? 0.0
        : ((gpu.gpuUtilPercent ?? 0) / 100.0).clamp(0.0, 1.0);

    final fan1 = hw.fan1Rpm;
    final fan2 = hw.fan2Rpm;
    final fanValue =
        '${fan1 ?? '--'} / ${fan2 ?? '--'} RPM';
    final maxRpm = (fan1 ?? 0) > (fan2 ?? 0) ? (fan1 ?? 0) : (fan2 ?? 0);
    final fanProgress = (maxRpm / 5800.0).clamp(0.0, 1.0);

    final batPct = hw.batteryPercent;
    final batValue = batPct != null ? '$batPct%' : '--%';
    final batProgress = batPct != null ? (batPct / 100.0).clamp(0.0, 1.0) : 0.0;

    final heroCards = [
      _HeroMetricCard(
        icon: Icons.memory_rounded,
        label: AppStrings.tr(lang, 'Processor', 'Processeur'),
        value: cpuValue,
        subtitle: snapshot.cpuShortName,
        progress: cpuProgress,
      ),
      _HeroMetricCard(
        icon: Icons.videogame_asset_rounded,
        label: AppStrings.tr(lang, 'Graphics', 'Carte graphique'),
        value: gpuTitle,
        subtitle: gpuSub,
        progress: gpuProgress,
        accentColor: gpu.isSleeping ? scheme.tertiary : scheme.primary,
      ),
      _HeroMetricCard(
        icon: Icons.air_rounded,
        label: AppStrings.tr(lang, 'Cooling', 'Ventilation'),
        value: fanValue,
        subtitle: snapshot.config.manualCurve.enabled
            ? AppStrings.tr(lang, 'Manual curve', 'Courbe manuelle')
            : snapshot.config.smartAutoFan
                ? 'Smart Auto'
                : AppStrings.perfModeLabel(lang, snapshot.activeMode),
        progress: fanProgress,
      ),
      _HeroMetricCard(
        icon: onAc ? Icons.power_rounded : Icons.battery_std_rounded,
        label: AppStrings.tr(lang, 'Power', 'Alimentation'),
        value: batValue,
        subtitle: snapshot.telemetry.powerPillText,
        progress: batProgress,
      ),
    ];

    final maxHz = disp?.maxHz ?? 165;
    final currentHz = disp?.currentHz ?? maxHz;
    final is60Hz = currentHz <= 65;

    return SingleChildScrollView(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          LayoutBuilder(
            builder: (context, constraints) {
              if (constraints.maxWidth >= 680) {
                return Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (var i = 0; i < heroCards.length; i++) ...[
                      if (i > 0) const SizedBox(width: 12),
                      Expanded(child: heroCards[i]),
                    ],
                  ],
                );
              }
              return Column(
                children: [
                  Row(
                    children: [
                      Expanded(child: heroCards[0]),
                      const SizedBox(width: 12),
                      Expanded(child: heroCards[1]),
                    ],
                  ),
                  const SizedBox(height: 12),
                  Row(
                    children: [
                      Expanded(child: heroCards[2]),
                      const SizedBox(width: 12),
                      Expanded(child: heroCards[3]),
                    ],
                  ),
                ],
              );
            },
          ),
          const SizedBox(height: 12),
          Card(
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
                              lang, 'Performance Mode', 'Mode de performance'),
                          style: Theme.of(context).textTheme.titleMedium,
                        ),
                      ),
                      Chip(
                        label: Text(
                          onAc
                              ? AppStrings.tr(
                                  lang, 'AC Profile', 'Profil Secteur')
                              : AppStrings.tr(
                                  lang, 'Battery Profile', 'Profil Batterie'),
                        ),
                        visualDensity: VisualDensity.compact,
                      ),
                      const SizedBox(width: 12),
                      Text(
                        'Smart Auto',
                        style: Theme.of(context).textTheme.labelLarge,
                      ),
                      const SizedBox(width: 6),
                      Switch(
                        value: snapshot.config.smartAutoFan,
                        onChanged: (v) =>
                            onDispatch(DesktopAction.setSmartAutoFan(v)),
                      ),
                    ],
                  ),
                  const SizedBox(height: 12),
                  SizedBox(
                    width: double.infinity,
                    child: SegmentedButton<PerfMode>(
                      segments: PerfMode.values
                          .map(
                            (m) => ButtonSegment<PerfMode>(
                              value: m,
                              label: Text(AppStrings.perfModeLabel(lang, m)),
                            ),
                          )
                          .toList(),
                      selected: {snapshot.activeMode},
                      onSelectionChanged: (sel) {
                        if (sel.isNotEmpty) {
                          onDispatch(DesktopAction.selectPerfMode(sel.first));
                        }
                      },
                    ),
                  ),
                  const SizedBox(height: 10),
                  Text(
                    snapshot.config.manualCurve.enabled
                        ? AppStrings.tr(
                            lang,
                            'Manual fan curve active — selecting a profile stops the custom curve and restores EC control.',
                            'Courbe manuelle active — choisir un profil arrête la courbe et restaure le contrôle EC.',
                          )
                        : AppStrings.perfModeDesc(lang, snapshot.activeMode),
                    style: Theme.of(context).textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                        ),
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 12),
          LayoutBuilder(
            builder: (context, constraints) {
              final displayCard = Card(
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
                                  lang, 'Internal display', 'Écran interne'),
                              style: Theme.of(context).textTheme.titleMedium,
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                          Text(
                            disp != null
                                ? '${disp.width}×${disp.height} • $currentHz Hz'
                                : '$currentHz Hz',
                            style: Theme.of(context)
                                .textTheme
                                .labelMedium
                                ?.copyWith(color: scheme.primary),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      SizedBox(
                        width: double.infinity,
                        child: SegmentedButton<bool>(
                          segments: [
                            const ButtonSegment<bool>(
                              value: true,
                              label: Text('60 Hz'),
                            ),
                            ButtonSegment<bool>(
                              value: false,
                              label: Text('$maxHz Hz'),
                            ),
                          ],
                          selected: {is60Hz},
                          onSelectionChanged: (sel) {
                            if (sel.isEmpty) return;
                            onDispatch(sel.first
                                ? DesktopAction.setRefresh60Hz()
                                : DesktopAction.setRefreshMaxHz());
                          },
                        ),
                      ),
                      const SizedBox(height: 10),
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              AppStrings.tr(
                                lang,
                                'Auto 60 Hz on battery',
                                '60 Hz auto sur batterie',
                              ),
                              style: Theme.of(context).textTheme.bodyMedium,
                            ),
                          ),
                          Switch(
                            value: snapshot.config.auto60hzOnBattery,
                            onChanged: (v) => onDispatch(
                                DesktopAction.setAuto60HzOnBattery(v)),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              );

              final batteryCard = Card(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        AppStrings.tr(lang, 'Battery health', 'Santé batterie'),
                        style: Theme.of(context).textTheme.titleMedium,
                      ),
                      const SizedBox(height: 12),
                      SizedBox(
                        width: double.infinity,
                        child: SegmentedButton<BatteryLimitChoice>(
                          segments: BatteryLimitChoice.values
                              .map(
                                (b) => ButtonSegment<BatteryLimitChoice>(
                                  value: b,
                                  label: Text(
                                    AppStrings.batteryLimitLabel(lang, b),
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                ),
                              )
                              .toList(),
                          selected: {snapshot.config.batteryLimit},
                          onSelectionChanged: (sel) {
                            if (sel.isNotEmpty) {
                              onDispatch(
                                  DesktopAction.setBatteryLimit(sel.first));
                            }
                          },
                        ),
                      ),
                      const SizedBox(height: 10),
                      Text(
                        snapshot.telemetry.batterySupportText,
                        style: Theme.of(context).textTheme.bodySmall?.copyWith(
                              color: scheme.onSurfaceVariant,
                            ),
                        softWrap: true,
                      ),
                    ],
                  ),
                ),
              );

              if (constraints.maxWidth >= 600) {
                return IntrinsicHeight(
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Expanded(child: displayCard),
                      const SizedBox(width: 12),
                      Expanded(child: batteryCard),
                    ],
                  ),
                );
              }
              return Column(
                children: [
                  displayCard,
                  const SizedBox(height: 12),
                  batteryCard,
                ],
              );
            },
          ),
        ],
      ),
    );
  }

  static String _shortGpu(String name) {
    return name
        .replaceAll('NVIDIA GeForce ', '')
        .replaceAll(' Laptop GPU', '')
        .trim();
  }
}

class _HeroMetricCard extends StatelessWidget {
  const _HeroMetricCard({
    required this.icon,
    required this.label,
    required this.value,
    required this.subtitle,
    required this.progress,
    this.accentColor,
  });

  final IconData icon;
  final String label;
  final String value;
  final String subtitle;
  final double progress;
  final Color? accentColor;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final tint = accentColor ?? scheme.primary;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(icon, size: 18, color: tint),
                const SizedBox(width: 6),
                Expanded(
                  child: Text(
                    label,
                    style: Theme.of(context).textTheme.labelMedium?.copyWith(
                          color: scheme.onSurfaceVariant,
                        ),
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              ],
            ),
            const SizedBox(height: 8),
            Text(
              value,
              style: Theme.of(context).textTheme.titleLarge?.copyWith(
                    fontWeight: FontWeight.w500,
                  ),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            const SizedBox(height: 4),
            Text(
              subtitle,
              style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: scheme.onSurfaceVariant,
                  ),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            const SizedBox(height: 10),
            LinearProgressIndicator(
              value: progress,
              color: tint,
              minHeight: 5,
            ),
          ],
        ),
      ),
    );
  }
}
