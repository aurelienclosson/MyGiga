//! Hybrid NVIDIA dGPU Telemetry via dynamic `nvml.dll` loading, `CREATE_NO_WINDOW` `nvidia-smi`
//! fallback, and zero-wakeup PCI D3cold/Eco sleep detection via `cfgmgr32` (`DEVPKEY_Device_PowerData`).

use crate::perf::{hidden_command, to_wide_null};
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
    CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT,
    CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName, DEVPKEY_Device_PowerData, DEVPROPTYPE,
};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::{
    PowerDeviceD0, PowerDeviceD1, PowerDeviceD2, PowerDeviceD3, CM_POWER_DATA,
};

/// PCI power state of the discrete NVIDIA GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuPowerState {
    /// PCIe `D0` — dGPU is awake and actively powered.
    ActiveD0,
    /// PCIe `D1`/`D2`/`D3hot`/`D3cold` — dGPU is suspended by Windows Optimus (0W battery save).
    SleepingD3,
    /// Could not determine PCI D-state.
    Unknown,
}

/// Source used to obtain the `GpuTelemetry` reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuTelemetrySource {
    /// Native `nvml.dll` C API.
    Nvml,
    /// Hidden `nvidia-smi` fallback (`CREATE_NO_WINDOW`).
    NvidiaSmi,
    /// Zero-wakeup PnP D3 sleep check (skipped NVML to avoid waking dGPU on battery!).
    SleepingZeroWake,
    /// No NVIDIA dGPU detected or driver unavailable.
    Unavailable,
}

/// Live discrete GPU telemetry & power/sleep state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuTelemetry {
    pub name: String,
    pub vendor: String,
    pub power_state: GpuPowerState,
    pub is_sleeping: bool,
    pub temperature_c: Option<u32>,
    pub power_draw_watts: Option<f32>,
    pub power_limit_watts: Option<f32>,
    pub gpu_util_percent: Option<u32>,
    pub vram_util_percent: Option<u32>,
    pub vram_used_mb: Option<u64>,
    pub vram_total_mb: Option<u64>,
    pub core_clock_mhz: Option<u32>,
    pub mem_clock_mhz: Option<u32>,
    pub pstate: Option<String>,
    pub source: GpuTelemetrySource,
}

impl GpuTelemetry {
    fn unavailable() -> Self {
        Self {
            name: "GPU non détecté".to_string(),
            vendor: "Unknown".to_string(),
            power_state: GpuPowerState::Unknown,
            is_sleeping: false,
            temperature_c: None,
            power_draw_watts: None,
            power_limit_watts: None,
            gpu_util_percent: None,
            vram_util_percent: None,
            vram_used_mb: None,
            vram_total_mb: None,
            core_clock_mhz: None,
            mem_clock_mhz: None,
            pstate: None,
            source: GpuTelemetrySource::Unavailable,
        }
    }
}

