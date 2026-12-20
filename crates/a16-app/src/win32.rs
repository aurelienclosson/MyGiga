//! Intégration Win32 native pour **MyGiga v2.0** : console CLI sans fenêtre parasite,
//! élévation UAC (`runas`), ouverture sécurisée de liens HTTPS officiels, mutex d'instance
//! unique avec réveil de fenêtre, centrage dans la zone de travail Windows et identité machine.

use anyhow::{bail, Result};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, HWND, RECT,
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
    FindWindowW, SetForegroundWindow, ShowWindow, SystemParametersInfoW, SPI_GETWORKAREA, SW_HIDE,
    SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

pub const WINDOW_TITLE: &str = "MyGiga";
pub const AUTOSTART_REG_NAME: &str = "MyGiga";

const SINGLE_INSTANCE_MUTEX: &str = "Local\\MyGiga_SingleInstance_v2";
const SINGLE_INSTANCE_WAKE_EVENT: &str = "Local\\MyGiga_WakeWindow_v2";

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Attache la console du processus parent (PowerShell / CMD) lorsque le binaire
/// `windows_subsystem = "windows"` est invoqué avec des options CLI (`--self-test`, etc.),
/// tout en préservant les pipes stdout/stderr existants en cas de redirection ou capture.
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

/// Relance l'exécutable courant en demandant l'élévation Administrateur (UAC `runas`),
/// en préservant tous les arguments de ligne de commande transmis.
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
        bail!("Échec ShellExecuteW(runas), code Win32={code}");
    }
}

/// Ouvre une URL officielle HTTPS dans le navigateur par défaut via `ShellExecuteW` (zéro console).
pub fn open_official_https_url(url: &str) -> Result<()> {
    if !url.starts_with("https://") {
        bail!("Seules les URL HTTPS officielles sont autorisées.");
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
        bail!(
            "Impossible d'ouvrir le navigateur (code {}).",
            hinst.0 as isize
        );
    }
}

/// Ramène la fenêtre principale MyGiga au premier plan via Win32 `HWND`.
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

/// Masque complètement la fenêtre principale dans la zone de notification (System Tray).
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

/// Calcule la position centrée et les dimensions de la fenêtre Material Design 3 (`800 × 580`)
/// dans la zone de travail Windows (au-dessus de la barre des tâches, compatible HiDPI).
pub fn compute_centered_m3_window(desired_w: f32, desired_h: f32) -> (egui::Pos2, egui::Vec2) {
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

            (egui::pos2(x, y), egui::vec2(final_w, final_h))
        } else {
            (egui::pos2(280.0, 160.0), egui::vec2(desired_w, desired_h))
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
        let (pos, size) = compute_centered_m3_window(920.0, 650.0);
        assert!(size.x >= 680.0 && size.x <= 920.0);
        assert!(size.y >= 500.0 && size.y <= 650.0);
        assert!(pos.x >= 0.0 && pos.y >= 0.0);
    }
}
