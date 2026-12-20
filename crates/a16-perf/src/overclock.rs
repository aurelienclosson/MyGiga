//! Safe GPU (NVIDIA RTX 5060 via dynamic `nvml.dll`) & CPU (`powrprof` `PROCFREQMAX` / Boost / EPP)
//! Overclocking Engine with Crash-Safe Boot Sentinel (`%APPDATA%\MyGiga\oc_guard.lock`).

use crate::gpu::{is_dgpu_sleeping, read_gpu_telemetry, GpuPowerState};
use crate::power::{
    read_cpu_power_state, set_cpu_boost_mode, set_cpu_epp, set_cpu_max_frequency_mhz, CpuBoostMode,
    CpuPowerState, PowerSource, MAX_CPU_FREQ_CAP_MHZ, MIN_CPU_FREQ_CAP_MHZ,
};
use crate::{is_elevated_admin, to_wide_null, PerfError, Result};
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HMODULE, STILL_ACTIVE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Safe minimum GPU Core VF clock offset in MHz (`-200 MHz` underclock / efficiency).
pub const GPU_CORE_OFFSET_MIN_MHZ: i32 = -200;
/// Safe maximum GPU Core VF clock offset in MHz (`+250 MHz` RTX 5060 mobile safe ceiling).
pub const GPU_CORE_OFFSET_MAX_MHZ: i32 = 250;

/// Safe minimum GPU VRAM VF clock offset in MHz (`-500 MHz`).
pub const GPU_MEM_OFFSET_MIN_MHZ: i32 = -500;
/// Safe maximum GPU VRAM VF clock offset in MHz (`+1000 MHz`).
pub const GPU_MEM_OFFSET_MAX_MHZ: i32 = 1000;

/// Safe minimum locked GPU Core clock in MHz.
pub const GPU_LOCKED_CLOCK_MIN_MHZ: u32 = 210;
/// Safe maximum locked GPU Core clock in MHz.
pub const GPU_LOCKED_CLOCK_MAX_MHZ: u32 = 3100;

const NVML_CLOCK_GRAPHICS: c_uint = 0;
const NVML_CLOCK_MEM: c_uint = 2;
const NVML_PSTATE_0: c_uint = 0;

/// Hardware & driver overclocking capabilities probed on this laptop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverclockCapabilities {
    pub gpu_name: String,
    pub nvml_available: bool,
    pub gpu_core_offset_supported: bool,
    pub gpu_mem_offset_supported: bool,
    pub gpu_locked_clocks_supported: bool,
    pub driver_core_offset_range_mhz: (i32, i32),
    pub driver_mem_offset_range_mhz: (i32, i32),
    pub safe_core_offset_range_mhz: (i32, i32),
    pub safe_mem_offset_range_mhz: (i32, i32),
    pub max_graphics_clock_mhz: Option<u32>,
    pub max_mem_clock_mhz: Option<u32>,
    pub power_limit_min_watts: Option<f32>,
    pub power_limit_default_watts: Option<f32>,
    pub power_limit_max_watts: Option<f32>,
    pub cpu_freq_cap_supported: bool,
    pub safe_cpu_freq_cap_range_mhz: (u32, u32),
    pub is_admin: bool,
    pub notes: Vec<String>,
}

/// User-configured GPU + CPU overclocking / undervolting-cap profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverclockProfile {
    /// RTX 5060 Core Clock VF Offset (`-200..=+250 MHz`, `0` = stock).
    pub gpu_core_offset_mhz: i32,
    /// RTX 5060 Memory Clock VF Offset (`-500..=+1000 MHz`, `0` = stock).
    pub gpu_mem_offset_mhz: i32,
    /// Optional GPU Core Clock lock `(min_mhz, max_mhz)` (`None` = unlocked dynamic boost).
    pub gpu_locked_core_range_mhz: Option<(u32, u32)>,
    /// Optional CPU Boost Mode override (`Disabled`, `EfficientAggressive`, `Aggressive`, ...).
    pub cpu_boost_mode: Option<CpuBoostMode>,
    /// CPU Maximum Frequency cap via `PROCFREQMAX` (`0` = uncapped, or `2000..=4800 MHz`).
    pub cpu_max_freq_mhz: u32,
    /// Optional CPU Energy Performance Preference (`0..=100`).
    pub cpu_epp: Option<u32>,
    /// Power source target (`Ac`, `Dc`, or `Both`).
    pub power_source: PowerSource,
}

impl Default for OverclockProfile {
    fn default() -> Self {
        Self::stock()
    }
}

impl OverclockProfile {
    /// Factory stock profile (`0 MHz` GPU core/mem offsets, unlocked GPU clocks, uncapped `0 MHz` CPU freq).
    pub fn stock() -> Self {
        Self {
            gpu_core_offset_mhz: 0,
            gpu_mem_offset_mhz: 0,
            gpu_locked_core_range_mhz: None,
            cpu_boost_mode: None,
            cpu_max_freq_mhz: 0,
            cpu_epp: None,
            power_source: PowerSource::Ac,
        }
    }

    /// Returns `true` if GPU offsets/locks and CPU frequency cap are all at factory stock defaults.
    pub fn is_stock(&self) -> bool {
        self.gpu_core_offset_mhz == 0
            && self.gpu_mem_offset_mhz == 0
            && self.gpu_locked_core_range_mhz.is_none()
            && self.cpu_max_freq_mhz == 0
    }

