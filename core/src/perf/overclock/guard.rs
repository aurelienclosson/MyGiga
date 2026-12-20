//! Crash-safe overclocking boot sentinel (`%APPDATA%\MyGiga\oc_guard.lock`) preventing automatic
//! clock offset re-application after an unclean shutdown or driver TDR crash.

use super::{OcBootSafetyStatus, OverclockProfile};
use crate::perf::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct OcGuardRecord {
    pub pid: u32,
    pub boot_epoch_sec: u64,
    pub armed_at_unix_sec: u64,
    pub profile_summary: String,
    pub core_offset_mhz: i32,
    pub mem_offset_mhz: i32,
    pub cpu_max_freq_mhz: u32,
}

/// Returns the default path to `%APPDATA%\MyGiga\oc_guard.lock`.
pub fn oc_guard_file_path() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("MyGiga").join("oc_guard.lock")
}

fn current_unix_and_boot_epoch() -> (u64, u64) {
    let now_sec = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let uptime_sec = unsafe { GetTickCount64() / 1000 };
    let boot_epoch = now_sec.saturating_sub(uptime_sec);
    (now_sec, boot_epoch)
}

fn is_win32_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut exit_code = 0u32;
        let ok = GetExitCodeProcess(handle, &mut exit_code).is_ok();
        let _ = CloseHandle(handle);
        ok && exit_code == (STILL_ACTIVE.0 as u32)
    }
}

pub(crate) fn evaluate_oc_guard_at_path<F>(
    guard_path: &Path,
    current_pid: u32,
    current_boot_epoch_sec: u64,
    is_pid_alive: F,
) -> OcBootSafetyStatus
where
    F: Fn(u32) -> bool,
{
    let path_str = guard_path.to_string_lossy().to_string();
    if !guard_path.is_file() {
        return OcBootSafetyStatus {
            guard_file_path: path_str,
            guard_present: false,
            unclean_shutdown_detected: false,
            safe_to_auto_apply: true,
            previous_profile_summary: None,
            message_fr: "Aucun arrêt anormal détecté (sentinelle OC propre).".to_string(),
        };
    }

    let Ok(raw) = std::fs::read_to_string(guard_path) else {
        return OcBootSafetyStatus {
            guard_file_path: path_str,
            guard_present: true,
            unclean_shutdown_detected: true,
            safe_to_auto_apply: false,
            previous_profile_summary: None,
            message_fr:
                "Verrou oc_guard.lock illisible détecté : réapplication OC auto bloquée par sécurité."
                    .to_string(),
        };
    };

    let Ok(rec) = serde_json::from_str::<OcGuardRecord>(&raw) else {
        return OcBootSafetyStatus {
            guard_file_path: path_str,
            guard_present: true,
            unclean_shutdown_detected: true,
            safe_to_auto_apply: false,
            previous_profile_summary: None,
            message_fr:
                "Sentinelle oc_guard.lock corrompue détectée : réapplication OC auto bloquée."
                    .to_string(),
        };
    };

    let same_boot = current_boot_epoch_sec.abs_diff(rec.boot_epoch_sec) <= 10;
    if same_boot && (rec.pid == current_pid || is_pid_alive(rec.pid)) {
        return OcBootSafetyStatus {
            guard_file_path: path_str,
            guard_present: true,
            unclean_shutdown_detected: false,
            safe_to_auto_apply: true,
            previous_profile_summary: Some(rec.profile_summary.clone()),
            message_fr: format!("Session OC active surveillée ({}).", rec.profile_summary),
        };
    }

    OcBootSafetyStatus {
        guard_file_path: path_str,
        guard_present: true,
        unclean_shutdown_detected: true,
        safe_to_auto_apply: false,
        previous_profile_summary: Some(rec.profile_summary.clone()),
        message_fr: format!(
            "Arrêt brusque détecté lors du profil « {} » : overclocking non réappliqué automatiquement.",
            rec.profile_summary
        ),
    }
}

pub(crate) fn write_oc_guard_to_path(
    guard_path: &Path,
    profile: &OverclockProfile,
    pid: u32,
    now_sec: u64,
    boot_epoch_sec: u64,
) -> Result<()> {
    if let Some(parent) = guard_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let rec = OcGuardRecord {
        pid,
        boot_epoch_sec,
        armed_at_unix_sec: now_sec,
        profile_summary: profile.summary_fr(),
        core_offset_mhz: profile.gpu_core_offset_mhz,
        mem_offset_mhz: profile.gpu_mem_offset_mhz,
        cpu_max_freq_mhz: profile.cpu_max_freq_mhz,
    };
    let json = serde_json::to_string_pretty(&rec)?;
    std::fs::write(guard_path, json.as_bytes())?;
    Ok(())
}

/// Checks whether `%APPDATA%\MyGiga\oc_guard.lock` indicates a previous crash or unclean shutdown.
pub fn check_oc_boot_safety() -> OcBootSafetyStatus {
    let path = oc_guard_file_path();
    let (_, boot_epoch) = current_unix_and_boot_epoch();
    evaluate_oc_guard_at_path(&path, std::process::id(), boot_epoch, is_win32_pid_alive)
}

/// Arms `%APPDATA%\MyGiga\oc_guard.lock` before applying non-stock overclock offsets.
pub fn arm_oc_boot_guard(profile: &OverclockProfile) -> Result<PathBuf> {
    let path = oc_guard_file_path();
    let (now_sec, boot_epoch) = current_unix_and_boot_epoch();
    write_oc_guard_to_path(&path, profile, std::process::id(), now_sec, boot_epoch)?;
    Ok(path)
}

/// Disarms (removes) `%APPDATA%\MyGiga\oc_guard.lock` on clean exit or stock reset.
pub fn disarm_oc_boot_guard() -> Result<()> {
    let path = oc_guard_file_path();
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// Clears a previous crash-recovery sentinel after the user acknowledges it or resets to stock.
pub fn acknowledge_oc_crash_recovery() -> Result<()> {
    disarm_oc_boot_guard()
}
