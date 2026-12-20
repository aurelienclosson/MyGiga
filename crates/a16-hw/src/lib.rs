//! `a16-hw` — Native Gigabyte Gaming A16 hardware control, manual fan curve engine & telemetry crate for **MyGiga v2.0**.
//!
//! Provides zero-subprocess, thread-safe (`Send + Sync + Clone`) access to:
//! - Gigabyte ACPI/WMI fan & platform TGP profiles ([`FanMode`]) and oscillation-free [`SmartAutoProfile`] hysteresis
//! - **Manual Fan Curve Engine** ([`curve`]): 4..=8 point CPU Fan 1 & GPU Fan 2 curves, mandatory `>=85°C` (`>=80%`) /
//!   `>=90°C` (`100%`) thermal safety floor, hysteresis, ramp smoothing, cancellable background worker, and
//!   multi-layer Hardware EC Auto Failsafe (`stop_manual_fan_curve` + `Drop` + `atexit`)
//! - Live EC & ACPI battery telemetry ([`HardwareTelemetry`])
//! - Battery health charge limit control & firmware capability detection ([`BatteryChargeLimit`])
//! - 51-byte USB-HID Microsoft `LampArray` RGB keyboard backlight control & wake restore ([`KeyboardBacklightConfig`])
//! - Win32 UAC elevation checks ([`is_admin`]) with graceful non-admin read-only fallback

pub mod battery;
pub mod curve;
pub mod error;
pub mod fan;
pub mod keyboard;
pub mod privilege;
pub mod telemetry;
mod wmi_bridge;

pub use battery::{BatteryChargeLimit, BatteryLimitSupport};
pub use curve::{
    apply_thermal_safety_floor, interpolate_curve_duty, sanitize_curve_points,
    validate_curve_points, CurvePoint, CurveTickOutput, FanCurvePreset, ManualCurveEvaluator,
    ManualCurveStatus, ManualFanCurveConfig, EC_FAILSAFE_AUTO_SEQUENCE, EC_MANUAL_ENGAGE_SEQUENCE,
    MAX_CURVE_POINTS, MAX_CURVE_TEMP_C, MIN_CURVE_POINTS, MIN_CURVE_TEMP_C,
    THERMAL_SAFETY_CEILING_DUTY_PCT, THERMAL_SAFETY_CEILING_TEMP_C, THERMAL_SAFETY_FLOOR_DUTY_PCT,
    THERMAL_SAFETY_FLOOR_TEMP_C,
};
pub use error::HwError;
pub use fan::{
    ec_duty_to_percent, fan_mode_wmi_sequence, percent_to_ec_duty, FanMode, SmartAutoConfig,
    SmartAutoProfile, GIGABYTE_EC_DUTY_TABLE, GIGABYTE_MAX_FAN_DUTY,
};
pub use keyboard::{
    build_gigabyte_hid_color_packet, build_gigabyte_hid_feature_packet,
    build_lamparray_control_report, build_lamparray_multi_update_report,
    build_lamparray_range_update_report, compute_animation_frame, hsv_to_rgb,
    parse_lamparray_attributes, rgb_to_hsv, KeyboardBacklightConfig, KeyboardDeviceInfo,
    LampArrayAttributes, LightingEffect, RgbColor, GIGABYTE_A16_PID_CTH, GIGABYTE_A16_PID_CVH,
    GIGABYTE_KEYBOARD_VID, HID_USAGE_LAMPARRAY, HID_USAGE_PAGE_LAMPARRAY, ITE_KEYBOARD_VID,
    KEYBOARD_ANIMATION_INTERVAL_MS, KEYBOARD_KEEPALIVE_INTERVAL_MS, LAMPARRAY_REPORT_LEN,
};
pub use privilege::is_admin;
pub use telemetry::{
    compute_battery_rate_watts, normalize_ec_rpm, normalize_ec_temp_c, HardwareTelemetry,
};

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Process-wide flag tracking whether real hardware EC fixed-fan mode is currently engaged,
/// allowing the `atexit` failsafe to restore automatic EC fan control even on `std::process::exit(0)`.
static GLOBAL_REAL_EC_ENGAGED: AtomicBool = AtomicBool::new(false);
static ATEXIT_REGISTERED: Once = Once::new();