    /// Validates all profile values against MyGiga's hardware-safe envelopes before touching NVML/`powrprof`.
    pub fn validate(&self) -> Result<()> {
        if !(GPU_CORE_OFFSET_MIN_MHZ..=GPU_CORE_OFFSET_MAX_MHZ).contains(&self.gpu_core_offset_mhz)
        {
            return Err(PerfError::InvalidParameter(format!(
                "Offset Core GPU hors plage sécurisée ({GPU_CORE_OFFSET_MIN_MHZ}..=+{GPU_CORE_OFFSET_MAX_MHZ} MHz) : {} MHz",
                self.gpu_core_offset_mhz
            )));
        }
        if !(GPU_MEM_OFFSET_MIN_MHZ..=GPU_MEM_OFFSET_MAX_MHZ).contains(&self.gpu_mem_offset_mhz) {
            return Err(PerfError::InvalidParameter(format!(
                "Offset VRAM GPU hors plage sécurisée ({GPU_MEM_OFFSET_MIN_MHZ}..=+{GPU_MEM_OFFSET_MAX_MHZ} MHz) : {} MHz",
                self.gpu_mem_offset_mhz
            )));
        }
        if let Some((min_clk, max_clk)) = self.gpu_locked_core_range_mhz {
            if min_clk < GPU_LOCKED_CLOCK_MIN_MHZ
                || max_clk > GPU_LOCKED_CLOCK_MAX_MHZ
                || min_clk > max_clk
            {
                return Err(PerfError::InvalidParameter(format!(
                    "Plage de verrouillage horloge GPU invalide : {min_clk}..={max_clk} MHz (attendu {GPU_LOCKED_CLOCK_MIN_MHZ}..={GPU_LOCKED_CLOCK_MAX_MHZ} MHz)"
                )));
            }
        }
        if self.cpu_max_freq_mhz != 0
            && !(MIN_CPU_FREQ_CAP_MHZ..=MAX_CPU_FREQ_CAP_MHZ).contains(&self.cpu_max_freq_mhz)
        {
            return Err(PerfError::InvalidParameter(format!(
                "Plafond fréquence CPU hors plage sécurisée (0 ou {MIN_CPU_FREQ_CAP_MHZ}..={MAX_CPU_FREQ_CAP_MHZ} MHz) : {} MHz",
                self.cpu_max_freq_mhz
            )));
        }
        if let Some(epp) = self.cpu_epp {
            if epp > 100 {
                return Err(PerfError::InvalidParameter(format!(
                    "EPP doit être compris entre 0 et 100 %, reçu {epp}"
                )));
            }
        }
        Ok(())
    }

    pub fn summary_fr(&self) -> String {
        let lock_str = match self.gpu_locked_core_range_mhz {
            Some((lo, hi)) => format!(", Lock {lo}-{hi} MHz"),
            None => String::new(),
        };
        let cpu_cap = if self.cpu_max_freq_mhz == 0 {
            "Illimité".to_string()
        } else {
            format!("{} MHz", self.cpu_max_freq_mhz)
        };
        format!(
            "GPU Core {:+} MHz, VRAM {:+} MHz{} • CPU Max {}",
            self.gpu_core_offset_mhz, self.gpu_mem_offset_mhz, lock_str, cpu_cap
        )
    }
}

/// Crash-safe boot sentinel status (`%APPDATA%\MyGiga\oc_guard.lock`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcBootSafetyStatus {
    pub guard_file_path: String,
    pub guard_present: bool,
    pub unclean_shutdown_detected: bool,
    pub safe_to_auto_apply: bool,
    pub previous_profile_summary: Option<String>,
    pub message_fr: String,
}

/// Live readback of GPU & CPU overclocking state, clocks, power limits, and crash-guard status.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverclockState {
    pub capabilities: OverclockCapabilities,
    pub gpu_sleeping: bool,
    pub current_gpu_core_offset_mhz: i32,
    pub current_gpu_mem_offset_mhz: i32,
    pub live_gpu_core_clock_mhz: Option<u32>,
    pub live_gpu_mem_clock_mhz: Option<u32>,
    pub live_gpu_power_watts: Option<f32>,
    pub live_gpu_power_limit_watts: Option<f32>,
    pub cpu_power: Option<CpuPowerState>,
    pub boot_guard: OcBootSafetyStatus,
}

/// Report returned after applying or resetting an `OverclockProfile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverclockApplyReport {
    pub gpu_applied: bool,
    pub cpu_applied: bool,
    pub readback_core_offset_mhz: i32,
    pub readback_mem_offset_mhz: i32,
    pub readback_cpu_max_freq_mhz: u32,
    pub guard_armed: bool,
    pub summary_fr: String,
    pub warnings: Vec<String>,
}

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

// --- Dynamic NVML Overclocking Bindings ---

type NvmlDevice = *mut c_void;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct NvmlClockOffsetV1 {
    version: u32,
    clock_type: c_uint,
    pstate: c_uint,
    clock_offset_mhz: c_int,
    min_clock_offset_mhz: c_int,
    max_clock_offset_mhz: c_int,
}

impl NvmlClockOffsetV1 {
    fn new(clock_type: c_uint, pstate: c_uint, offset_mhz: c_int) -> Self {
        let version = (std::mem::size_of::<Self>() as u32) | (1u32 << 24);
        Self {
            version,
            clock_type,
            pstate,
            clock_offset_mhz: offset_mhz,
            min_clock_offset_mhz: 0,
            max_clock_offset_mhz: 0,
        }
    }
}

