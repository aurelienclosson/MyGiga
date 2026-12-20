//! Windows Registry & Task Scheduler operations for `MyGiga-Setup.exe`.
//!
//! Owns `AppsUseLightTheme` live OS theme polling, `UserGpuPreferences` (`GpuPreference=1;` Intel UHD
//! iGPU affinity), Windows 11 Installed Apps (`Uninstall\MyGiga`) registration & path-verified removal,
//! and battery-safe elevated `\MyGiga` Scheduled Task / `HKCU\...\Run` autostart registration.

use super::{
    hidden_command, normalize_path_for_compare, normalize_win32_path_string, to_wide_null,
};
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};

pub const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MyGiga";
pub const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const GPU_PREF_SUBKEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
pub const PERSONALIZE_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
pub const SCHTASK_NAME: &str = r"\MyGiga";
pub const LEGACY_SCHTASK_NAME: &str = r"\GigaHelperA16";
pub const RUN_VALUE_NAME: &str = "MyGiga";
pub const LEGACY_RUN_VALUE_NAME: &str = "GigaHelperA16";

fn reg_write_sz(hkey: HKEY, name: &str, value: &str) -> Result<()> {
    unsafe {
        let name_w = to_wide_null(name);
        let val_w = to_wide_null(value);
        let bytes = std::slice::from_raw_parts(val_w.as_ptr().cast::<u8>(), val_w.len() * 2);
        let status = RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, REG_SZ, Some(bytes));
        if status != ERROR_SUCCESS {
            bail!("RegSetValueExW({name}) a échoué (code {:?})", status);
        }
    }
    Ok(())
}

fn reg_write_dword(hkey: HKEY, name: &str, value: u32) -> Result<()> {
    unsafe {
        let name_w = to_wide_null(name);
        let bytes = value.to_le_bytes();
        let status = RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, REG_DWORD, Some(&bytes));
        if status != ERROR_SUCCESS {
            bail!("RegSetValueExW({name}) a échoué (code {:?})", status);
        }
    }
    Ok(())
}