extern "C" {
    fn atexit(cb: extern "C" fn()) -> i32;
}

extern "C" fn atexit_ec_fan_failsafe() {
    if GLOBAL_REAL_EC_ENGAGED.swap(false, Ordering::SeqCst) {
        let _ = wmi_bridge::restore_wmi_auto_fan_failsafe();
    }
}

fn ensure_atexit_failsafe_registered() {
    ATEXIT_REGISTERED.call_once(|| unsafe {
        let _ = atexit(atexit_ec_fan_failsafe);
    });
}

/// Lightweight `(cpu_temp_c, gpu_temp_c, fan1_rpm, fan2_rpm)` EC sensor sample tuple.
pub type EcSensorSample = (Option<f32>, Option<f32>, Option<u32>, Option<u32>);

/// Pluggable backend abstraction used internally so live `HardwareController` talks directly to
/// Gigabyte WMI/EC while automated unit tests can verify worker threads, change-only writes, and
/// `Drop` failsafes with ZERO real hardware mutations.
pub trait ManualCurveBackend: Send + Sync + 'static {
    fn is_real_hardware(&self) -> bool {
        false
    }
    fn check_privilege(&self) -> Result<(), HwError>;
    fn read_sensors(&self) -> Result<EcSensorSample, HwError>;
    fn engage(&self, initial_cpu_raw: u8, initial_gpu_raw: u8) -> Result<(), HwError>;
    fn write_duties(&self, cpu_raw: Option<u8>, gpu_raw: Option<u8>) -> Result<(), HwError>;
    fn restore_auto_failsafe(&self) -> Result<(), HwError>;
}

struct RealWmiCurveBackend;

impl ManualCurveBackend for RealWmiCurveBackend {
    fn is_real_hardware(&self) -> bool {
        true
    }

    fn check_privilege(&self) -> Result<(), HwError> {
        if is_admin() {
            Ok(())
        } else {
            Err(HwError::admin_required(
                "activation de la courbe de ventilation manuelle ACPI/WMI",
            ))
        }
    }

    fn read_sensors(&self) -> Result<EcSensorSample, HwError> {
        wmi_bridge::read_ec_temps_and_rpms()
    }

    fn engage(&self, initial_cpu_raw: u8, initial_gpu_raw: u8) -> Result<(), HwError> {
        wmi_bridge::engage_wmi_manual_fan_mode(initial_cpu_raw, initial_gpu_raw)
    }

    fn write_duties(&self, cpu_raw: Option<u8>, gpu_raw: Option<u8>) -> Result<(), HwError> {
        wmi_bridge::write_wmi_manual_fan_duties(cpu_raw, gpu_raw)
    }

    fn restore_auto_failsafe(&self) -> Result<(), HwError> {
        wmi_bridge::restore_wmi_auto_fan_failsafe()
    }
}

/// Comprehensive read-only diagnostic summary of hardware interfaces detected on this PC.
/// Designed for `--self-test` CLI output and UI capability badges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareCapabilities {
    pub is_admin: bool,
    pub model_name: String,
    pub system_sku: String,
    pub bios_version: String,
    pub wmi_get_available: bool,
    pub wmi_set_available: bool,
    pub wmi_classes_detected: Vec<String>,
    pub fan_control_supported: bool,
    pub fan_telemetry_supported: bool,
    pub battery_telemetry_supported: bool,
    pub battery_limit_support: BatteryLimitSupport,
    pub keyboard_hid_supported: bool,
    pub keyboard_devices: Vec<KeyboardDeviceInfo>,
    pub notes: Vec<String>,
}

/// Persisted hardware configuration re-applied on startup, AC/DC switch, or sleep/wake resume.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PersistedHardwareState {
    pub fan_mode: Option<FanMode>,
    pub keyboard: Option<KeyboardBacklightConfig>,
    pub battery_limit: Option<BatteryChargeLimit>,
    #[serde(default)]
    pub manual_fan_curve: Option<ManualFanCurveConfig>,
}

/// Outcome report of [`HardwareController::reapply_state`] on boot or sleep resume.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReapplyReport {
    pub fan_applied: bool,
    pub keyboard_applied: bool,
    pub battery_limit_applied: bool,
    #[serde(default)]
    pub manual_curve_applied: bool,
    pub errors: Vec<String>,
}

