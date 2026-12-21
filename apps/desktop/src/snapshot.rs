//! Comprehensive JSON snapshot DTOs ([`DesktopSnapshot`]) and builder for C-ABI FFI.
//!
//! Serializes all hardware telemetry, manual fan curve status, RTX 5060 / Intel Core OC bounds,
//! signed driver inventory, GiMATE audit, RAM boost, Windows startup status, and Zero-Trust
//! updater state (including structured `http_status`, `error_kind`, `error_message`, `error_detail`)
//! for the Flutter Desktop UI.

use crate::app::MyGigaApp;
use crate::bridge::to_hw_manual_curve;
use crate::config::{
    AppConfig, CpuBoostChoice, EditingFanTarget, NavTab, PerfMode, ThemePreference,
};
use crate::i18n::{battery_support_text, power_pill_text, startup_method_label, tr, Language};
use crate::updater::client::InstallStage;
use crate::updater::controller::CheckStatusBadge;
use crate::updater::postpone::PostponeMode;
use crate::updater::{AvailableUpdate, ParsedSemVer, ReleaseChannel};
use mygigacore::hw::{BatteryLimitSupport, HardwareTelemetry, ManualCurveStatus};
use mygigacore::perf::{
    DisplayInfo, DriverInstallProgress, DriverInstallStage, DriverInventory, GimateAudit,
    GpuTelemetry, StartupStatus, GIGABYTE_A16_SUPPORT_URL, GPU_CORE_OFFSET_MAX_MHZ,
    GPU_CORE_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ, GPU_MEM_OFFSET_MIN_MHZ, INTEL_DRIVERS_URL,
    MAX_CPU_FREQ_CAP_MHZ, MIN_CPU_FREQ_CAP_MHZ, NVIDIA_DRIVERS_URL,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshotDto {
    pub on_ac: bool,
    pub hw: HardwareTelemetry,
    pub power_pill_text: String,
    pub curve_status: ManualCurveStatus,
    pub simulated_cpu_duty_pct: u8,
    pub simulated_gpu_duty_pct: u8,
    pub gpu: GpuTelemetry,
    pub display: Option<DisplayInfo>,
    pub battery_limit_support: BatteryLimitSupport,
    pub battery_support_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverclockMetaDto {
    pub oc_unclean_recovery: bool,
    pub gpu_core_min_mhz: i32,
    pub gpu_core_max_mhz: i32,
    pub gpu_mem_min_mhz: i32,
    pub gpu_mem_max_mhz: i32,
    pub cpu_freq_min_mhz: u32,
    pub cpu_freq_max_mhz: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriverSupportUrlsDto {
    pub gigabyte: String,
    pub nvidia: String,
    pub intel: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriversSnapshotDto {
    pub checking: bool,
    pub inventory: Option<DriverInventory>,
    pub summary_text: String,
    pub install_progress: DriverInstallProgress,
    pub support_urls: DriverSupportUrlsDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSnapshotDto {
    pub gimate_audit_busy: bool,
    pub gimate_audit: Option<GimateAudit>,
    pub last_ram_freed_mb: Option<u64>,
    pub startup_status: StartupStatus,
    pub startup_method_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallOverlaySnapshotDto {
    pub installing: bool,
    pub stage: String,
    pub stage_label: String,
    pub got_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub target_version: String,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdaterSnapshotDto {
    pub channel: ReleaseChannel,
    pub checking: bool,
    pub status_kind: String,
    pub status_summary: String,
    pub http_status: Option<u16>,
    pub error_kind: Option<String>,
    pub error_message: Option<String>,
    pub error_detail: Option<String>,
    pub available: Option<AvailableUpdate>,
    pub dialog_open: bool,
    pub selected_postpone: PostponeMode,
    pub auto_install_on_due: bool,
    pub install_overlay: InstallOverlaySnapshotDto,
}

/// Complete JSON state snapshot returned by `mygiga_desktop_get_snapshot`, `mygiga_desktop_tick`,
/// and `mygiga_desktop_dispatch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopSnapshot {
    pub version: String,
    pub active_tab: NavTab,
    pub editing_fan: EditingFanTarget,
    pub language: Language,
    pub theme_preference: ThemePreference,
    pub resolved_dark_theme: bool,
    pub header_badge: String,
    pub cpu_short_name: String,
    pub is_admin: bool,
    pub hidden_in_tray: bool,
    pub allow_quit: bool,
    pub needs_fast_poll: bool,
    pub status_msg: String,
    pub status_is_warn: bool,
    pub action_seq: u64,
    pub config: AppConfig,
    pub active_mode: PerfMode,
    pub active_cpu_boost: CpuBoostChoice,
    pub active_epp: u8,
    pub telemetry: TelemetrySnapshotDto,
    pub overclock: OverclockMetaDto,
    pub drivers: DriversSnapshotDto,
    pub system: SystemSnapshotDto,
    pub updater: UpdaterSnapshotDto,
}

pub fn build_snapshot(app: &MyGigaApp) -> DesktopSnapshot {
    let lang = app.lang();
    let on_ac = app.live.on_ac;
    let active_mode = app.config.active_profile(on_ac);
    let (active_cpu_boost, active_epp) = app.config.active_cpu_tuning(on_ac);

    let hw_curve = to_hw_manual_curve(&app.config.manual_curve);
    let sim_cpu_t = app.live.hw.cpu_temp_c.unwrap_or(55.0);
    let sim_gpu_t = app
        .live
        .gpu
        .temperature_c
        .map(|t| t as f32)
        .or(app.live.hw.gpu_temp_c)
        .unwrap_or(sim_cpu_t);
    let simulated_cpu_duty_pct = hw_curve.evaluate_cpu_duty(sim_cpu_t);
    let simulated_gpu_duty_pct = hw_curve.evaluate_gpu_duty(sim_gpu_t);

    let driver_checking = app.driver_check_busy.load(Ordering::Relaxed);
    let install_progress = app
        .driver_install_progress
        .lock()
        .map(|p| p.clone())
        .unwrap_or_default();
    let driver_installing =
        !matches!(install_progress.stage, DriverInstallStage::Idle) && !install_progress.finished;
    let avail_driver_updates = app
        .driver_inventory
        .as_ref()
        .map(|inv| {
            inv.drivers
                .iter()
                .filter(|d| d.status.is_update_available())
                .count()
        })
        .unwrap_or(0);
    let driver_summary_text = if driver_checking {
        tr(
            lang,
            "Checking Windows Update WHQL & vendor catalogs...",
            "Recherche Windows Update WHQL & catalogues constructeurs en cours...",
        )
        .to_string()
    } else if avail_driver_updates > 0 {
        match lang {
            Language::En => format!("{avail_driver_updates} update(s) ready to install."),
            Language::Fr => {
                format!("{avail_driver_updates} mise(s) à jour disponible(s) prête(s) à installer.")
            }
        }
    } else {
        match lang {
            Language::En => "All signed system drivers verified.".to_string(),
            Language::Fr => app.driver_summary_fr.clone(),
        }
    };

    let updater_checking = app.updater.is_checking();
    let overlay = app.updater.overlay_snapshot();
    let (http_status, error_kind, error_message, error_detail) = match &app.updater.status {
        CheckStatusBadge::Error(err) => (
            err.http_status(),
            Some(err.error_kind().to_string()),
            Some(err.message(lang)),
            err.detail(),
        ),
        _ => (None, None, None, None),
    };
    let stage_slug = match overlay.stage {
        InstallStage::Preparing => "preparing",
        InstallStage::Downloading => "downloading",
        InstallStage::Installing => "installing",
    };

    DesktopSnapshot {
        version: ParsedSemVer::current_compiled().to_string(),
        active_tab: app.active_tab,
        editing_fan: app.editing_fan,
        language: lang,
        theme_preference: app.effective_theme_pref(),
        resolved_dark_theme: app.resolved_dark_theme(),
        header_badge: app.header_badge.clone(),
        cpu_short_name: app.cpu_short_name.clone(),
        is_admin: app.caps.is_admin,
        hidden_in_tray: app.hidden_in_tray,
        allow_quit: app.allow_quit,
        needs_fast_poll: overlay.installing
            || updater_checking
            || driver_checking
            || driver_installing,
        status_msg: app.status_msg.clone(),
        status_is_warn: app.status_is_warn,
        action_seq: app.action_seq,
        config: app.config.clone(),
        active_mode,
        active_cpu_boost,
        active_epp,
        telemetry: TelemetrySnapshotDto {
            on_ac,
            hw: app.live.hw.clone(),
            power_pill_text: power_pill_text(lang, &app.live.hw, on_ac),
            curve_status: app.live.curve_status.clone(),
            simulated_cpu_duty_pct,
            simulated_gpu_duty_pct,
            gpu: app.live.gpu.clone(),
            display: app.live.display.clone(),
            battery_limit_support: app.caps.battery_limit_support.clone(),
            battery_support_text: battery_support_text(lang, &app.caps.battery_limit_support),
        },
        overclock: OverclockMetaDto {
            oc_unclean_recovery: app.oc_unclean_recovery,
            gpu_core_min_mhz: GPU_CORE_OFFSET_MIN_MHZ,
            gpu_core_max_mhz: GPU_CORE_OFFSET_MAX_MHZ,
            gpu_mem_min_mhz: GPU_MEM_OFFSET_MIN_MHZ,
            gpu_mem_max_mhz: GPU_MEM_OFFSET_MAX_MHZ,
            cpu_freq_min_mhz: MIN_CPU_FREQ_CAP_MHZ,
            cpu_freq_max_mhz: MAX_CPU_FREQ_CAP_MHZ,
        },
        drivers: DriversSnapshotDto {
            checking: driver_checking,
            inventory: app.driver_inventory.clone(),
            summary_text: driver_summary_text,
            install_progress,
            support_urls: DriverSupportUrlsDto {
                gigabyte: GIGABYTE_A16_SUPPORT_URL.to_string(),
                nvidia: NVIDIA_DRIVERS_URL.to_string(),
                intel: INTEL_DRIVERS_URL.to_string(),
            },
        },
        system: SystemSnapshotDto {
            gimate_audit_busy: app.gimate_audit_busy.load(Ordering::Relaxed),
            gimate_audit: app.gimate_audit.clone(),
            last_ram_freed_mb: app.last_ram_freed_mb,
            startup_status: app.startup_status.clone(),
            startup_method_label: startup_method_label(lang, app.startup_status.method).to_string(),
        },
        updater: UpdaterSnapshotDto {
            channel: app.updater.channel,
            checking: updater_checking,
            status_kind: app.updater.status.kind_slug().to_string(),
            status_summary: app.updater.status.summary(lang),
            http_status,
            error_kind,
            error_message,
            error_detail,
            available: app.updater.available.clone(),
            dialog_open: app.updater.dialog_open,
            selected_postpone: app.updater.selected_postpone,
            auto_install_on_due: app.updater.auto_install_on_due,
            install_overlay: InstallOverlaySnapshotDto {
                installing: overlay.installing,
                stage: stage_slug.to_string(),
                stage_label: overlay.stage.label(lang, overlay.percent),
                got_bytes: overlay.got_bytes,
                total_bytes: overlay.total_bytes,
                percent: overlay.percent,
                target_version: overlay.target_version,
                last_error: overlay.last_error.map(|e| e.message(lang)),
            },
        },
    }
}

#[cfg(test)]
impl MyGigaApp {
    /// Creates an isolated, non-mutating in-memory `MyGigaApp` for deterministic unit tests.
    pub fn new_test_instance() -> Self {
        use crate::bridge::{to_hw_fan_mode, SensorPoller};
        use crate::updater::controller::UpdaterController;
        use mygigacore::hw::{HardwareCapabilities, HardwareController, SmartAutoProfile};
        use mygigacore::perf::StartupMethod;
        use std::sync::atomic::AtomicBool;
        use std::sync::{Arc, Mutex};
        use std::time::Instant;

        let config = AppConfig::default();
        let hw = HardwareController::new();
        let caps = HardwareCapabilities {
            is_admin: false,
            model_name: "Gigabyte Gaming A16".to_string(),
            system_sku: "GA6CVH".to_string(),
            bios_version: "FB05".to_string(),
            wmi_get_available: false,
            wmi_set_available: false,
            wmi_classes_detected: Vec::new(),
            fan_control_supported: false,
            fan_telemetry_supported: false,
            battery_telemetry_supported: false,
            battery_limit_support: BatteryLimitSupport {
                supported: true,
                bios_locked: false,
                backend: Some("GB_WMIACPI".to_string()),
                status_fr: "Test mock".to_string(),
            },
            keyboard_hid_supported: false,
            keyboard_devices: Vec::new(),
            notes: Vec::new(),
        };
        let poller = SensorPoller::stopped_for_test();
        let live = poller.snapshot();
        let on_ac = live.on_ac;
        let active_mode = config.active_profile(on_ac);
        let mut smart_auto = SmartAutoProfile::with_defaults();
        smart_auto.reset(to_hw_fan_mode(active_mode));

        Self {
            hwnd: 0,
            active_tab: NavTab::Accueil,
            editing_fan: EditingFanTarget::CpuFan1,
            config,
            cli_theme_override: None,
            cli_lang_override: None,
            persist_to_disk: false,
            hw,
            caps,
            caps_slot: Arc::new(Mutex::new(None)),
            fallback_model_name: "Gigabyte Gaming A16".to_string(),
            cpu_short_name: "Core i7-13620H".to_string(),
            header_badge: "Gigabyte Gaming A16 • RTX 5060".to_string(),
            startup_status: StartupStatus {
                enabled: false,
                method: StartupMethod::Disabled,
                task_name: "MyGiga".to_string(),
                command: None,
            },
            oc_unclean_recovery: false,
            poller,
            live,
            last_known_ac: on_ac,
            smart_auto,
            boot_epoch: Instant::now(),
            driver_inventory: None,
            driver_summary_fr: "Tous les pilotes système signés sont vérifiés.".to_string(),
            driver_slot: Arc::new(Mutex::new(None)),
            driver_check_busy: Arc::new(AtomicBool::new(false)),
            driver_install_progress: Arc::new(Mutex::new(DriverInstallProgress::default())),
            driver_install_done_msg: Arc::new(Mutex::new(None)),
            gimate_audit: None,
            gimate_audit_slot: Arc::new(Mutex::new(None)),
            gimate_audit_busy: Arc::new(AtomicBool::new(false)),
            last_ram_freed_mb: None,
            updater: UpdaterController::new(ReleaseChannel::Release, false),
            status_msg: String::new(),
            status_is_warn: false,
            action_seq: 0,
            hidden_in_tray: false,
            allow_quit: false,
            tray_rx: None,
            last_tray_sync: None,
            _instance_guard: None,
        }
    }
}
