import 'desktop_enums.dart';
import 'system_updater_models.dart';
import 'telemetry_models.dart';

export 'system_updater_models.dart';
export 'telemetry_models.dart';

/// Complete JSON state snapshot matching `DesktopSnapshot` in `apps/desktop/src/snapshot.rs`.
class DesktopSnapshot {
  const DesktopSnapshot({
    required this.version,
    required this.activeTab,
    required this.editingFan,
    required this.language,
    required this.themePreference,
    required this.resolvedDarkTheme,
    required this.headerBadge,
    required this.cpuShortName,
    required this.isAdmin,
    required this.hiddenInTray,
    required this.allowQuit,
    required this.needsFastPoll,
    required this.statusMsg,
    required this.statusIsWarn,
    required this.actionSeq,
    required this.config,
    required this.activeMode,
    required this.activeCpuBoost,
    required this.activeEpp,
    required this.telemetry,
    required this.overclock,
    required this.drivers,
    required this.system,
    required this.updater,
  });

  final String version;
  final NavTab activeTab;
  final EditingFanTarget editingFan;
  final Language language;
  final ThemePreference themePreference;
  final bool resolvedDarkTheme;
  final String headerBadge;
  final String cpuShortName;
  final bool isAdmin;
  final bool hiddenInTray;
  final bool allowQuit;
  final bool needsFastPoll;
  final String statusMsg;
  final bool statusIsWarn;
  final int actionSeq;
  final AppConfigDto config;
  final PerfMode activeMode;
  final CpuBoostChoice activeCpuBoost;
  final int activeEpp;
  final TelemetrySnapshotDto telemetry;
  final OverclockMetaDto overclock;
  final DriversSnapshotDto drivers;
  final SystemSnapshotDto system;
  final UpdaterSnapshotDto updater;

  factory DesktopSnapshot.fromJson(Map<String, dynamic> json) {
    return DesktopSnapshot(
      version: json['version'] as String? ?? '2.1.0',
      activeTab: NavTab.fromSlug(json['active_tab'] as String?),
      editingFan: EditingFanTarget.fromSlug(json['editing_fan'] as String?),
      language: Language.fromSlug(json['language'] as String?),
      themePreference:
          ThemePreference.fromSlug(json['theme_preference'] as String?),
      resolvedDarkTheme: json['resolved_dark_theme'] as bool? ?? true,
      headerBadge: json['header_badge'] as String? ?? 'Gigabyte Gaming A16',
      cpuShortName: json['cpu_short_name'] as String? ?? 'Intel Core',
      isAdmin: json['is_admin'] as bool? ?? false,
      hiddenInTray: json['hidden_in_tray'] as bool? ?? false,
      allowQuit: json['allow_quit'] as bool? ?? false,
      needsFastPoll: json['needs_fast_poll'] as bool? ?? false,
      statusMsg: json['status_msg'] as String? ?? '',
      statusIsWarn: json['status_is_warn'] as bool? ?? false,
      actionSeq: (json['action_seq'] as num?)?.toInt() ?? 0,
      config: AppConfigDto.fromJson(
        (json['config'] as Map<String, dynamic>?) ?? const {},
      ),
      activeMode: PerfMode.fromSlug(json['active_mode'] as String?),
      activeCpuBoost:
          CpuBoostChoice.fromSlug(json['active_cpu_boost'] as String?),
      activeEpp: (json['active_epp'] as num?)?.toInt() ?? 35,
      telemetry: TelemetrySnapshotDto.fromJson(
        (json['telemetry'] as Map<String, dynamic>?) ?? const {},
      ),
      overclock: OverclockMetaDto.fromJson(
        (json['overclock'] as Map<String, dynamic>?) ?? const {},
      ),
      drivers: DriversSnapshotDto.fromJson(
        (json['drivers'] as Map<String, dynamic>?) ?? const {},
      ),
      system: SystemSnapshotDto.fromJson(
        (json['system'] as Map<String, dynamic>?) ?? const {},
      ),
      updater: UpdaterSnapshotDto.fromJson(
        (json['updater'] as Map<String, dynamic>?) ?? const {},
      ),
    );
  }