struct CurveSharedState {
    generation: u64,
    restore_auto_on_exit: bool,
    config: ManualFanCurveConfig,
    config_updated: bool,
    status: ManualCurveStatus,
}

struct CurveWorkerShared {
    backend: Arc<dyn ManualCurveBackend>,
    state: Mutex<CurveSharedState>,
    cv: Condvar,
    hw_engaged: AtomicBool,
}

impl CurveWorkerShared {
    fn new(backend: Arc<dyn ManualCurveBackend>) -> Self {
        Self {
            backend,
            state: Mutex::new(CurveSharedState {
                generation: 0,
                restore_auto_on_exit: true,
                config: ManualFanCurveConfig::default(),
                config_updated: false,
                status: ManualCurveStatus::default(),
            }),
            cv: Condvar::new(),
            hw_engaged: AtomicBool::new(false),
        }
    }

    fn run_failsafe_if_engaged(&self) -> Result<(), HwError> {
        if self.hw_engaged.swap(false, Ordering::SeqCst) {
            if self.backend.is_real_hardware() {
                GLOBAL_REAL_EC_ENGAGED.store(false, Ordering::SeqCst);
            }
            self.backend.restore_auto_failsafe()?;
        }
        Ok(())
    }

    fn clear_engaged_without_reset(&self) {
        self.hw_engaged.store(false, Ordering::SeqCst);
        if self.backend.is_real_hardware() {
            GLOBAL_REAL_EC_ENGAGED.store(false, Ordering::SeqCst);
        }
    }
}

/// Stack RAII guard inside the background curve worker thread ensuring automatic EC fan control
/// is restored even if the worker exits unexpectedly or panics.
struct WorkerStackFailsafeGuard {
    shared: Arc<CurveWorkerShared>,
}

impl Drop for WorkerStackFailsafeGuard {
    fn drop(&mut self) {
        let should_restore = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .restore_auto_on_exit;
        if should_restore {
            let _ = self.shared.run_failsafe_if_engaged();
        } else {
            self.shared.clear_engaged_without_reset();
        }
    }
}

struct ControllerInner {
    curve_shared: Arc<CurveWorkerShared>,
    curve_worker: Mutex<Option<JoinHandle<()>>>,
}

impl ControllerInner {
    fn new(backend: Arc<dyn ManualCurveBackend>) -> Self {
        if backend.is_real_hardware() {
            ensure_atexit_failsafe_registered();
        }
        Self {
            curve_shared: Arc::new(CurveWorkerShared::new(backend)),
            curve_worker: Mutex::new(None),
        }
    }

    fn stop_worker_internal(&self, restore_auto: bool) -> Result<(), HwError> {
        {
            let mut st = self
                .curve_shared
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            st.generation = st.generation.wrapping_add(1);
            st.restore_auto_on_exit = restore_auto;
            st.status.active = false;
            if restore_auto {
                st.status.applied_cpu_raw_duty = 0;
                st.status.applied_gpu_raw_duty = 0;
                st.status.target_cpu_duty_pct = 0;
                st.status.target_gpu_duty_pct = 0;
                st.status.safety_override_active = false;
            }
        }
        self.curve_shared.cv.notify_all();

        if let Some(handle) = self
            .curve_worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = handle.join();
        }

        if restore_auto {
            self.curve_shared.run_failsafe_if_engaged()?;
        } else {
            self.curve_shared.clear_engaged_without_reset();
        }
        Ok(())
    }
}

impl Drop for ControllerInner {
    fn drop(&mut self) {
        // Hardware EC Failsafe on Drop: stop worker thread & restore automatic EC fan control
        let _ = self.stop_worker_internal(true);
    }
}

/// Thread-safe (`Send + Sync + Clone`) controller for Gigabyte Gaming A16 hardware.
///
/// Cloning `HardwareController` shares the active manual fan curve controller state; when all
/// clones drop (or [`HardwareController::stop_manual_fan_curve`] is called), the Hardware EC
/// Failsafe automatically restores automatic EC fan control (`SetFixedFanStatus(0)`,
/// `SetStepFanStatus(0)`, `SetAutoFanStatus(1)`).
#[derive(Clone)]
pub struct HardwareController {
    inner: Arc<ControllerInner>,
}

