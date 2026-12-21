import 'dart:math' as math;

import '../l10n/app_strings.dart';
import '../models/desktop_action.dart';
import '../models/desktop_enums.dart';
import '../models/desktop_snapshot.dart';
import 'desktop_backend.dart';
import 'fake_snapshot_factory.dart';

/// Deterministic in-memory mock backend for `flutter test` with zero host or hardware mutation.
class FakeDesktopBackend implements DesktopBackend {
  FakeDesktopBackend({DesktopSnapshot? initial})
      : _snapshot = initial ?? createDefaultSnapshot();

  DesktopSnapshot _snapshot;

  void replaceSnapshot(DesktopSnapshot next) {
    _snapshot = next;
  }

  static DesktopSnapshot createDefaultSnapshot({
    Language language = Language.en,
    ThemePreference themePreference = ThemePreference.dark,
    NavTab activeTab = NavTab.accueil,
    bool gpuSleeping = false,
    UpdaterSnapshotDto? updaterOverride,
  }) =>
      createFakeDefaultSnapshot(
        language: language,
        themePreference: themePreference,
        activeTab: activeTab,
        gpuSleeping: gpuSleeping,
        updaterOverride: updaterOverride,
      );

  /// Mirrors `sanitize_curve_points` in `apps/desktop/src/config.rs`.
  static List<List<int>> sanitizeCurvePoints(List<List<int>> raw) {
    final pts = raw.length < 4
        ? FanCurvePresetChoice.gaming.defaultPoints
            .map((e) => List<int>.from(e))
            .toList()
        : raw.take(8).map((e) => [e[0], e[1]]).toList();
    pts.sort((a, b) => a[0].compareTo(b[0]));

    var prevT = 28;
    var prevD = 0;
    for (var idx = 0; idx < pts.length; idx++) {
      final maxT = math.max(30, 100 - ((pts.length - 1 - idx) * 2));
      final minT = idx == 0 ? 30 : math.min(prevT + 2, maxT);
      final t = pts[idx][0].clamp(minT, maxT).toInt();
      final safetyFloor = t >= 90
          ? 100
          : t >= 85
              ? 80
              : 0;
      final d = pts[idx][1].clamp(math.max(prevD, safetyFloor), 100).toInt();
      pts[idx][0] = t;
      pts[idx][1] = d;
      prevT = t;
      prevD = d;
    }
    return pts;
  }

  @override
  DesktopSnapshot getSnapshot() => _snapshot;

  @override
  DesktopSnapshot tick({
    required bool windowVisible,
    required bool windowFocused,
  }) =>
      _snapshot;