struct NvmlOcApi {
    _module: HMODULE,
    init_v2: unsafe extern "C" fn() -> c_int,
    shutdown: unsafe extern "C" fn() -> c_int,
    device_get_count_v2: unsafe extern "C" fn(*mut c_uint) -> c_int,
    device_get_handle_by_index_v2: unsafe extern "C" fn(c_uint, *mut NvmlDevice) -> c_int,
    device_get_name: unsafe extern "C" fn(NvmlDevice, *mut c_char, c_uint) -> c_int,
    device_get_max_clock_info:
        Option<unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> c_int>,
    device_get_power_limit_constraints:
        Option<unsafe extern "C" fn(NvmlDevice, *mut c_uint, *mut c_uint) -> c_int>,
    device_get_power_default_limit: Option<unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> c_int>,
    // Modern R555+/R617 Blackwell ClockOffsets v1 API
    device_get_clock_offsets:
        Option<unsafe extern "C" fn(NvmlDevice, *mut NvmlClockOffsetV1) -> c_int>,
    device_set_clock_offsets:
        Option<unsafe extern "C" fn(NvmlDevice, *const NvmlClockOffsetV1) -> c_int>,
    // Direct VF Offset APIs
    device_get_gpc_clk_vf_offset: Option<unsafe extern "C" fn(NvmlDevice, *mut c_int) -> c_int>,
    device_set_gpc_clk_vf_offset: Option<unsafe extern "C" fn(NvmlDevice, c_int) -> c_int>,
    device_get_gpc_clk_min_max_vf_offset:
        Option<unsafe extern "C" fn(NvmlDevice, *mut c_int, *mut c_int) -> c_int>,
    device_get_mem_clk_vf_offset: Option<unsafe extern "C" fn(NvmlDevice, *mut c_int) -> c_int>,
    device_set_mem_clk_vf_offset: Option<unsafe extern "C" fn(NvmlDevice, c_int) -> c_int>,
    device_get_mem_clk_min_max_vf_offset:
        Option<unsafe extern "C" fn(NvmlDevice, *mut c_int, *mut c_int) -> c_int>,
    // Locked Clocks APIs
    device_set_gpu_locked_clocks: Option<unsafe extern "C" fn(NvmlDevice, c_uint, c_uint) -> c_int>,
    device_reset_gpu_locked_clocks: Option<unsafe extern "C" fn(NvmlDevice) -> c_int>,
    device_reset_memory_locked_clocks: Option<unsafe extern "C" fn(NvmlDevice) -> c_int>,
}

unsafe impl Send for NvmlOcApi {}
unsafe impl Sync for NvmlOcApi {}

static NVML_OC_CACHE: OnceLock<Option<NvmlOcApi>> = OnceLock::new();

unsafe fn load_sym<T>(module: HMODULE, sym: &[u8]) -> Option<T> {
    let p = GetProcAddress(module, PCSTR(sym.as_ptr()))?;
    Some(std::mem::transmute_copy(&p))
}

fn get_nvml_oc() -> Option<&'static NvmlOcApi> {
    NVML_OC_CACHE
        .get_or_init(|| unsafe {
            let candidates = [
                r"C:\Windows\System32\nvml.dll",
                r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
            ];
            for path_str in candidates {
                if !Path::new(path_str).is_file() {
                    continue;
                }
                let wide = to_wide_null(path_str);
                let Ok(module) = LoadLibraryW(PCWSTR(wide.as_ptr())) else {
                    continue;
                };
                if module.is_invalid() {
                    continue;
                }
                let Some(init_v2) = load_sym(module, b"nvmlInit_v2\0") else {
                    continue;
                };
                let Some(shutdown) = load_sym(module, b"nvmlShutdown\0") else {
                    continue;
                };
                let Some(device_get_count_v2) = load_sym(module, b"nvmlDeviceGetCount_v2\0") else {
                    continue;
                };
                let Some(device_get_handle_by_index_v2) =
                    load_sym(module, b"nvmlDeviceGetHandleByIndex_v2\0")
                else {
                    continue;
                };
                let Some(device_get_name) = load_sym(module, b"nvmlDeviceGetName\0") else {
                    continue;
                };

                return Some(NvmlOcApi {
                    _module: module,
                    init_v2,
                    shutdown,
                    device_get_count_v2,
                    device_get_handle_by_index_v2,
                    device_get_name,
                    device_get_max_clock_info: load_sym(module, b"nvmlDeviceGetMaxClockInfo\0"),
                    device_get_power_limit_constraints: load_sym(
                        module,
                        b"nvmlDeviceGetPowerManagementLimitConstraints\0",
                    ),
                    device_get_power_default_limit: load_sym(
                        module,
                        b"nvmlDeviceGetPowerManagementDefaultLimit\0",
                    ),
                    device_get_clock_offsets: load_sym(module, b"nvmlDeviceGetClockOffsets\0"),
                    device_set_clock_offsets: load_sym(module, b"nvmlDeviceSetClockOffsets\0"),
                    device_get_gpc_clk_vf_offset: load_sym(
                        module,
                        b"nvmlDeviceGetGpcClkVfOffset\0",
                    ),
                    device_set_gpc_clk_vf_offset: load_sym(
                        module,
                        b"nvmlDeviceSetGpcClkVfOffset\0",
                    ),
                    device_get_gpc_clk_min_max_vf_offset: load_sym(
                        module,
                        b"nvmlDeviceGetGpcClkMinMaxVfOffset\0",
                    ),
                    device_get_mem_clk_vf_offset: load_sym(
                        module,
                        b"nvmlDeviceGetMemClkVfOffset\0",
                    ),
                    device_set_mem_clk_vf_offset: load_sym(
                        module,
                        b"nvmlDeviceSetMemClkVfOffset\0",
                    ),
                    device_get_mem_clk_min_max_vf_offset: load_sym(
                        module,
                        b"nvmlDeviceGetMemClkMinMaxVfOffset\0",
                    ),
                    device_set_gpu_locked_clocks: load_sym(
                        module,
                        b"nvmlDeviceSetGpuLockedClocks\0",
                    ),
                    device_reset_gpu_locked_clocks: load_sym(
                        module,
                        b"nvmlDeviceResetGpuLockedClocks\0",
                    ),
                    device_reset_memory_locked_clocks: load_sym(
                        module,
                        b"nvmlDeviceResetMemoryLockedClocks\0",
                    ),
                });
            }
            None
        })
        .as_ref()
}

