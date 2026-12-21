//! Native Win32 integration for `mygigadesktop`: zero-flash parent console attachment, UAC
//! elevation (`runas`), TLS-only URL opening, single-instance mutex with foreground wake event,
//! work-area centering, Win32 window messaging, and SMBIOS machine identity probing.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, HWND, LPARAM, RECT,
    WPARAM,
};
use windows::Win32::System::Console::{
    AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, REG_DWORD, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetEvent, WaitForMultipleObjects, INFINITE,
};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, PostMessageW, SetForegroundWindow, ShowWindow, SystemParametersInfoW,
    SPI_GETWORKAREA, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_APP,
};

pub const WINDOW_TITLE: &str = "MyGiga";
pub const AUTOSTART_REG_NAME: &str = "MyGiga";

/// Win32 message posted to `FlutterWindow` to wake and show the window (`WM_APP + 101`).
pub const WM_APP_WAKE_SHOW: u32 = WM_APP + 101;
/// Win32 message posted to `FlutterWindow` when Quit is selected from the tray (`WM_APP + 102`).
pub const WM_APP_TRAY_QUIT: u32 = WM_APP + 102;
/// Win32 message posted to `FlutterWindow` when a tray menu action changes state (`WM_APP + 103`).
pub const WM_APP_TRAY_ACTION: u32 = WM_APP + 103;
/// Win32 message posted to `FlutterWindow` when `TrayController` needs main-thread sync (`WM_APP + 104`).
pub const WM_APP_TRAY_SYNC: u32 = WM_APP + 104;

const SINGLE_INSTANCE_MUTEX: &str = "Local\\MyGiga_SingleInstance_v2";
const SINGLE_INSTANCE_WAKE_EVENT: &str = "Local\\MyGiga_WakeWindow_v2";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CenteredWindowRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Posts a Win32 message to `hwnd` asynchronously if `hwnd` is non-zero.
pub fn post_window_message(hwnd: isize, msg: u32) {
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd as *mut core::ffi::c_void),
                msg,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// Attaches the parent process console (PowerShell / CMD) when the `windows_subsystem = "windows"`