impl fmt::Debug for HardwareController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HardwareController")
            .field("manual_curve_active", &self.is_manual_fan_curve_active())
            .finish()
    }
}

impl Default for HardwareController {
    fn default() -> Self {
        Self::new()
    }
}

impl HardwareController {
    /// Creates a new hardware controller handle (never panics, works in both Admin and Non-Admin modes).
    pub fn new() -> Self {
        Self {
            inner: Arc::new(ControllerInner::new(Arc::new(RealWmiCurveBackend))),
        }
    }

    /// Constructs a `HardwareController` backed by a custom [`ManualCurveBackend`] (for deterministic unit testing without mutating real hardware).
    pub fn with_curve_backend(backend: Arc<dyn ManualCurveBackend>) -> Self {
        Self {
            inner: Arc::new(ControllerInner::new(backend)),
        }
    }

    /// Returns `true` if the current process holds an elevated Administrator UAC token.
    pub fn is_admin(&self) -> bool {
        is_admin()
    }

    /// Performs a strictly read-only capability scan of WMI, EC, battery, and USB-HID RGB interfaces.
    pub fn probe_capabilities(&self) -> HardwareCapabilities {
        let admin = is_admin();
        let (model_name, system_sku, bios_version) = wmi_bridge::probe_system_identity();
        let (
            wmi_get_available,
            wmi_set_available,
            wmi_classes_detected,
            battery_limit_support,
            ai_power_ctl,
        ) = wmi_bridge::discover_wmi_classes();
        let keyboard_devices = wmi_bridge::enumerate_keyboard_hid_devices();
        let keyboard_hid_supported = !keyboard_devices.is_empty();
        let battery_telemetry_supported = wmi_classes_detected
            .iter()
            .any(|c| c == "BatteryStatus" || c == "BatteryFullChargedCapacity");

        let mut notes = Vec::new();
        if !admin {
            notes.push(
                "Mode lecture seule (non-Admin) : relancez en Administrateur (UAC) pour piloter les ventilateurs WMI et la limite batterie (le clavier RGB LampArray fonctionne sans Admin)."
                    .to_string(),
            );
        }
        if ai_power_ctl == Some(true) {
            notes.push(
                "SetFanModeNotify (0xED / 50W..85W Dynamic Boost TGP) supporté par le BIOS."
                    .to_string(),
            );
        }
        if !wmi_get_available && !wmi_set_available {
            notes.push("Classes GB_WMIACPI absentes ou inaccessibles dans root\\WMI.".to_string());
        }
        if !keyboard_hid_supported {
            notes.push(
                "Aucune collection HID LampArray clavier RGB (VID 0x0414, UsagePage 0x0059) détectée."
                    .to_string(),
            );
        }

        HardwareCapabilities {
            is_admin: admin,
            model_name,
            system_sku,
            bios_version,
            wmi_get_available,
            wmi_set_available,
            wmi_classes_detected,
            fan_control_supported: wmi_set_available,
            fan_telemetry_supported: wmi_get_available,
            battery_telemetry_supported,
            battery_limit_support,
            keyboard_hid_supported,
            keyboard_devices,
            notes,
        }
    }

    /// Reads live CPU/GPU EC temperatures, Fan 1/2 RPM, AC status, battery %, and live charge/discharge Watts.
    pub fn read_telemetry(&self) -> Result<HardwareTelemetry, HwError> {
        wmi_bridge::read_live_telemetry()
    }

    /// Applies a native hardware fan mode preset via Gigabyte ACPI/WMI (`GB_WMIACPI_Set`).
    ///
    /// Automatically stops any active manual fan curve worker first so manual duty writes do not override the selected preset.
    pub fn apply_fan_mode(&self, mode: FanMode) -> Result<(), HwError> {
        if self.is_manual_fan_curve_active() {
            let _ = self.inner.stop_worker_internal(false);
        }
        wmi_bridge::apply_wmi_fan_mode(mode)
    }