unsafe fn read_nvml_core_offset_and_bounds(
    api: &NvmlOcApi,
    dev: NvmlDevice,
) -> Option<(i32, i32, i32)> {
    // 1. Try modern Blackwell/Ada `nvmlDeviceGetClockOffsets` (`P0`, `GRAPHICS`)
    if let Some(get_offsets) = api.device_get_clock_offsets {
        let mut info = NvmlClockOffsetV1::new(NVML_CLOCK_GRAPHICS, NVML_PSTATE_0, 0);
        if get_offsets(dev, &mut info) == 0 {
            return Some((
                info.clock_offset_mhz,
                info.min_clock_offset_mhz,
                info.max_clock_offset_mhz,
            ));
        }
    }
    // 2. Fallback to `nvmlDeviceGetGpcClkVfOffset` + `nvmlDeviceGetGpcClkMinMaxVfOffset`
    if let Some(get_vf) = api.device_get_gpc_clk_vf_offset {
        let mut cur: c_int = 0;
        if get_vf(dev, &mut cur) == 0 {
            let mut min_v: c_int = GPU_CORE_OFFSET_MIN_MHZ;
            let mut max_v: c_int = GPU_CORE_OFFSET_MAX_MHZ;
            if let Some(get_mm) = api.device_get_gpc_clk_min_max_vf_offset {
                let _ = get_mm(dev, &mut min_v, &mut max_v);
            }
            return Some((cur, min_v, max_v));
        }
    }
    None
}

unsafe fn read_nvml_mem_offset_and_bounds(
    api: &NvmlOcApi,
    dev: NvmlDevice,
) -> Option<(i32, i32, i32)> {
    if let Some(get_offsets) = api.device_get_clock_offsets {
        let mut info = NvmlClockOffsetV1::new(NVML_CLOCK_MEM, NVML_PSTATE_0, 0);
        if get_offsets(dev, &mut info) == 0 {
            return Some((
                info.clock_offset_mhz,
                info.min_clock_offset_mhz,
                info.max_clock_offset_mhz,
            ));
        }
    }
    if let Some(get_vf) = api.device_get_mem_clk_vf_offset {
        let mut cur: c_int = 0;
        if get_vf(dev, &mut cur) == 0 {
            let mut min_v: c_int = GPU_MEM_OFFSET_MIN_MHZ;
            let mut max_v: c_int = GPU_MEM_OFFSET_MAX_MHZ;
            if let Some(get_mm) = api.device_get_mem_clk_min_max_vf_offset {
                let _ = get_mm(dev, &mut min_v, &mut max_v);
            }
            return Some((cur, min_v, max_v));
        }
    }
    None
}

unsafe fn write_nvml_core_offset(
    api: &NvmlOcApi,
    dev: NvmlDevice,
    offset_mhz: i32,
) -> std::result::Result<(), c_int> {
    let mut last_err = -1;
    if let Some(set_offsets) = api.device_set_clock_offsets {
        let req = NvmlClockOffsetV1::new(NVML_CLOCK_GRAPHICS, NVML_PSTATE_0, offset_mhz);
        let rc = set_offsets(dev, &req);
        if rc == 0 {
            if offset_mhz == 0 {
                // Best-effort clear intermediate P3/P4 states on stock reset
                for ps in [3u32, 4u32] {
                    let r = NvmlClockOffsetV1::new(NVML_CLOCK_GRAPHICS, ps, 0);
                    let _ = set_offsets(dev, &r);
                }
            }
            return Ok(());
        }
        last_err = rc;
    }
    if let Some(set_vf) = api.device_set_gpc_clk_vf_offset {
        let rc = set_vf(dev, offset_mhz);
        if rc == 0 {
            return Ok(());
        }
        last_err = rc;
    }
    Err(last_err)
}

unsafe fn write_nvml_mem_offset(
    api: &NvmlOcApi,
    dev: NvmlDevice,
    offset_mhz: i32,
) -> std::result::Result<(), c_int> {
    let mut last_err = -1;
    if let Some(set_offsets) = api.device_set_clock_offsets {
        let req = NvmlClockOffsetV1::new(NVML_CLOCK_MEM, NVML_PSTATE_0, offset_mhz);
        let rc = set_offsets(dev, &req);
        if rc == 0 {
            if offset_mhz == 0 {
                for ps in [3u32, 4u32] {
                    let r = NvmlClockOffsetV1::new(NVML_CLOCK_MEM, ps, 0);
                    let _ = set_offsets(dev, &r);
                }
            }
            return Ok(());
        }
        last_err = rc;
    }
    if let Some(set_vf) = api.device_set_mem_clk_vf_offset {
        let rc = set_vf(dev, offset_mhz);
        if rc == 0 {
            return Ok(());
        }
        last_err = rc;
    }
    Err(last_err)
}

