//! Typed Gigabyte Gaming A16 (`GA6CVH`) `GB_WMIACPI_Get` / `GB_WMIACPI_Set` (`ACPI\PNP0C14\DCK_0`)
//! operations: live EC telemetry, fan mode & manual duty registers (`0..=229`), EC auto-fan
//! failsafe restore, battery charge thresholds, and EC keyboard auto-sleep toggle.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use super::session::{get_bool_prop, get_i64_prop, get_string_prop, WmiSession};
use crate::hw::battery::{BatteryChargeLimit, BatteryLimitSupport};
use crate::hw::curve::{EC_FAILSAFE_AUTO_SEQUENCE, EC_MANUAL_ENGAGE_SEQUENCE};
use crate::hw::error::HwError;
use crate::hw::fan::{fan_mode_wmi_sequence, FanMode};
use crate::hw::privilege::is_admin;
use crate::hw::telemetry::{
    compute_battery_rate_watts, normalize_ec_rpm, normalize_ec_temp_c, HardwareTelemetry,
};
use crate::hw::EcSensorSample;

/// Reads basic AC/Battery status via fast Win32 `GetSystemPowerStatus` (always works non-admin).
fn read_win32_power_status(telemetry: &mut HardwareTelemetry) {
    unsafe {
        let mut sps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut sps).is_ok() {
            if sps.ACLineStatus != 255 {
                telemetry.ac_online = Some(sps.ACLineStatus == 1);
            }
            if sps.BatteryLifePercent <= 100 {
                telemetry.battery_percent = Some(sps.BatteryLifePercent);
            }
        }
    }
}

/// Reads live `HardwareTelemetry` combining Win32 power, `root\WMI` `BatteryStatus`, and `GB_WMIACPI_Get`.
pub fn read_live_telemetry() -> Result<HardwareTelemetry, HwError> {
    let mut t = HardwareTelemetry::default();
    read_win32_power_status(&mut t);

    if let Ok(wmi) = WmiSession::connect(r"root\WMI") {
        if let Ok(bat_rows) = wmi.query("SELECT * FROM BatteryStatus WHERE Active = TRUE") {
            if let Some(b) = bat_rows.first() {
                let power_online = get_bool_prop(b, "PowerOnline");
                let charging = get_bool_prop(b, "Charging").unwrap_or(false);
                let discharging = get_bool_prop(b, "Discharging").unwrap_or(false);
                let charge_rate = get_i64_prop(b, "ChargeRate");
                let discharge_rate = get_i64_prop(b, "DischargeRate");
                let rem_cap =
                    get_i64_prop(b, "RemainingCapacity").and_then(|v| u32::try_from(v).ok());
                let voltage = get_i64_prop(b, "Voltage").and_then(|v| u32::try_from(v).ok());

                if power_online.is_some() {
                    t.ac_online = power_online;
                }
                t.battery_charging = Some(charging);
                t.battery_discharging = Some(discharging);
                t.remaining_capacity_mwh = rem_cap;
                t.battery_voltage_mv = voltage;
                t.battery_rate_watts =
                    compute_battery_rate_watts(charging, discharging, charge_rate, discharge_rate);
            }
        }

        if let Ok(full_rows) = wmi.query("SELECT * FROM BatteryFullChargedCapacity") {
            if let Some(f) = full_rows.first() {
                if let Some(full) =
                    get_i64_prop(f, "FullChargedCapacity").and_then(|v| u32::try_from(v).ok())
                {
                    if full > 0 {
                        t.full_charge_capacity_mwh = Some(full);
                        if let Some(rem) = t.remaining_capacity_mwh {
                            let pct = ((rem as u64 * 100 + (full as u64 / 2)) / full as u64)
                                .clamp(0, 100) as u8;
                            if t.battery_percent.is_none() {
                                t.battery_percent = Some(pct);
                            }
                        }
                    }
                }
            }
        }

        if let Ok(inst_path) = wmi.first_instance_path("GB_WMIACPI_Get") {
            if let Ok(raw_cpu) = wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getCpuTemp")
            {
                t.cpu_temp_c = normalize_ec_temp_c(raw_cpu);
            }
            if let Ok(raw_gpu) = wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getGpuTemp1")
            {
                t.gpu_temp_c = normalize_ec_temp_c(raw_gpu);
            }
            if let Ok(raw_rpm1) = wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getRpm1") {
                t.fan1_rpm = normalize_ec_rpm(raw_rpm1);
            }
            if let Ok(raw_rpm2) = wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getRpm2") {
                t.fan2_rpm = normalize_ec_rpm(raw_rpm2);
            }
        }

        if t.cpu_temp_c.is_none() {
            if let Ok(tz_rows) = wmi.query("SELECT * FROM MSAcpi_ThermalZoneTemperature") {
                if let Some(tz) = tz_rows.first() {
                    if let Some(tenth_k) = get_i64_prop(tz, "CurrentTemperature") {
                        let c = (tenth_k as f32 / 10.0) - 273.15;
                        if (1.0..=125.0).contains(&c) {
                            t.cpu_temp_c = Some(c);
                        }
                    }
                }
            }
        }
    }

    if t.battery_percent.is_none() {
        if let Ok(cimv2) = WmiSession::connect(r"root\CIMV2") {
            if let Ok(rows) = cimv2.query("SELECT EstimatedChargeRemaining FROM Win32_Battery") {
                if let Some(b) = rows.first() {
                    if let Some(pct) = get_i64_prop(b, "EstimatedChargeRemaining") {
                        if (0..=100).contains(&pct) {
                            t.battery_percent = Some(pct as u8);
                        }
                    }
                }
            }
        }
    }

    Ok(t)
}

