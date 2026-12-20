//! Native Gigabyte Gaming A16 hardware domain (`mygigacore::hw`).
//!
//! Provides zero-subprocess, thread-safe (`Send + Sync + Clone`) access to:
//! - Gigabyte ACPI/WMI fan & platform TGP profiles ([`FanMode`]) and [`SmartAutoProfile`] hysteresis
//! - **Manual Fan Curve Engine** ([`curve`]): 4..=8 point CPU Fan 1 & GPU Fan 2 curves, mandatory
//!   `>= 85 °C` (`>= 80%`) / `>= 90 °C` (`100%`) thermal safety floor, and multi-layer EC Auto Failsafe
//! - Live EC & ACPI battery telemetry ([`HardwareTelemetry`])
//! - Battery health charge limit control & firmware capability detection ([`BatteryChargeLimit`])
//! - 51-byte USB-HID Microsoft `LampArray` RGB keyboard backlight control & idle keep-alive
//! - Win32 UAC elevation checks ([`is_admin`]) with graceful non-admin read-only fallback

pub mod battery;
pub mod controller;
pub mod curve;
pub mod error;
pub mod fan;
pub mod keyboard;
pub mod privilege;
pub mod telemetry;
mod wmi;

pub use battery::{BatteryChargeLimit, BatteryLimitSupport};
pub use controller::{HardwareController, ManualCurveBackend};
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

use serde::{Deserialize, Serialize};

/// Lightweight `(cpu_temp_c, gpu_temp_c, fan1_rpm, fan2_rpm)` EC sensor sample tuple.
pub type EcSensorSample = (Option<f32>, Option<f32>, Option<u32>, Option<u32>);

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

/// Convenience free function: runs a read-only capability scan on this machine.
pub fn probe_capabilities() -> HardwareCapabilities {
    HardwareController::new().probe_capabilities()
}

/// Convenience free function: reads a live sensor snapshot on this machine.
pub fn read_telemetry() -> Result<HardwareTelemetry, HwError> {
    HardwareController::new().read_telemetry()
}
