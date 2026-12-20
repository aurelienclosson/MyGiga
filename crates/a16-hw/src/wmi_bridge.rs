//! Native COM/Win32 WMI & 51-byte LampArray HID hardware bridge for Gigabyte Gaming A16 (`GA6CVH`).
//!
//! Uses direct COM (`IWbemLocator` / `IWbemServices`), Win32 (`GetSystemPowerStatus`, `Registry`),
//! and `hidapi` with ZERO external subprocesses.

use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, Once, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::battery::{BatteryChargeLimit, BatteryLimitSupport};
use crate::curve::{EC_FAILSAFE_AUTO_SEQUENCE, EC_MANUAL_ENGAGE_SEQUENCE};
use crate::error::HwError;
use crate::fan::{fan_mode_wmi_sequence, FanMode};
use crate::keyboard::{
    build_gigabyte_hid_color_packet, build_gigabyte_hid_feature_packet,
    build_lamparray_control_report, build_lamparray_multi_update_report,
    build_lamparray_range_update_report, compute_animation_frame, parse_lamparray_attributes,
    KeyboardBacklightConfig, KeyboardDeviceInfo, GIGABYTE_A16_PID_CTH, GIGABYTE_A16_PID_CVH,
    GIGABYTE_KEYBOARD_VID, HID_USAGE_LAMPARRAY, HID_USAGE_PAGE_LAMPARRAY, ITE_KEYBOARD_VID,
    LAMPARRAY_REPORT_LEN,
};
use crate::privilege::is_admin;
use crate::telemetry::{
    compute_battery_rate_watts, normalize_ec_rpm, normalize_ec_temp_c, HardwareTelemetry,
};
use crate::EcSensorSample;

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::collections::BTreeSet;
    use windows::core::{BSTR, PCWSTR, PWSTR, VARIANT};
    use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, RPC_E_TOO_LATE};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoInitializeSecurity, CoSetProxyBlanket,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Power::{
        GetSystemPowerStatus, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING,
        SYSTEM_POWER_STATUS,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_ENUMERATE_SUB_KEYS, KEY_SET_VALUE, REG_DWORD,
    };
    use windows::Win32::System::Wmi::{
        IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT,
        WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
    };

    const RPC_C_AUTHN_WINNT: u32 = 10;
    const RPC_C_AUTHZ_NONE: u32 = 0;

    /// Initializes COM once per thread without calling `CoUninitialize` on drop
    /// (avoids `STATUS_ACCESS_VIOLATION` on WMI proxy teardown; see windows-rs#1169),
    /// while safely tolerating UI threads already initialized in STA (`RPC_E_CHANGED_MODE`).
    fn ensure_thread_com_init() -> Result<(), HwError> {
        std::thread_local! {
            static COM_INIT: Result<(), u32> = unsafe {
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                if hr.is_ok() || hr == RPC_E_CHANGED_MODE {
                    let sec_hr = CoInitializeSecurity(
                        None,
                        -1,
                        None,
                        None,
                        RPC_C_AUTHN_LEVEL_DEFAULT,
                        RPC_C_IMP_LEVEL_IMPERSONATE,
                        None,
                        EOAC_NONE,
                        None,
                    );
                    if let Err(e) = sec_hr {
                        if e.code() != RPC_E_TOO_LATE {
                            // Non-fatal if host process already configured COM security
                        }
                    }
                    Ok(())
                } else {
                    Err(hr.0 as u32)
                }
            };
        }

        COM_INIT.with(|res| match *res {
            Ok(()) => Ok(()),
            Err(code) => Err(HwError::WmiUnavailable(format!(
                "CoInitializeEx failed: 0x{code:08X}"
            ))),
        })
    }

    pub struct WmiSession {
        services: IWbemServices,
    }

    impl WmiSession {
        pub fn connect(namespace: &str) -> Result<Self, HwError> {
            ensure_thread_com_init()?;
            unsafe {
                let locator: IWbemLocator =
                    CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| HwError::WmiUnavailable(format!("WbemLocator failed: {e}")))?;

                let ns = BSTR::from(namespace);
                let services = locator
                    .ConnectServer(
                        &ns,
                        &BSTR::new(),
                        &BSTR::new(),
                        &BSTR::new(),
                        WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                        &BSTR::new(),
                        None,
                    )
                    .map_err(|e| {
                        HwError::WmiUnavailable(format!("ConnectServer({namespace}) failed: {e}"))
                    })?;

                let _ = CoSetProxyBlanket(
                    &services,
                    RPC_C_AUTHN_WINNT,
                    RPC_C_AUTHZ_NONE,
                    PCWSTR::null(),
                    RPC_C_AUTHN_LEVEL_CALL,
                    RPC_C_IMP_LEVEL_IMPERSONATE,
                    None,
                    EOAC_NONE,
                );

                Ok(Self { services })
            }
        }

        pub fn query(&self, wql: &str) -> Result<Vec<IWbemClassObject>, HwError> {
            unsafe {
                let enumerator = self
                    .services
                    .ExecQuery(
                        &BSTR::from("WQL"),
                        &BSTR::from(wql),
                        WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                        None,
                    )
                    .map_err(|e| HwError::WmiUnavailable(format!("WQL '{wql}' failed: {e}")))?;

                let mut results = Vec::new();
                loop {
                    let mut row: [Option<IWbemClassObject>; 1] = [None];
                    let mut returned = 0u32;
                    let hr = enumerator.Next(WBEM_INFINITE, &mut row, &mut returned);
                    if returned == 0 || hr.is_err() {
                        break;
                    }
                    if let Some(obj) = row[0].take() {
                        results.push(obj);
                    } else {
                        break;
                    }
                }
                Ok(results)
            }
        }

        /// Returns the active WMI instance path (e.g. `GB_WMIACPI_Get.InstanceName="ACPI\\PNP0C14\\DCK_0"`).
        pub fn first_instance_path(&self, class_name: &str) -> Result<String, HwError> {
            let active_rows = self
                .query(&format!("SELECT * FROM {class_name} WHERE Active = TRUE"))
                .ok()
                .filter(|r| !r.is_empty());

            let rows = match active_rows {
                Some(r) => r,
                None => self.query(&format!("SELECT * FROM {class_name}"))?,
            };

            let first = rows.first().ok_or_else(|| HwError::WmiCallFailed {
                class: class_name.to_string(),
                method: "SELECT".to_string(),
                detail: "No WMI instance returned".to_string(),
            })?;

            if let Some(rel) = get_string_prop(first, "__RELPATH") {
                if !rel.is_empty() {
                    return Ok(rel);
                }
            }
            if let Some(inst_name) = get_string_prop(first, "InstanceName") {
                if !inst_name.is_empty() {
                    let escaped = inst_name.replace('\\', "\\\\");
                    return Ok(format!("{class_name}.InstanceName=\"{escaped}\""));
                }
            }
            get_string_prop(first, "__PATH").ok_or_else(|| HwError::WmiCallFailed {
                class: class_name.to_string(),
                method: "__RELPATH".to_string(),
                detail: "Missing instance path".to_string(),
            })
        }

        /// Lists method names declared on `class_name` in the WMI CIM schema.
        pub fn list_class_methods(&self, class_name: &str) -> Vec<String> {
            let mut methods = Vec::new();
            unsafe {
                let mut cls_obj: Option<IWbemClassObject> = None;
                if self
                    .services
                    .GetObject(
                        &BSTR::from(class_name),
                        Default::default(),
                        None,
                        Some(&mut cls_obj),
                        None,
                    )
                    .is_err()
                {
                    return methods;
                }
                let Some(cls) = cls_obj else {
                    return methods;
                };
                if cls.BeginMethodEnumeration(0).is_err() {
                    return methods;
                }
                loop {
                    let mut name = BSTR::new();
                    let mut in_sig: Option<IWbemClassObject> = None;
                    let mut out_sig: Option<IWbemClassObject> = None;
                    let hr = cls.NextMethod(0, &mut name, &mut in_sig, &mut out_sig);
                    if hr.is_err() || name.is_empty() {
                        break;
                    }
                    methods.push(name.to_string());
                }
                let _ = cls.EndMethodEnumeration();
            }
            methods
        }

        /// Invokes a 0-argument getter method on `class_name` (`inst_path`) and extracts `Data` as `i64`.
        pub fn exec_getter_i64_on(
            &self,
            class_name: &str,
            inst_path: &str,
            method_name: &str,
        ) -> Result<i64, HwError> {
            unsafe {
                let mut out_params: Option<IWbemClassObject> = None;
                self.services
                    .ExecMethod(
                        &BSTR::from(inst_path),
                        &BSTR::from(method_name),
                        Default::default(),
                        None,
                        None,
                        Some(&mut out_params),
                        None,
                    )
                    .map_err(|e| map_wmi_err(class_name, method_name, e))?;

                let out = out_params.ok_or_else(|| HwError::WmiCallFailed {
                    class: class_name.to_string(),
                    method: method_name.to_string(),
                    detail: "No output object returned".to_string(),
                })?;

                get_i64_prop(&out, "Data")
                    .or_else(|| get_i64_prop(&out, "DataOut"))
                    .or_else(|| get_i64_prop(&out, "dout"))
                    .or_else(|| get_i64_prop(&out, "ReturnValue"))
                    .ok_or_else(|| HwError::WmiCallFailed {
                        class: class_name.to_string(),
                        method: method_name.to_string(),
                        detail: "No numeric output property (Data/DataOut/ReturnValue)".to_string(),
                    })
            }
        }

        pub fn exec_getter_i64(&self, class_name: &str, method_name: &str) -> Result<i64, HwError> {
            let inst_path = self.first_instance_path(class_name)?;
            self.exec_getter_i64_on(class_name, &inst_path, method_name)
        }

        /// Invokes a 1-argument `Data: UInt8` (`VT_UI1`) setter method on `class_name`.
        pub fn exec_setter_u8_on(
            &self,
            class_name: &str,
            inst_path: &str,
            cls: &IWbemClassObject,
            method_name: &str,
            value: u8,
        ) -> Result<(), HwError> {
            unsafe {
                let mut in_sig: Option<IWbemClassObject> = None;
                let mut out_sig: Option<IWbemClassObject> = None;
                cls.GetMethod(&BSTR::from(method_name), 0, &mut in_sig, &mut out_sig)
                    .map_err(|e| map_wmi_err(class_name, method_name, e))?;

                let in_inst = if let Some(sig) = in_sig {
                    let spawned = sig
                        .SpawnInstance(0)
                        .map_err(|e| map_wmi_err(class_name, method_name, e))?;

                    let param_name =
                        first_non_system_prop_name(&sig).unwrap_or_else(|| "Data".to_string());
                    let var = VARIANT::from(value); // VT_UI1 matching MOF UInt8
                    let put_res = spawned.Put(&BSTR::from(param_name.as_str()), 0, &var, 0);
                    if put_res.is_err() {
                        let var32 = VARIANT::from(value as i32);
                        spawned
                            .Put(&BSTR::from(param_name.as_str()), 0, &var32, 0)
                            .map_err(|e| map_wmi_err(class_name, method_name, e))?;
                    }
                    Some(spawned)
                } else {
                    None
                };

                let mut out_params: Option<IWbemClassObject> = None;
                self.services
                    .ExecMethod(
                        &BSTR::from(inst_path),
                        &BSTR::from(method_name),
                        Default::default(),
                        None,
                        in_inst.as_ref(),
                        Some(&mut out_params),
                        None,
                    )
                    .map_err(|e| map_wmi_err(class_name, method_name, e))?;

                Ok(())
            }
        }

        pub fn get_class_object(&self, class_name: &str) -> Result<IWbemClassObject, HwError> {
            unsafe {
                let mut cls_obj: Option<IWbemClassObject> = None;
                self.services
                    .GetObject(
                        &BSTR::from(class_name),
                        Default::default(),
                        None,
                        Some(&mut cls_obj),
                        None,
                    )
                    .map_err(|e| map_wmi_err(class_name, "GetObject", e))?;
                cls_obj.ok_or_else(|| HwError::WmiCallFailed {
                    class: class_name.to_string(),
                    method: "GetObject".to_string(),
                    detail: "Class definition missing".to_string(),
                })
            }
        }
    }

    fn map_wmi_err(class_name: &str, method_name: &str, err: windows::core::Error) -> HwError {
        let code = err.code().0 as u32;
        if code == 0x8004_1003 || code == 0x8007_0005 {
            HwError::AdminRequired {
                operation: format!("{class_name}::{method_name}"),
            }
        } else {
            HwError::WmiCallFailed {
                class: class_name.to_string(),
                method: method_name.to_string(),
                detail: format!("{err} (0x{code:08X})"),
            }
        }
    }

    fn first_non_system_prop_name(obj: &IWbemClassObject) -> Option<String> {
        unsafe {
            if obj.BeginEnumeration(0x40).is_err() {
                return None;
            }
            let mut name = BSTR::new();
            let mut val = VARIANT::default();
            let mut cim_type = 0i32;
            let mut flavor = 0i32;
            let hr = obj.Next(0, &mut name, &mut val, &mut cim_type, &mut flavor);
            let found = if hr.is_ok() && !name.is_empty() {
                Some(name.to_string())
            } else {
                None
            };
            let _ = obj.EndEnumeration();
            found
        }
    }

    pub fn get_string_prop(obj: &IWbemClassObject, prop: &str) -> Option<String> {
        unsafe {
            let mut val = VARIANT::default();
            if obj.Get(&BSTR::from(prop), 0, &mut val, None, None).is_err() {
                return None;
            }
            let raw = val.as_raw();
            let vt = raw.Anonymous.Anonymous.vt;
            // VT_EMPTY (0) or VT_NULL (1)
            if vt == 0 || vt == 1 {
                return None;
            }
            // VT_BSTR (8): in COM, a null BSTR pointer represents the empty string ""
            if vt == 8 {
                let ptr = raw.Anonymous.Anonymous.Anonymous.bstrVal;
                if ptr.is_null() {
                    return Some(String::new());
                }
                let bstr_ref: &BSTR = &*((&ptr) as *const *const u16 as *const BSTR);
                return Some(bstr_ref.to_string());
            }
            BSTR::try_from(&val).ok().map(|b| b.to_string())
        }
    }

    pub fn get_i64_prop(obj: &IWbemClassObject, prop: &str) -> Option<i64> {
        unsafe {
            let mut val = VARIANT::default();
            if obj.Get(&BSTR::from(prop), 0, &mut val, None, None).is_err() {
                return None;
            }
            let raw = val.as_raw();
            let vt = raw.Anonymous.Anonymous.vt;
            // VT_EMPTY (0) or VT_NULL (1)
            if vt == 0 || vt == 1 {
                return None;
            }
            // Inspect VT_UI1 (17) directly first so u8 bytes never depend on PropVariant coercion quirks
            if vt == 17 {
                return Some(raw.Anonymous.Anonymous.Anonymous.bVal as i64);
            }
            if let Ok(v) = i64::try_from(&val) {
                return Some(v);
            }
            if let Ok(v) = u64::try_from(&val) {
                return i64::try_from(v).ok();
            }
            if let Ok(v) = i32::try_from(&val) {
                return Some(v as i64);
            }
            if let Ok(v) = u32::try_from(&val) {
                return Some(v as i64);
            }
            if let Ok(v) = i16::try_from(&val) {
                return Some(v as i64);
            }
            if let Ok(v) = u16::try_from(&val) {
                return Some(v as i64);
            }
            if let Ok(b) = bool::try_from(&val) {
                return Some(if b { 1 } else { 0 });
            }
            if let Ok(s) = BSTR::try_from(&val) {
                if let Ok(parsed) = s.to_string().trim().parse::<i64>() {
                    return Some(parsed);
                }
            }
            None
        }
    }

    pub fn get_bool_prop(obj: &IWbemClassObject, prop: &str) -> Option<bool> {
        get_i64_prop(obj, prop).map(|v| v != 0)
    }

    /// Reads basic AC/Battery status via fast Win32 `GetSystemPowerStatus` (always works non-admin).
    pub fn read_win32_power_status(telemetry: &mut HardwareTelemetry) {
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
            // 1. Live BatteryStatus + BatteryFullChargedCapacity in root\WMI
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
                    t.battery_rate_watts = compute_battery_rate_watts(
                        charging,
                        discharging,
                        charge_rate,
                        discharge_rate,
                    );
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

            // 2. Verified Gigabyte A16 CVH EC Telemetry (`GB_WMIACPI_Get` on `ACPI\PNP0C14\DCK_0`)
            if let Ok(inst_path) = wmi.first_instance_path("GB_WMIACPI_Get") {
                if let Ok(raw_cpu) =
                    wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getCpuTemp")
                {
                    t.cpu_temp_c = normalize_ec_temp_c(raw_cpu);
                }
                if let Ok(raw_gpu) =
                    wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getGpuTemp1")
                {
                    t.gpu_temp_c = normalize_ec_temp_c(raw_gpu);
                }
                if let Ok(raw_rpm1) =
                    wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getRpm1")
                {
                    t.fan1_rpm = normalize_ec_rpm(raw_rpm1);
                }
                if let Ok(raw_rpm2) =
                    wmi.exec_getter_i64_on("GB_WMIACPI_Get", &inst_path, "getRpm2")
                {
                    t.fan2_rpm = normalize_ec_rpm(raw_rpm2);
                }
            }

            // Fallback CPU thermal zone if GB_WMIACPI_Get is restricted under non-admin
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

        // Fallback Win32_Battery if percentage still unknown
        if t.battery_percent.is_none() {
            if let Ok(cimv2) = WmiSession::connect(r"root\CIMV2") {
                if let Ok(rows) = cimv2.query("SELECT EstimatedChargeRemaining FROM Win32_Battery")
                {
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
    pub fn engage_wmi_manual_fan_mode(
        initial_cpu_raw: u8,
        initial_gpu_raw: u8,
    ) -> Result<(), HwError> {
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

        // 1. Engage manual step/fixed registers per V2_SPEC §2.2:
        // SetAutoFanStatus(0) -> SetNvThermalTarget(0) -> SetStepFanStatus(1) -> SetFixedFanStatus(1)
        for &(m, v) in EC_MANUAL_ENGAGE_SEQUENCE {
            if methods.contains(m) {
                wmi.exec_setter_u8_on("GB_WMIACPI_Set", &inst_path, &cls, m, v)?;
            }
        }
        // 2. Write initial CPU Fan 1 (`SetFixedFanSpeed`) & GPU Fan 2 (`SetGPUFanDuty`) raw duties (`0..=229`)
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

    pub fn probe_battery_limit_support_wmi(wmi: &WmiSession) -> BatteryLimitSupport {
        let set_methods: BTreeSet<String> = wmi
            .list_class_methods("GB_WMIACPI_Set")
            .into_iter()
            .collect();

        let has_set_pair =
            set_methods.contains("SetChargePolicy") && set_methods.contains("SetChargeStop");

        // Attempt live read via GB_WMIACPI_Get::GetChargePolicy + GetChargeStop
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

    /// Ensures Windows 11 Dynamic Lighting (`HKCU\Software\Microsoft\Lighting\Devices`) does not
    /// overwrite host RGB updates on `VID_0414&PID_8105` / `VID_0414&PID_8104` (user hive, no Admin needed).
    pub fn ensure_hkcu_dynamic_lighting_disabled() {
        let devices_subkey: Vec<u16> = "Software\\Microsoft\\Lighting\\Devices\0"
            .encode_utf16()
            .collect();
        let value_name: Vec<u16> = "AmbientLightingEnabled\0".encode_utf16().collect();

        unsafe {
            let mut h_devices = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(devices_subkey.as_ptr()),
                0,
                KEY_ENUMERATE_SUB_KEYS,
                &mut h_devices,
            )
            .is_err()
            {
                return;
            }

            let mut index = 0u32;
            let mut name_buf = [0u16; 260];
            loop {
                let mut name_len = (name_buf.len() - 1) as u32;
                let status = RegEnumKeyExW(
                    h_devices,
                    index,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                );
                if status.is_err() {
                    break;
                }
                index += 1;

                let subkey_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let upper = subkey_name.to_ascii_uppercase();
                if upper.contains("VID_0414&PID_8105") || upper.contains("VID_0414&PID_8104") {
                    let mut child_w: Vec<u16> = subkey_name.encode_utf16().collect();
                    child_w.push(0);
                    let mut h_child = HKEY::default();
                    if RegOpenKeyExW(
                        h_devices,
                        PCWSTR(child_w.as_ptr()),
                        0,
                        KEY_SET_VALUE,
                        &mut h_child,
                    )
                    .is_ok()
                    {
                        let zero_val: u32 = 0;
                        let bytes = zero_val.to_le_bytes();
                        let _ = RegSetValueExW(
                            h_child,
                            PCWSTR(value_name.as_ptr()),
                            0,
                            REG_DWORD,
                            Some(&bytes),
                        );
                        let _ = RegCloseKey(h_child);
                    }
                }
            }

            let _ = RegCloseKey(h_devices);
        }
    }

    static ORIG_PS2_KB_AUTO_MODE: OnceLock<Option<u8>> = OnceLock::new();

    /// Best-effort EC keyboard backlight auto-sleep configuration (`GB_WMIACPI_Set::SetPs2KbAutoMode`,
    /// `WmiMethodId = 217`: `0` = disable EC idle sleep, `1` = enable EC idle sleep).
    ///
    /// Preserves the machine's original EC register value before overriding so disabling
    /// `keep_awake_on_idle` restores the exact factory setting without side effects.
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

    const DEVICE_NOTIFY_CALLBACK_FLAG: u32 = 2;
    const PBT_APMSUSPEND: u32 = 0x0004;
    const PBT_APMRESUMESUSPEND: u32 = 0x0007;
    const PBT_APMRESUMEAUTOMATIC: u32 = 0x0012;
    const PBT_POWERSETTINGCHANGE: u32 = 0x8013;
    const GUID_CONSOLE_DISPLAY_STATE: windows::core::GUID =
        windows::core::GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);

    #[link(name = "powrprof")]
    extern "system" {
        fn PowerSettingRegisterNotification(
            setting_guid: *const windows::core::GUID,
            flags: u32,
            recipient: *const core::ffi::c_void,
            registration_handle: *mut *mut core::ffi::c_void,
        ) -> u32;

        fn PowerRegisterSuspendResumeNotification(
            flags: u32,
            recipient: *const core::ffi::c_void,
            registration_handle: *mut *mut core::ffi::c_void,
        ) -> u32;
    }

    unsafe extern "system" fn power_notify_callback(
        _context: *const core::ffi::c_void,
        event_type: u32,
        setting: *const core::ffi::c_void,
    ) -> u32 {
        match event_type {
            PBT_APMSUSPEND => {
                animator().ctrl.update_power_awake_state(Some(true), None);
            }
            PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                animator().ctrl.update_power_awake_state(Some(false), None);
            }
            PBT_POWERSETTINGCHANGE if !setting.is_null() => {
                let pbs = &*(setting as *const POWERBROADCAST_SETTING);
                if pbs.PowerSetting == GUID_CONSOLE_DISPLAY_STATE && pbs.DataLength >= 4 {
                    let bytes = core::slice::from_raw_parts(pbs.Data.as_ptr(), 4);
                    let display_state =
                        u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    // 0 = Display Off, 1 = Display On, 2 = Display Dimmed
                    animator()
                        .ctrl
                        .update_power_awake_state(None, Some(display_state != 0));
                }
            }
            _ => {}
        }
        0
    }

    /// Registers windowless Win32 display-state (`GUID_CONSOLE_DISPLAY_STATE`) and suspend/resume
    /// notifications once per process so the 4s keyboard keep-alive worker pauses when the screen
    /// is off/sleeping and restores lighting within `< 100 ms` on wake.
    pub fn ensure_power_notifications_registered() {
        static POWER_REG_ONCE: Once = Once::new();
        POWER_REG_ONCE.call_once(|| unsafe {
            // Leak the small 16-byte callback struct so its pointer stays valid for process lifetime
            let params = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
                Callback: Some(power_notify_callback),
                Context: core::ptr::null_mut(),
            }));
            let recipient_ptr = (params as *const DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS).cast();

            let mut h_display: *mut core::ffi::c_void = core::ptr::null_mut();
            let _ = PowerSettingRegisterNotification(
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_CALLBACK_FLAG,
                recipient_ptr,
                &mut h_display,
            );

            let mut h_suspend: *mut core::ffi::c_void = core::ptr::null_mut();
            let _ = PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK_FLAG,
                recipient_ptr,
                &mut h_suspend,
            );
        });
    }
}

