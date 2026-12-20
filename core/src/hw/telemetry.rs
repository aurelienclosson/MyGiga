//! Live hardware sensor snapshot and EC temperature/RPM/battery normalization helpers.

use serde::{Deserialize, Serialize};

/// Live hardware sensor snapshot for the Gigabyte Gaming A16.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HardwareTelemetry {
    /// CPU package/EC temperature in °C (`GB_WMIACPI_Get::getCpuTemp`).
    pub cpu_temp_c: Option<f32>,
    /// GPU EC temperature in °C (`GB_WMIACPI_Get::getGpuTemp1`; `None` when dGPU is in D3cold sleep returning `0`).
    pub gpu_temp_c: Option<f32>,
    /// Fan 1 (CPU fan) rotational speed in RPM (`0` when idle/stopped).
    pub fan1_rpm: Option<u32>,
    /// Fan 2 (GPU fan) rotational speed in RPM (`0` when idle/stopped).
    pub fan2_rpm: Option<u32>,
    /// `true` when external AC adapter is plugged in.
    pub ac_online: Option<bool>,
    /// Battery charge percentage (`0..=100`).
    pub battery_percent: Option<u8>,
    /// Signed live battery power flow in Watts:
    /// - negative (`-29.5`) when discharging on battery
    /// - positive (`+42.0`) when charging
    /// - `0.0` when idle / full on AC
    pub battery_rate_watts: Option<f32>,
    pub battery_charging: Option<bool>,
    pub battery_discharging: Option<bool>,
    pub remaining_capacity_mwh: Option<u32>,
    pub full_charge_capacity_mwh: Option<u32>,
    pub battery_voltage_mv: Option<u32>,
}

impl HardwareTelemetry {
    /// Formats a concise French power pill label for the header (e.g., `"Secteur (AC)"`, `"-29.5 W"`, `"+38.2 W"`).
    pub fn power_pill_fr(&self) -> String {
        match (self.ac_online, self.battery_rate_watts) {
            (Some(false), Some(w)) if w.abs() > 0.05 => {
                format!("-{:.1} W", w.abs())
            }
            (Some(true), Some(w)) if w > 0.5 => {
                format!("AC (+{:.1} W)", w)
            }
            (Some(true), _) => "Secteur (AC)".to_string(),
            (Some(false), _) => "Batterie".to_string(),
            (None, Some(w)) => format!("{:+.1} W", w),
            (None, None) => "N/A".to_string(),
        }
    }
}

/// Normalizes a raw EC temperature value from `GB_WMIACPI_Get::getCpuTemp` / `getGpuTemp1`.
///
/// Note: On `GA6CVH`, `getGpuTemp1` returns `0` when the RTX dGPU is in D3cold sleep,
/// so `0` is mapped to `None` rather than a bogus `0.0 °C` reading.
pub fn normalize_ec_temp_c(raw: i64) -> Option<f32> {
    if (1..=130).contains(&raw) {
        Some(raw as f32)
    } else {
        None
    }
}

/// Normalizes a raw `u16` RPM value from `GB_WMIACPI_Get::getRpm1` / `getRpm2`,
/// applying the Gigabyte Aero/Aorus vs 2025/2026 A16 ITE EC endianness guard:
/// `if raw > 8500 && raw.swap_bytes() <= 7500 { raw.swap_bytes() } else { raw }`.
pub fn normalize_ec_rpm(raw: i64) -> Option<u32> {
    if raw < 0 || raw > i64::from(u16::MAX) {
        return None;
    }
    let u = raw as u16;
    if u == 0 {
        return Some(0);
    }
    if u > 8_500 {
        let swapped = u.swap_bytes();
        if swapped <= 7_500 {
            Some(u32::from(swapped))
        } else {
            None
        }
    } else {
        Some(u32::from(u))
    }
}

/// Computes signed battery power rate in Watts from raw WMI `BatteryStatus` fields (`mW`).
/// WMI `ChargeRate` and `DischargeRate` are reported in milliwatts (`mW`), occasionally
/// as `0x80000000` (`i32::MIN`) when unknown by the ACPI battery driver.
pub fn compute_battery_rate_watts(
    charging: bool,
    discharging: bool,
    charge_rate_mw: Option<i64>,
    discharge_rate_mw: Option<i64>,
) -> Option<f32> {
    const MAX_VALID_RATE_MW: i64 = 300_000;

    let sanitize = |val: Option<i64>| -> Option<f32> {
        let v = val?;
        if v <= 0 || v >= MAX_VALID_RATE_MW {
            if v == 0 {
                Some(0.0)
            } else {
                None
            }
        } else {
            Some((v as f32) / 1000.0)
        }
    };

    if discharging {
        if let Some(w) = sanitize(discharge_rate_mw) {
            if w > 0.0 {
                return Some(-w);
            }
        }
        if let Some(w) = sanitize(charge_rate_mw) {
            if w > 0.0 {
                return Some(-w);
            }
        }
        return Some(0.0);
    }

    if charging {
        if let Some(w) = sanitize(charge_rate_mw) {
            if w > 0.0 {
                return Some(w);
            }
        }
        return Some(0.0);
    }

    if charge_rate_mw.is_some() || discharge_rate_mw.is_some() {
        Some(0.0)
    } else {
        None
    }
}