  @override
  DesktopSnapshot dispatch(DesktopAction action) {
    final p = action.toJson();
    final type = p['type'] as String;
    final lang = _snapshot.language;

    DesktopSnapshot withStatus(DesktopSnapshot s, String msg,
        {bool warn = false}) {
      return s.copyWith(
        statusMsg: msg,
        statusIsWarn: warn,
        actionSeq: s.actionSeq + 1,
      );
    }

    switch (type) {
      case 'set_tab':
        _snapshot = _snapshot.copyWith(
            activeTab: NavTab.fromSlug(p['tab'] as String?));
      case 'set_language':
        final nextLang = Language.fromSlug(p['language'] as String?);
        _snapshot = withStatus(
          _snapshot.copyWith(
            language: nextLang,
            config: _snapshot.config.copyWith(language: nextLang),
          ),
          nextLang == Language.fr
              ? 'Langue basculée en français.'
              : 'Language switched to English.',
        );
      case 'toggle_language':
        final nextLang =
            lang == Language.en ? Language.fr : Language.en;
        _snapshot = withStatus(
          _snapshot.copyWith(
            language: nextLang,
            config: _snapshot.config.copyWith(language: nextLang),
          ),
          nextLang == Language.fr
              ? 'Langue basculée en français.'
              : 'Language switched to English.',
        );
      case 'set_theme':
        final nextTheme = ThemePreference.fromSlug(p['theme'] as String?);
        _snapshot = _snapshot.copyWith(
          themePreference: nextTheme,
          resolvedDarkTheme: nextTheme != ThemePreference.light,
          config: _snapshot.config.copyWith(theme: nextTheme),
        );
      case 'cycle_theme':
        final cur = _snapshot.themePreference;
        final nextTheme = cur == ThemePreference.dark
            ? ThemePreference.light
            : cur == ThemePreference.light
                ? ThemePreference.system
                : ThemePreference.dark;
        _snapshot = _snapshot.copyWith(
          themePreference: nextTheme,
          resolvedDarkTheme: nextTheme != ThemePreference.light,
          config: _snapshot.config.copyWith(theme: nextTheme),
        );
      case 'select_perf_mode':
        final mode = PerfMode.fromSlug(p['mode'] as String?);
        final curve = _snapshot.config.manualCurve.copyWith(enabled: false);
        _snapshot = withStatus(
          _snapshot.copyWith(
            activeMode: mode,
            config: _snapshot.config.copyWith(
              acProfile: mode,
              manualCurve: curve,
            ),
          ),
          '${AppStrings.perfModeLabel(lang, mode)} profile active',
        );
      case 'set_smart_auto_fan':
        final enabled = p['enabled'] as bool? ?? false;
        final curve = enabled
            ? _snapshot.config.manualCurve.copyWith(enabled: false)
            : _snapshot.config.manualCurve;
        _snapshot = _snapshot.copyWith(
          config: _snapshot.config.copyWith(
            smartAutoFan: enabled,
            manualCurve: curve,
          ),
        );
      case 'set_refresh60_hz':
        _updateRefreshHz(60, 'Display refresh rate set to 60 Hz.');
      case 'set_refresh_max_hz':
        final maxHz = _snapshot.telemetry.display?.maxHz ?? 165;
        _updateRefreshHz(maxHz, 'Maximum refresh rate enabled: $maxHz Hz.');
      case 'set_auto60hz_on_battery':
        _snapshot = _snapshot.copyWith(
          config: _snapshot.config.copyWith(
              auto60hzOnBattery: p['enabled'] as bool? ?? true),
        );
      case 'set_battery_limit':
        final lim = BatteryLimitChoice.fromSlug(p['limit'] as String?);
        _snapshot = withStatus(
          _snapshot.copyWith(
              config: _snapshot.config.copyWith(batteryLimit: lim)),
          'Battery limit updated',
        );
      case 'set_manual_curve_enabled':
        final enabled = p['enabled'] as bool? ?? false;
        _snapshot = withStatus(
          _snapshot.copyWith(
            config: _snapshot.config.copyWith(
              smartAutoFan: enabled ? false : _snapshot.config.smartAutoFan,
              manualCurve:
                  _snapshot.config.manualCurve.copyWith(enabled: enabled),
            ),
          ),
          enabled ? 'Manual fan curve enabled.' : 'Manual fan curve stopped.',
        );
      case 'set_manual_curve_target':
        final target = p['target'] as String? ?? 'linked';
        if (target == 'linked') {
          _snapshot = _snapshot.copyWith(
            config: _snapshot.config.copyWith(
              manualCurve: _snapshot.config.manualCurve.copyWith(
                linkedFans: true,
                gpuPoints: _snapshot.config.manualCurve.cpuPoints,
              ),
            ),
          );
        } else {
          _snapshot = _snapshot.copyWith(
            editingFan: target == 'gpu_fan2'
                ? EditingFanTarget.gpuFan2
                : EditingFanTarget.cpuFan1,
            config: _snapshot.config.copyWith(
              manualCurve:
                  _snapshot.config.manualCurve.copyWith(linkedFans: false),
            ),
          );
        }
      case 'apply_fan_curve_preset':
        final slug = p['preset'] as String? ?? 'gaming';
        final preset = FanCurvePresetChoice.values.firstWhere(
          (e) => e.slug == slug,
          orElse: () => FanCurvePresetChoice.gaming,
        );
        final pts =
            preset.defaultPoints.map((e) => List<int>.from(e)).toList();
        final mc = _snapshot.config.manualCurve;
        _snapshot = _snapshot.copyWith(
          config: _snapshot.config.copyWith(
            manualCurve: mc.linkedFans
                ? mc.copyWith(cpuPoints: pts, gpuPoints: pts)
                : _snapshot.editingFan == EditingFanTarget.gpuFan2
                    ? mc.copyWith(gpuPoints: pts)
                    : mc.copyWith(cpuPoints: pts),
          ),
        );
      case 'update_fan_curve_points':
        final linked = p['linked_fans'] as bool? ?? true;
        final cpuPts = sanitizeCurvePoints((p['cpu_points'] as List)
            .map((e) => (e as List).map((n) => (n as num).toInt()).toList())
            .toList());
        final gpuPts = linked
            ? cpuPts.map((e) => List<int>.from(e)).toList()
            : sanitizeCurvePoints((p['gpu_points'] as List)
                .map((e) => (e as List).map((n) => (n as num).toInt()).toList())
                .toList());
        final hyst = ((p['hysteresis_c'] as num?)?.toInt() ?? 3).clamp(1, 8);
        _snapshot = _snapshot.copyWith(
          config: _snapshot.config.copyWith(
            manualCurve: _snapshot.config.manualCurve.copyWith(
              linkedFans: linked,
              cpuPoints: cpuPts,
              gpuPoints: gpuPts,
              hysteresisC: hyst,
            ),
          ),
        );
      case 'set_gpu_core_offset':
        final mhz = ((p['mhz'] as num?)?.toInt() ?? 0).clamp(-200, 250);
        _snapshot = _snapshot.copyWith(
          config: _snapshot.config.copyWith(
            overclock:
                _snapshot.config.overclock.copyWith(gpuCoreOffsetMhz: mhz),
          ),
        );
      case 'set_gpu_mem_offset':
        final mhz = ((p['mhz'] as num?)?.toInt() ?? 0).clamp(-500, 1000);
        _snapshot = _snapshot.copyWith(
          config: _snapshot.config.copyWith(
            overclock:
                _snapshot.config.overclock.copyWith(gpuMemOffsetMhz: mhz),
          ),
        );
      case 'set_cpu_boost':
        final boost = CpuBoostChoice.fromSlug(p['boost'] as String?);
        _snapshot = _snapshot.copyWith(
          activeCpuBoost: boost,
          config: _snapshot.config.copyWith(acCpuBoost: boost),
        );
      case 'set_cpu_max_freq':
        final rawMhz = (p['mhz'] as num?)?.toInt() ?? 0;
        final mhz =
            (rawMhz == 0 || rawMhz > 4800) ? 0 : rawMhz.clamp(2000, 4800);
        _snapshot = _snapshot.copyWith(
          config: _snapshot.config.copyWith(
            overclock: _snapshot.config.overclock.copyWith(cpuMaxFreqMhz: mhz),
          ),
        );
      case 'set_cpu_epp':
        final epp = ((p['epp'] as num?)?.toInt() ?? 35).clamp(0, 100);
        _snapshot = _snapshot.copyWith(
          activeEpp: epp,
          config: _snapshot.config.copyWith(acEpp: epp),
        );
      case 'apply_overclock':
        _snapshot =
            withStatus(_snapshot, 'Overclocking & CPU tuning profile applied.');
      case 'reset_overclock_stock':
        _snapshot = withStatus(
          _snapshot.copyWith(
            config: _snapshot.config.copyWith(
              overclock: const SavedOverclockDto(
                gpuCoreOffsetMhz: 0,
                gpuMemOffsetMhz: 0,
                cpuMaxFreqMhz: 0,
              ),
            ),
          ),
          'Factory stock clocks restored (0 MHz offsets).',
        );
      case 'set_keyboard_config':
        _snapshot = _snapshot.copyWith(
          config: _snapshot.config.copyWith(
            keyboard: KeyboardConfigDto(
              r: (p['r'] as num?)?.toInt() ?? 229,
              g: (p['g'] as num?)?.toInt() ?? 191,
              b: (p['b'] as num?)?.toInt() ?? 160,
              brightness:
                  ((p['brightness'] as num?)?.toInt() ?? 80).clamp(0, 100),
              effect: KbEffectChoice.fromSlug(p['effect'] as String?),
              keepAwakeOnIdle: p['keep_awake_on_idle'] as bool? ?? false,
            ),
          ),
        );
      case 'run_gaming_boost':
        _snapshot = withStatus(
          _snapshot.copyWith(
            system: SystemSnapshotDto(
              gimateAuditBusy: _snapshot.system.gimateAuditBusy,
              gimateAudit: _snapshot.system.gimateAudit,
              lastRamFreedMb: 420,
              startupStatus: _snapshot.system.startupStatus,
              startupMethodLabel: _snapshot.system.startupMethodLabel,
            ),
          ),
          'Gaming Boost: 420 MB RAM freed.',
        );
      case 'set_windows_startup':
        final enabled = p['enabled'] as bool? ?? false;
        _snapshot = _snapshot.copyWith(
          system: SystemSnapshotDto(
            gimateAuditBusy: _snapshot.system.gimateAuditBusy,
            gimateAudit: _snapshot.system.gimateAudit,
            lastRamFreedMb: _snapshot.system.lastRamFreedMb,
            startupStatus: StartupStatusDto(
              enabled: enabled,
              method: enabled ? 'ElevatedScheduledTask' : 'Disabled',
              taskName: r'\MyGiga',
            ),
            startupMethodLabel: enabled
                ? 'Elevated Scheduled Task (no UAC prompt)'
                : 'Disabled',
          ),
        );
      case 'updater_open_dialog':
        _updateUpdater(dialogOpen: p['open'] as bool? ?? false);
      case 'updater_set_postpone_mode':
        final mode = PostponeMode.fromSlug(p['mode'] as String?);
        _updateUpdater(
          selectedPostpone: mode,
          autoInstallOnDue: mode.supportsAutoInstallOnDue
              ? _snapshot.updater.autoInstallOnDue
              : false,
        );
      case 'updater_set_auto_install':
        final en = (p['enabled'] as bool? ?? false) &&
            _snapshot.updater.selectedPostpone.supportsAutoInstallOnDue;
        _updateUpdater(autoInstallOnDue: en);
      case 'updater_postpone':
        _updateUpdater(dialogOpen: false);
      case 'updater_start_install':
        _updateUpdater(
          dialogOpen: false,
          installOverlay: InstallOverlaySnapshotDto(
            installing: true,
            stage: 'downloading',
            stageLabel: 'Downloading… 42%',
            gotBytes: 12582912,
            totalBytes: 29960000,
            percent: 42,
            targetVersion: _snapshot.updater.available?.version ?? '2.1.0',
          ),
        );
      default:
        break;
    }

    return _snapshot;
  }