#[cfg(not(windows))]
fn ensure_hkcu_dynamic_lighting_disabled() {}

#[cfg(not(windows))]
fn sync_wmi_kb_keep_awake(_keep_awake: bool) {}

#[cfg(not(windows))]
fn ensure_power_notifications_registered() {}

#[cfg(windows)]
use win_impl::{
    ensure_hkcu_dynamic_lighting_disabled, ensure_power_notifications_registered,
    sync_wmi_kb_keep_awake,
};

// ---------------------------------------------------------------------------
// Cancellable 0%-Idle-CPU LampArray Keep-Alive (4s) & Animation (25 Hz) Worker
// ---------------------------------------------------------------------------

pub(crate) struct AnimatorControl {
    generation: Mutex<u64>,
    cv: Condvar,
    display_on: AtomicBool,
    system_suspended: AtomicBool,
    wake_restore_pending: AtomicBool,
}

impl AnimatorControl {
    fn new() -> Self {
        Self {
            generation: Mutex::new(0),
            cv: Condvar::new(),
            display_on: AtomicBool::new(true),
            system_suspended: AtomicBool::new(false),
            wake_restore_pending: AtomicBool::new(false),
        }
    }

    pub(crate) fn is_awake(&self) -> bool {
        self.display_on.load(Ordering::SeqCst) && !self.system_suspended.load(Ordering::SeqCst)
    }

