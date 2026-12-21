import '../models/desktop_enums.dart';
import '../models/desktop_snapshot.dart';

/// Builds deterministic in-memory [DesktopSnapshot] fixtures for `flutter test`.
DesktopSnapshot createFakeDefaultSnapshot({
  Language language = Language.en,
  ThemePreference themePreference = ThemePreference.dark,
  NavTab activeTab = NavTab.accueil,
  bool gpuSleeping = false,
  UpdaterSnapshotDto? updaterOverride,
}) {
  return DesktopSnapshot(
    version: '2.0.0',
    activeTab: activeTab,
    editingFan: EditingFanTarget.cpuFan1,
    language: language,
    themePreference: themePreference,
    resolvedDarkTheme: themePreference != ThemePreference.light,
    headerBadge: 'Gigabyte Gaming A16 • RTX 5060',
    cpuShortName: 'Core i7-13620H',
    isAdmin: true,
    hiddenInTray: false,
    allowQuit: false,
    needsFastPoll: false,
    statusMsg: '',
    statusIsWarn: false,
    actionSeq: 0,
    config: AppConfigDto(
      language: language,
      theme: themePreference,
      acProfile: PerfMode.balanced,
      batteryProfile: PerfMode.silent,
      smartAutoFan: false,
      acCpuBoost: CpuBoostChoice.efficientGaming,
      acEpp: 35,
      batteryCpuBoost: CpuBoostChoice.disabled,
      batteryEpp: 80,
      auto60hzOnBattery: true,
      preferMaxHzOnAc: true,
      keyboard: const KeyboardConfigDto(
        r: 229,
        g: 191,
        b: 160,
        brightness: 80,
        effect: KbEffectChoice.staticEffect,
        keepAwakeOnIdle: false,
      ),
      batteryLimit: BatteryLimitChoice.balanced80,
      manualCurve: SavedManualFanCurveDto(
        enabled: false,
        linkedFans: true,
        hysteresisC: 3,
        cpuPoints: FanCurvePresetChoice.gaming.defaultPoints
            .map((e) => List<int>.from(e))
            .toList(),
        gpuPoints: FanCurvePresetChoice.gaming.defaultPoints
            .map((e) => List<int>.from(e))
            .toList(),
      ),
      overclock: const SavedOverclockDto(
        gpuCoreOffsetMhz: 0,
        gpuMemOffsetMhz: 0,
        cpuMaxFreqMhz: 0,
      ),
      applyOnStartup: true,
      updateChannel: ReleaseChannel.release,
    ),
    activeMode: PerfMode.balanced,
    activeCpuBoost: CpuBoostChoice.efficientGaming,
    activeEpp: 35,
    telemetry: TelemetrySnapshotDto(
      onAc: true,
      hw: const HardwareTelemetryDto(
        cpuTempC: 54.0,
        gpuTempC: 46.0,
        fan1Rpm: 2400,
        fan2Rpm: 2200,
        acOnline: true,
        batteryPercent: 80,
        batteryRateWatts: 22.5,
      ),
      powerPillText: 'AC (+22.5 W)',
      curveStatus: const ManualCurveStatusDto(
        active: false,
        linked: true,
        targetCpuDutyPct: 45,
        targetGpuDutyPct: 42,
        appliedCpuRawDuty: 103,
        appliedGpuRawDuty: 96,
        fan1Rpm: 2400,
        fan2Rpm: 2200,
        safetyOverrideActive: false,
      ),
      simulatedCpuDutyPct: 48,
      simulatedGpuDutyPct: 38,
      gpu: GpuTelemetryDto(
        name: 'NVIDIA GeForce RTX 5060 Laptop GPU',
        powerState: gpuSleeping ? 'SleepingD3' : 'ActiveD0',
        isSleeping: gpuSleeping,
        temperatureC: gpuSleeping ? null : 46,
        powerDrawWatts: gpuSleeping ? 0.0 : 28.4,
        powerLimitWatts: gpuSleeping ? null : 85.0,
        gpuUtilPercent: gpuSleeping ? 0 : 12,
        coreClockMhz: gpuSleeping ? 0 : 1410,
        memClockMhz: gpuSleeping ? 0 : 8000,
        pstate: gpuSleeping ? 'D3cold (0W)' : 'P0',
        source: gpuSleeping ? 'SleepingZeroWake' : 'Nvml',
      ),
      display: const DisplayInfoDto(
        deviceName: r'\\.\DISPLAY1',
        monitorLabel: 'Internal Panel (BOE0B77)',
        width: 1920,
        height: 1200,
        currentHz: 165,
        minHz: 60,
        maxHz: 165,
      ),
      batteryLimitSupport: const BatteryLimitSupportDto(
        supported: true,
        biosLocked: false,
        backend: 'GB_WMIACPI',
      ),
      batterySupportText: 'Hardware threshold active via GB_WMIACPI',
    ),
    overclock: const OverclockMetaDto(
      ocUncleanRecovery: false,
      gpuCoreMinMhz: -200,
      gpuCoreMaxMhz: 250,
      gpuMemMinMhz: -500,
      gpuMemMaxMhz: 1000,
      cpuFreqMinMhz: 2000,
      cpuFreqMaxMhz: 4800,
    ),
    drivers: const DriversSnapshotDto(
      checking: false,
      summaryText: 'All signed system drivers verified.',
      installProgress: DriverInstallProgressDto(
        driverName: '',
        stageKind: 'Idle',
        percent: 0,
        finished: false,
        statusFr: 'Prêt',
      ),
      supportUrls: DriverSupportUrlsDto(
        gigabyte:
            'https://www.gigabyte.com/Laptop/GIGABYTE-GAMING-A16-GA6H/Support',
        nvidia: 'https://www.nvidia.com/fr-fr/geforce/drivers/',
        intel:
            'https://www.intel.com/content/www/us/en/download-center/home.html',
      ),
      inventory: DriverInventoryDto(
        biosVersion: 'FB05',
        biosDate: '2026-08-14',
        drivers: [
          InstalledDriverInfoDto(
            id: 'dgpu',
            category: 'DiscreteGpu',
            deviceName: 'NVIDIA GeForce RTX 5060 Laptop GPU',
            provider: 'NVIDIA',
            version: '32.0.15.7216',
            driverDate: '2026-09-01',
            isSigned: true,
            updateAvailable: true,
            availableVersion: '32.0.15.7602',
            officialSupportUrl: 'https://www.nvidia.com/fr-fr/geforce/drivers/',
            updateCandidateRaw: {
              'driver_id': 'dgpu',
              'device_name': 'NVIDIA GeForce RTX 5060 Laptop GPU',
              'available_version': '32.0.15.7602',
              'title': 'NVIDIA Game Ready Driver 576.02',
              'source': {
                'VendorSupportPage': {
                  'url': 'https://www.nvidia.com/fr-fr/geforce/drivers/'
                }
              }
            },
          ),
          InstalledDriverInfoDto(
            id: 'igpu',
            category: 'IntegratedGpu',
            deviceName: 'Intel(R) UHD Graphics',
            provider: 'Intel Corporation',
            version: '32.0.101.6556',
            driverDate: '2026-08-20',
            isSigned: true,
            updateAvailable: false,
            officialSupportUrl:
                'https://www.intel.com/content/www/us/en/download-center/home.html',
          ),
        ],
      ),
    ),
    system: const SystemSnapshotDto(
      gimateAuditBusy: false,
      gimateAudit: GimateAuditDto(
        installed: true,
        totalRamMb: 184.2,
        runningProcessesCount: 2,
        activeServicesCount: 2,
        totalServicesCount: 3,
        autopinSourcesSummary: ['LayoutModification.xml'],
        hasSavedRestoreState: false,
      ),
      lastRamFreedMb: null,
      startupStatus: StartupStatusDto(
        enabled: true,
        method: 'ElevatedScheduledTask',
        taskName: r'\MyGiga',
      ),
      startupMethodLabel: 'Elevated Scheduled Task (no UAC prompt)',
    ),
    updater: updaterOverride ??
        const UpdaterSnapshotDto(
          channel: ReleaseChannel.release,
          checking: false,
          statusKind: 'idle',
          statusSummary: 'Verified • v2.0.0',
          dialogOpen: false,
          selectedPostpone: PostponeMode.hours1,
          autoInstallOnDue: false,
          installOverlay: InstallOverlaySnapshotDto(
            installing: false,
            stage: 'preparing',
            stageLabel: 'Preparing…',
            gotBytes: 0,
            totalBytes: 0,
            percent: 0,
            targetVersion: '',
          ),
        ),
  );
}
