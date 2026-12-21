// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../../l10n/app_strings.dart';
import '../../models/desktop_action.dart';
import '../../models/desktop_enums.dart';
import '../../models/desktop_snapshot.dart';
import '../widgets/fan_curve_canvas.dart';

/// Cooling Studio view: manual 2D fan curve editor, presets, hysteresis, and safety floor status.
class CoolingView extends StatelessWidget {
  const CoolingView({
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
    final mc = snapshot.config.manualCurve;
    final status = snapshot.telemetry.curveStatus;
    final hw = snapshot.telemetry.hw;

    final ManualCurveTarget activeTarget = mc.linkedFans
        ? ManualCurveTarget.linked
        : snapshot.editingFan == EditingFanTarget.gpuFan2
            ? ManualCurveTarget.gpuFan2
            : ManualCurveTarget.cpuFan1;

    final bool editingGpu =
        !mc.linkedFans && snapshot.editingFan == EditingFanTarget.gpuFan2;
    final primaryPoints = editingGpu ? mc.gpuPoints : mc.cpuPoints;
    final secondaryPoints =
        mc.linkedFans ? null : (editingGpu ? mc.cpuPoints : mc.gpuPoints);

    final liveTemp = editingGpu
        ? (snapshot.telemetry.gpu.temperatureC?.toDouble() ?? hw.gpuTempC)
        : hw.cpuTempC;
    final liveDuty = mc.enabled
        ? (editingGpu ? status.targetGpuDutyPct : status.targetCpuDutyPct)
        : (editingGpu
            ? snapshot.telemetry.simulatedGpuDutyPct
            : snapshot.telemetry.simulatedCpuDutyPct);

    final cpuDutyDisplay = mc.enabled
        ? status.targetCpuDutyPct
        : snapshot.telemetry.simulatedCpuDutyPct;
    final gpuDutyDisplay = mc.enabled
        ? status.targetGpuDutyPct
        : snapshot.telemetry.simulatedGpuDutyPct;
    final cpuEcDisplay = mc.enabled
        ? status.appliedCpuRawDuty
        : ((cpuDutyDisplay * 229) / 100).round();

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Card(
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                LayoutBuilder(
                  builder: (context, constraints) {
                    return Wrap(
                      alignment: WrapAlignment.spaceBetween,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      spacing: 8,
                      runSpacing: 6,
                      children: [
                        ConstrainedBox(
                          constraints: BoxConstraints(
                            maxWidth: constraints.maxWidth,
                          ),
                          child: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Switch(
                                value: mc.enabled,
                                onChanged: (v) => onDispatch(
                                    DesktopAction.setManualCurveEnabled(v)),
                              ),
                              const SizedBox(width: 8),
                              Flexible(
                                child: Text(
                                  AppStrings.tr(
                                    lang,
                                    'Manual fan curve active',
                                    'Courbe de ventilation manuelle active',
                                  ),
                                  style: Theme.of(context).textTheme.titleSmall,
                                  softWrap: true,
                                ),
                              ),
                            ],
                          ),
                        ),
                        Wrap(
                          spacing: 4,
                          runSpacing: 4,
                          children: FanCurvePresetChoice.values
                              .map(
                                (preset) => TextButton(
                                  onPressed: () => onDispatch(
                                      DesktopAction.applyFanCurvePreset(
                                          preset)),
                                  child: Text(
                                      AppStrings.fanPresetLabel(lang, preset)),
                                ),
                              )
                              .toList(),
                        ),
                      ],
                    );
                  },
                ),
                const SizedBox(height: 8),
                SizedBox(
                  width: double.infinity,
                  child: SegmentedButton<ManualCurveTarget>(
                    segments: [
                      ButtonSegment<ManualCurveTarget>(
                        value: ManualCurveTarget.linked,
                        label: Text(
                          AppStrings.tr(
                              lang, 'Linked (CPU + GPU)', 'Liés (CPU + GPU)'),
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                      const ButtonSegment<ManualCurveTarget>(
                        value: ManualCurveTarget.cpuFan1,
                        label: Text(
                          'Fan 1 (CPU)',
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                      const ButtonSegment<ManualCurveTarget>(
                        value: ManualCurveTarget.gpuFan2,
                        label: Text(
                          'Fan 2 (GPU)',
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    ],
                    selected: {activeTarget},
                    onSelectionChanged: (sel) {
                      if (sel.isNotEmpty) {
                        onDispatch(
                            DesktopAction.setManualCurveTarget(sel.first));
                      }
                    },
                  ),
                ),
              ],
            ),
          ),
        ),
        const SizedBox(height: 12),
        Expanded(
          child: Card(
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: FanCurveCanvas(
                language: lang,
                points: primaryPoints,
                secondaryPoints: secondaryPoints,
                liveTempC: liveTemp,
                liveDutyPct: liveDuty,
                isGpuChannel: editingGpu,
                onPointsChanged: (nextPts, {required commit}) {
                  onDispatch(
                    DesktopAction.updateFanCurvePoints(
                      linkedFans: mc.linkedFans,
                      cpuPoints: editingGpu ? mc.cpuPoints : nextPts,
                      gpuPoints: editingGpu ? nextPts : mc.gpuPoints,
                      hysteresisC: mc.hysteresisC,
                      commit: commit,
                    ),
                  );
                },
              ),
            ),
          ),
        ),
        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
            child: LayoutBuilder(
              builder: (context, constraints) {
                return Wrap(
                  spacing: 12,
                  runSpacing: 8,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  alignment: WrapAlignment.spaceBetween,
                  children: [
                    Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          AppStrings.tr(
                            lang,
                            'Hysteresis: ${mc.hysteresisC} °C',
                            'Hystérésis : ${mc.hysteresisC} °C',
                          ),
                          style: Theme.of(context).textTheme.labelLarge,
                        ),
                        SizedBox(
                          width: constraints.maxWidth > 620 ? 180 : 140,
                          child: Slider(
                            value: mc.hysteresisC.toDouble().clamp(1.0, 8.0),
                            min: 1,
                            max: 8,
                            divisions: 7,
                            label: '${mc.hysteresisC} °C',
                            onChanged: (v) {
                              onDispatch(
                                DesktopAction.updateFanCurvePoints(
                                  linkedFans: mc.linkedFans,
                                  cpuPoints: mc.cpuPoints,
                                  gpuPoints: mc.gpuPoints,
                                  hysteresisC: v.round(),
                                  commit: true,
                                ),
                              );
                            },
                          ),
                        ),
                      ],
                    ),
                    Wrap(
                      spacing: 8,
                      runSpacing: 6,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        Chip(
                          visualDensity: VisualDensity.compact,
                          label: Text(
                            mc.enabled
                                ? 'CPU $cpuDutyDisplay% (EC $cpuEcDisplay) • GPU $gpuDutyDisplay%'
                                : AppStrings.tr(
                                    lang,
                                    'Sim: CPU $cpuDutyDisplay% • GPU $gpuDutyDisplay%',
                                    'Simul. : CPU $cpuDutyDisplay% • GPU $gpuDutyDisplay%',
                                  ),
                          ),
                        ),
                        if (status.safetyOverrideActive)
                          Chip(
                            visualDensity: VisualDensity.compact,
                            backgroundColor: scheme.errorContainer,
                            labelStyle:
                                TextStyle(color: scheme.onErrorContainer),
                            avatar: Icon(
                              Icons.warning_amber_rounded,
                              size: 16,
                              color: scheme.onErrorContainer,
                            ),
                            label: Text(
                              AppStrings.tr(
                                lang,
                                'Thermal floor ≥85°C active',
                                'Plancher ≥85°C actif',
                              ),
                            ),
                          ),
                        Chip(
                          visualDensity: VisualDensity.compact,
                          avatar: Icon(
                            Icons.verified_user_outlined,
                            size: 16,
                            color: scheme.primary,
                          ),
                          label: Text(
                            AppStrings.tr(
                              lang,
                              'Auto EC Failsafe',
                              'Failsafe EC Auto',
                            ),
                          ),
                        ),
                      ],
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      ],
    );
  }
}