    pub(crate) fn update_power_awake_state(
        &self,
        suspended: Option<bool>,
        display_on: Option<bool>,
    ) {
        let was_awake = self.is_awake();
        if let Some(s) = suspended {
            self.system_suspended.store(s, Ordering::SeqCst);
        }
        if let Some(d) = display_on {
            self.display_on.store(d, Ordering::SeqCst);
        }
        let now_awake = self.is_awake();

        if (!was_awake && now_awake) || suspended == Some(false) {
            self.wake_restore_pending.store(true, Ordering::SeqCst);
            let _guard = self.generation.lock().unwrap_or_else(|e| e.into_inner());
            self.cv.notify_all();
        } else if was_awake && !now_awake {
            let _guard = self.generation.lock().unwrap_or_else(|e| e.into_inner());
            self.cv.notify_all();
        }
    }
}

struct AnimatorManager {
    ctrl: std::sync::Arc<AnimatorControl>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

static ANIMATOR: OnceLock<AnimatorManager> = OnceLock::new();

fn animator() -> &'static AnimatorManager {
    ANIMATOR.get_or_init(|| AnimatorManager {
        ctrl: std::sync::Arc::new(AnimatorControl::new()),
        worker: Mutex::new(None),
    })
}

fn stop_lamp_animator() -> u64 {
    let mgr = animator();
    let next_gen = {
        let mut g = mgr
            .ctrl
            .generation
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *g = g.wrapping_add(1);
        *g
    };
    mgr.ctrl.cv.notify_all();
    if let Some(handle) = mgr.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = handle.join();
    }
    next_gen
}