  DesktopSnapshot copyWith({
    NavTab? activeTab,
    EditingFanTarget? editingFan,
    Language? language,
    ThemePreference? themePreference,
    bool? resolvedDarkTheme,
    String? statusMsg,
    bool? statusIsWarn,
    int? actionSeq,
    AppConfigDto? config,
    PerfMode? activeMode,
    CpuBoostChoice? activeCpuBoost,
    int? activeEpp,
    TelemetrySnapshotDto? telemetry,
    OverclockMetaDto? overclock,
    DriversSnapshotDto? drivers,
    SystemSnapshotDto? system,
    UpdaterSnapshotDto? updater,
  }) {
    return DesktopSnapshot(
      version: version,
      activeTab: activeTab ?? this.activeTab,
      editingFan: editingFan ?? this.editingFan,
      language: language ?? this.language,
      themePreference: themePreference ?? this.themePreference,
      resolvedDarkTheme: resolvedDarkTheme ?? this.resolvedDarkTheme,
      headerBadge: headerBadge,
      cpuShortName: cpuShortName,
      isAdmin: isAdmin,
      hiddenInTray: hiddenInTray,
      allowQuit: allowQuit,
      needsFastPoll: needsFastPoll,
      statusMsg: statusMsg ?? this.statusMsg,
      statusIsWarn: statusIsWarn ?? this.statusIsWarn,
      actionSeq: actionSeq ?? this.actionSeq,
      config: config ?? this.config,
      activeMode: activeMode ?? this.activeMode,
      activeCpuBoost: activeCpuBoost ?? this.activeCpuBoost,
      activeEpp: activeEpp ?? this.activeEpp,
      telemetry: telemetry ?? this.telemetry,
      overclock: overclock ?? this.overclock,
      drivers: drivers ?? this.drivers,
      system: system ?? this.system,
      updater: updater ?? this.updater,
    );
  }
}

class AppConfigDto {
  const AppConfigDto({
    required this.language,
    required this.theme,
    required this.acProfile,
    required this.batteryProfile,
    required this.smartAutoFan,
    required this.acCpuBoost,
    required this.acEpp,
    required this.batteryCpuBoost,
    required this.batteryEpp,
    required this.auto60hzOnBattery,
    required this.preferMaxHzOnAc,
    required this.keyboard,
    required this.batteryLimit,
    required this.manualCurve,
    required this.overclock,
    required this.applyOnStartup,
    required this.updateChannel,
  });

  final Language language;
  final ThemePreference theme;
  final PerfMode acProfile;
  final PerfMode batteryProfile;
  final bool smartAutoFan;
  final CpuBoostChoice acCpuBoost;
  final int acEpp;
  final CpuBoostChoice batteryCpuBoost;
  final int batteryEpp;
  final bool auto60hzOnBattery;
  final bool preferMaxHzOnAc;
  final KeyboardConfigDto keyboard;
  final BatteryLimitChoice batteryLimit;
  final SavedManualFanCurveDto manualCurve;
  final SavedOverclockDto overclock;
  final bool applyOnStartup;
  final ReleaseChannel updateChannel;

  factory AppConfigDto.fromJson(Map<String, dynamic> json) {
    return AppConfigDto(
      language: Language.fromSlug(json['language'] as String?),
      theme: ThemePreference.fromSlug(json['theme'] as String?),
      acProfile: PerfMode.fromSlug(json['ac_profile'] as String?),
      batteryProfile: PerfMode.fromSlug(json['battery_profile'] as String?),
      smartAutoFan: json['smart_auto_fan'] as bool? ?? false,
      acCpuBoost: CpuBoostChoice.fromSlug(json['ac_cpu_boost'] as String?),
      acEpp: (json['ac_epp'] as num?)?.toInt() ?? 35,
      batteryCpuBoost:
          CpuBoostChoice.fromSlug(json['battery_cpu_boost'] as String?),
      batteryEpp: (json['battery_epp'] as num?)?.toInt() ?? 80,
      auto60hzOnBattery: json['auto_60hz_on_battery'] as bool? ?? true,
      preferMaxHzOnAc: json['prefer_max_hz_on_ac'] as bool? ?? true,
      keyboard: KeyboardConfigDto.fromJson(
        (json['keyboard'] as Map<String, dynamic>?) ?? const {},
      ),
      batteryLimit:
          BatteryLimitChoice.fromSlug(json['battery_limit'] as String?),
      manualCurve: SavedManualFanCurveDto.fromJson(
        (json['manual_curve'] as Map<String, dynamic>?) ?? const {},
      ),
      overclock: SavedOverclockDto.fromJson(
        (json['overclock'] as Map<String, dynamic>?) ?? const {},
      ),
      applyOnStartup: json['apply_on_startup'] as bool? ?? true,
      updateChannel:
          ReleaseChannel.fromSlug(json['update_channel'] as String?),
    );
  }

  AppConfigDto copyWith({
    Language? language,
    ThemePreference? theme,
    PerfMode? acProfile,
    PerfMode? batteryProfile,
    bool? smartAutoFan,
    CpuBoostChoice? acCpuBoost,
    int? acEpp,
    CpuBoostChoice? batteryCpuBoost,
    int? batteryEpp,
    bool? auto60hzOnBattery,
    bool? preferMaxHzOnAc,
    KeyboardConfigDto? keyboard,
    BatteryLimitChoice? batteryLimit,
    SavedManualFanCurveDto? manualCurve,
    SavedOverclockDto? overclock,
    bool? applyOnStartup,
    ReleaseChannel? updateChannel,
  }) {
    return AppConfigDto(
      language: language ?? this.language,
      theme: theme ?? this.theme,
      acProfile: acProfile ?? this.acProfile,
      batteryProfile: batteryProfile ?? this.batteryProfile,
      smartAutoFan: smartAutoFan ?? this.smartAutoFan,
      acCpuBoost: acCpuBoost ?? this.acCpuBoost,
      acEpp: acEpp ?? this.acEpp,
      batteryCpuBoost: batteryCpuBoost ?? this.batteryCpuBoost,
      batteryEpp: batteryEpp ?? this.batteryEpp,
      auto60hzOnBattery: auto60hzOnBattery ?? this.auto60hzOnBattery,
      preferMaxHzOnAc: preferMaxHzOnAc ?? this.preferMaxHzOnAc,
      keyboard: keyboard ?? this.keyboard,
      batteryLimit: batteryLimit ?? this.batteryLimit,
      manualCurve: manualCurve ?? this.manualCurve,
      overclock: overclock ?? this.overclock,
      applyOnStartup: applyOnStartup ?? this.applyOnStartup,
      updateChannel: updateChannel ?? this.updateChannel,
    );
  }
}

