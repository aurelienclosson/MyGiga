//! 51-byte USB-HID Microsoft `LampArray` (`0x0059`, `VID_0414&PID_8105`) transport, Windows 11
//! Dynamic Lighting HKCU coexistence, display/sleep power-state notification listener, and
//! cancellable 0%-idle-CPU keep-alive (4s) & animation (25 Hz) worker.

use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::sync_wmi_kb_keep_awake;
use crate::hw::error::HwError;
use crate::hw::keyboard::{
    build_gigabyte_hid_color_packet, build_gigabyte_hid_feature_packet,
    build_lamparray_control_report, build_lamparray_multi_update_report,
    build_lamparray_range_update_report, compute_animation_frame, parse_lamparray_attributes,
    KeyboardBacklightConfig, KeyboardDeviceInfo, LampArrayAttributes, LightingEffect,
    GIGABYTE_A16_PID_CTH, GIGABYTE_A16_PID_CVH, GIGABYTE_KEYBOARD_VID, HID_USAGE_LAMPARRAY,
    HID_USAGE_PAGE_LAMPARRAY, ITE_KEYBOARD_VID, LAMPARRAY_REPORT_LEN,
};
use crate::hw::privilege::is_admin;

#[cfg(windows)]
mod win_power {
    use super::animator;
    use std::sync::Once;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_ENUMERATE_SUB_KEYS, KEY_SET_VALUE, REG_DWORD,
    };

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

#[cfg(windows)]
use win_power::{ensure_hkcu_dynamic_lighting_disabled, ensure_power_notifications_registered};

#[cfg(not(windows))]
fn ensure_hkcu_dynamic_lighting_disabled() {}

#[cfg(not(windows))]
fn ensure_power_notifications_registered() {}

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

/// Stops any active USB-HID keyboard animation or 4s keep-alive background thread cleanly.
pub fn shutdown_hid_keyboard_animator() {
    let _ = stop_lamp_animator();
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
        .name("mygigacore_lamparray".to_string())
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
                    if device.send_feature_report(&ctrl_pkt).is_err()
                        || device.send_feature_report(&report).is_err()
                    {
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
pub fn read_hid_lamparray_attributes() -> Result<Option<LampArrayAttributes>, HwError> {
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
/// managing Windows 11 Dynamic Lighting HKCU coexistence and optional 25 Hz animation or 4s keep-alive.
pub fn apply_hid_keyboard_backlight(cfg: &KeyboardBacklightConfig) -> Result<(), HwError> {
    let current_gen = stop_lamp_animator();
    ensure_hkcu_dynamic_lighting_disabled();
    let keep_awake_active =
        cfg.keep_awake_on_idle && cfg.effect != LightingEffect::Off && cfg.clamped_brightness() > 0;
    sync_wmi_kb_keep_awake(keep_awake_active);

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

    if !lamp_candidates.is_empty() {
        let mut last_err = None;
        for info in lamp_candidates {
            let dev_path = info.path().to_owned();
            match info.open_device(&api) {
                Ok(device) => {
                    let mut attr_buf = [0u8; LAMPARRAY_REPORT_LEN];
                    attr_buf[0] = 0x01;
                    let lamp_count = if device.get_feature_report(&mut attr_buf).is_ok() {
                        parse_lamparray_attributes(&attr_buf)
                            .map(|a| a.lamp_count)
                            .unwrap_or(1)
                    } else {
                        1
                    };

                    let ctrl_pkt = build_lamparray_control_report(false);
                    if let Err(e) = device.send_feature_report(&ctrl_pkt) {
                        last_err = Some(format!(
                            "LampArrayControl (0x06) sur {:04X}:{:04X} échoué : {e}",
                            info.vendor_id(),
                            info.product_id()
                        ));
                        continue;
                    }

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
            if cfg.effect != LightingEffect::Off {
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

#[cfg(test)]
mod tests {
    use super::AnimatorControl;
    use std::sync::atomic::Ordering;

    #[test]
    fn animator_control_pauses_on_display_off_or_suspend_and_flags_wake_restore() {
        let ctrl = AnimatorControl::new();
        assert!(ctrl.is_awake());
        assert!(!ctrl.wake_restore_pending.load(Ordering::SeqCst));

        ctrl.update_power_awake_state(None, Some(false));
        assert!(!ctrl.is_awake());
        assert!(!ctrl.wake_restore_pending.load(Ordering::SeqCst));

        ctrl.update_power_awake_state(None, Some(true));
        assert!(ctrl.is_awake());
        assert!(ctrl.wake_restore_pending.swap(false, Ordering::SeqCst));

        ctrl.update_power_awake_state(Some(true), None);
        assert!(!ctrl.is_awake());

        ctrl.update_power_awake_state(Some(false), None);
        assert!(ctrl.is_awake());
        assert!(ctrl.wake_restore_pending.swap(false, Ordering::SeqCst));
    }
}
