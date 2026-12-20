//! Direct Win32 COM WMI session (`IWbemLocator` / `IWbemServices`) and `VARIANT` property
//! marshaling with zero subprocesses.

use windows::core::{BSTR, PCWSTR, VARIANT};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, RPC_E_TOO_LATE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoInitializeSecurity, CoSetProxyBlanket,
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT,
    WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

use crate::hw::error::HwError;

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

pub(super) struct WmiSession {
    services: IWbemServices,
}

impl WmiSession {
    pub fn connect(namespace: &str) -> Result<Self, HwError> {
        ensure_thread_com_init()?;
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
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
                let var = VARIANT::from(value);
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

pub(super) fn get_string_prop(obj: &IWbemClassObject, prop: &str) -> Option<String> {
    unsafe {
        let mut val = VARIANT::default();
        if obj.Get(&BSTR::from(prop), 0, &mut val, None, None).is_err() {
            return None;
        }
        let raw = val.as_raw();
        let vt = raw.Anonymous.Anonymous.vt;
        if vt == 0 || vt == 1 {
            return None;
        }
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

pub(super) fn get_i64_prop(obj: &IWbemClassObject, prop: &str) -> Option<i64> {
    unsafe {
        let mut val = VARIANT::default();
        if obj.Get(&BSTR::from(prop), 0, &mut val, None, None).is_err() {
            return None;
        }
        let raw = val.as_raw();
        let vt = raw.Anonymous.Anonymous.vt;
        if vt == 0 || vt == 1 {
            return None;
        }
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

pub(super) fn get_bool_prop(obj: &IWbemClassObject, prop: &str) -> Option<bool> {
    get_i64_prop(obj, prop).map(|v| v != 0)
}