/// Applies a Gigabyte A16 fan & platform TGP preset via `GB_WMIACPI_Set` (`ACPI\PNP0C14\DCK_0`).
pub fn apply_wmi_fan_mode(mode: FanMode) -> Result<(), HwError> {
    if !is_admin() {
        return Err(HwError::admin_required(
            "application du profil ventilateur & TGP ACPI/WMI",
        ));
    }

    let wmi = WmiSession::connect(r"root\WMI")?;
    let methods: BTreeSet<String> = wmi
        .list_class_methods("GB_WMIACPI_Set")
        .into_iter()
        .collect();

    if methods.is_empty() {
        return Err(HwError::unsupported(
            "GB_WMIACPI_Set",
            "Classe WMI Gigabyte GB_WMIACPI_Set absente dans root\\WMI",
        ));
    }

    let inst_path = wmi.first_instance_path("GB_WMIACPI_Set")?;
    let cls = wmi.get_class_object("GB_WMIACPI_Set")?;

    let sequence = fan_mode_wmi_sequence(mode);
    let mut applied_any = false;
    for &(method_name, data_byte) in sequence {
        if methods.contains(method_name) {
            wmi.exec_setter_u8_on("GB_WMIACPI_Set", &inst_path, &cls, method_name, data_byte)?;
            applied_any = true;
        }
    }

    if !applied_any {
        return Err(HwError::unsupported(
            "GB_WMIACPI_Set",
            "Aucune méthode de contrôle ventilateur attendue trouvée sur GB_WMIACPI_Set",
        ));
    }

    Ok(())
}

/// Lightweight EC-only poll reading `(cpu_temp_c, gpu_temp_c, fan1_rpm, fan2_rpm)` for the manual curve loop.
pub fn read_ec_temps_and_rpms() -> Result<EcSensorSample, HwError> {
    let wmi = WmiSession::connect(r"root\WMI")?;
    let inst_path = wmi.first_instance_path("GB_WMIACPI_Get")?;
    let cpu = wmi
        .exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getCpuTemp")
        .ok()
        .and_then(normalize_ec_temp_c);
    let gpu = wmi
        .exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getGpuTemp1")
        .ok()
        .and_then(normalize_ec_temp_c);
    let rpm1 = wmi
        .exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getRpm1")
        .ok()
        .and_then(normalize_ec_rpm);
    let rpm2 = wmi
        .exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getRpm2")
        .ok()
        .and_then(normalize_ec_rpm);
    Ok((cpu, gpu, rpm1, rpm2))
}

