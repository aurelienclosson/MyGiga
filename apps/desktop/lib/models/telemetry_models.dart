/// Hardware telemetry, display, GPU, battery, and overclock bounds DTOs.
class TelemetrySnapshotDto {
  const TelemetrySnapshotDto({
    required this.onAc,
    required this.hw,
    required this.powerPillText,
    required this.curveStatus,
    required this.simulatedCpuDutyPct,
    required this.simulatedGpuDutyPct,
    required this.gpu,
    required this.display,
    required this.batteryLimitSupport,
    required this.batterySupportText,
  });

  final bool onAc;
  final HardwareTelemetryDto hw;
  final String powerPillText;
  final ManualCurveStatusDto curveStatus;
  final int simulatedCpuDutyPct;
  final int simulatedGpuDutyPct;
  final GpuTelemetryDto gpu;
  final DisplayInfoDto? display;
  final BatteryLimitSupportDto batteryLimitSupport;
  final String batterySupportText;

  factory TelemetrySnapshotDto.fromJson(Map<String, dynamic> json) {
    return TelemetrySnapshotDto(
      onAc: json['on_ac'] as bool? ?? true,
      hw: HardwareTelemetryDto.fromJson(
        (json['hw'] as Map<String, dynamic>?) ?? const {},
      ),
      powerPillText: json['power_pill_text'] as String? ?? 'AC Power',
      curveStatus: ManualCurveStatusDto.fromJson(
        (json['curve_status'] as Map<String, dynamic>?) ?? const {},
      ),
      simulatedCpuDutyPct:
          (json['simulated_cpu_duty_pct'] as num?)?.toInt() ?? 25,
      simulatedGpuDutyPct:
          (json['simulated_gpu_duty_pct'] as num?)?.toInt() ?? 25,
      gpu: GpuTelemetryDto.fromJson(
        (json['gpu'] as Map<String, dynamic>?) ?? const {},
      ),
      display: json['display'] is Map<String, dynamic>
          ? DisplayInfoDto.fromJson(json['display'] as Map<String, dynamic>)
          : null,
      batteryLimitSupport: BatteryLimitSupportDto.fromJson(
        (json['battery_limit_support'] as Map<String, dynamic>?) ?? const {},
      ),
      batterySupportText: json['battery_support_text'] as String? ?? '',
    );
  }
}

class HardwareTelemetryDto {
  const HardwareTelemetryDto({
    this.cpuTempC,
    this.gpuTempC,
    this.fan1Rpm,
    this.fan2Rpm,
    this.acOnline,
    this.batteryPercent,
    this.batteryRateWatts,
  });

  final double? cpuTempC;
  final double? gpuTempC;
  final int? fan1Rpm;
  final int? fan2Rpm;
  final bool? acOnline;
  final int? batteryPercent;
  final double? batteryRateWatts;

  factory HardwareTelemetryDto.fromJson(Map<String, dynamic> json) {
    return HardwareTelemetryDto(
      cpuTempC: (json['cpu_temp_c'] as num?)?.toDouble(),
      gpuTempC: (json['gpu_temp_c'] as num?)?.toDouble(),
      fan1Rpm: (json['fan1_rpm'] as num?)?.toInt(),
      fan2Rpm: (json['fan2_rpm'] as num?)?.toInt(),
      acOnline: json['ac_online'] as bool?,
      batteryPercent: (json['battery_percent'] as num?)?.toInt(),
      batteryRateWatts: (json['battery_rate_watts'] as num?)?.toDouble(),
    );
  }
}

class ManualCurveStatusDto {
  const ManualCurveStatusDto({
    required this.active,
    required this.linked,
    required this.targetCpuDutyPct,
    required this.targetGpuDutyPct,
    required this.appliedCpuRawDuty,
    required this.appliedGpuRawDuty,
    this.fan1Rpm,
    this.fan2Rpm,
    required this.safetyOverrideActive,
    this.lastError,
  });

  final bool active;
  final bool linked;
  final int targetCpuDutyPct;
  final int targetGpuDutyPct;
  final int appliedCpuRawDuty;
  final int appliedGpuRawDuty;
  final int? fan1Rpm;
  final int? fan2Rpm;
  final bool safetyOverrideActive;
  final String? lastError;

  factory ManualCurveStatusDto.fromJson(Map<String, dynamic> json) {
    return ManualCurveStatusDto(
      active: json['active'] as bool? ?? false,
      linked: json['linked'] as bool? ?? true,
      targetCpuDutyPct: (json['target_cpu_duty_pct'] as num?)?.toInt() ?? 0,
      targetGpuDutyPct: (json['target_gpu_duty_pct'] as num?)?.toInt() ?? 0,
      appliedCpuRawDuty: (json['applied_cpu_raw_duty'] as num?)?.toInt() ?? 0,
      appliedGpuRawDuty: (json['applied_gpu_raw_duty'] as num?)?.toInt() ?? 0,
      fan1Rpm: (json['fan1_rpm'] as num?)?.toInt(),
      fan2Rpm: (json['fan2_rpm'] as num?)?.toInt(),
      safetyOverrideActive: json['safety_override_active'] as bool? ?? false,
      lastError: json['last_error'] as String?,
    );
  }
}

