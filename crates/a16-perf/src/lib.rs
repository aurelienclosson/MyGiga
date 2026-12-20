//! `a16-perf`: Windows Performance Engine, Display/GPU Telemetry, Safe GPU/CPU Overclocking,
//! Signed Driver Inventory/Updater, No-UAC Elevated Startup & Anti-GiMATE Suite for **MyGiga v2.0**.

pub mod boost;
pub mod display;
pub mod drivers;
pub mod gimate;
pub mod gpu;
pub mod overclock;
pub mod power;

pub use boost::{
    restore_default_power_throttling, run_gaming_boost, GamingBoostReport, TrimmedProcessInfo,
};
pub use display::{
    apply_power_refresh_policy, get_internal_display_info, list_displays, set_max_hz, set_min_hz,
    set_refresh_rate, AutoRefreshPolicy, DisplayInfo,
};
pub use drivers::{
    check_driver_updates, check_driver_updates_cached, check_driver_updates_with_mode,
    compare_driver_versions, download_and_install_driver, download_https_with_progress,
    open_official_driver_url, parse_https_url, run_driver_install_blocking, scan_system_drivers,
    verify_authenticode_signature, AuthenticodeVerifyResult, DriverCategory, DriverCheckReport,
    DriverInstallProgress, DriverInstallResult, DriverInstallSource, DriverInstallStage,
    DriverInventory, DriverUpdateCandidate, DriverUpdateStatus, InstalledDriverInfo,
    GIGABYTE_A16_SUPPORT_URL, INTEL_DRIVERS_URL, NVIDIA_DRIVERS_URL,
};
pub use gimate::{
    audit_gimate, set_gimate_services_disabled, strip_gimate_from_layout_json,
    strip_gimate_from_layout_xml, unpin_gimate_permanently, GimateAudit, GimateProcessInfo,
    GimateRunEntry, GimateServiceInfo, GimateTaskInfo, LayoutXmlFinding, ServiceToggleReport,
    UnpinReport,
};
pub use gpu::{
    is_dgpu_sleeping, read_gpu_telemetry, GpuPowerState, GpuTelemetry, GpuTelemetrySource,
};
pub use overclock::{
    acknowledge_oc_crash_recovery, apply_overclock_profile, arm_oc_boot_guard,
    check_oc_boot_safety, disarm_oc_boot_guard, oc_guard_file_path, probe_overclock_capabilities,
    read_overclock_state, reset_overclock_to_stock, OcBootSafetyStatus, OverclockApplyReport,
    OverclockCapabilities, OverclockProfile, OverclockState, GPU_CORE_OFFSET_MAX_MHZ,
    GPU_CORE_OFFSET_MIN_MHZ, GPU_LOCKED_CLOCK_MAX_MHZ, GPU_LOCKED_CLOCK_MIN_MHZ,
    GPU_MEM_OFFSET_MAX_MHZ, GPU_MEM_OFFSET_MIN_MHZ,
};
pub use power::{
    apply_perf_preset, read_cpu_max_frequency_mhz, read_cpu_power_state, set_cpu_boost_mode,
    set_cpu_epp, set_cpu_max_frequency_mhz, set_processor_throttle_limits,
    unhide_processor_boost_setting, CpuBoostMode, CpuPowerState, PerfTuningPreset, PowerSource,
    GUID_PERFBOOSTMODE, GUID_PERFEPP, GUID_PROCFREQMAX, GUID_PROCFREQMAX1, GUID_PROCTHROTTLEMAX,
    GUID_PROCTHROTTLEMIN, GUID_SUB_PROCESSOR, MAX_CPU_FREQ_CAP_MHZ, MIN_CPU_FREQ_CAP_MHZ,
};

use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Win32 `CREATE_NO_WINDOW` process creation flag (`0x08000000`).
pub const CREATE_NO_WINDOW_FLAG: u32 = 0x08000000;

/// Crate-wide error type for `a16-perf`.
#[derive(Debug, thiserror::Error)]
pub enum PerfError {
    #[error("Action requires Administrator privileges (UAC): {0}")]
    AdminRequired(String),