/// Engages manual fixed/step fan mode on `GB_WMIACPI_Set` and latches initial CPU & GPU raw duties (`0..=229`).
pub fn engage_wmi_manual_fan_mode(initial_cpu_raw: u8, initial_gpu_raw: u8) -> Result<(), HwError> {
    if !is_admin() {
        return Err(HwError::admin_required(
            "activation de la courbe de ventilation manuelle ACPI/WMI",
        ));
    }

    let wmi = WmiSession::connect(r"root\WMI")?;
    let methods: BTreeSet<String> = wmi
        .list_class_methods("GB_WMIACPI_Set")
        .into_iter()
        .collect();

    if !methods.contains("SetFixedFanSpeed") && !methods.contains("SetFixedFanStatus") {
        return Err(HwError::unsupported(
            "ManualFanCurve",
            "Méthodes WMI SetFixedFanStatus / SetFixedFanSpeed absentes sur GB_WMIACPI_Set",
        ));
    }

    let inst_path = wmi.first_instance_path("GB_WMIACPI_Set")?;
    let cls = wmi.get_class_object("GB_WMIACPI_Set")?;

    for &(m, v) in EC_MANUAL_ENGAGE_SEQUENCE {
        if methods.contains(m) {
            wmi.exec_setter_u8_on("GB_WMIACPI_Set", &inst_path, &cls, m, v)?;
        }
    }
    if methods.contains("SetFixedFanSpeed") {
        wmi.exec_setter_u8_on(
            "GB_WMIACPI_Set",
            &inst_path,
            &cls,
            "SetFixedFanSpeed",
            initial_cpu_raw,
        )?;
    }
    if methods.contains("SetGPUFanDuty") {
        wmi.exec_setter_u8_on(
            "GB_WMIACPI_Set",
            &inst_path,
            &cls,
            "SetGPUFanDuty",
            initial_gpu_raw,
        )?;
    }

    Ok(())
}

/// Writes updated raw EC duty bytes (`0..=229`) ONLY for fans whose duty actually changed.
pub fn write_wmi_manual_fan_duties(
    cpu_raw: Option<u8>,
    gpu_raw: Option<u8>,
) -> Result<(), HwError> {
    if cpu_raw.is_none() && gpu_raw.is_none() {
        return Ok(());
    }
    if !is_admin() {
        return Err(HwError::admin_required(
            "mise à jour vitesse ventilateur manuelle WMI/EC",
        ));
    }

    let wmi = WmiSession::connect(r"root\WMI")?;
    let inst_path = wmi.first_instance_path("GB_WMIACPI_Set")?;
    let cls = wmi.get_class_object("GB_WMIACPI_Set")?;

    if let Some(c) = cpu_raw {
        wmi.exec_setter_u8_on("GB_WMIACPI_Set", &inst_path, &cls, "SetFixedFanSpeed", c)?;
    }
    if let Some(g) = gpu_raw {
        let _ = wmi.exec_setter_u8_on("GB_WMIACPI_Set", &inst_path, &cls, "SetGPUFanDuty", g);
    }
    Ok(())
}