/// Probes GPU & CPU overclocking capabilities and current NVML offset readouts (`read-only`).
pub fn probe_overclock_capabilities() -> OverclockCapabilities {
    let (caps, _, _) = probe_nvml_oc_internal(true);
    caps
}

fn probe_nvml_oc_internal(allow_wake_gpu: bool) -> (OverclockCapabilities, i32, i32) {
    let is_admin = is_elevated_admin();
    let cpu_freq_cap_supported = read_cpu_power_state().is_ok();
    let mut notes = Vec::new();

    if !allow_wake_gpu && is_dgpu_sleeping() == GpuPowerState::SleepingD3 {
        let gpu_telem = read_gpu_telemetry(false);
        notes.push(
            "dGPU en veille Eco D3cold (0W) : lecture NVML différée pour préserver la batterie."
                .to_string(),
        );
        return (
            OverclockCapabilities {
                gpu_name: gpu_telem.name,
                nvml_available: get_nvml_oc().is_some(),
                gpu_core_offset_supported: true,
                gpu_mem_offset_supported: true,
                gpu_locked_clocks_supported: true,
                driver_core_offset_range_mhz: (GPU_CORE_OFFSET_MIN_MHZ, GPU_CORE_OFFSET_MAX_MHZ),
                driver_mem_offset_range_mhz: (GPU_MEM_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ),
                safe_core_offset_range_mhz: (GPU_CORE_OFFSET_MIN_MHZ, GPU_CORE_OFFSET_MAX_MHZ),
                safe_mem_offset_range_mhz: (GPU_MEM_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ),
                max_graphics_clock_mhz: None,
                max_mem_clock_mhz: None,
                power_limit_min_watts: None,
                power_limit_default_watts: None,
                power_limit_max_watts: None,
                cpu_freq_cap_supported,
                safe_cpu_freq_cap_range_mhz: (MIN_CPU_FREQ_CAP_MHZ, MAX_CPU_FREQ_CAP_MHZ),
                is_admin,
                notes,
            },
            0,
            0,
        );
    }

    let Some(api) = get_nvml_oc() else {
        notes.push("Bibliothèque nvml.dll introuvable : seul le réglage fréquence/Boost CPU est disponible.".to_string());
        return (
            OverclockCapabilities {
                gpu_name: "GPU non détecté".to_string(),
                nvml_available: false,
                gpu_core_offset_supported: false,
                gpu_mem_offset_supported: false,
                gpu_locked_clocks_supported: false,
                driver_core_offset_range_mhz: (0, 0),
                driver_mem_offset_range_mhz: (0, 0),
                safe_core_offset_range_mhz: (GPU_CORE_OFFSET_MIN_MHZ, GPU_CORE_OFFSET_MAX_MHZ),
                safe_mem_offset_range_mhz: (GPU_MEM_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ),
                max_graphics_clock_mhz: None,
                max_mem_clock_mhz: None,
                power_limit_min_watts: None,
                power_limit_default_watts: None,
                power_limit_max_watts: None,
                cpu_freq_cap_supported,
                safe_cpu_freq_cap_range_mhz: (MIN_CPU_FREQ_CAP_MHZ, MAX_CPU_FREQ_CAP_MHZ),
                is_admin,
                notes,
            },
            0,
            0,
        );
    };

    unsafe {
        if (api.init_v2)() != 0 {
            notes.push("Échec initialisation NVML.".to_string());
            return (
                OverclockCapabilities {
                    gpu_name: "NVIDIA GPU".to_string(),
                    nvml_available: false,
                    gpu_core_offset_supported: false,
                    gpu_mem_offset_supported: false,
                    gpu_locked_clocks_supported: false,
                    driver_core_offset_range_mhz: (0, 0),
                    driver_mem_offset_range_mhz: (0, 0),
                    safe_core_offset_range_mhz: (GPU_CORE_OFFSET_MIN_MHZ, GPU_CORE_OFFSET_MAX_MHZ),
                    safe_mem_offset_range_mhz: (GPU_MEM_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ),
                    max_graphics_clock_mhz: None,
                    max_mem_clock_mhz: None,
                    power_limit_min_watts: None,
                    power_limit_default_watts: None,
                    power_limit_max_watts: None,
                    cpu_freq_cap_supported,
                    safe_cpu_freq_cap_range_mhz: (MIN_CPU_FREQ_CAP_MHZ, MAX_CPU_FREQ_CAP_MHZ),
                    is_admin,
                    notes,
                },
                0,
                0,
            );
        }
        struct Guard<'a>(&'a NvmlOcApi);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                unsafe {
                    let _ = (self.0.shutdown)();
                }
            }
        }
        let _g = Guard(api);

        let mut count: c_uint = 0;
        let mut dev: NvmlDevice = std::ptr::null_mut();
        if (api.device_get_count_v2)(&mut count) != 0
            || count == 0
            || (api.device_get_handle_by_index_v2)(0, &mut dev) != 0
            || dev.is_null()
        {
            notes.push("Aucun périphérique NVIDIA NVML actif.".to_string());
            return (
                OverclockCapabilities {
                    gpu_name: "NVIDIA GPU".to_string(),
                    nvml_available: true,
                    gpu_core_offset_supported: false,
                    gpu_mem_offset_supported: false,
                    gpu_locked_clocks_supported: false,
                    driver_core_offset_range_mhz: (0, 0),
                    driver_mem_offset_range_mhz: (0, 0),
                    safe_core_offset_range_mhz: (GPU_CORE_OFFSET_MIN_MHZ, GPU_CORE_OFFSET_MAX_MHZ),
                    safe_mem_offset_range_mhz: (GPU_MEM_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ),
                    max_graphics_clock_mhz: None,
                    max_mem_clock_mhz: None,
                    power_limit_min_watts: None,
                    power_limit_default_watts: None,
                    power_limit_max_watts: None,
                    cpu_freq_cap_supported,
                    safe_cpu_freq_cap_range_mhz: (MIN_CPU_FREQ_CAP_MHZ, MAX_CPU_FREQ_CAP_MHZ),
                    is_admin,
                    notes,
                },
                0,
                0,
            );
        }

        let mut name_buf = [0 as c_char; 128];
        let gpu_name = if (api.device_get_name)(dev, name_buf.as_mut_ptr(), 127) == 0 {
            CStr::from_ptr(name_buf.as_ptr())
                .to_string_lossy()
                .trim()
                .to_string()
        } else {
            "NVIDIA GeForce GPU".to_string()
        };

        let core_info = read_nvml_core_offset_and_bounds(api, dev);
        let mem_info = read_nvml_mem_offset_and_bounds(api, dev);

        let (cur_core, drv_core_range, core_supported) = match core_info {
            Some((cur, lo, hi)) => (cur, (lo, hi), true),
            None => (
                0,
                (GPU_CORE_OFFSET_MIN_MHZ, GPU_CORE_OFFSET_MAX_MHZ),
                api.device_set_clock_offsets.is_some()
                    || api.device_set_gpc_clk_vf_offset.is_some(),
            ),
        };

        let (cur_mem, drv_mem_range, mem_supported) = match mem_info {
            Some((cur, lo, hi)) => (cur, (lo, hi), true),
            None => (
                0,
                (GPU_MEM_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ),
                api.device_set_clock_offsets.is_some()
                    || api.device_set_mem_clk_vf_offset.is_some(),
            ),
        };

        let max_graphics_clock_mhz = api.device_get_max_clock_info.and_then(|f| {
            let mut clk = 0;
            if f(dev, NVML_CLOCK_GRAPHICS, &mut clk) == 0 {
                Some(clk)
            } else {
                None
            }
        });
        let max_mem_clock_mhz = api.device_get_max_clock_info.and_then(|f| {
            let mut clk = 0;
            if f(dev, NVML_CLOCK_MEM, &mut clk) == 0 {
                Some(clk)
            } else {
                None
            }
        });

        let (power_limit_min_watts, power_limit_max_watts) = api
            .device_get_power_limit_constraints
            .and_then(|f| {
                let mut min_mw = 0;
                let mut max_mw = 0;
                if f(dev, &mut min_mw, &mut max_mw) == 0 {
                    Some((Some(min_mw as f32 / 1000.0), Some(max_mw as f32 / 1000.0)))
                } else {
                    None
                }
            })
            .unwrap_or((None, None));

        let power_limit_default_watts = api.device_get_power_default_limit.and_then(|f| {
            let mut def_mw = 0;
            if f(dev, &mut def_mw) == 0 {
                Some(def_mw as f32 / 1000.0)
            } else {
                None
            }
        });

        let locked_supported = api.device_set_gpu_locked_clocks.is_some()
            && api.device_reset_gpu_locked_clocks.is_some();

        if !is_admin {
            notes.push(
                "Mode Administrateur requis pour écrire les offsets GPU NVML (lecture active)."
                    .to_string(),
            );
        }

        (
            OverclockCapabilities {
                gpu_name,
                nvml_available: true,
                gpu_core_offset_supported: core_supported,
                gpu_mem_offset_supported: mem_supported,
                gpu_locked_clocks_supported: locked_supported,
                driver_core_offset_range_mhz: drv_core_range,
                driver_mem_offset_range_mhz: drv_mem_range,
                safe_core_offset_range_mhz: (GPU_CORE_OFFSET_MIN_MHZ, GPU_CORE_OFFSET_MAX_MHZ),
                safe_mem_offset_range_mhz: (GPU_MEM_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ),
                max_graphics_clock_mhz,
                max_mem_clock_mhz,
                power_limit_min_watts,
                power_limit_default_watts,
                power_limit_max_watts,
                cpu_freq_cap_supported,
                safe_cpu_freq_cap_range_mhz: (MIN_CPU_FREQ_CAP_MHZ, MAX_CPU_FREQ_CAP_MHZ),
                is_admin,
                notes,
            },
            cur_core,
            cur_mem,
        )
    }
}