fn read_devnode_string_prop(
    devinst: u32,
    prop_key: &windows::Win32::Devices::Properties::DEVPROPKEY,
) -> Option<String> {
    unsafe {
        let mut prop_type = DEVPROPTYPE::default();
        let mut buf_bytes = [0u8; 512];
        let mut size = buf_bytes.len() as u32;
        let cr = CM_Get_DevNode_PropertyW(
            devinst,
            prop_key,
            &mut prop_type,
            Some(buf_bytes.as_mut_ptr()),
            &mut size,
            0,
        );
        if cr != CR_SUCCESS || size < 2 {
            return None;
        }
        let u16_len = (size as usize) / 2;
        let wide = std::slice::from_raw_parts(buf_bytes.as_ptr().cast::<u16>(), u16_len);
        let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
        let s = String::from_utf16_lossy(&wide[..end]).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

/// Queries Windows PnP `cfgmgr32` for the NVIDIA PCI display device (`PCI\VEN_10DE...`) and reads
/// its cached `(friendly_name, GpuPowerState)` WITHOUT sending any wake IRP to the GPU driver!
pub fn probe_nvidia_pci_power_state() -> Option<(String, GpuPowerState)> {
    unsafe {
        let filter = to_wide_null("PCI");
        let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        let mut list_chars = 0u32;
        if CM_Get_Device_ID_List_SizeW(&mut list_chars, PCWSTR(filter.as_ptr()), flags)
            != CR_SUCCESS
            || list_chars == 0
        {
            return None;
        }

        let mut buf = vec![0u16; (list_chars as usize) + 2];
        if CM_Get_Device_ID_ListW(PCWSTR(filter.as_ptr()), &mut buf, flags) != CR_SUCCESS {
            return None;
        }

        // Parse MULTI_SZ UTF-16 device instance IDs
        let mut start = 0usize;
        while start < buf.len() && buf[start] != 0 {
            let end = buf[start..]
                .iter()
                .position(|&c| c == 0)
                .map(|p| start + p)
                .unwrap_or(buf.len());
            let dev_id = String::from_utf16_lossy(&buf[start..end]);
            start = end + 1;

            let upper = dev_id.to_ascii_uppercase();
            if !upper.starts_with("PCI\\VEN_10DE&") {
                continue;
            }

            let id_wide = to_wide_null(&dev_id);
            let mut devinst = 0u32;
            if CM_Locate_DevNodeW(
                &mut devinst,
                PCWSTR(id_wide.as_ptr()),
                CM_LOCATE_DEVNODE_NORMAL,
            ) != CR_SUCCESS
            {
                continue;
            }

            let name = read_devnode_string_prop(devinst, &DEVPKEY_Device_FriendlyName)
                .or_else(|| read_devnode_string_prop(devinst, &DEVPKEY_Device_DeviceDesc))
                .unwrap_or_default();
            let name_upper = name.to_ascii_uppercase();

            // Skip NVIDIA High Definition Audio / USB-C subfunctions on the same PCI package
            if name_upper.contains("AUDIO") || name_upper.contains("USB") {
                continue;
            }
            if !(name_upper.contains("NVIDIA")
                || name_upper.contains("GEFORCE")
                || name_upper.contains("RTX")
                || name_upper.contains("GTX"))
            {
                continue;
            }

            let mut prop_type = DEVPROPTYPE::default();
            let mut power_data = CM_POWER_DATA::default();
            let mut pd_size = std::mem::size_of::<CM_POWER_DATA>() as u32;
            let cr = CM_Get_DevNode_PropertyW(
                devinst,
                &DEVPKEY_Device_PowerData,
                &mut prop_type,
                Some((&mut power_data as *mut CM_POWER_DATA).cast::<u8>()),
                &mut pd_size,
                0,
            );

            let state = if cr == CR_SUCCESS {
                let d = power_data.PD_MostRecentPowerState;
                if d == PowerDeviceD0 {
                    GpuPowerState::ActiveD0
                } else if d == PowerDeviceD1 || d == PowerDeviceD2 || d == PowerDeviceD3 {
                    GpuPowerState::SleepingD3
                } else {
                    GpuPowerState::Unknown
                }
            } else {
                GpuPowerState::Unknown
            };

            return Some((name, state));
        }
        None
    }
}

/// Zero-wakeup check returning whether the NVIDIA discrete GPU is currently active (`D0`) or sleeping (`D3`).
pub fn is_dgpu_sleeping() -> GpuPowerState {
    probe_nvidia_pci_power_state()
        .map(|(_, state)| state)
        .unwrap_or(GpuPowerState::Unknown)
}

// --- Dynamic NVML FFI bindings via Win32 LoadLibraryW / GetProcAddress ---

type NvmlDevice = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct NvmlUtilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
#[derive(Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

struct NvmlFunctions {
    _module: HMODULE,
    init_v2: unsafe extern "C" fn() -> c_int,
    shutdown: unsafe extern "C" fn() -> c_int,
    device_get_count_v2: unsafe extern "C" fn(*mut c_uint) -> c_int,
    device_get_handle_by_index_v2: unsafe extern "C" fn(c_uint, *mut NvmlDevice) -> c_int,
    device_get_name: unsafe extern "C" fn(NvmlDevice, *mut c_char, c_uint) -> c_int,
    device_get_temperature: unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> c_int,
    device_get_power_usage: unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> c_int,
    device_get_enforced_power_limit: Option<unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> c_int>,
    device_get_power_management_limit:
        Option<unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> c_int>,
    device_get_utilization_rates: unsafe extern "C" fn(NvmlDevice, *mut NvmlUtilization) -> c_int,
    device_get_memory_info: unsafe extern "C" fn(NvmlDevice, *mut NvmlMemory) -> c_int,
    device_get_clock_info: unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> c_int,
    device_get_performance_state: Option<unsafe extern "C" fn(NvmlDevice, *mut c_int) -> c_int>,
}

// HMODULE and C function pointers in nvml.dll are process-wide immutable once loaded.
unsafe impl Send for NvmlFunctions {}
unsafe impl Sync for NvmlFunctions {}

static NVML_CACHE: OnceLock<Option<NvmlFunctions>> = OnceLock::new();

fn candidate_nvml_paths() -> Vec<PathBuf> {
    let mut paths = vec![
        PathBuf::from(r"C:\Windows\System32\nvml.dll"),
        PathBuf::from(r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll"),
    ];
    let driver_store = PathBuf::from(r"C:\Windows\System32\DriverStore\FileRepository");
    if let Ok(entries) = std::fs::read_dir(&driver_store) {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name_lower = file_name.to_string_lossy().to_ascii_lowercase();
            if name_lower.starts_with("nv") {
                let candidate = entry.path().join("nvml.dll");
                if candidate.is_file() {
                    paths.push(candidate);
                }
            }
        }
    }
    paths
}

unsafe fn load_proc<T>(module: HMODULE, symbol_nul: &[u8]) -> Option<T> {
    let proc = GetProcAddress(module, PCSTR(symbol_nul.as_ptr()))?;
    Some(std::mem::transmute_copy(&proc))
}

fn get_nvml() -> Option<&'static NvmlFunctions> {
    NVML_CACHE
        .get_or_init(|| unsafe {
            for path in candidate_nvml_paths() {
                if !path.is_file() {
                    continue;
                }
                let wide = to_wide_null(&path.to_string_lossy());
                let Ok(module) = LoadLibraryW(PCWSTR(wide.as_ptr())) else {
                    continue;
                };
                if module.is_invalid() {
                    continue;
                }
                let Some(init_v2) = load_proc(module, b"nvmlInit_v2\0") else {
                    continue;
                };
                let Some(shutdown) = load_proc(module, b"nvmlShutdown\0") else {
                    continue;
                };
                let Some(device_get_count_v2) = load_proc(module, b"nvmlDeviceGetCount_v2\0")
                else {
                    continue;
                };
                let Some(device_get_handle_by_index_v2) =
                    load_proc(module, b"nvmlDeviceGetHandleByIndex_v2\0")
                else {
                    continue;
                };
                let Some(device_get_name) = load_proc(module, b"nvmlDeviceGetName\0") else {
                    continue;
                };
                let Some(device_get_temperature) = load_proc(module, b"nvmlDeviceGetTemperature\0")
                else {
                    continue;
                };
                let Some(device_get_power_usage) = load_proc(module, b"nvmlDeviceGetPowerUsage\0")
                else {
                    continue;
                };
                let Some(device_get_utilization_rates) =
                    load_proc(module, b"nvmlDeviceGetUtilizationRates\0")
                else {
                    continue;
                };
                let Some(device_get_memory_info) = load_proc(module, b"nvmlDeviceGetMemoryInfo\0")
                else {
                    continue;
                };
                let Some(device_get_clock_info) = load_proc(module, b"nvmlDeviceGetClockInfo\0")
                else {
                    continue;
                };

                let device_get_enforced_power_limit =
                    load_proc(module, b"nvmlDeviceGetEnforcedPowerLimit\0");
                let device_get_power_management_limit =
                    load_proc(module, b"nvmlDeviceGetPowerManagementLimit\0");
                let device_get_performance_state =
                    load_proc(module, b"nvmlDeviceGetPerformanceState\0");

                return Some(NvmlFunctions {
                    _module: module,
                    init_v2,
                    shutdown,
                    device_get_count_v2,
                    device_get_handle_by_index_v2,
                    device_get_name,
                    device_get_temperature,
                    device_get_power_usage,
                    device_get_enforced_power_limit,
                    device_get_power_management_limit,
                    device_get_utilization_rates,
                    device_get_memory_info,
                    device_get_clock_info,
                    device_get_performance_state,
                });
            }
            None
        })
        .as_ref()
}

fn query_via_nvml(power_state: GpuPowerState) -> Option<GpuTelemetry> {
    let nvml = get_nvml()?;
    unsafe {
        if (nvml.init_v2)() != 0 {
            return None;
        }
        struct ShutdownGuard<'a>(&'a NvmlFunctions);
        impl Drop for ShutdownGuard<'_> {
            fn drop(&mut self) {
                unsafe {
                    let _ = (self.0.shutdown)();
                }
            }
        }
        let _guard = ShutdownGuard(nvml);

        let mut count: c_uint = 0;
        if (nvml.device_get_count_v2)(&mut count) != 0 || count == 0 {
            return None;
        }

        let mut handle: NvmlDevice = std::ptr::null_mut();
        if (nvml.device_get_handle_by_index_v2)(0, &mut handle) != 0 || handle.is_null() {
            return None;
        }

        let mut name_buf = [0 as c_char; 128];
        let name = if (nvml.device_get_name)(handle, name_buf.as_mut_ptr(), 127) == 0 {
            CStr::from_ptr(name_buf.as_ptr())
                .to_string_lossy()
                .trim()
                .to_string()
        } else {
            "NVIDIA GeForce GPU".to_string()
        };

        let mut temp: c_uint = 0;
        let temperature_c = if (nvml.device_get_temperature)(handle, 0, &mut temp) == 0 {
            Some(temp)
        } else {
            None
        };

        let mut power_mw: c_uint = 0;
        let power_draw_watts = if (nvml.device_get_power_usage)(handle, &mut power_mw) == 0 {
            Some((power_mw as f32) / 1000.0)
        } else {
            None
        };

        let mut limit_mw: c_uint = 0;
        let power_limit_watts = if let Some(f) = nvml.device_get_enforced_power_limit {
            if f(handle, &mut limit_mw) == 0 {
                Some((limit_mw as f32) / 1000.0)
            } else {
                None
            }
        } else {
            None
        }
        .or_else(|| {
            let f = nvml.device_get_power_management_limit?;
            if f(handle, &mut limit_mw) == 0 {
                Some((limit_mw as f32) / 1000.0)
            } else {
                None
            }
        });

        let mut util = NvmlUtilization::default();
        let gpu_util_percent = if (nvml.device_get_utilization_rates)(handle, &mut util) == 0 {
            Some(util.gpu)
        } else {
            None
        };

        let mut mem = NvmlMemory::default();
        let (vram_used_mb, vram_total_mb, vram_util_percent) =
            if (nvml.device_get_memory_info)(handle, &mut mem) == 0 && mem.total > 0 {
                let used_mb = mem.used / (1024 * 1024);
                let total_mb = mem.total / (1024 * 1024);
                let pct = ((mem.used as f64 / mem.total as f64) * 100.0).round() as u32;
                (Some(used_mb), Some(total_mb), Some(pct))
            } else {
                (None, None, None)
            };

        let mut core_mhz: c_uint = 0;
        let core_clock_mhz = if (nvml.device_get_clock_info)(handle, 0, &mut core_mhz) == 0 {
            Some(core_mhz)
        } else {
            None
        };

        let mut mem_mhz: c_uint = 0;
        let mem_clock_mhz = if (nvml.device_get_clock_info)(handle, 2, &mut mem_mhz) == 0 {
            Some(mem_mhz)
        } else {
            None
        };

        let pstate = nvml.device_get_performance_state.and_then(|f| {
            let mut ps: c_int = 0;
            if f(handle, &mut ps) == 0 {
                Some(format!("P{ps}"))
            } else {
                None
            }
        });

        Some(GpuTelemetry {
            name,
            vendor: "NVIDIA".to_string(),
            power_state: if matches!(power_state, GpuPowerState::Unknown) {
                GpuPowerState::ActiveD0
            } else {
                power_state
            },
            is_sleeping: false,
            temperature_c,
            power_draw_watts,
            power_limit_watts,
            gpu_util_percent,
            vram_util_percent,
            vram_used_mb,
            vram_total_mb,
            core_clock_mhz,
            mem_clock_mhz,
            pstate,
            source: GpuTelemetrySource::Nvml,
        })
    }
}