/// Hardware EC Failsafe: ALWAYS restores automatic EC fan control (`SetFixedFanStatus(0)`,
/// `SetStepFanStatus(0)`, `SetAutoFanStatus(1)`) on stop or `Drop` so fans can NEVER stay stuck.
pub fn restore_wmi_auto_fan_failsafe() -> Result<(), HwError> {
    if !is_admin() {
        return Err(HwError::admin_required(
            "restauration automatique EC des ventilateurs",
        ));
    }

    let wmi = WmiSession::connect(r"root\WMI")?;
    let methods: BTreeSet<String> = wmi
        .list_class_methods("GB_WMIACPI_Set")
        .into_iter()
        .collect();
    let inst_path = wmi.first_instance_path("GB_WMIACPI_Set")?;
    let cls = wmi.get_class_object("GB_WMIACPI_Set")?;

    for &(method_name, val) in EC_FAILSAFE_AUTO_SEQUENCE {
        if methods.contains(method_name) {
            wmi.exec_setter_u8_on("GB_WMIACPI_Set", &inst_path, &cls, method_name, val)?;
        }
    }
    Ok(())
}

fn probe_battery_limit_support_wmi(wmi: &WmiSession) -> BatteryLimitSupport {
    let set_methods: BTreeSet<String> = wmi
        .list_class_methods("GB_WMIACPI_Set")
        .into_iter()
        .collect();

    let has_set_pair =
        set_methods.contains("SetChargePolicy") && set_methods.contains("SetChargeStop");

    let mut live_limit_note = None;
    if let Ok(inst_path) = wmi.first_instance_path("GB_WMIACPI_Get") {
        if let (Ok(policy), Ok(stop)) = (
            wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "GetChargePolicy"),
            wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "GetChargeStop"),
        ) {
            if (50..=100).contains(&stop) {
                let effective = if policy == 0 { 100 } else { stop };
                live_limit_note = Some(format!(
                    "Supporté via Gigabyte WMI (limite EC active : {effective}%)"
                ));
            }
        }
    }

    if has_set_pair || live_limit_note.is_some() {
        let status_fr = live_limit_note.unwrap_or_else(|| {
            if is_admin() {
                "Supporté via Gigabyte WMI (SetChargePolicy + SetChargeStop)".to_string()
            } else {
                "Supporté via Gigabyte WMI (mode Admin requis pour modifier)".to_string()
            }
        });
        BatteryLimitSupport {
            supported: true,
            bios_locked: false,
            backend: Some("GB_WMIACPI_Set::SetChargePolicy(4/0) + SetChargeStop".to_string()),
            status_fr,
        }
    } else {
        BatteryLimitSupport {
            supported: false,
            bios_locked: true,
            backend: None,
            status_fr: "Verrouillé dans le BIOS/UEFI sur ce firmware (SetChargeStop absent)"
                .to_string(),
        }
    }
}

pub fn get_wmi_battery_limit() -> Result<Option<BatteryChargeLimit>, HwError> {
    let wmi = WmiSession::connect(r"root\WMI")?;
    let inst_path = wmi.first_instance_path("GB_WMIACPI_Get")?;
    let policy = wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "GetChargePolicy")?;
    let stop = wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "GetChargeStop")?;
    Ok(BatteryChargeLimit::from_wmi_policy_and_stop(policy, stop))
}

pub fn set_wmi_battery_limit(limit: BatteryChargeLimit) -> Result<(), HwError> {
    if !is_admin() {
        return Err(HwError::admin_required(
            "modification de la limite de charge batterie WMI/EC",
        ));
    }

    let wmi = WmiSession::connect(r"root\WMI")?;
    let support = probe_battery_limit_support_wmi(&wmi);
    if !support.supported {
        return Err(HwError::unsupported(
            "BatteryChargeLimit",
            support.status_fr,
        ));
    }

    let inst_path = wmi.first_instance_path("GB_WMIACPI_Set")?;
    let cls = wmi.get_class_object("GB_WMIACPI_Set")?;
    for (method_name, data_byte) in limit.wmi_sequence() {
        wmi.exec_setter_u8_on("GB_WMIACPI_Set", &inst_path, &cls, method_name, data_byte)?;
    }
    Ok(())
}