    #[error("Win32 API error ({context}): code {code}")]
    Win32 { context: &'static str, code: u32 },

    #[error("Invalid parameter: {0}")]
    InvalidParameter(String),

    #[error("Display operation failed: {0}")]
    Display(String),

    #[error("GPU telemetry unavailable: {0}")]
    GpuUnavailable(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, PerfError>;

/// Centralized helper ensuring EVERY spawned subprocess sets `CREATE_NO_WINDOW` (`0x08000000`)
/// so console windows never flash.
pub(crate) fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(0x08000000);
    cmd
}

/// Returns `%APPDATA%\MyGiga` directory path for MyGiga v2.0 configuration & state persistence.
pub fn mygiga_appdata_dir() -> PathBuf {
    std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("MyGiga")
}

/// Checks whether the current process is running with elevated Administrator privileges.
pub fn is_elevated_admin() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut return_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut return_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// Returns `Some(true)` when running on AC power, `Some(false)` on battery, or `None` if unknown.
pub fn is_on_ac_power() -> Option<bool> {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok() {
            match status.ACLineStatus {
                1 => Some(true),
                0 => Some(false),
                _ => None,
            }
        } else {
            None
        }
    }
}

const HKCU_RUN_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

pub(crate) fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_hkcu_run_value(app_name: &str) -> Option<String> {
    unsafe {
        let subkey = to_wide_null(HKCU_RUN_PATH);
        let val_name = to_wide_null(app_name);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let mut val_type = REG_VALUE_TYPE::default();
        let mut buf = [0u8; 1024];
        let mut data_len = buf.len() as u32;
        let status = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut data_len),
        );
        let _ = RegCloseKey(hkey);
        if status != ERROR_SUCCESS || data_len < 2 {
            return None;
        }
        let u16s = std::slice::from_raw_parts(buf.as_ptr().cast::<u16>(), (data_len as usize) / 2);
        let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
        let s = String::from_utf16_lossy(&u16s[..end]).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

/// Checks whether an entry exists in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
/// OR as an active elevated Scheduled Task `\<app_name>`.
pub fn is_app_autostart_enabled(app_name: &str) -> bool {
    get_startup_status(app_name).enabled
}

/// Enables or disables Windows login autostart in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub fn set_app_autostart(app_name: &str, command_line: &str, enabled: bool) -> Result<()> {
    unsafe {
        let subkey = to_wide_null(HKCU_RUN_PATH);
        let val_name = to_wide_null(app_name);
        let mut hkey = HKEY::default();
        let open_res = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_READ,
            None,
            &mut hkey,
            None,
        );
        if open_res != ERROR_SUCCESS {
            return Err(PerfError::Win32 {
                context: "RegCreateKeyExW(HKCU\\Run)",
                code: open_res.0,
            });
        }

        let res = if enabled {
            let wide_cmd = to_wide_null(command_line);
            let bytes =
                std::slice::from_raw_parts(wide_cmd.as_ptr().cast::<u8>(), wide_cmd.len() * 2);
            RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes))
        } else {
            let del = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            if del.0 == 2 {
                ERROR_SUCCESS
            } else {
                del
            }
        };

        let _ = RegCloseKey(hkey);
        if res != ERROR_SUCCESS {
            return Err(PerfError::Win32 {
                context: "RegSetValueExW/RegDeleteValueW(HKCU\\Run)",
                code: res.0,
            });
        }
        Ok(())
    }
}

/// Windows startup registration mechanism used for **MyGiga**.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartupMethod {
    /// Autostart is disabled.
    Disabled,
    /// Elevated Scheduled Task (`\MyGiga`, `HighestAvailable` logon trigger, zero UAC prompt, battery-safe!).
    ElevatedScheduledTask,
    /// Non-admin fallback (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).
    RegistryRunFallback,
}

impl StartupMethod {
    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Disabled => "Désactivé",
            Self::ElevatedScheduledTask => "Tâche planifiée Admin (sans popup UAC)",
            Self::RegistryRunFallback => "Registre utilisateur (HKCU\\Run)",
        }
    }
}

/// Detailed startup state for `app_name` (e.g. `"MyGiga"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupStatus {
    pub enabled: bool,
    pub method: StartupMethod,
    pub task_name: String,
    pub command: Option<String>,
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Splits a raw `exe_or_command` string into `(exe_path, args)` for Task Scheduler `<Exec>` XML.
pub fn split_exe_and_args(exe_or_command: &str) -> (String, String) {
    let trimmed = exe_or_command.trim();
    if let Some(after_quote) = trimmed.strip_prefix('"') {
        if let Some(end_q) = after_quote.find('"') {
            let exe = after_quote[..end_q].trim().to_string();
            let args = after_quote[end_q + 1..].trim().to_string();
            return (exe, args);
        }
    }
    if std::path::Path::new(trimmed).exists() || trimmed.to_ascii_lowercase().ends_with(".exe") {
        return (trimmed.to_string(), String::new());
    }
    if let Some(exe_idx) = trimmed.to_ascii_lowercase().find(".exe ") {
        let split_at = exe_idx + 4;
        return (
            trimmed[..split_at].trim().to_string(),
            trimmed[split_at..].trim().to_string(),
        );
    }
    (trimmed.to_string(), String::new())
}