/// Parses a single CSV output line from `nvidia-smi --query-gpu=... --format=csv,noheader,nounits`.
pub fn parse_nvidia_smi_csv_line(line: &str, power_state: GpuPowerState) -> Option<GpuTelemetry> {
    let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
    if cols.len() < 10 || cols[0].is_empty() {
        return None;
    }
    let parse_u32 = |s: &str| s.parse::<u32>().ok();
    let parse_u64 = |s: &str| s.parse::<u64>().ok();
    let parse_f32 = |s: &str| s.parse::<f32>().ok();

    let vram_used_mb = parse_u64(cols[6]);
    let vram_total_mb = parse_u64(cols[7]);
    let vram_util_percent = match (vram_used_mb, vram_total_mb) {
        (Some(u), Some(t)) if t > 0 => Some(((u as f64 / t as f64) * 100.0).round() as u32),
        _ => parse_u32(cols[5]),
    };

    Some(GpuTelemetry {
        name: cols[0].to_string(),
        vendor: "NVIDIA".to_string(),
        power_state: if matches!(power_state, GpuPowerState::Unknown) {
            GpuPowerState::ActiveD0
        } else {
            power_state
        },
        is_sleeping: false,
        temperature_c: parse_u32(cols[1]),
        power_draw_watts: parse_f32(cols[2]),
        power_limit_watts: parse_f32(cols[3]),
        gpu_util_percent: parse_u32(cols[4]),
        vram_util_percent,
        vram_used_mb,
        vram_total_mb,
        core_clock_mhz: parse_u32(cols[8]),
        mem_clock_mhz: parse_u32(cols[9]),
        pstate: cols.get(10).and_then(|s| {
            if s.is_empty() || *s == "[N/A]" {
                None
            } else {
                Some((*s).to_string())
            }
        }),
        source: GpuTelemetrySource::NvidiaSmi,
    })
}