    /// Failsafe helper returning fans to normal automatic EC management (`FanMode::Balanced`).
    pub fn reset_fans_to_auto(&self) -> Result<(), HwError> {
        if self.is_manual_fan_curve_active() {
            let _ = self.inner.stop_worker_internal(false);
        }
        wmi_bridge::apply_wmi_fan_mode(FanMode::Balanced)
    }

    // -----------------------------------------------------------------------
    // Manual Fan Curve Controller (MyGiga v2.0)
    // -----------------------------------------------------------------------

    /// Starts (or restarts) the live cancellable background manual fan curve controller.
    ///
    /// - Enforces mandatory `>= 85 °C => >= 80%` and `>= 90 °C => 100%` (`229` raw EC) thermal safety floor.
    /// - Writes `SetFixedFanSpeed` / `SetGPUFanDuty` ONLY when raw EC duty bytes change.
    /// - Automatically restores hardware automatic EC fan control on [`Self::stop_manual_fan_curve`] or `Drop`.
    pub fn start_manual_fan_curve(
        &self,
        cfg: ManualFanCurveConfig,
    ) -> Result<ManualCurveStatus, HwError> {
        self.inner.curve_shared.backend.check_privilege()?;

        let mut sanitized = cfg.sanitized();
        sanitized.enabled = true;

        // Stop any existing worker generation cleanly without pulsing auto mode in between
        let _ = self.inner.stop_worker_internal(false);

        let (cpu_t, gpu_t, rpm1, rpm2) = self
            .inner
            .curve_shared
            .backend
            .read_sensors()
            .unwrap_or((None, None, None, None));

        let mut evaluator = ManualCurveEvaluator::new(sanitized.clone());
        let first_tick = evaluator.evaluate(cpu_t, gpu_t);

        self.inner
            .curve_shared
            .backend
            .engage(first_tick.cpu_raw_duty, first_tick.gpu_raw_duty)?;

        self.inner
            .curve_shared
            .hw_engaged
            .store(true, Ordering::SeqCst);
        if self.inner.curve_shared.backend.is_real_hardware() {
            GLOBAL_REAL_EC_ENGAGED.store(true, Ordering::SeqCst);
        }

        let initial_status = ManualCurveStatus {
            active: true,
            linked: sanitized.linked,
            cpu_temp_c: cpu_t,
            gpu_temp_c: gpu_t,
            target_cpu_duty_pct: first_tick.cpu_duty_pct,
            target_gpu_duty_pct: first_tick.gpu_duty_pct,
            applied_cpu_raw_duty: first_tick.cpu_raw_duty,
            applied_gpu_raw_duty: first_tick.gpu_raw_duty,
            fan1_rpm: rpm1,
            fan2_rpm: rpm2,
            safety_override_active: first_tick.safety_override_active,
            last_error: None,
        };

        let my_gen = {
            let mut st = self
                .inner
                .curve_shared
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            st.generation = st.generation.wrapping_add(1);
            st.restore_auto_on_exit = true;
            st.config = sanitized.clone();
            st.config_updated = false;
            st.status = initial_status.clone();
            st.generation
        };

        let shared = Arc::clone(&self.inner.curve_shared);
        let init_cpu_raw = first_tick.cpu_raw_duty;
        let init_gpu_raw = first_tick.gpu_raw_duty;

        let handle = std::thread::Builder::new()
            .name("a16-hw-fancurve".to_string())
            .spawn(move || {
                let _failsafe_guard = WorkerStackFailsafeGuard {
                    shared: Arc::clone(&shared),
                };

                let mut last_cpu_raw = init_cpu_raw;
                let mut last_gpu_raw = init_gpu_raw;
                let mut poll_ms = evaluator.config().poll_interval_ms;

                loop {
                    let updated_cfg = {
                        let st = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                        if st.generation != my_gen {
                            break;
                        }
                        if st.config_updated {
                            // Wake immediately to apply updated curve without waiting for poll timeout
                            let mut st_mut = st;
                            st_mut.config_updated = false;
                            Some(st_mut.config.clone())
                        } else {
                            let (mut st_after, _) = shared
                                .cv
                                .wait_timeout(st, Duration::from_millis(poll_ms))
                                .unwrap_or_else(|e| e.into_inner());
                            if st_after.generation != my_gen {
                                break;
                            }
                            if st_after.config_updated {
                                st_after.config_updated = false;
                                Some(st_after.config.clone())
                            } else {
                                None
                            }
                        }
                    };

                    if let Some(new_cfg) = updated_cfg {
                        poll_ms = new_cfg.poll_interval_ms;
                        evaluator.set_config(new_cfg);
                    }

                    let (c_t, g_t, r1, r2) = match shared.backend.read_sensors() {
                        Ok(s) => s,
                        Err(e) => {
                            let mut st = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                            if st.generation == my_gen {
                                st.status.last_error = Some(e.message_fr());
                            }
                            continue;
                        }
                    };

                    let tick = evaluator.evaluate(c_t, g_t);
                    let cpu_write =
                        (tick.cpu_raw_duty != last_cpu_raw).then_some(tick.cpu_raw_duty);
                    let gpu_write =
                        (tick.gpu_raw_duty != last_gpu_raw).then_some(tick.gpu_raw_duty);

                    let write_err = if cpu_write.is_some() || gpu_write.is_some() {
                        match shared.backend.write_duties(cpu_write, gpu_write) {
                            Ok(()) => {
                                last_cpu_raw = tick.cpu_raw_duty;
                                last_gpu_raw = tick.gpu_raw_duty;
                                None
                            }
                            Err(e) => Some(e.message_fr()),
                        }
                    } else {
                        None
                    };

                    let mut st = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                    if st.generation != my_gen {
                        break;
                    }
                    st.status.active = true;
                    st.status.linked = evaluator.config().linked;
                    st.status.cpu_temp_c = c_t;
                    st.status.gpu_temp_c = g_t;
                    st.status.target_cpu_duty_pct = tick.cpu_duty_pct;
                    st.status.target_gpu_duty_pct = tick.gpu_duty_pct;
                    st.status.applied_cpu_raw_duty = last_cpu_raw;
                    st.status.applied_gpu_raw_duty = last_gpu_raw;
                    st.status.fan1_rpm = r1;
                    st.status.fan2_rpm = r2;
                    st.status.safety_override_active = tick.safety_override_active;
                    st.status.last_error = write_err;
                }
            })
            .map_err(|e| {
                let _ = self.inner.curve_shared.run_failsafe_if_engaged();
                HwError::WmiUnavailable(format!(
                    "Impossible de démarrer le thread courbe manuelle : {e}"
                ))
            })?;

        *self
            .inner
            .curve_worker
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(handle);

        Ok(initial_status)
    }

