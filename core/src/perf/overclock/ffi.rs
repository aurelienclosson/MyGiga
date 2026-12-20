//! Dynamic `nvml.dll` function loader, `NvmlClockOffsetV1` (`0x0100_0018`) Blackwell ABI bindings,
//! and low-level Core/VRAM VF clock offset read/write helpers.

use super::{
    GPU_CORE_OFFSET_MAX_MHZ, GPU_CORE_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ,
    GPU_MEM_OFFSET_MIN_MHZ,
};
use crate::perf::to_wide_null;
use std::ffi::{c_char, c_int, c_uint, c_void};
use std::path::Path;
use std::sync::OnceLock;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

pub(super) const NVML_CLOCK_GRAPHICS: c_uint = 0;
pub(super) const NVML_CLOCK_MEM: c_uint = 2;
pub(super) const NVML_PSTATE_0: c_uint = 0;

pub(super) type NvmlDevice = *mut c_void;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct NvmlClockOffsetV1 {
    pub version: u32,
    pub clock_type: c_uint,
    pub pstate: c_uint,
    pub clock_offset_mhz: c_int,
    pub min_clock_offset_mhz: c_int,
    pub max_clock_offset_mhz: c_int,
}

impl NvmlClockOffsetV1 {
    pub fn new(clock_type: c_uint, pstate: c_uint, offset_mhz: c_int) -> Self {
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

pub(super) struct NvmlOcApi {
    pub _module: HMODULE,
    pub init_v2: unsafe extern "C" fn() -> c_int,
    pub shutdown: unsafe extern "C" fn() -> c_int,
    pub device_get_count_v2: unsafe extern "C" fn(*mut c_uint) -> c_int,
    pub device_get_handle_by_index_v2: unsafe extern "C" fn(c_uint, *mut NvmlDevice) -> c_int,
    pub device_get_name: unsafe extern "C" fn(NvmlDevice, *mut c_char, c_uint) -> c_int,
    pub device_get_max_clock_info:
        Option<unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> c_int>,
    pub device_get_power_limit_constraints:
        Option<unsafe extern "C" fn(NvmlDevice, *mut c_uint, *mut c_uint) -> c_int>,
    pub device_get_power_default_limit:
        Option<unsafe extern "C" fn(NvmlDevice, *mut c_uint) -> c_int>,
    pub device_get_clock_offsets:
        Option<unsafe extern "C" fn(NvmlDevice, *mut NvmlClockOffsetV1) -> c_int>,
    pub device_set_clock_offsets:
        Option<unsafe extern "C" fn(NvmlDevice, *const NvmlClockOffsetV1) -> c_int>,
    pub device_get_gpc_clk_vf_offset: Option<unsafe extern "C" fn(NvmlDevice, *mut c_int) -> c_int>,
    pub device_set_gpc_clk_vf_offset: Option<unsafe extern "C" fn(NvmlDevice, c_int) -> c_int>,
    pub device_get_gpc_clk_min_max_vf_offset:
        Option<unsafe extern "C" fn(NvmlDevice, *mut c_int, *mut c_int) -> c_int>,
    pub device_get_mem_clk_vf_offset: Option<unsafe extern "C" fn(NvmlDevice, *mut c_int) -> c_int>,
    pub device_set_mem_clk_vf_offset: Option<unsafe extern "C" fn(NvmlDevice, c_int) -> c_int>,
    pub device_get_mem_clk_min_max_vf_offset:
        Option<unsafe extern "C" fn(NvmlDevice, *mut c_int, *mut c_int) -> c_int>,
    pub device_set_gpu_locked_clocks:
        Option<unsafe extern "C" fn(NvmlDevice, c_uint, c_uint) -> c_int>,
    pub device_reset_gpu_locked_clocks: Option<unsafe extern "C" fn(NvmlDevice) -> c_int>,
    pub device_reset_memory_locked_clocks: Option<unsafe extern "C" fn(NvmlDevice) -> c_int>,
}

unsafe impl Send for NvmlOcApi {}
unsafe impl Sync for NvmlOcApi {}

static NVML_OC_CACHE: OnceLock<Option<NvmlOcApi>> = OnceLock::new();

unsafe fn load_sym<T>(module: HMODULE, sym: &[u8]) -> Option<T> {
    let p = GetProcAddress(module, PCSTR(sym.as_ptr()))?;
    Some(std::mem::transmute_copy(&p))
}

pub(super) fn get_nvml_oc() -> Option<&'static NvmlOcApi> {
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

pub(super) unsafe fn read_nvml_core_offset_and_bounds(
    api: &NvmlOcApi,
    dev: NvmlDevice,
) -> Option<(i32, i32, i32)> {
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

pub(super) unsafe fn read_nvml_mem_offset_and_bounds(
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

pub(super) unsafe fn write_nvml_core_offset(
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

pub(super) unsafe fn write_nvml_mem_offset(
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
