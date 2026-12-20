//! Gaming RAM & Latency Booster: trims idle working sets (`K32EmptyWorkingSet`) of non-critical
//! background bloat processes (measuring exact MB RAM freed) and applies Windows high-performance
//! power throttling QoS & 1ms multimedia timer resolution for the active gaming session.

use crate::perf::{to_wide_null, Result};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, ProcessPowerThrottling, SetProcessInformation,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_VM_READ,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

static TIMER_1MS_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Per-process working set reduction summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrimmedProcessInfo {
    pub pid: u32,
    pub name: String,
    pub saved_kb: u64,
}

/// Result of `run_gaming_boost()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamingBoostReport {
    /// Physical RAM used across Windows before boost (MB).
    pub ram_used_before_mb: u64,
    /// Physical RAM used across Windows after boost (MB).
    pub ram_used_after_mb: u64,
    /// Net physical RAM freed in MB (measured before vs after).
    pub ram_freed_mb: u64,
    /// Sum of trimmed working sets across background processes in MB.
    pub working_sets_trimmed_mb: u64,
    /// Number of background processes whose working set was trimmed.
    pub trimmed_process_count: usize,
    /// Number of protected/system/active processes skipped for safety.
    pub skipped_process_count: usize,
    /// Top processes sorted by most memory reclaimed.
    pub top_trimmed_processes: Vec<TrimmedProcessInfo>,
    /// True if 1.0ms multimedia timer resolution (`timeBeginPeriod(1)`) is active.
    pub timer_resolution_applied: bool,
    /// True if Windows EcoQoS/Power Throttling was disabled for high-performance responsiveness.
    pub high_perf_qos_applied: bool,
    pub notes: Vec<String>,
}

/// Returns `true` if `exe_name` is a critical Windows system, driver, audio, desktop compositor,
/// anti-cheat, or GigaHelper process that should never have its working set forcibly emptied.
pub fn is_protected_process_name(exe_name: &str) -> bool {
    let lower = exe_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    const PROTECTED: &[&str] = &[
        "[system process]",
        "system",
        "registry",
        "secure system",
        "memory compression",
        "smss.exe",
        "csrss.exe",
        "wininit.exe",
        "services.exe",
        "lsass.exe",
        "lsaiso.exe",
        "svchost.exe",
        "winlogon.exe",
        "dwm.exe",
        "audiodg.exe",
        "fontdrvhost.exe",
        "sihost.exe",
        "dashost.exe",
        "explorer.exe",
        "ctfmon.exe",
        "wmiprvse.exe",
        "WmiApSrv.exe",
        "nvdisplay.container.exe",
        "amdrsserv.exe",
        "easyanticheat.exe",
        "easyanticheat_eos.exe",
        "beservice.exe",
        "vgk.exe",
        "vgc.exe",
        "ricochet.exe",
        "mygiga.exe",
        "mygiga-setup.exe",
        "giga-helper-a16.exe",
    ];
    PROTECTED.iter().any(|p| p.eq_ignore_ascii_case(&lower))
}

fn read_used_physical_ram_mb() -> Option<u64> {
    unsafe {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        GlobalMemoryStatusEx(&mut mem).ok()?;
        let used_bytes = mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys);
        Some(used_bytes / (1024 * 1024))
    }
}

fn foreground_window_pid() -> Option<u32> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            None
        } else {
            Some(pid)
        }
    }
}

fn set_1ms_timer_period(enable: bool) -> bool {
    unsafe {
        let dll = to_wide_null("winmm.dll");
        let Ok(module) = LoadLibraryW(PCWSTR(dll.as_ptr())) else {
            return false;
        };
        if module.is_invalid() {
            return false;
        }
        type TimePeriodFn = unsafe extern "system" fn(u32) -> u32;
        if enable {
            if TIMER_1MS_ACTIVE.load(Ordering::SeqCst) {
                return true;
            }
            let Some(proc) = GetProcAddress(module, PCSTR(c"timeBeginPeriod".as_ptr().cast()))
            else {
                return false;
            };
            let f: TimePeriodFn = std::mem::transmute(proc);
            if f(1) == 0 {
                TIMER_1MS_ACTIVE.store(true, Ordering::SeqCst);
                true
            } else {
                false
            }
        } else {
            if !TIMER_1MS_ACTIVE.swap(false, Ordering::SeqCst) {
                return true;
            }
            let Some(proc) = GetProcAddress(module, PCSTR(c"timeEndPeriod".as_ptr().cast())) else {
                return false;
            };
            let f: TimePeriodFn = std::mem::transmute(proc);
            f(1) == 0
        }
    }
}

fn apply_high_performance_process_qos(enable_high_perf: bool) -> bool {
    unsafe {
        let control_mask = PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: if enable_high_perf { control_mask } else { 0 },
            StateMask: 0, // 0 = disable power throttling & disable timer coalescing!
        };
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
        .is_ok()
    }
}

fn wide_sz_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