fn spawn_lamp_worker(
    my_gen: u64,
    device_path: CString,
    lamp_count: u16,
    cfg: KeyboardBacklightConfig,
    tick_ms: u64,
) {
    ensure_power_notifications_registered();

    let mgr = animator();
    let ctrl = std::sync::Arc::clone(&mgr.ctrl);
    let is_static_keepalive = !cfg.effect.is_animated();

    let handle = std::thread::Builder::new()
        .name("a16-hw-lamparray".to_string())
        .spawn(move || {
            let ctrl_pkt = build_lamparray_control_report(false);
            let start = Instant::now();
            let mut last_rgb_payload = [0xFFu8; 4];
            let mut last_usb_touch = Instant::now();
            let mut opt_device: Option<hidapi::HidDevice> = hidapi::HidApi::new()
                .ok()
                .and_then(|api| api.open_path(device_path.as_c_str()).ok());

            if let Some(ref dev) = opt_device {
                let _ = dev.send_feature_report(&ctrl_pkt);
            }

            loop {
                {
                    let g = ctrl.generation.lock().unwrap_or_else(|e| e.into_inner());
                    if *g != my_gen {
                        break;
                    }
                    // If wake_restore_pending was just signaled before we slept, service it immediately
                    if !ctrl.wake_restore_pending.load(Ordering::SeqCst) {
                        let (g_after, _) = ctrl
                            .cv
                            .wait_timeout(g, Duration::from_millis(tick_ms))
                            .unwrap_or_else(|e| e.into_inner());
                        if *g_after != my_gen {
                            break;
                        }
                    }
                }

                // Pause USB-HID reports while display is off or PC is entering Modern Standby/Sleep
                // so the keyboard LEDs turn off naturally instead of glowing while locked/closed.
                if !ctrl.is_awake() {
                    opt_device = None;
                    continue;
                }

                let woke_up = ctrl.wake_restore_pending.swap(false, Ordering::SeqCst);
                if woke_up {
                    ensure_hkcu_dynamic_lighting_disabled();
                }

                if opt_device.is_none() {
                    opt_device = hidapi::HidApi::new()
                        .ok()
                        .and_then(|api| api.open_path(device_path.as_c_str()).ok());
                }

                let Some(ref device) = opt_device else {
                    continue;
                };

                let elapsed_ms = start.elapsed().as_millis() as u64;
                let (color, brightness, active) = compute_animation_frame(&cfg, elapsed_ms);
                let report =
                    build_lamparray_range_update_report(color, brightness, active, lamp_count);
                let rgb_payload = [report[6], report[7], report[8], report[9]];

                if is_static_keepalive || woke_up {
                    // Zero-flicker keep-alive / wake restore: send ReportID 0x06 + ReportID 0x05
                    // to prevent Windows USB Selective Suspend (D2/D3) and reset MCU idle watchdog.
                    if device.send_feature_report(&ctrl_pkt).is_err()
                        || device.send_feature_report(&report).is_err()
                    {
                        // Drop handle so next tick re-opens cleanly across USB re-enumeration
                        opt_device = None;
                        continue;
                    }
                    last_rgb_payload = rgb_payload;
                    last_usb_touch = Instant::now();
                } else {
                    let keepalive_due = cfg.keep_awake_on_idle
                        && last_usb_touch.elapsed() >= Duration::from_millis(3_500);
                    if rgb_payload != last_rgb_payload || keepalive_due {
                        if keepalive_due {
                            let _ = device.send_feature_report(&ctrl_pkt);
                        }
                        if device.send_feature_report(&report).is_err() {
                            opt_device = None;
                            continue;
                        }
                        last_rgb_payload = rgb_payload;
                        last_usb_touch = Instant::now();
                    }
                }
            }
        })
        .ok();

    *mgr.worker.lock().unwrap_or_else(|e| e.into_inner()) = handle;
}