class GpuTelemetryDto {
  const GpuTelemetryDto({
    required this.name,
    required this.powerState,
    required this.isSleeping,
    this.temperatureC,
    this.powerDrawWatts,
    this.powerLimitWatts,
    this.gpuUtilPercent,
    this.coreClockMhz,
    this.memClockMhz,
    this.pstate,
    required this.source,
  });

  final String name;
  final String powerState;
  final bool isSleeping;
  final int? temperatureC;
  final double? powerDrawWatts;
  final double? powerLimitWatts;
  final int? gpuUtilPercent;
  final int? coreClockMhz;
  final int? memClockMhz;
  final String? pstate;
  final String source;

  factory GpuTelemetryDto.fromJson(Map<String, dynamic> json) {
    return GpuTelemetryDto(
      name: json['name'] as String? ?? 'NVIDIA GeForce RTX 5060',
      powerState: json['power_state'] as String? ?? 'Unknown',
      isSleeping: json['is_sleeping'] as bool? ?? false,
      temperatureC: (json['temperature_c'] as num?)?.toInt(),
      powerDrawWatts: (json['power_draw_watts'] as num?)?.toDouble(),
      powerLimitWatts: (json['power_limit_watts'] as num?)?.toDouble(),
      gpuUtilPercent: (json['gpu_util_percent'] as num?)?.toInt(),
      coreClockMhz: (json['core_clock_mhz'] as num?)?.toInt(),
      memClockMhz: (json['mem_clock_mhz'] as num?)?.toInt(),
      pstate: json['pstate'] as String?,
      source: json['source'] as String? ?? 'Unavailable',
    );
  }
}

class DisplayInfoDto {
  const DisplayInfoDto({
    required this.deviceName,
    required this.monitorLabel,
    required this.width,
    required this.height,
    required this.currentHz,
    required this.minHz,
    required this.maxHz,
  });

  final String deviceName;
  final String monitorLabel;
  final int width;
  final int height;
  final int currentHz;
  final int minHz;
  final int maxHz;

  factory DisplayInfoDto.fromJson(Map<String, dynamic> json) {
    return DisplayInfoDto(
      deviceName: json['device_name'] as String? ?? r'\\.\DISPLAY1',
      monitorLabel: json['monitor_label'] as String? ?? 'Internal Panel',
      width: (json['width'] as num?)?.toInt() ?? 1920,
      height: (json['height'] as num?)?.toInt() ?? 1200,
      currentHz: (json['current_hz'] as num?)?.toInt() ?? 165,
      minHz: (json['min_hz'] as num?)?.toInt() ?? 60,
      maxHz: (json['max_hz'] as num?)?.toInt() ?? 165,
    );
  }
}

class BatteryLimitSupportDto {
  const BatteryLimitSupportDto({
    required this.supported,
    required this.biosLocked,
    this.backend,
  });

  final bool supported;
  final bool biosLocked;
  final String? backend;

  factory BatteryLimitSupportDto.fromJson(Map<String, dynamic> json) {
    return BatteryLimitSupportDto(
      supported: json['supported'] as bool? ?? true,
      biosLocked: json['bios_locked'] as bool? ?? false,
      backend: json['backend'] as String?,
    );
  }
}

class OverclockMetaDto {
  const OverclockMetaDto({
    required this.ocUncleanRecovery,
    required this.gpuCoreMinMhz,
    required this.gpuCoreMaxMhz,
    required this.gpuMemMinMhz,
    required this.gpuMemMaxMhz,
    required this.cpuFreqMinMhz,
    required this.cpuFreqMaxMhz,
  });

  final bool ocUncleanRecovery;
  final int gpuCoreMinMhz;
  final int gpuCoreMaxMhz;
  final int gpuMemMinMhz;
  final int gpuMemMaxMhz;
  final int cpuFreqMinMhz;
  final int cpuFreqMaxMhz;

  factory OverclockMetaDto.fromJson(Map<String, dynamic> json) {
    return OverclockMetaDto(
      ocUncleanRecovery: json['oc_unclean_recovery'] as bool? ?? false,
      gpuCoreMinMhz: (json['gpu_core_min_mhz'] as num?)?.toInt() ?? -200,
      gpuCoreMaxMhz: (json['gpu_core_max_mhz'] as num?)?.toInt() ?? 250,
      gpuMemMinMhz: (json['gpu_mem_min_mhz'] as num?)?.toInt() ?? -500,
      gpuMemMaxMhz: (json['gpu_mem_max_mhz'] as num?)?.toInt() ?? 1000,
      cpuFreqMinMhz: (json['cpu_freq_min_mhz'] as num?)?.toInt() ?? 2000,
      cpuFreqMaxMhz: (json['cpu_freq_max_mhz'] as num?)?.toInt() ?? 4800,
    );
  }
}