fn query_via_nvidia_smi(power_state: GpuPowerState) -> Option<GpuTelemetry> {
    let output = hidden_command("nvidia-smi")
        .args([
            "--query-gpu=name,temperature.gpu,power.draw,power.limit,utilization.gpu,utilization.memory,memory.used,memory.total,clocks.current.graphics,clocks.current.memory,pstate",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout.lines().find(|l| !l.trim().is_empty())?;
    parse_nvidia_smi_csv_line(first_line, power_state)
}

/// Reads discrete NVIDIA GPU telemetry.
///
/// When `allow_wake == false` and the PCIe device is in `D3` sleep (Optimus Eco/battery saving),
/// returns immediately with `is_sleeping: true` and `source: SleepingZeroWake` so polling NEVER
/// wakes the sleeping dGPU or drains battery!
pub fn read_gpu_telemetry(allow_wake: bool) -> GpuTelemetry {
    let pci_probe = probe_nvidia_pci_power_state();
    let power_state = pci_probe
        .as_ref()
        .map(|(_, s)| *s)
        .unwrap_or(GpuPowerState::Unknown);

    if !allow_wake && power_state == GpuPowerState::SleepingD3 {
        let name = pci_probe
            .map(|(n, _)| n)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "NVIDIA GeForce GPU (Veille Eco D3)".to_string());
        return GpuTelemetry {
            name,
            vendor: "NVIDIA".to_string(),
            power_state: GpuPowerState::SleepingD3,
            is_sleeping: true,
            temperature_c: None,
            power_draw_watts: Some(0.0),
            power_limit_watts: None,
            gpu_util_percent: Some(0),
            vram_util_percent: Some(0),
            vram_used_mb: None,
            vram_total_mb: None,
            core_clock_mhz: Some(0),
            mem_clock_mhz: Some(0),
            pstate: Some("D3cold (0W)".to_string()),
            source: GpuTelemetrySource::SleepingZeroWake,
        };
    }

    if let Some(telem) = query_via_nvml(power_state) {
        return telem;
    }
    if let Some(telem) = query_via_nvidia_smi(power_state) {
        return telem;
    }

    if let Some((name, state)) = pci_probe {
        return GpuTelemetry {
            name,
            vendor: "NVIDIA".to_string(),
            power_state: state,
            is_sleeping: state == GpuPowerState::SleepingD3,
            ..GpuTelemetry::unavailable()
        };
    }

    GpuTelemetry::unavailable()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_nvidia_smi_csv_valid_and_na_fields() {
        let line = "NVIDIA GeForce RTX 4060 Laptop GPU, 52, 34.85, 115.00, 41, 22, 2048, 8188, 1890, 8001, P0";
        let t = parse_nvidia_smi_csv_line(line, GpuPowerState::ActiveD0).expect("valid CSV line");
        assert_eq!(t.name, "NVIDIA GeForce RTX 4060 Laptop GPU");
        assert_eq!(t.vendor, "NVIDIA");
        assert_eq!(t.temperature_c, Some(52));
        assert!((t.power_draw_watts.unwrap() - 34.85).abs() < 0.01);
        assert!((t.power_limit_watts.unwrap() - 115.0).abs() < 0.01);
        assert_eq!(t.gpu_util_percent, Some(41));
        assert_eq!(t.vram_used_mb, Some(2048));
        assert_eq!(t.vram_total_mb, Some(8188));
        assert_eq!(t.vram_util_percent, Some(25));
        assert_eq!(t.core_clock_mhz, Some(1890));
        assert_eq!(t.mem_clock_mhz, Some(8001));
        assert_eq!(t.pstate.as_deref(), Some("P0"));
        assert_eq!(t.source, GpuTelemetrySource::NvidiaSmi);

        let na_line = "NVIDIA GeForce RTX 5060 Laptop GPU, 44, [N/A], [N/A], 0, 0, 512, 8192, 210, 405, [N/A]";
        let t2 =
            parse_nvidia_smi_csv_line(na_line, GpuPowerState::ActiveD0).expect("valid NA line");
        assert_eq!(t2.temperature_c, Some(44));
        assert_eq!(t2.power_draw_watts, None);
        assert_eq!(t2.pstate, None);

        assert!(parse_nvidia_smi_csv_line("malformed,line", GpuPowerState::Unknown).is_none());
    }

    #[test]
    fn live_zero_wakeup_gpu_telemetry_readonly() {
        let gpu = read_gpu_telemetry(false);
        println!("Live Zero-Wake GPU Telemetry: {gpu:?}");
        assert!(!gpu.name.is_empty());
    }
}