    /// Updates the active manual fan curve configuration on the fly (waking the worker immediately).
    ///
    /// - If `!cfg.enabled`, stops the manual curve and restores hardware EC automatic fan control.
    /// - If `cfg.enabled` and the worker is not running yet, starts it via [`Self::start_manual_fan_curve`].
    pub fn update_manual_fan_curve(
        &self,
        cfg: ManualFanCurveConfig,
    ) -> Result<ManualCurveStatus, HwError> {
        if !cfg.enabled {
            self.stop_manual_fan_curve()?;
            return Ok(self.manual_curve_status());
        }

        if !self.is_manual_fan_curve_active() {
            return self.start_manual_fan_curve(cfg);
        }

        let sanitized = cfg.sanitized();
        let status_snapshot = {
            let mut st = self
                .inner
                .curve_shared
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            st.config = sanitized;
            st.config_updated = true;
            st.status.linked = st.config.linked;
            st.status.clone()
        };
        self.inner.curve_shared.cv.notify_all();
        Ok(status_snapshot)
    }

    /// Stops the background manual fan curve worker (0% idle CPU) and ALWAYS executes the
    /// Hardware EC Failsafe (`SetFixedFanStatus(0)`, `SetStepFanStatus(0)`, `SetAutoFanStatus(1)`).
    pub fn stop_manual_fan_curve(&self) -> Result<(), HwError> {
        self.inner.stop_worker_internal(true)
    }

    /// Returns `true` when the background manual fan curve controller is actively governing fan duties.
    pub fn is_manual_fan_curve_active(&self) -> bool {
        self.inner
            .curve_shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status
            .active
    }