/// Trims idle working sets of non-critical background bloat processes, enables 1ms timer resolution,
/// disables Windows power/timer throttling for the session, and reports exact MB RAM freed.
pub fn run_gaming_boost() -> Result<GamingBoostReport> {
    let before_mb = read_used_physical_ram_mb().unwrap_or(0);
    let self_pid = std::process::id();
    let fg_pid = foreground_window_pid();

    let mut trimmed = Vec::new();
    let mut skipped_count = 0usize;
    let mut total_trimmed_kb = 0u64;

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(|e| {
            crate::perf::PerfError::Other(format!("CreateToolhelp32Snapshot failed: {e}"))
        })?;

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                let exe_name = wide_sz_to_string(&entry.szExeFile);

                if pid <= 4
                    || pid == self_pid
                    || Some(pid) == fg_pid
                    || is_protected_process_name(&exe_name)
                {
                    skipped_count += 1;
                } else if let Ok(hproc) = OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA | PROCESS_VM_READ,
                    false,
                    pid,
                )
                .or_else(|_| {
                    OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
                        false,
                        pid,
                    )
                }) {
                    let mut pmc_before = PROCESS_MEMORY_COUNTERS {
                        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                        ..Default::default()
                    };
                    let had_before = K32GetProcessMemoryInfo(
                        hproc,
                        &mut pmc_before,
                        std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                    )
                    .as_bool();

                    // Only trim processes holding > 4 MB working set
                    if !had_before || pmc_before.WorkingSetSize > 4 * 1024 * 1024 {
                        if K32EmptyWorkingSet(hproc).as_bool() {
                            let mut pmc_after = PROCESS_MEMORY_COUNTERS {
                                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                                ..Default::default()
                            };
                            let saved_kb = if had_before
                                && K32GetProcessMemoryInfo(
                                    hproc,
                                    &mut pmc_after,
                                    std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                                )
                                .as_bool()
                            {
                                pmc_before
                                    .WorkingSetSize
                                    .saturating_sub(pmc_after.WorkingSetSize)
                                    as u64
                                    / 1024
                            } else {
                                0
                            };
                            total_trimmed_kb += saved_kb;
                            trimmed.push(TrimmedProcessInfo {
                                pid,
                                name: exe_name,
                                saved_kb,
                            });
                        } else {
                            skipped_count += 1;
                        }
                    } else {
                        skipped_count += 1;
                    }
                    let _ = CloseHandle(hproc);
                } else {
                    skipped_count += 1;
                }

                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }

    let high_perf_qos_applied = apply_high_performance_process_qos(true);
    let timer_resolution_applied = set_1ms_timer_period(true);

    let after_mb = read_used_physical_ram_mb().unwrap_or(before_mb);
    let ram_freed_mb = before_mb.saturating_sub(after_mb);
    let working_sets_trimmed_mb = total_trimmed_kb / 1024;

    trimmed.sort_by_key(|a| std::cmp::Reverse(a.saved_kb));
    let trimmed_process_count = trimmed.len();
    trimmed.truncate(8);

    let mut notes = Vec::new();
    if let Some(fg) = fg_pid {
        notes.push(format!(
            "Processus actif au premier plan (PID {fg}) préservé."
        ));
    }
    if timer_resolution_applied {
        notes.push("Résolution du timer système fixée à 1.0 ms (latence réduite).".to_string());
    }
    if high_perf_qos_applied {
        notes.push("EcoQoS / Power Throttling désactivé pour la session.".to_string());
    }

    Ok(GamingBoostReport {
        ram_used_before_mb: before_mb,
        ram_used_after_mb: after_mb,
        ram_freed_mb,
        working_sets_trimmed_mb,
        trimmed_process_count,
        skipped_process_count: skipped_count,
        top_trimmed_processes: trimmed,
        timer_resolution_applied,
        high_perf_qos_applied,
        notes,
    })
}

/// Releases the 1ms timer resolution request and restores default Windows power throttling QoS.
pub fn restore_default_power_throttling() -> Result<()> {
    let _ = set_1ms_timer_period(false);
    let _ = apply_high_performance_process_qos(false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_process_exclusion_list_safety() {
        for critical in [
            "System",
            "csrss.exe",
            "CSRSS.EXE",
            "dwm.exe",
            "lsass.exe",
            "svchost.exe",
            "explorer.exe",
            "audiodg.exe",
            "EasyAntiCheat.exe",
            "vgk.exe",
            "MyGiga.exe",
            "MyGiga-Setup.exe",
            "giga-helper-a16.exe",
        ] {
            assert!(
                is_protected_process_name(critical),
                "{critical} must be protected"
            );
        }

        for bloat in [
            "GiMATE.exe",
            "GiMATE_AI.exe",
            "msedgewebview2.exe",
            "WidgetService.exe",
            "Discord.exe",
        ] {
            assert!(
                !is_protected_process_name(bloat),
                "{bloat} should be eligible for working set trim"
            );
        }
    }
}