/// Generates a Windows Task Scheduler 1.2 XML definition for an interactive elevated (`HighestAvailable`)
/// logon task that ALSO runs cleanly on laptop battery power (`DisallowStartIfOnBatteries = false`,
/// `StopIfGoingOnBatteries = false`, `ExecutionTimeLimit = PT0S`).
pub fn build_elevated_logon_task_xml(exe_path: &str, arguments: &str) -> String {
    let cmd_escaped = xml_escape(exe_path);
    let args_tag = if arguments.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\n      <Arguments>{}</Arguments>",
            xml_escape(arguments.trim())
        )
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <GroupId>S-1-5-32-544</GroupId>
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
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{cmd_escaped}"</Command>{args_tag}
    </Exec>
  </Actions>
</Task>"#
    )
}

/// Queries whether `app_name` (e.g. `"MyGiga"`) is currently registered to start with Windows
/// via `\MyGiga` elevated Scheduled Task or `HKCU\...\Run`.
pub fn get_startup_status(app_name: &str) -> StartupStatus {
    let clean_name = app_name.trim().trim_start_matches('\\');
    let task_name = format!("\\{clean_name}");

    if let Ok(out) = hidden_command("schtasks")
        .args(["/Query", "/TN", &task_name, "/FO", "CSV", "/NH"])
        .output()
    {
        if out.status.success() {
            let line = String::from_utf8_lossy(&out.stdout);
            let lower = line.to_ascii_lowercase();
            let disabled = lower.contains("disabled") || lower.contains("sactiv");
            if !line.trim().is_empty() && !disabled {
                return StartupStatus {
                    enabled: true,
                    method: StartupMethod::ElevatedScheduledTask,
                    task_name,
                    command: None,
                };
            }
        }
    }

    if let Some(cmd) = read_hkcu_run_value(clean_name) {
        return StartupStatus {
            enabled: true,
            method: StartupMethod::RegistryRunFallback,
            task_name,
            command: Some(cmd),
        };
    }

    StartupStatus {
        enabled: false,
        method: StartupMethod::Disabled,
        task_name,
        command: None,
    }
}

/// Configures **MyGiga** startup with Windows:
/// - When Admin & `enabled == true`: creates an elevated (`HighestAvailable`, zero-UAC, battery-safe)
///   Scheduled Task `\<app_name>` (`CREATE_NO_WINDOW`) and removes any duplicate `HKCU\...\Run` entry.
/// - When non-Admin & `enabled == true`: falls back cleanly to `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
/// - When `enabled == false`: removes both the Scheduled Task (if permitted) and `HKCU\...\Run`.
pub fn set_elevated_startup_task(
    app_name: &str,
    exe_or_command: &str,
    enabled: bool,
) -> Result<StartupMethod> {
    let clean_name: String = app_name
        .trim()
        .trim_start_matches('\\')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' '))
        .collect();
    if clean_name.is_empty() {
        return Err(PerfError::InvalidParameter(
            "Nom de tâche de démarrage vide".to_string(),
        ));
    }
    let task_name = format!("\\{clean_name}");

    if !enabled {
        let _ = set_app_autostart(&clean_name, "", false);
        let _ = hidden_command("schtasks")
            .args(["/Delete", "/TN", &task_name, "/F"])
            .output();
        return Ok(StartupMethod::Disabled);
    }

    let (exe_path, args) = split_exe_and_args(exe_or_command);
    let formatted_run_cmd = if args.is_empty() {
        format!("\"{exe_path}\"")
    } else {
        format!("\"{exe_path}\" {args}")
    };

    if is_elevated_admin() {
        let xml_str = build_elevated_logon_task_xml(&exe_path, &args);
        // Write UTF-16LE with BOM so schtasks.exe XML parser accepts any Unicode path characters cleanly
        let mut utf16_bytes = vec![0xFFu8, 0xFEu8];
        for cu in xml_str.encode_utf16() {
            utf16_bytes.extend_from_slice(&cu.to_le_bytes());
        }
        let tmp_xml = std::env::temp_dir().join(format!(
            "mygiga_task_{}_{}.xml",
            clean_name.replace(' ', "_"),
            std::process::id()
        ));
        std::fs::write(&tmp_xml, &utf16_bytes)?;

        let create_out = hidden_command("schtasks")
            .args([
                "/Create",
                "/TN",
                &task_name,
                "/XML",
                &tmp_xml.to_string_lossy(),
                "/F",
            ])
            .output();
        let _ = std::fs::remove_file(&tmp_xml);

        match create_out {
            Ok(o) if o.status.success() => {
                // Remove any duplicate HKCU\Run entry so Windows doesn't launch twice
                let _ = set_app_autostart(&clean_name, "", false);
                return Ok(StartupMethod::ElevatedScheduledTask);
            }
            _ => {
                // Fallback to direct schtasks /SC ONLOGON /RL HIGHEST
                if let Ok(o2) = hidden_command("schtasks")
                    .args([
                        "/Create",
                        "/TN",
                        &task_name,
                        "/TR",
                        &formatted_run_cmd,
                        "/SC",
                        "ONLOGON",
                        "/RL",
                        "HIGHEST",
                        "/F",
                    ])
                    .output()
                {
                    if o2.status.success() {
                        let _ = set_app_autostart(&clean_name, "", false);
                        return Ok(StartupMethod::ElevatedScheduledTask);
                    }
                }
            }
        }
    }

    // Non-admin (or Task Scheduler policy blocked): clean HKCU\Run fallback
    set_app_autostart(&clean_name, &formatted_run_cmd, true)?;
    Ok(StartupMethod::RegistryRunFallback)
}