/// Reads live GPU & CPU overclocking offsets, clocks, TGP power limits, and crash-safe boot guard state.
pub fn read_overclock_state(allow_wake_gpu: bool) -> OverclockState {
    let gpu = read_gpu_telemetry(allow_wake_gpu);
    let (capabilities, cur_core_offset, cur_mem_offset) =
        probe_nvml_oc_internal(allow_wake_gpu && !gpu.is_sleeping);
    let cpu_power = read_cpu_power_state().ok();
    let boot_guard = check_oc_boot_safety();

    OverclockState {
        capabilities,
        gpu_sleeping: gpu.is_sleeping,
        current_gpu_core_offset_mhz: cur_core_offset,
        current_gpu_mem_offset_mhz: cur_mem_offset,
        live_gpu_core_clock_mhz: gpu.core_clock_mhz,
        live_gpu_mem_clock_mhz: gpu.mem_clock_mhz,
        live_gpu_power_watts: gpu.power_draw_watts,
        live_gpu_power_limit_watts: gpu.power_limit_watts,
        cpu_power,
        boot_guard,
    }
}

/// Applies a validated `OverclockProfile` (arming `oc_guard.lock` first when non-stock, or disarming when stock).
pub fn apply_overclock_profile(profile: &OverclockProfile) -> Result<OverclockApplyReport> {
    profile.validate()?;

    let mut warnings = Vec::new();
    let wants_gpu_change = profile.gpu_core_offset_mhz != 0
        || profile.gpu_mem_offset_mhz != 0
        || profile.gpu_locked_core_range_mhz.is_some();

    if wants_gpu_change && !is_elevated_admin() {
        return Err(PerfError::AdminRequired(
            "L'application d'un overclocking GPU NVML nécessite le Mode Administrateur (UAC)."
                .to_string(),
        ));
    }

    // Arm or disarm crash-safe boot sentinel BEFORE touching clocks!
    let guard_armed = if profile.is_stock() {
        let _ = disarm_oc_boot_guard();
        false
    } else {
        let _ = arm_oc_boot_guard(profile)?;
        true
    };

    // 1. Apply CPU Frequency Cap (`PROCFREQMAX`) + optional Boost & EPP
    set_cpu_max_frequency_mhz(profile.power_source, profile.cpu_max_freq_mhz)?;
    if let Some(boost) = profile.cpu_boost_mode {
        set_cpu_boost_mode(profile.power_source, boost)?;
    }
    if let Some(epp) = profile.cpu_epp {
        set_cpu_epp(profile.power_source, epp)?;
    }
    let cpu_applied = true;

    // 2. Apply GPU NVML Core/VRAM VF Offsets & Locked Clocks (if Admin or if NVML accessible)
    let mut gpu_applied = false;
    let mut readback_core = 0i32;
    let mut readback_mem = 0i32;

    if is_elevated_admin() {
        if let Some(api) = get_nvml_oc() {
            unsafe {
                if (api.init_v2)() == 0 {
                    struct Guard<'a>(&'a NvmlOcApi);
                    impl Drop for Guard<'_> {
                        fn drop(&mut self) {
                            unsafe {
                                let _ = (self.0.shutdown)();
                            }
                        }
                    }
                    let _g = Guard(api);

                    let mut count: c_uint = 0;
                    let mut dev: NvmlDevice = std::ptr::null_mut();
                    if (api.device_get_count_v2)(&mut count) == 0
                        && count > 0
                        && (api.device_get_handle_by_index_v2)(0, &mut dev) == 0
                        && !dev.is_null()
                    {
                        let core_res =
                            write_nvml_core_offset(api, dev, profile.gpu_core_offset_mhz);
                        let mem_res = write_nvml_mem_offset(api, dev, profile.gpu_mem_offset_mhz);

                        if let Err(rc) = core_res {
                            if profile.gpu_core_offset_mhz != 0 {
                                warnings.push(format!(
                                    "Pilote NVIDIA a refusé l'offset Core {} MHz (code NVML {rc}).",
                                    profile.gpu_core_offset_mhz
                                ));
                            }
                        }
                        if let Err(rc) = mem_res {
                            if profile.gpu_mem_offset_mhz != 0 {
                                warnings.push(format!(
                                    "Pilote NVIDIA a refusé l'offset VRAM {} MHz (code NVML {rc}).",
                                    profile.gpu_mem_offset_mhz
                                ));
                            }
                        }

                        match profile.gpu_locked_core_range_mhz {
                            Some((min_clk, max_clk)) => {
                                if let Some(lock_fn) = api.device_set_gpu_locked_clocks {
                                    let rc = lock_fn(dev, min_clk, max_clk);
                                    if rc != 0 {
                                        warnings.push(format!(
                                            "Échec verrouillage horloge GPU {min_clk}-{max_clk} MHz (code NVML {rc})."
                                        ));
                                    }
                                }
                            }
                            None => {
                                if let Some(unlock_fn) = api.device_reset_gpu_locked_clocks {
                                    let _ = unlock_fn(dev);
                                }
                                if let Some(unlock_mem) = api.device_reset_memory_locked_clocks {
                                    let _ = unlock_mem(dev);
                                }
                            }
                        }

                        gpu_applied = core_res.is_ok() && mem_res.is_ok();
                        if let Some((c, _, _)) = read_nvml_core_offset_and_bounds(api, dev) {
                            readback_core = c;
                        }
                        if let Some((m, _, _)) = read_nvml_mem_offset_and_bounds(api, dev) {
                            readback_mem = m;
                        }
                    }
                }
            }
        }
    } else {
        warnings.push(
            "Réglages CPU appliqués (droits Admin requis pour modifier les horloges GPU NVML)."
                .to_string(),
        );
    }

    let cpu_state = read_cpu_power_state().ok();
    let readback_cpu_max = cpu_state
        .map(|s| match profile.power_source {
            PowerSource::Dc => s.dc_max_freq_mhz,
            PowerSource::Ac | PowerSource::Both => s.ac_max_freq_mhz,
        })
        .unwrap_or(profile.cpu_max_freq_mhz);

    let summary_fr = format!(
        "Profil OC appliqué : GPU Core {:+} MHz, VRAM {:+} MHz • Plafond CPU {}",
        readback_core,
        readback_mem,
        if readback_cpu_max == 0 {
            "Illimité (Stock)".to_string()
        } else {
            format!("{readback_cpu_max} MHz")
        }
    );

    Ok(OverclockApplyReport {
        gpu_applied,
        cpu_applied,
        readback_core_offset_mhz: readback_core,
        readback_mem_offset_mhz: readback_mem,
        readback_cpu_max_freq_mhz: readback_cpu_max,
        guard_armed,
        summary_fr,
        warnings,
    })
}