fn reg_read_sz(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    unsafe {
        let wide_key = to_wide_null(subkey);
        let wide_val = to_wide_null(value_name);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(wide_key.as_ptr()), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }

        let mut val_type = REG_VALUE_TYPE::default();
        let mut byte_len = 0u32;
        if RegQueryValueExW(
            hkey,
            PCWSTR(wide_val.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut byte_len),
        ) != ERROR_SUCCESS
            || val_type != REG_SZ
            || byte_len < 2
        {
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
        let slice = std::slice::from_raw_parts(buf.as_ptr().cast::<u16>(), u16_len);
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let s = String::from_utf16_lossy(&slice[..end]).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

/// Reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`
/// (`1` = Light mode, `0` = Dark mode).
pub fn windows_uses_light_theme() -> bool {
    unsafe {
        let wide_key = to_wide_null(PERSONALIZE_SUBKEY);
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
        let mut buf = [0u8; 4];
        let mut len = 4u32;
        let q = RegQueryValueExW(
            hkey,
            PCWSTR(wide_val.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        );
        let _ = RegCloseKey(hkey);
        q == ERROR_SUCCESS && val_type == REG_DWORD && len == 4 && u32::from_le_bytes(buf) != 0
    }
}

/// Forces iGPU rendering affinity (`GpuPreference=1;` = Intel UHD minimum-power adapter)
/// in `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` for the specified executable path.
pub fn register_igpu_preference(exe_path: &Path) -> Result<()> {
    unsafe {
        let subkey_w = to_wide_null(GPU_PREF_SUBKEY);
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        if status != ERROR_SUCCESS {
            bail!(
                "Impossible d'ouvrir HKCU\\{} (code {:?})",
                GPU_PREF_SUBKEY,
                status
            );
        }
        let exe_str = normalize_win32_path_string(exe_path);
        let res = reg_write_sz(hkey, &exe_str, "GpuPreference=1;");
        let _ = RegCloseKey(hkey);
        res
    }
}

pub fn unregister_igpu_preference(exe_path: &Path) {
    unsafe {
        let subkey_w = to_wide_null(GPU_PREF_SUBKEY);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        ) == ERROR_SUCCESS
        {
            let exe_str = normalize_win32_path_string(exe_path);
            let val_w = to_wide_null(&exe_str);
            let _ = RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Exact Windows 11 Installed Apps metadata stored under `Software\Microsoft\Windows\CurrentVersion\Uninstall\MyGiga`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallRegistryMetadata {
    pub display_name: String,
    pub display_version: String,
    pub publisher: String,
    pub display_icon: String,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub estimated_size_kb: u32,
    pub no_modify: u32,
    pub no_repair: u32,
}

/// Writes the Windows 11 Installed Apps registry entry to `HKLM` (when Admin) or `HKCU` fallback.
pub fn write_uninstall_registry_entry(
    meta: &UninstallRegistryMetadata,
    prefer_hklm: bool,
) -> Result<&'static str> {
    if prefer_hklm && write_uninstall_to_hive(HKEY_LOCAL_MACHINE, meta).is_ok() {
        return Ok("HKLM");
    }
    write_uninstall_to_hive(HKEY_CURRENT_USER, meta)?;
    Ok("HKCU")
}

fn write_uninstall_to_hive(root: HKEY, meta: &UninstallRegistryMetadata) -> Result<()> {
    unsafe {
        let subkey_w = to_wide_null(UNINSTALL_SUBKEY);
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        if status != ERROR_SUCCESS {
            bail!(
                "RegCreateKeyExW({}) a échoué (code {:?})",
                UNINSTALL_SUBKEY,
                status
            );
        }

        let res = (|| -> Result<()> {
            reg_write_sz(hkey, "DisplayName", &meta.display_name)?;
            reg_write_sz(hkey, "DisplayVersion", &meta.display_version)?;
            reg_write_sz(hkey, "Publisher", &meta.publisher)?;
            reg_write_sz(hkey, "DisplayIcon", &meta.display_icon)?;
            reg_write_sz(hkey, "InstallLocation", &meta.install_location)?;
            reg_write_sz(hkey, "UninstallString", &meta.uninstall_string)?;
            reg_write_sz(hkey, "QuietUninstallString", &meta.quiet_uninstall_string)?;
            reg_write_dword(hkey, "EstimatedSize", meta.estimated_size_kb)?;
            reg_write_dword(hkey, "NoModify", meta.no_modify)?;
            reg_write_dword(hkey, "NoRepair", meta.no_repair)?;
            Ok(())
        })();

        let _ = RegCloseKey(hkey);
        res
    }
}

/// Removes `Uninstall\MyGiga` ONLY when its `InstallLocation` matches `expected_dir`.
pub fn remove_uninstall_registry_entry_matching(expected_dir: &Path) -> bool {
    let expected_norm = normalize_path_for_compare(expected_dir);
    let mut removed = false;
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if let Some(loc) = reg_read_sz(root, UNINSTALL_SUBKEY, "InstallLocation") {
            if normalize_path_for_compare(Path::new(&loc)) == expected_norm {
                unsafe {
                    let subkey_w = to_wide_null(UNINSTALL_SUBKEY);
                    if RegDeleteKeyW(root, PCWSTR(subkey_w.as_ptr())) == ERROR_SUCCESS {
                        removed = true;
                    }
                }
            }
        }
    }
    removed
}

/// Detects any registered `InstallLocation` from `HKLM` or `HKCU` (`Uninstall\MyGiga`).
pub fn detect_registered_install_location() -> Option<PathBuf> {
    reg_read_sz(HKEY_LOCAL_MACHINE, UNINSTALL_SUBKEY, "InstallLocation")
        .or_else(|| reg_read_sz(HKEY_CURRENT_USER, UNINSTALL_SUBKEY, "InstallLocation"))
        .map(PathBuf::from)
}

/// Registers UAC-free Windows autostart (`\MyGiga` elevated Scheduled Task when Admin, or `HKCU\...\Run` fallback).
pub fn register_autostart(installed_exe: &Path, is_admin: bool) -> Result<&'static str> {
    let exe_str = normalize_win32_path_string(installed_exe);
    if is_admin {
        let work_dir = installed_exe
            .parent()
            .map(normalize_win32_path_string)
            .unwrap_or_default();
        if register_elevated_scheduled_task(&exe_str, &work_dir).is_ok() {
            remove_hkcu_run_entry();
            return Ok("ScheduledTask(\\MyGiga)");
        }
    }

    unsafe {
        let subkey_w = to_wide_null(RUN_SUBKEY);
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        if status != ERROR_SUCCESS {
            bail!("Impossible d'ouvrir HKCU\\{RUN_SUBKEY} (code {:?})", status);
        }
        let cmd_line = format!("\"{exe_str}\" --minimized");
        let res = reg_write_sz(hkey, RUN_VALUE_NAME, &cmd_line);
        let _ = RegCloseKey(hkey);
        res?;
    }
    Ok("Registry(HKCU\\Run\\MyGiga)")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn register_elevated_scheduled_task(exe_str: &str, work_dir: &str) -> Result<()> {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>MyGiga — Démarrage automatique sans popup UAC (Gigabyte Gaming A16)</Description>
    <Author>MyGiga Project</Author>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{}"</Command>
      <Arguments>--minimized</Arguments>
      <WorkingDirectory>{}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>"#,
        xml_escape(exe_str),
        xml_escape(work_dir)
    );

    let xml_path = std::env::temp_dir().join(format!("mygiga_task_{}.xml", std::process::id()));
    let mut utf16_bytes = Vec::with_capacity(2 + xml.len() * 2);
    utf16_bytes.extend_from_slice(&[0xFF, 0xFE]);
    for u in xml.encode_utf16() {
        utf16_bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(&xml_path, utf16_bytes)?;

    let out = hidden_command("schtasks.exe")
        .args([
            "/Create",
            "/TN",
            SCHTASK_NAME,
            "/XML",
            &xml_path.to_string_lossy(),
            "/F",
        ])
        .output();
    let _ = fs::remove_file(&xml_path);

    if let Ok(o) = out {
        if o.status.success() {
            return Ok(());
        }
    }

    let tr = format!("\"{exe_str}\" --minimized");
    let fallback = hidden_command("schtasks.exe")
        .args([
            "/Create",
            "/TN",
            SCHTASK_NAME,
            "/TR",
            &tr,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/F",
        ])
        .output()?;

    if !fallback.status.success() {
        bail!(
            "schtasks /Create a échoué : {}",
            String::from_utf8_lossy(&fallback.stderr).trim()
        );
    }
    Ok(())
}

fn remove_hkcu_run_value(value_name: &str) {
    unsafe {
        let subkey_w = to_wide_null(RUN_SUBKEY);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        ) == ERROR_SUCCESS
        {
            let val_w = to_wide_null(value_name);
            let _ = RegDeleteValueW(hkey, PCWSTR(val_w.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn remove_hkcu_run_entry() {
    remove_hkcu_run_value(RUN_VALUE_NAME);
    remove_hkcu_run_value(LEGACY_RUN_VALUE_NAME);
}

/// Removes legacy `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GigaHelperA16` (and
/// `\GigaHelperA16` Scheduled Task when elevated) during upgrade/installation to MyGiga v2.0.
pub fn cleanup_legacy_gigahelper_autostart(is_admin: bool) {
    remove_hkcu_run_value(LEGACY_RUN_VALUE_NAME);
    if is_admin {
        let _ = hidden_command("schtasks.exe")
            .args(["/Delete", "/TN", LEGACY_SCHTASK_NAME, "/F"])
            .output();
    }
}

pub fn unregister_autostart(is_admin: bool) {
    remove_hkcu_run_entry();
    if is_admin {
        let _ = hidden_command("schtasks.exe")
            .args(["/Delete", "/TN", SCHTASK_NAME, "/F"])
            .output();
    }
}