/// Performs a strictly read-only `HidD_GetFeature` (`ReportID 0x01`) query on the Gigabyte A16
/// `LampArray` (`0x0059`) keyboard interface, returning `Ok(None)` if no LampArray is present.
pub fn read_hid_lamparray_attributes(
) -> Result<Option<crate::keyboard::LampArrayAttributes>, HwError> {
    let api = hidapi::HidApi::new()
        .map_err(|e| HwError::HidError(format!("Initialisation HidApi échouée : {e}")))?;

    let mut lamp_candidates: Vec<_> = api
        .device_list()
        .filter(|d| {
            (d.vendor_id() == GIGABYTE_KEYBOARD_VID || d.vendor_id() == ITE_KEYBOARD_VID)
                && d.usage_page() == HID_USAGE_PAGE_LAMPARRAY
                && (d.usage() == HID_USAGE_LAMPARRAY || d.usage() == 0)
        })
        .collect();

    lamp_candidates.sort_by_key(|d| {
        if d.vendor_id() == GIGABYTE_KEYBOARD_VID
            && (d.product_id() == GIGABYTE_A16_PID_CVH || d.product_id() == GIGABYTE_A16_PID_CTH)
        {
            0u8
        } else {
            1u8
        }
    });

    for info in lamp_candidates {
        if let Ok(device) = info.open_device(&api) {
            let mut attr_buf = [0u8; LAMPARRAY_REPORT_LEN];
            attr_buf[0] = 0x01;
            if device.get_feature_report(&mut attr_buf).is_ok() {
                if let Some(attrs) = parse_lamparray_attributes(&attr_buf) {
                    return Ok(Some(attrs));
                }
            }
        }
    }
    Ok(None)
}

