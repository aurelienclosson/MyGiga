import 'desktop_enums.dart';

/// Tagged JSON command matching `DesktopAction` in `apps/desktop/src/actions/mod.rs`.
class DesktopAction {
  const DesktopAction._(this.payload);

  final Map<String, dynamic> payload;

  Map<String, dynamic> toJson() => payload;

  factory DesktopAction.setTab(NavTab tab) =>
      DesktopAction._({'type': 'set_tab', 'tab': tab.slug});

  factory DesktopAction.setLanguage(Language language) =>
      DesktopAction._({'type': 'set_language', 'language': language.slug});

  factory DesktopAction.toggleLanguage() =>
      const DesktopAction._({'type': 'toggle_language'});

  factory DesktopAction.setTheme(ThemePreference theme) =>
      DesktopAction._({'type': 'set_theme', 'theme': theme.slug});

  factory DesktopAction.cycleTheme() =>
      const DesktopAction._({'type': 'cycle_theme'});

  factory DesktopAction.selectPerfMode(PerfMode mode) =>
      DesktopAction._({'type': 'select_perf_mode', 'mode': mode.slug});

  factory DesktopAction.setSmartAutoFan(bool enabled) =>
      DesktopAction._({'type': 'set_smart_auto_fan', 'enabled': enabled});

  factory DesktopAction.setRefresh60Hz() =>
      const DesktopAction._({'type': 'set_refresh60_hz'});

  factory DesktopAction.setRefreshMaxHz() =>
      const DesktopAction._({'type': 'set_refresh_max_hz'});

  factory DesktopAction.setAuto60HzOnBattery(bool enabled) => DesktopAction._(
      {'type': 'set_auto60hz_on_battery', 'enabled': enabled});

  factory DesktopAction.setBatteryLimit(BatteryLimitChoice limit) =>
      DesktopAction._({'type': 'set_battery_limit', 'limit': limit.slug});

  factory DesktopAction.setManualCurveEnabled(bool enabled) =>
      DesktopAction._({'type': 'set_manual_curve_enabled', 'enabled': enabled});

  factory DesktopAction.setManualCurveTarget(ManualCurveTarget target) =>
      DesktopAction._({'type': 'set_manual_curve_target', 'target': target.slug});

  factory DesktopAction.applyFanCurvePreset(FanCurvePresetChoice preset) =>
      DesktopAction._({'type': 'apply_fan_curve_preset', 'preset': preset.slug});

  factory DesktopAction.updateFanCurvePoints({
    required bool linkedFans,
    required List<List<int>> cpuPoints,
    required List<List<int>> gpuPoints,
    required int hysteresisC,
    required bool commit,
  }) =>
      DesktopAction._({
        'type': 'update_fan_curve_points',
        'linked_fans': linkedFans,
        'cpu_points': cpuPoints,
        'gpu_points': gpuPoints,
        'hysteresis_c': hysteresisC,
        'commit': commit,
      });

  factory DesktopAction.setGpuCoreOffset(int mhz) =>
      DesktopAction._({'type': 'set_gpu_core_offset', 'mhz': mhz});

  factory DesktopAction.setGpuMemOffset(int mhz) =>
      DesktopAction._({'type': 'set_gpu_mem_offset', 'mhz': mhz});

  factory DesktopAction.setCpuBoost(CpuBoostChoice boost) =>
      DesktopAction._({'type': 'set_cpu_boost', 'boost': boost.slug});

  factory DesktopAction.setCpuMaxFreq(int mhz) =>
      DesktopAction._({'type': 'set_cpu_max_freq', 'mhz': mhz});

  factory DesktopAction.setCpuEpp(int epp) =>
      DesktopAction._({'type': 'set_cpu_epp', 'epp': epp});

  factory DesktopAction.applyOverclock() =>
      const DesktopAction._({'type': 'apply_overclock'});

  factory DesktopAction.resetOverclockStock() =>
      const DesktopAction._({'type': 'reset_overclock_stock'});

  factory DesktopAction.checkDriverUpdates() =>
      const DesktopAction._({'type': 'check_driver_updates'});

  factory DesktopAction.installDriver(Map<String, dynamic> candidateRaw) =>
      DesktopAction._({'type': 'install_driver', 'candidate': candidateRaw});

  factory DesktopAction.openUrl(String url) =>
      DesktopAction._({'type': 'open_url', 'url': url});

  factory DesktopAction.setKeyboardConfig({
    required int r,
    required int g,
    required int b,
    required int brightness,
    required KbEffectChoice effect,
    required bool keepAwakeOnIdle,
    required bool commit,
  }) =>
      DesktopAction._({
        'type': 'set_keyboard_config',
        'r': r,
        'g': g,
        'b': b,
        'brightness': brightness,
        'effect': effect.slug,
        'keep_awake_on_idle': keepAwakeOnIdle,
        'commit': commit,
      });

  factory DesktopAction.refreshGimateAudit() =>
      const DesktopAction._({'type': 'refresh_gimate_audit'});

  factory DesktopAction.disableGimate() =>
      const DesktopAction._({'type': 'disable_gimate'});

  factory DesktopAction.restoreGimate() =>
      const DesktopAction._({'type': 'restore_gimate'});

  factory DesktopAction.runGamingBoost() =>
      const DesktopAction._({'type': 'run_gaming_boost'});

  factory DesktopAction.setWindowsStartup(bool enabled) =>
      DesktopAction._({'type': 'set_windows_startup', 'enabled': enabled});

  factory DesktopAction.updaterCheckNow() =>
      const DesktopAction._({'type': 'updater_check_now'});

  factory DesktopAction.updaterOpenDialog(bool open) =>
      DesktopAction._({'type': 'updater_open_dialog', 'open': open});

  factory DesktopAction.updaterSetPostponeMode(PostponeMode mode) =>
      DesktopAction._({'type': 'updater_set_postpone_mode', 'mode': mode.slug});

  factory DesktopAction.updaterSetAutoInstall(bool enabled) =>
      DesktopAction._({'type': 'updater_set_auto_install', 'enabled': enabled});

  factory DesktopAction.updaterPostpone() =>
      const DesktopAction._({'type': 'updater_postpone'});

  factory DesktopAction.updaterStartInstall() =>
      const DesktopAction._({'type': 'updater_start_install'});

  factory DesktopAction.requestQuit() =>
      const DesktopAction._({'type': 'request_quit'});
}