pub fn probe_system_identity() -> (String, String, String) {
    let mut model = String::from("GIGABYTE GAMING A16");
    let mut sku = String::new();
    let mut bios = String::new();

    if let Ok(cim) = WmiSession::connect(r"root\CIMV2") {
        if let Ok(rows) = cim.query("SELECT Model, SystemSKUNumber FROM Win32_ComputerSystem") {
            if let Some(r) = rows.first() {
                if let Some(m) = get_string_prop(r, "Model") {
                    let trimmed = m.trim();
                    if !trimmed.is_empty() {
                        model = trimmed.to_string();
                    }
                }
                if let Some(s) = get_string_prop(r, "SystemSKUNumber") {
                    sku = s.trim().to_string();
                }
            }
        }
        if let Ok(rows) = cim.query("SELECT SMBIOSBIOSVersion FROM Win32_BIOS") {
            if let Some(r) = rows.first() {
                if let Some(b) = get_string_prop(r, "SMBIOSBIOSVersion") {
                    bios = b.trim().to_string();
                }
            }
        }
    }

    (model, sku, bios)
}

pub fn discover_wmi_classes() -> (bool, bool, Vec<String>, BatteryLimitSupport, Option<bool>) {
    let mut get_ok = false;
    let mut set_ok = false;
    let mut classes = Vec::new();
    let mut bat_support = BatteryLimitSupport::default();
    let mut ai_power_ctl = None;

    if let Ok(wmi) = WmiSession::connect(r"root\WMI") {
        for candidate in [
            "GB_WMIACPI_Get",
            "GB_WMIACPI_Set",
            "GB_WMIACPI_Data",
            "RW_GMWMI",
            "BatteryStatus",
            "BatteryFullChargedCapacity",
        ] {
            let exists = wmi
                .query(&format!("SELECT * FROM {candidate}"))
                .map(|r| !r.is_empty())
                .unwrap_or(false)
                || !wmi.list_class_methods(candidate).is_empty();

            if exists {
                classes.push(candidate.to_string());
                if candidate == "GB_WMIACPI_Get" {
                    get_ok = true;
                } else if candidate == "GB_WMIACPI_Set" {
                    set_ok = true;
                }
            }
        }

        if get_ok {
            if let Ok(val) = wmi.exec_getter_i64("GB_WMIACPI_Get", "getAiPowerCtlCapability") {
                ai_power_ctl = Some(val != 0);
            }
        }

        bat_support = probe_battery_limit_support_wmi(&wmi);
    }

    (get_ok, set_ok, classes, bat_support, ai_power_ctl)
}

static ORIG_PS2_KB_AUTO_MODE: OnceLock<Option<u8>> = OnceLock::new();

/// Best-effort EC keyboard backlight auto-sleep configuration (`GB_WMIACPI_Set::SetPs2KbAutoMode`,
/// `WmiMethodId = 217`: `0` = disable EC idle sleep, `1` = enable EC idle sleep).
pub fn sync_wmi_kb_keep_awake(keep_awake: bool) {
    if !is_admin() {
        return;
    }
    let Ok(wmi) = WmiSession::connect(r"root\WMI") else {
        return;
    };
    let orig = *ORIG_PS2_KB_AUTO_MODE.get_or_init(|| {
        wmi.exec_getter_i64("GB_WMIACPI_Get", "getPs2KbAutoMode")
            .ok()
            .and_then(|v| u8::try_from(v).ok())
    });

    let target_byte = if keep_awake {
        0u8
    } else {
        match orig {
            Some(b) => b,
            None => return,
        }
    };

    let methods = wmi.list_class_methods("GB_WMIACPI_Set");
    if !methods.iter().any(|m| m == "SetPs2KbAutoMode") {
        return;
    }
    if let (Ok(inst_path), Ok(cls)) = (
        wmi.first_instance_path("GB_WMIACPI_Set"),
        wmi.get_class_object("GB_WMIACPI_Set"),
    ) {
        let _ = wmi.exec_setter_u8_on(
            "GB_WMIACPI_Set",
            &inst_path,
            &cls,
            "SetPs2KbAutoMode",
            target_byte,
        );
    }
}