class KeyboardConfigDto {
  const KeyboardConfigDto({
    required this.r,
    required this.g,
    required this.b,
    required this.brightness,
    required this.effect,
    required this.keepAwakeOnIdle,
  });

  final int r;
  final int g;
  final int b;
  final int brightness;
  final KbEffectChoice effect;
  final bool keepAwakeOnIdle;

  factory KeyboardConfigDto.fromJson(Map<String, dynamic> json) {
    return KeyboardConfigDto(
      r: (json['r'] as num?)?.toInt() ?? 229,
      g: (json['g'] as num?)?.toInt() ?? 191,
      b: (json['b'] as num?)?.toInt() ?? 160,
      brightness: (json['brightness'] as num?)?.toInt() ?? 80,
      effect: KbEffectChoice.fromSlug(json['effect'] as String?),
      keepAwakeOnIdle: json['keep_awake_on_idle'] as bool? ?? false,
    );
  }
}

class SavedManualFanCurveDto {
  const SavedManualFanCurveDto({
    required this.enabled,
    required this.linkedFans,
    required this.hysteresisC,
    required this.cpuPoints,
    required this.gpuPoints,
  });

  final bool enabled;
  final bool linkedFans;
  final int hysteresisC;
  final List<List<int>> cpuPoints;
  final List<List<int>> gpuPoints;

  factory SavedManualFanCurveDto.fromJson(Map<String, dynamic> json) {
    return SavedManualFanCurveDto(
      enabled: json['enabled'] as bool? ?? false,
      linkedFans: json['linked_fans'] as bool? ?? true,
      hysteresisC: (json['hysteresis_c'] as num?)?.toInt() ?? 3,
      cpuPoints: _parsePoints(json['cpu_points']),
      gpuPoints: _parsePoints(json['gpu_points']),
    );
  }

  static List<List<int>> _parsePoints(dynamic raw) {
    if (raw is! List || raw.isEmpty) {
      return FanCurvePresetChoice.gaming.defaultPoints
          .map((e) => List<int>.from(e))
          .toList();
    }
    return raw
        .whereType<List>()
        .map((pair) => [
              (pair[0] as num).toInt(),
              (pair[1] as num).toInt(),
            ])
        .toList();
  }

  SavedManualFanCurveDto copyWith({
    bool? enabled,
    bool? linkedFans,
    int? hysteresisC,
    List<List<int>>? cpuPoints,
    List<List<int>>? gpuPoints,
  }) {
    return SavedManualFanCurveDto(
      enabled: enabled ?? this.enabled,
      linkedFans: linkedFans ?? this.linkedFans,
      hysteresisC: hysteresisC ?? this.hysteresisC,
      cpuPoints: cpuPoints ?? this.cpuPoints,
      gpuPoints: gpuPoints ?? this.gpuPoints,
    );
  }
}

class SavedOverclockDto {
  const SavedOverclockDto({
    required this.gpuCoreOffsetMhz,
    required this.gpuMemOffsetMhz,
    required this.cpuMaxFreqMhz,
  });

  final int gpuCoreOffsetMhz;
  final int gpuMemOffsetMhz;
  final int cpuMaxFreqMhz;

  factory SavedOverclockDto.fromJson(Map<String, dynamic> json) {
    return SavedOverclockDto(
      gpuCoreOffsetMhz: (json['gpu_core_offset_mhz'] as num?)?.toInt() ?? 0,
      gpuMemOffsetMhz: (json['gpu_mem_offset_mhz'] as num?)?.toInt() ?? 0,
      cpuMaxFreqMhz: (json['cpu_max_freq_mhz'] as num?)?.toInt() ?? 0,
    );
  }

  SavedOverclockDto copyWith({
    int? gpuCoreOffsetMhz,
    int? gpuMemOffsetMhz,
    int? cpuMaxFreqMhz,
  }) {
    return SavedOverclockDto(
      gpuCoreOffsetMhz: gpuCoreOffsetMhz ?? this.gpuCoreOffsetMhz,
      gpuMemOffsetMhz: gpuMemOffsetMhz ?? this.gpuMemOffsetMhz,
      cpuMaxFreqMhz: cpuMaxFreqMhz ?? this.cpuMaxFreqMhz,
    );
  }
}