  void _updateRefreshHz(int hz, String msg) {
    final disp = _snapshot.telemetry.display;
    if (disp == null) return;
    _snapshot = _snapshot.copyWith(
      statusMsg: msg,
      actionSeq: _snapshot.actionSeq + 1,
      telemetry: TelemetrySnapshotDto(
        onAc: _snapshot.telemetry.onAc,
        hw: _snapshot.telemetry.hw,
        powerPillText: _snapshot.telemetry.powerPillText,
        curveStatus: _snapshot.telemetry.curveStatus,
        simulatedCpuDutyPct: _snapshot.telemetry.simulatedCpuDutyPct,
        simulatedGpuDutyPct: _snapshot.telemetry.simulatedGpuDutyPct,
        gpu: _snapshot.telemetry.gpu,
        display: DisplayInfoDto(
          deviceName: disp.deviceName,
          monitorLabel: disp.monitorLabel,
          width: disp.width,
          height: disp.height,
          currentHz: hz,
          minHz: disp.minHz,
          maxHz: disp.maxHz,
        ),
        batteryLimitSupport: _snapshot.telemetry.batteryLimitSupport,
        batterySupportText: _snapshot.telemetry.batterySupportText,
      ),
    );
  }

  void _updateUpdater({
    bool? dialogOpen,
    PostponeMode? selectedPostpone,
    bool? autoInstallOnDue,
    InstallOverlaySnapshotDto? installOverlay,
  }) {
    final cur = _snapshot.updater;
    _snapshot = _snapshot.copyWith(
      updater: UpdaterSnapshotDto(
        channel: cur.channel,
        checking: cur.checking,
        statusKind: cur.statusKind,
        statusSummary: cur.statusSummary,
        httpStatus: cur.httpStatus,
        errorKind: cur.errorKind,
        errorMessage: cur.errorMessage,
        errorDetail: cur.errorDetail,
        available: cur.available,
        dialogOpen: dialogOpen ?? cur.dialogOpen,
        selectedPostpone: selectedPostpone ?? cur.selectedPostpone,
        autoInstallOnDue: autoInstallOnDue ?? cur.autoInstallOnDue,
        installOverlay: installOverlay ?? cur.installOverlay,
      ),
    );
  }

  @override
  void setWindowVisible(bool visible) {}

  @override
  void shutdown() {}
}