/// Enumerates Gigabyte (`0x0414`, PIDs `0x8105` / `0x8104`) Microsoft HID `LampArray` (`UsagePage 0x0059`)
/// keyboard RGB interfaces (with legacy ITE `0x048D` fallback only if no LampArray exists).
pub fn enumerate_keyboard_hid_devices() -> Vec<KeyboardDeviceInfo> {
    let mut lamp_arrays = Vec::new();
    let mut legacy_vendor = Vec::new();

    let Ok(api) = hidapi::HidApi::new() else {
        return lamp_arrays;
    };

    for dev in api.device_list() {
        let vid = dev.vendor_id();
        let pid = dev.product_id();
        let up = dev.usage_page();
        let u = dev.usage();

        if (vid == GIGABYTE_KEYBOARD_VID || vid == ITE_KEYBOARD_VID)
            && up == HID_USAGE_PAGE_LAMPARRAY
            && (u == HID_USAGE_LAMPARRAY || u == 0)
        {
            let default_label = if pid == GIGABYTE_A16_PID_CVH || pid == GIGABYTE_A16_PID_CTH {
                "Gigabyte Gaming A16 RGB Keyboard (MI_04 LampArray)"
            } else {
                "Gigabyte HID LampArray Keyboard"
            };
            lamp_arrays.push(KeyboardDeviceInfo {
                vendor_id: vid,
                product_id: pid,
                usage_page: up,
                usage: u,
                product_string: dev
                    .product_string()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(default_label)
                    .to_string(),
                backend: "Microsoft HID LampArray (0x0059, 51 octets)".to_string(),
            });
        } else if vid == ITE_KEYBOARD_VID && up >= 0xFF00 {
            legacy_vendor.push(KeyboardDeviceInfo {
                vendor_id: vid,
                product_id: pid,
                usage_page: up,
                usage: u,
                product_string: dev
                    .product_string()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("ITE RGB Keyboard")
                    .to_string(),
                backend: "USB-HID ITE Vendor Feature Report".to_string(),
            });
        }
    }

    if !lamp_arrays.is_empty() {
        lamp_arrays
    } else {
        legacy_vendor
    }
}

