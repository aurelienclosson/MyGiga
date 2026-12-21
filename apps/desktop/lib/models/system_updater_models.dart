import 'desktop_enums.dart';

/// Drivers, GiMATE audit, startup status, and Zero-Trust updater DTOs.
class DriversSnapshotDto {
  const DriversSnapshotDto({
    required this.checking,
    this.inventory,
    required this.summaryText,
    required this.installProgress,
    required this.supportUrls,
  });

  final bool checking;
  final DriverInventoryDto? inventory;
  final String summaryText;
  final DriverInstallProgressDto installProgress;
  final DriverSupportUrlsDto supportUrls;

  factory DriversSnapshotDto.fromJson(Map<String, dynamic> json) {
    return DriversSnapshotDto(
      checking: json['checking'] as bool? ?? false,
      inventory: json['inventory'] is Map<String, dynamic>
          ? DriverInventoryDto.fromJson(
              json['inventory'] as Map<String, dynamic>)
          : null,
      summaryText: json['summary_text'] as String? ?? '',
      installProgress: DriverInstallProgressDto.fromJson(
        (json['install_progress'] as Map<String, dynamic>?) ?? const {},
      ),
      supportUrls: DriverSupportUrlsDto.fromJson(
        (json['support_urls'] as Map<String, dynamic>?) ?? const {},
      ),
    );
  }
}

class DriverSupportUrlsDto {
  const DriverSupportUrlsDto({
    required this.gigabyte,
    required this.nvidia,
    required this.intel,
  });

  final String gigabyte;
  final String nvidia;
  final String intel;

  factory DriverSupportUrlsDto.fromJson(Map<String, dynamic> json) {
    return DriverSupportUrlsDto(
      gigabyte: json['gigabyte'] as String? ??
          'https://www.gigabyte.com/Laptop/GIGABYTE-GAMING-A16-GA6H/Support',
      nvidia: json['nvidia'] as String? ??
          'https://www.nvidia.com/fr-fr/geforce/drivers/',
      intel: json['intel'] as String? ??
          'https://www.intel.com/content/www/us/en/download-center/home.html',
    );
  }
}

class DriverInventoryDto {
  const DriverInventoryDto({
    required this.biosVersion,
    required this.biosDate,
    required this.drivers,
  });

  final String biosVersion;
  final String biosDate;
  final List<InstalledDriverInfoDto> drivers;

  factory DriverInventoryDto.fromJson(Map<String, dynamic> json) {
    final rawList = json['drivers'] as List? ?? const [];
    return DriverInventoryDto(
      biosVersion: json['bios_version'] as String? ?? 'Unknown',
      biosDate: json['bios_date'] as String? ?? '',
      drivers: rawList
          .whereType<Map<String, dynamic>>()
          .map(InstalledDriverInfoDto.fromJson)
          .toList(),
    );
  }
}

class InstalledDriverInfoDto {
  const InstalledDriverInfoDto({
    required this.id,
    required this.category,
    required this.deviceName,
    required this.provider,
    required this.version,
    required this.driverDate,
    required this.isSigned,
    required this.updateAvailable,
    this.availableVersion,
    required this.officialSupportUrl,
    this.updateCandidateRaw,
  });

  final String id;
  final String category;
  final String deviceName;
  final String provider;
  final String version;
  final String driverDate;
  final bool isSigned;
  final bool updateAvailable;
  final String? availableVersion;
  final String officialSupportUrl;
  final Map<String, dynamic>? updateCandidateRaw;

  factory InstalledDriverInfoDto.fromJson(Map<String, dynamic> json) {
    final rawStatus = json['status'];
    var updateAvail = false;
    String? availVer;
    if (rawStatus is Map<String, dynamic> &&
        rawStatus['UpdateAvailable'] is Map<String, dynamic>) {
      updateAvail = true;
      availVer = (rawStatus['UpdateAvailable']
          as Map<String, dynamic>)['available_version'] as String?;
    }

    return InstalledDriverInfoDto(
      id: json['id'] as String? ?? '',
      category: json['category'] as String? ?? 'Chipset',
      deviceName: json['device_name'] as String? ?? 'Unknown Device',
      provider: json['provider'] as String? ?? '',
      version: json['version'] as String? ?? '1.0.0',
      driverDate: json['driver_date'] as String? ?? '',
      isSigned: json['is_signed'] as bool? ?? true,
      updateAvailable: updateAvail,
      availableVersion: availVer,
      officialSupportUrl: json['official_support_url'] as String? ?? '',
      updateCandidateRaw: json['update_candidate'] as Map<String, dynamic>?,
    );
  }
}

