//! Native COM/Win32 WMI (`GB_WMIACPI_Get` / `GB_WMIACPI_Set`) and 51-byte USB-HID `LampArray`
//! hardware transport facade for Gigabyte Gaming A16 (`GA6CVH`).

#[cfg(windows)]
mod acpi;
mod lamparray;
#[cfg(windows)]
mod session;

pub use lamparray::{
    apply_hid_keyboard_backlight, enumerate_keyboard_hid_devices, read_hid_lamparray_attributes,
    shutdown_hid_keyboard_animator,
};

#[cfg(windows)]
pub use acpi::{
    apply_wmi_fan_mode, discover_wmi_classes, engage_wmi_manual_fan_mode, get_wmi_battery_limit,
    probe_system_identity, read_ec_temps_and_rpms, read_live_telemetry,
    restore_wmi_auto_fan_failsafe, set_wmi_battery_limit, sync_wmi_kb_keep_awake,
    write_wmi_manual_fan_duties,
};

#[cfg(not(windows))]
use crate::hw::{
    BatteryChargeLimit, BatteryLimitSupport, EcSensorSample, FanMode, HardwareTelemetry, HwError,
};

#[cfg(not(windows))]
pub(super) fn sync_wmi_kb_keep_awake(_keep_awake: bool) {}

#[cfg(not(windows))]
pub fn read_ec_temps_and_rpms() -> Result<EcSensorSample, HwError> {
    Err(HwError::WmiUnavailable("Windows requis".to_string()))
}

#[cfg(not(windows))]
pub fn engage_wmi_manual_fan_mode(_cpu: u8, _gpu: u8) -> Result<(), HwError> {
    Err(HwError::WmiUnavailable("Windows requis".to_string()))
}

#[cfg(not(windows))]
pub fn write_wmi_manual_fan_duties(_cpu: Option<u8>, _gpu: Option<u8>) -> Result<(), HwError> {
    Err(HwError::WmiUnavailable("Windows requis".to_string()))
}

#[cfg(not(windows))]
pub fn restore_wmi_auto_fan_failsafe() -> Result<(), HwError> {
    Err(HwError::WmiUnavailable("Windows requis".to_string()))
}

#[cfg(not(windows))]
pub fn read_live_telemetry() -> Result<HardwareTelemetry, HwError> {
    Err(HwError::WmiUnavailable("Windows requis".to_string()))
}

#[cfg(not(windows))]
pub fn apply_wmi_fan_mode(_mode: FanMode) -> Result<(), HwError> {
    Err(HwError::WmiUnavailable("Windows requis".to_string()))
}

#[cfg(not(windows))]
pub fn get_wmi_battery_limit() -> Result<Option<BatteryChargeLimit>, HwError> {
    Err(HwError::WmiUnavailable("Windows requis".to_string()))
}

#[cfg(not(windows))]
pub fn set_wmi_battery_limit(_limit: BatteryChargeLimit) -> Result<(), HwError> {
    Err(HwError::WmiUnavailable("Windows requis".to_string()))
}

#[cfg(not(windows))]
pub fn probe_system_identity() -> (String, String, String) {
    (
        "GIGABYTE GAMING A16".to_string(),
        String::new(),
        String::new(),
    )
}

#[cfg(not(windows))]
pub fn discover_wmi_classes() -> (bool, bool, Vec<String>, BatteryLimitSupport, Option<bool>) {
    (
        false,
        false,
        Vec::new(),
        BatteryLimitSupport::default(),
        None,
    )
}