/// Sends 51-byte Microsoft HID `LampArray` (`0x0059`) reports to the Gigabyte A16 keyboard (`VID_0414&PID_8105`),
/// managing Windows 11 Dynamic Lighting HKCU coexistence and optional 25 Hz animation for non-static effects.
pub fn apply_hid_keyboard_backlight(cfg: &KeyboardBacklightConfig) -> Result<(), HwError> {
    // Always stop any active animation / keep-alive worker before touching the HID device
    let current_gen = stop_lamp_animator();
    ensure_hkcu_dynamic_lighting_disabled();
    let keep_awake_active = cfg.keep_awake_on_idle
        && cfg.effect != crate::keyboard::LightingEffect::Off
        && cfg.clamped_brightness() > 0;
    sync_wmi_kb_keep_awake(keep_awake_active);

    let api = hidapi::HidApi::new()
        .map_err(|e| HwError::HidError(format!("Initialisation HidApi échouée : {e}")))?;

    // 1. Primary path: Microsoft HID LampArray on MI_04 (VID 0x0414 / 0x048D, UsagePage 0x0059, Usage 0x0001)
    let mut lamp_candidates: Vec<_> = api
        .device_list()
        .filter(|d| {
            (d.vendor_id() == GIGABYTE_KEYBOARD_VID || d.vendor_id() == ITE_KEYBOARD_VID)
                && d.usage_page() == HID_USAGE_PAGE_LAMPARRAY
                && (d.usage() == HID_USAGE_LAMPARRAY || d.usage() == 0)
        })
        .collect();

    // Sort exact A16 PIDs (0x8105 / 0x8104) first
    lamp_candidates.sort_by_key(|d| {
        if d.vendor_id() == GIGABYTE_KEYBOARD_VID
            && (d.product_id() == GIGABYTE_A16_PID_CVH || d.product_id() == GIGABYTE_A16_PID_CTH)
        {
            0u8
        } else {
            1u8
        }
    });

    if !lamp_candidates.is_empty() {
        let mut last_err = None;
        for info in lamp_candidates {
            let dev_path = info.path().to_owned();
            match info.open_device(&api) {
                Ok(device) => {
                    // Query ReportID 0x01 (LampArrayAttributesReport, 51 bytes) to read exact LampCount (1 on GA6CVH)
                    let mut attr_buf = [0u8; LAMPARRAY_REPORT_LEN];
                    attr_buf[0] = 0x01;
                    let lamp_count = if device.get_feature_report(&mut attr_buf).is_ok() {
                        parse_lamparray_attributes(&attr_buf)
                            .map(|a| a.lamp_count)
                            .unwrap_or(1)
                    } else {
                        1
                    };

                    // Claim host control first: ReportID 0x06 (51 bytes) [0x06, 0x00, 0..]
                    let ctrl_pkt = build_lamparray_control_report(false);
                    if let Err(e) = device.send_feature_report(&ctrl_pkt) {
                        last_err = Some(format!(
                            "LampArrayControl (0x06) sur {:04X}:{:04X} échoué : {e}",
                            info.vendor_id(),
                            info.product_id()
                        ));
                        continue;
                    }

                    // Send initial frame via ReportID 0x05 (LampRangeUpdateReport, 51 bytes)
                    let (color, brightness, active) = compute_animation_frame(cfg, 0);
                    let range_pkt =
                        build_lamparray_range_update_report(color, brightness, active, lamp_count);

                    let update_res = device.send_feature_report(&range_pkt).or_else(|_| {
                        let multi_pkt =
                            build_lamparray_multi_update_report(color, brightness, active);
                        device.send_feature_report(&multi_pkt)
                    });

                    match update_res {
                        Ok(()) => {
                            drop(device);
                            if let Some(tick_ms) = cfg.worker_tick_interval_ms() {
                                spawn_lamp_worker(
                                    current_gen,
                                    dev_path,
                                    lamp_count,
                                    cfg.clone(),
                                    tick_ms,
                                );
                            }
                            return Ok(());
                        }
                        Err(e) => {
                            last_err = Some(format!(
                                "LampRangeUpdate (0x05) sur {:04X}:{:04X} échoué : {e}",
                                info.vendor_id(),
                                info.product_id()
                            ));
                        }
                    }
                }
                Err(e) => {
                    last_err = Some(format!(
                        "Ouverture HID LampArray {:04X}:{:04X} échouée : {e}",
                        info.vendor_id(),
                        info.product_id()
                    ));
                }
            }
        }

        return Err(HwError::HidError(last_err.unwrap_or_else(|| {
            "Échec d'envoi du rapport HID LampArray (51 octets)".to_string()
        })));
    }

    // 2. Legacy fallback for non-LampArray ITE 0x048D vendor HID controllers
    let legacy_candidates: Vec<_> = api
        .device_list()
        .filter(|d| d.vendor_id() == ITE_KEYBOARD_VID && d.usage_page() >= 0xFF00)
        .collect();

    if legacy_candidates.is_empty() {
        return Err(HwError::HidDeviceNotFound(format!(
            "Aucune interface HID LampArray (VID 0x{GIGABYTE_KEYBOARD_VID:04X}, UsagePage 0x{HID_USAGE_PAGE_LAMPARRAY:04X}) détectée"
        )));
    }

    let color_pkt = build_gigabyte_hid_color_packet(cfg);
    let effect_pkt = build_gigabyte_hid_feature_packet(cfg);
    let mut last_err = None;

    for info in legacy_candidates {
        if let Ok(device) = info.open_device(&api) {
            if cfg.effect != crate::keyboard::LightingEffect::Off {
                let _ = device.send_feature_report(&color_pkt);
            }
            match device.send_feature_report(&effect_pkt) {
                Ok(()) => return Ok(()),
                Err(e) => last_err = Some(format!("{e}")),
            }
        }
    }

    if !is_admin() {
        Err(HwError::admin_required(
            "accès en écriture au contrôleur USB-HID clavier RGB",
        ))
    } else {
        Err(HwError::HidError(last_err.unwrap_or_else(|| {
            "Échec d'envoi du feature report HID".to_string()
        })))
    }
}