class DriverInstallProgressDto {
  const DriverInstallProgressDto({
    required this.driverName,
    required this.stageKind,
    required this.percent,
    required this.finished,
    this.success,
    required this.statusFr,
  });

  final String driverName;
  final String stageKind;
  final int percent;
  final bool finished;
  final bool? success;
  final String statusFr;

  bool get isInstalling => stageKind != 'Idle' && !finished;

  factory DriverInstallProgressDto.fromJson(Map<String, dynamic> json) {
    final rawStage = json['stage'];
    var stageName = 'Idle';
    if (rawStage is String) {
      stageName = rawStage;
    } else if (rawStage is Map<String, dynamic> &&
        rawStage.containsKey('Failed')) {
      stageName = 'Failed';
    }
    return DriverInstallProgressDto(
      driverName: json['driver_name'] as String? ?? '',
      stageKind: stageName,
      percent: (json['percent'] as num?)?.toInt() ?? 0,
      finished: json['finished'] as bool? ?? false,
      success: json['success'] as bool?,
      statusFr: json['status_fr'] as String? ?? '',
    );
  }
}

class SystemSnapshotDto {
  const SystemSnapshotDto({
    required this.gimateAuditBusy,
    this.gimateAudit,
    this.lastRamFreedMb,
    required this.startupStatus,
    required this.startupMethodLabel,
  });

  final bool gimateAuditBusy;
  final GimateAuditDto? gimateAudit;
  final int? lastRamFreedMb;
  final StartupStatusDto startupStatus;
  final String startupMethodLabel;

  factory SystemSnapshotDto.fromJson(Map<String, dynamic> json) {
    return SystemSnapshotDto(
      gimateAuditBusy: json['gimate_audit_busy'] as bool? ?? false,
      gimateAudit: json['gimate_audit'] is Map<String, dynamic>
          ? GimateAuditDto.fromJson(
              json['gimate_audit'] as Map<String, dynamic>)
          : null,
      lastRamFreedMb: (json['last_ram_freed_mb'] as num?)?.toInt(),
      startupStatus: StartupStatusDto.fromJson(
        (json['startup_status'] as Map<String, dynamic>?) ?? const {},
      ),
      startupMethodLabel: json['startup_method_label'] as String? ?? '',
    );
  }
}

class GimateAuditDto {
  const GimateAuditDto({
    required this.installed,
    required this.totalRamMb,
    required this.runningProcessesCount,
    required this.activeServicesCount,
    required this.totalServicesCount,
    required this.autopinSourcesSummary,
    required this.hasSavedRestoreState,
  });

  final bool installed;
  final double totalRamMb;
  final int runningProcessesCount;
  final int activeServicesCount;
  final int totalServicesCount;
  final List<String> autopinSourcesSummary;
  final bool hasSavedRestoreState;

  factory GimateAuditDto.fromJson(Map<String, dynamic> json) {
    final procs = json['running_processes'] as List? ?? const [];
    final services = json['services'] as List? ?? const [];
    final activeServices = services.where((s) {
      if (s is! Map<String, dynamic>) return false;
      final state = (s['state'] as String? ?? '').toLowerCase();
      final critical = s['is_kernel_or_wmi_critical'] as bool? ?? false;
      return !critical && (state.contains('run') || state.contains('cours'));
    }).length;
    final pins = (json['autopin_sources_summary'] as List? ?? const [])
        .map((e) => e.toString())
        .toList();

    return GimateAuditDto(
      installed: json['installed'] as bool? ?? false,
      totalRamMb: (json['total_ram_mb'] as num?)?.toDouble() ?? 0.0,
      runningProcessesCount: procs.length,
      activeServicesCount: activeServices,
      totalServicesCount: services.length,
      autopinSourcesSummary: pins,
      hasSavedRestoreState: json['has_saved_restore_state'] as bool? ?? false,
    );
  }
}