    /// Returns the latest live snapshot of the manual fan curve controller.
    pub fn manual_curve_status(&self) -> ManualCurveStatus {
        self.inner
            .curve_shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status
            .clone()
    }

    // -----------------------------------------------------------------------
    // Battery & Keyboard RGB
    // -----------------------------------------------------------------------

    /// Returns `true` if runtime battery charge thresholds (`60% / 80% / 100%`) are supported via WMI/EC.
    pub fn is_battery_limit_supported(&self) -> bool {
        self.battery_limit_support().supported
    }

    /// Returns detailed support/BIOS-lock status for battery charge thresholds.
    pub fn battery_limit_support(&self) -> BatteryLimitSupport {
        let (_, _, _, support, _) = wmi_bridge::discover_wmi_classes();
        support
    }

    /// Reads the active battery charge limit from firmware if readable.
    pub fn get_battery_charge_limit(&self) -> Result<Option<BatteryChargeLimit>, HwError> {
        wmi_bridge::get_wmi_battery_limit()
    }

    /// Applies a battery charge threshold (`Desktop60`, `Balanced80`, `Full100`).
    pub fn set_battery_charge_limit(&self, limit: BatteryChargeLimit) -> Result<(), HwError> {
        wmi_bridge::set_wmi_battery_limit(limit)
    }

    /// Strictly read-only query of the keyboard's Microsoft HID `LampArrayAttributesReport` (`ReportID 0x01`).
    pub fn read_keyboard_lamparray_attributes(
        &self,
    ) -> Result<Option<LampArrayAttributes>, HwError> {
        wmi_bridge::read_hid_lamparray_attributes()
    }

    /// Applies RGB color, brightness (`0..=100`), and effect to the Gigabyte keyboard controller.
    pub fn apply_keyboard_backlight(
        &self,
        config: &KeyboardBacklightConfig,
    ) -> Result<(), HwError> {
        wmi_bridge::apply_hid_keyboard_backlight(config)
    }

    /// Re-applies keyboard backlight on dark-boot or resume from sleep if `config.restore_on_wake` is enabled.
    pub fn restore_keyboard_backlight(
        &self,
        config: &KeyboardBacklightConfig,
    ) -> Result<(), HwError> {
        if !config.restore_on_wake {
            return Ok(());
        }
        wmi_bridge::apply_hid_keyboard_backlight(config)
    }

    /// Boot / wake persistence hook: re-applies saved manual fan curve (or preset fan mode),
    /// keyboard backlight, and battery limit, collecting non-fatal errors cleanly.
    pub fn reapply_state(&self, state: &PersistedHardwareState) -> ReapplyReport {
        let mut report = ReapplyReport::default();

        if let Some(ref curve_cfg) = state.manual_fan_curve {
            if curve_cfg.enabled {
                match self.start_manual_fan_curve(curve_cfg.clone()) {
                    Ok(_) => report.manual_curve_applied = true,
                    Err(e) => report.errors.push(e.message_fr()),
                }
            }
        }

        if !report.manual_curve_applied {
            if let Some(mode) = state.fan_mode {
                match self.apply_fan_mode(mode) {
                    Ok(()) => report.fan_applied = true,
                    Err(e) => report.errors.push(e.message_fr()),
                }
            }
        }

        if let Some(ref kb) = state.keyboard {
            if kb.restore_on_wake {
                match self.apply_keyboard_backlight(kb) {
                    Ok(()) => report.keyboard_applied = true,
                    Err(e) => report.errors.push(e.message_fr()),
                }
            }
        }

        if let Some(limit) = state.battery_limit {
            if self.is_battery_limit_supported() {
                match self.set_battery_charge_limit(limit) {
                    Ok(()) => report.battery_limit_applied = true,
                    Err(e) => report.errors.push(e.message_fr()),
                }
            }
        }

        report
    }
}

/// Convenience free function: runs a read-only capability scan on this machine.
pub fn probe_capabilities() -> HardwareCapabilities {
    HardwareController::new().probe_capabilities()
}

/// Convenience free function: reads a live sensor snapshot on this machine.
pub fn read_telemetry() -> Result<HardwareTelemetry, HwError> {
    HardwareController::new().read_telemetry()
}