/// binary is invoked with CLI options (`--self-test`, etc.) while preserving existing stdout/stderr pipes.
pub fn attach_parent_console_if_needed() {
    unsafe {
        let stdout_valid = match GetStdHandle(STD_OUTPUT_HANDLE) {
            Ok(h) => !h.is_invalid() && !h.0.is_null(),
            Err(_) => false,
        };
        let stderr_valid = match GetStdHandle(STD_ERROR_HANDLE) {
            Ok(h) => !h.is_invalid() && !h.0.is_null(),
            Err(_) => false,
        };
        if !stdout_valid && !stderr_valid {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Relaunches the current executable requesting Administrator elevation (UAC `runas`),
/// preserving all command-line arguments.
pub fn relaunch_as_admin(args: &[String]) -> Result<bool> {
    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy();
    let verb = to_wide_null("runas");
    let file = to_wide_null(&exe_str);
    let joined_params = args
        .iter()
        .map(|a| {
            if a.contains(' ') || a.contains('"') {
                format!("\"{}\"", a.replace('"', "\\\""))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let params_wide = to_wide_null(&joined_params);
    let params_ptr = if args.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR(params_wide.as_ptr())
    };

    let hinst = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            params_ptr,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    let code = hinst.0 as isize;
    if code > 32 {
        Ok(true)
    } else if code == 5 || code == 1223 {
        Ok(false)
    } else {
        bail!("ShellExecuteW(runas) failed, Win32 code={code}");
    }
}

/// Opens an official HTTPS URL in the default browser via `ShellExecuteW` (zero console popup).
pub fn open_official_https_url(url: &str) -> Result<()> {
    if !url.starts_with("https://") {
        bail!("Only official HTTPS URLs are permitted.");
    }
    let verb = to_wide_null("open");
    let target = to_wide_null(url);
    let hinst = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (hinst.0 as isize) > 32 {
        Ok(())
    } else {
        bail!("Failed to open browser (code {}).", hinst.0 as isize);
    }
}

/// Brings the main MyGiga window to the foreground via Win32 `HWND`.
pub fn show_and_focus_main_window() {
    unsafe {
        let title = to_wide_null(WINDOW_TITLE);
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
            if !hwnd.0.is_null() {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

/// Hides the main window completely into the Windows Notification Area (System Tray).
pub fn hide_main_window_to_tray() {
    unsafe {
        let title = to_wide_null(WINDOW_TITLE);
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
            if !hwnd.0.is_null() {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

/// Computes the centered Material Design 3 window bounds inside the Windows work area
/// (above the taskbar, HiDPI-aware).
pub fn compute_centered_m3_window(desired_w: f32, desired_h: f32) -> CenteredWindowRect {
    const TITLEBAR_PT: f32 = 38.0;
    const FRAME_W_PT: f32 = 16.0;

    unsafe {
        let mut work_rect = RECT::default();
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work_rect as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok();

        let dpi = GetDpiForSystem();
        let scale = if dpi >= 96 { (dpi as f32) / 96.0 } else { 1.0 };

        if ok && work_rect.right > work_rect.left && work_rect.bottom > work_rect.top {
            let left_pt = (work_rect.left as f32) / scale;
            let top_pt = (work_rect.top as f32) / scale;
            let right_pt = (work_rect.right as f32) / scale;
            let bottom_pt = (work_rect.bottom as f32) / scale;

            let avail_w = (right_pt - left_pt - 24.0 - FRAME_W_PT).max(680.0);
            let avail_h = (bottom_pt - top_pt - 24.0 - TITLEBAR_PT).max(500.0);

            let final_w = desired_w.min(avail_w);
            let final_h = desired_h.min(avail_h);

            let x = (left_pt + ((right_pt - left_pt) - (final_w + FRAME_W_PT)) * 0.5)
                .max(left_pt + 8.0);
            let y =
                (top_pt + ((bottom_pt - top_pt) - (final_h + TITLEBAR_PT)) * 0.5).max(top_pt + 8.0);

            CenteredWindowRect {
                x,
                y,
                width: final_w,
                height: final_h,
            }
        } else {
            CenteredWindowRect {
                x: 280.0,
                y: 160.0,
                width: desired_w,
                height: desired_h,
            }
        }
    }
}

#[derive(Clone, Copy)]
struct SendHandle(isize);

impl SendHandle {
    fn from_handle(h: HANDLE) -> Self {
        Self(h.0 as isize)
    }

    fn to_handle(self) -> HANDLE {
        HANDLE(self.0 as *mut core::ffi::c_void)
    }

    fn is_valid(self) -> bool {
        self.0 != 0 && self.0 != -1
    }
}

pub struct SingleInstanceGuard {
    mutex_handle: SendHandle,
    wake_event: SendHandle,
    stop_event: SendHandle,
}

pub enum InstanceAcquire {
    Primary(SingleInstanceGuard),
    SecondarySignaled,
}

impl SingleInstanceGuard {
    pub fn acquire() -> InstanceAcquire {
        unsafe {
            let wake_name = to_wide_null(SINGLE_INSTANCE_WAKE_EVENT);
            let mutex_name = to_wide_null(SINGLE_INSTANCE_MUTEX);

            let wake_event =
                CreateEventW(None, false, false, PCWSTR(wake_name.as_ptr())).unwrap_or_default();
            let mutex = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())).unwrap_or_default();
            let last_err = GetLastError();

            if last_err == ERROR_ALREADY_EXISTS {
                if !wake_event.is_invalid() && !wake_event.0.is_null() {
                    let _ = SetEvent(wake_event);
                    let _ = CloseHandle(wake_event);
                }
                if !mutex.is_invalid() && !mutex.0.is_null() {
                    let _ = CloseHandle(mutex);
                }
                show_and_focus_main_window();
                return InstanceAcquire::SecondarySignaled;
            }

            let stop_event = CreateEventW(None, true, false, PCWSTR::null()).unwrap_or_default();

            InstanceAcquire::Primary(Self {
                mutex_handle: SendHandle::from_handle(mutex),
                wake_event: SendHandle::from_handle(wake_event),
                stop_event: SendHandle::from_handle(stop_event),
            })
        }
    }

    pub fn spawn_wakeup_listener<F>(&self, on_wake: F)
    where
        F: Fn() + Send + Sync + 'static,
    {
        let wake = self.wake_event;
        let stop = self.stop_event;
        if !wake.is_valid() || !stop.is_valid() {
            return;
        }
        let cb = Arc::new(on_wake);
        std::thread::Builder::new()
            .name("mygiga-instance-wake".into())
            .spawn(move || unsafe {
                let handles = [wake.to_handle(), stop.to_handle()];
                loop {
                    let wait = WaitForMultipleObjects(&handles, false, INFINITE);
                    if wait.0 == 0 {
                        show_and_focus_main_window();
                        cb();
                    } else {
                        break;
                    }
                }
            })
            .ok();
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            if self.stop_event.is_valid() {
                let h = self.stop_event.to_handle();
                let _ = SetEvent(h);
                let _ = CloseHandle(h);
            }
            if self.wake_event.is_valid() {
                let _ = CloseHandle(self.wake_event.to_handle());
            }
            if self.mutex_handle.is_valid() {
                let _ = CloseHandle(self.mutex_handle.to_handle());
            }
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MachineIdentity {
    pub product_name: String,
    pub baseboard_product: String,
    pub bios_version: String,
    pub cpu_name: String,
}

fn read_hklm_string(subkey: &str, value_name: &str) -> Option<String> {
    unsafe {
        let wide_key = to_wide_null(subkey);
        let wide_val = to_wide_null(value_name);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(wide_key.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return None;
        }

        let mut val_type = REG_VALUE_TYPE::default();
        let mut byte_len = 0u32;
        let q1 = RegQueryValueExW(
            hkey,
            PCWSTR(wide_val.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut byte_len),
        );
        if q1 != ERROR_SUCCESS || val_type != REG_SZ || byte_len < 2 {
            let _ = RegCloseKey(hkey);
            return None;
        }

        let mut buf = vec![0u8; byte_len as usize];
        let q2 = RegQueryValueExW(
            hkey,
            PCWSTR(wide_val.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        );
        let _ = RegCloseKey(hkey);
        if q2 != ERROR_SUCCESS {
            return None;
        }

        let u16_len = (byte_len as usize) / 2;
        let wide_slice = std::slice::from_raw_parts(buf.as_ptr().cast::<u16>(), u16_len);
        let end = wide_slice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(wide_slice.len());
        let text = String::from_utf16_lossy(&wide_slice[..end])
            .trim()
            .to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }
}

pub fn read_machine_identity() -> MachineIdentity {
    const BIOS_KEY: &str = "HARDWARE\\DESCRIPTION\\System\\BIOS";
    const CPU_KEY: &str = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";

    MachineIdentity {
        product_name: read_hklm_string(BIOS_KEY, "SystemProductName")
            .unwrap_or_else(|| "Gigabyte Gaming A16".to_string()),
        baseboard_product: read_hklm_string(BIOS_KEY, "BaseBoardProduct").unwrap_or_default(),
        bios_version: read_hklm_string(BIOS_KEY, "BIOSVersion").unwrap_or_default(),
        cpu_name: read_hklm_string(CPU_KEY, "ProcessorNameString").unwrap_or_default(),
    }
}

pub fn autostart_command_line() -> Result<String> {
    let exe = std::env::current_exe()?;
    Ok(format!("\"{}\" --minimized", exe.display()))
}

/// Reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`
/// (`1` = Light theme, `0` = Dark theme). Defaults to `false` (Dark) if unavailable.
pub fn is_windows_light_theme_enabled() -> bool {
    const PERSONALIZE_KEY: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    unsafe {
        let wide_key = to_wide_null(PERSONALIZE_KEY);
        let wide_val = to_wide_null("AppsUseLightTheme");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide_key.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let mut val_type = REG_VALUE_TYPE::default();
        let mut data = 0u32;
        let mut len = std::mem::size_of::<u32>() as u32;
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(wide_val.as_ptr()),
            None,
            Some(&mut val_type),
            Some((&mut data as *mut u32).cast::<u8>()),
            Some(&mut len),
        );
        let _ = RegCloseKey(hkey);
        status == ERROR_SUCCESS && val_type == REG_DWORD && data != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_machine_identity_does_not_panic() {
        let id = read_machine_identity();
        assert!(!id.product_name.is_empty());
    }

    #[test]
    fn centered_m3_window_dimensions_are_sane() {
        let rect = compute_centered_m3_window(920.0, 650.0);
        assert!(rect.width >= 680.0 && rect.width <= 920.0);
        assert!(rect.height >= 500.0 && rect.height <= 650.0);
        assert!(rect.x >= 0.0 && rect.y >= 0.0);
    }
}