/// Combined read-only performance, OC, driver & GiMATE diagnostic snapshot (ideal for `--self-test` and UI startup).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerfSnapshot {
    pub is_admin: bool,
    pub on_ac_power: Option<bool>,
    pub startup: StartupStatus,
    pub cpu_power: std::result::Result<CpuPowerState, String>,
    pub internal_display: std::result::Result<DisplayInfo, String>,
    pub gpu: GpuTelemetry,
    pub overclock: OverclockState,
    pub drivers: std::result::Result<DriverInventory, String>,
    pub gimate: GimateAudit,
}

/// Collects a read-only diagnostic snapshot of CPU boost/EPP/freq, internal display Hz, dGPU telemetry,
/// RTX 5060 OC capabilities, live `GA6CVH` driver inventory, startup status, and GiMATE audit.
pub fn collect_perf_snapshot(allow_wake_gpu: bool) -> PerfSnapshot {
    PerfSnapshot {
        is_admin: is_elevated_admin(),
        on_ac_power: is_on_ac_power(),
        startup: get_startup_status("MyGiga"),
        cpu_power: read_cpu_power_state().map_err(|e| e.to_string()),
        internal_display: get_internal_display_info().map_err(|e| e.to_string()),
        gpu: read_gpu_telemetry(allow_wake_gpu),
        overclock: read_overclock_state(allow_wake_gpu),
        drivers: scan_system_drivers().map_err(|e| e.to_string()),
        gimate: audit_gimate(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevated_task_xml_generation_is_battery_safe_and_highest_runlevel() {
        let (exe, args) = split_exe_and_args(r#""C:\Program Files\MyGiga\MyGiga.exe" --minimized"#);
        assert_eq!(exe, r"C:\Program Files\MyGiga\MyGiga.exe");
        assert_eq!(args, "--minimized");

        let xml = build_elevated_logon_task_xml(&exe, &args);
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains(r#"<Command>"C:\Program Files\MyGiga\MyGiga.exe"</Command>"#));
        assert!(xml.contains("<Arguments>--minimized</Arguments>"));
    }

    #[test]
    fn collect_perf_snapshot_serializes_cleanly_to_json() {
        let snap = collect_perf_snapshot(false);
        assert!(snap.cpu_power.is_ok());
        assert!(snap.internal_display.is_ok());
        assert!(snap.drivers.is_ok());
        let json = serde_json::to_string_pretty(&snap).expect("PerfSnapshot JSON serialize");
        assert!(json.contains("active_scheme_guid"));
        assert!(json.contains("supported_hz"));
        assert!(json.contains("overclock"));
        assert!(json.contains("drivers"));
    }
}