#[cfg(windows)]
pub use win_impl::{
    apply_wmi_fan_mode, discover_wmi_classes, engage_wmi_manual_fan_mode, get_wmi_battery_limit,
    probe_system_identity, read_ec_temps_and_rpms, read_live_telemetry,
    restore_wmi_auto_fan_failsafe, set_wmi_battery_limit, write_wmi_manual_fan_duties,
};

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

#[cfg(test)]
mod tests {
    use super::AnimatorControl;
    use std::sync::atomic::Ordering;

    #[test]
    fn animator_control_pauses_on_display_off_or_suspend_and_flags_wake_restore() {
        let ctrl = AnimatorControl::new();
        assert!(ctrl.is_awake());
        assert!(!ctrl.wake_restore_pending.load(Ordering::SeqCst));

        // Display turns off (0 = Display Off) -> pauses keep-alive
        ctrl.update_power_awake_state(None, Some(false));
        assert!(!ctrl.is_awake());
        assert!(!ctrl.wake_restore_pending.load(Ordering::SeqCst));

        // Display wakes (1 = Display On) -> immediately awake + flags immediate wake restore
        ctrl.update_power_awake_state(None, Some(true));
        assert!(ctrl.is_awake());
        assert!(ctrl.wake_restore_pending.swap(false, Ordering::SeqCst));

        // System enters sleep / Modern Standby (PBT_APMSUSPEND) -> pauses keep-alive
        ctrl.update_power_awake_state(Some(true), None);
        assert!(!ctrl.is_awake());

        // System resumes (PBT_APMRESUMEAUTOMATIC) -> awake + flags immediate wake restore
        ctrl.update_power_awake_state(Some(false), None);
        assert!(ctrl.is_awake());
        assert!(ctrl.wake_restore_pending.swap(false, Ordering::SeqCst));
    }
}