class StartupStatusDto {
  const StartupStatusDto({
    required this.enabled,
    required this.method,
    required this.taskName,
  });

  final bool enabled;
  final String method;
  final String taskName;

  factory StartupStatusDto.fromJson(Map<String, dynamic> json) {
    return StartupStatusDto(
      enabled: json['enabled'] as bool? ?? false,
      method: json['method'] as String? ?? 'Disabled',
      taskName: json['task_name'] as String? ?? r'\MyGiga',
    );
  }
}

class UpdaterSnapshotDto {
  const UpdaterSnapshotDto({
    required this.channel,
    required this.checking,
    required this.statusKind,
    required this.statusSummary,
    this.httpStatus,
    this.errorKind,
    this.errorMessage,
    this.errorDetail,
    this.available,
    required this.dialogOpen,
    required this.selectedPostpone,
    required this.autoInstallOnDue,
    required this.installOverlay,
  });

  final ReleaseChannel channel;
  final bool checking;
  final String statusKind;
  final String statusSummary;
  final int? httpStatus;
  final String? errorKind;
  final String? errorMessage;
  final String? errorDetail;
  final AvailableUpdateDto? available;
  final bool dialogOpen;
  final PostponeMode selectedPostpone;
  final bool autoInstallOnDue;
  final InstallOverlaySnapshotDto installOverlay;

  factory UpdaterSnapshotDto.fromJson(Map<String, dynamic> json) {
    return UpdaterSnapshotDto(
      channel: ReleaseChannel.fromSlug(json['channel'] as String?),
      checking: json['checking'] as bool? ?? false,
      statusKind: json['status_kind'] as String? ?? 'idle',
      statusSummary: json['status_summary'] as String? ?? 'Verified • v2.1.0',
      httpStatus: (json['http_status'] as num?)?.toInt(),
      errorKind: json['error_kind'] as String?,
      errorMessage: json['error_message'] as String?,
      errorDetail: json['error_detail'] as String?,
      available: json['available'] is Map<String, dynamic>
          ? AvailableUpdateDto.fromJson(
              json['available'] as Map<String, dynamic>)
          : null,
      dialogOpen: json['dialog_open'] as bool? ?? false,
      selectedPostpone:
          PostponeMode.fromSlug(json['selected_postpone'] as String?),
      autoInstallOnDue: json['auto_install_on_due'] as bool? ?? false,
      installOverlay: InstallOverlaySnapshotDto.fromJson(
        (json['install_overlay'] as Map<String, dynamic>?) ?? const {},
      ),
    );
  }
}

class AvailableUpdateDto {
  const AvailableUpdateDto({
    required this.version,
    required this.notes,
    this.pubDate,
    required this.url,
    required this.signature,
  });

  final String version;
  final String notes;
  final String? pubDate;
  final String url;
  final String signature;

  factory AvailableUpdateDto.fromJson(Map<String, dynamic> json) {
    return AvailableUpdateDto(
      version: json['version'] as String? ?? '',
      notes: json['notes'] as String? ?? '',
      pubDate: json['pub_date'] as String?,
      url: json['url'] as String? ?? '',
      signature: json['signature'] as String? ?? '',
    );
  }
}

class InstallOverlaySnapshotDto {
  const InstallOverlaySnapshotDto({
    required this.installing,
    required this.stage,
    required this.stageLabel,
    required this.gotBytes,
    required this.totalBytes,
    required this.percent,
    required this.targetVersion,
    this.lastError,
  });

  final bool installing;
  final String stage;
  final String stageLabel;
  final int gotBytes;
  final int totalBytes;
  final int percent;
  final String targetVersion;
  final String? lastError;

  factory InstallOverlaySnapshotDto.fromJson(Map<String, dynamic> json) {
    return InstallOverlaySnapshotDto(
      installing: json['installing'] as bool? ?? false,
      stage: json['stage'] as String? ?? 'preparing',
      stageLabel: json['stage_label'] as String? ?? 'Preparing…',
      gotBytes: (json['got_bytes'] as num?)?.toInt() ?? 0,
      totalBytes: (json['total_bytes'] as num?)?.toInt() ?? 0,
      percent: (json['percent'] as num?)?.toInt() ?? 0,
      targetVersion: json['target_version'] as String? ?? '',
      lastError: json['last_error'] as String?,
    );
  }
}