/// Immediately resets GPU Core/VRAM offsets to `0 MHz`, unlocks GPU locked clocks, restores
/// uncapped CPU frequency (`PROCFREQMAX = 0` on AC & Battery), and disarms `oc_guard.lock`.
pub fn reset_overclock_to_stock() -> Result<OverclockApplyReport> {
    let _ = disarm_oc_boot_guard();
    let stock = OverclockProfile {
        power_source: PowerSource::Both,
        ..OverclockProfile::stock()
    };
    let mut report = apply_overclock_profile(&stock)?;
    report.guard_armed = false;
    report.summary_fr =
        "Valeurs d'usine (Stock) restaurées : GPU +0/+0 MHz, horloges déverrouillées, CPU sans plafond."
            .to_string();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static OC_TEST_ID: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn overclock_profile_validation_enforces_safe_bounds() {
        assert!(OverclockProfile::stock().is_stock());
        assert!(OverclockProfile::stock().validate().is_ok());

        let valid = OverclockProfile {
            gpu_core_offset_mhz: 150,
            gpu_mem_offset_mhz: 500,
            gpu_locked_core_range_mhz: Some((1200, 2400)),
            cpu_boost_mode: Some(CpuBoostMode::EfficientAggressive),
            cpu_max_freq_mhz: 4000,
            cpu_epp: Some(25),
            power_source: PowerSource::Ac,
        };
        assert!(!valid.is_stock());
        assert!(valid.validate().is_ok());

        // Reject unsafe GPU Core offset > +250 MHz or < -200 MHz
        let unsafe_core = OverclockProfile {
            gpu_core_offset_mhz: 450,
            ..OverclockProfile::stock()
        };
        assert!(matches!(
            unsafe_core.validate(),
            Err(PerfError::InvalidParameter(_))
        ));

        // Reject unsafe GPU VRAM offset > +1000 MHz
        let unsafe_mem = OverclockProfile {
            gpu_mem_offset_mhz: 1500,
            ..OverclockProfile::stock()
        };
        assert!(matches!(
            unsafe_mem.validate(),
            Err(PerfError::InvalidParameter(_))
        ));

        // Reject inverted locked clock range
        let inverted_lock = OverclockProfile {
            gpu_locked_core_range_mhz: Some((2200, 1500)),
            ..OverclockProfile::stock()
        };
        assert!(matches!(
            inverted_lock.validate(),
            Err(PerfError::InvalidParameter(_))
        ));

        // Reject unsafe CPU frequency cap
        let unsafe_cpu = OverclockProfile {
            cpu_max_freq_mhz: 1100,
            ..OverclockProfile::stock()
        };
        assert!(matches!(
            unsafe_cpu.validate(),
            Err(PerfError::InvalidParameter(_))
        ));
    }

    #[test]
    fn oc_boot_guard_detects_crashed_session_and_allows_clean_session() {
        let id = OC_TEST_ID.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "mygiga_oc_guard_test_{}_{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let guard_path = dir.join("oc_guard.lock");

        // 1. Clean state (no file)
        let s0 = evaluate_oc_guard_at_path(&guard_path, 1000, 500_000, |_| false);
        assert!(!s0.guard_present);
        assert!(!s0.unclean_shutdown_detected);
        assert!(s0.safe_to_auto_apply);

        // 2. Armed in active live process on same boot -> safe
        let prof = OverclockProfile {
            gpu_core_offset_mhz: 120,
            gpu_mem_offset_mhz: 300,
            ..OverclockProfile::stock()
        };
        write_oc_guard_to_path(&guard_path, &prof, 1000, 500_100, 500_000).unwrap();
        let s1 = evaluate_oc_guard_at_path(&guard_path, 1000, 500_002, |_| true);
        assert!(s1.guard_present);
        assert!(!s1.unclean_shutdown_detected);
        assert!(s1.safe_to_auto_apply);

        // 3. After reboot (new boot_epoch_sec) -> unclean shutdown detected, blocks auto-reapply!
        let s2 = evaluate_oc_guard_at_path(&guard_path, 2048, 509_000, |_| false);
        assert!(s2.guard_present);
        assert!(s2.unclean_shutdown_detected);
        assert!(!s2.safe_to_auto_apply);

        // 4. Same boot, but previous PID died without disarming -> crash detected, blocks auto-reapply!
        let s3 = evaluate_oc_guard_at_path(&guard_path, 2048, 500_001, |_| false);
        assert!(s3.unclean_shutdown_detected);
        assert!(!s3.safe_to_auto_apply);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_readonly_probe_rtx5060_overclock_capabilities() {
        let state = read_overclock_state(false);
        println!("Live Overclock State (GA6CVH): {state:?}");
        assert!(!state.capabilities.gpu_name.is_empty());
        assert!(state.capabilities.cpu_freq_cap_supported);
    }
}
