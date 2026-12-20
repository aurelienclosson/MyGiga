//! High-level GPU & CPU overclocking capability probing, `D3cold` sleep-safe readback, profile
//! application, and factory stock reset orchestration.

use super::ffi::{
    get_nvml_oc, read_nvml_core_offset_and_bounds, read_nvml_mem_offset_and_bounds,
    write_nvml_core_offset, write_nvml_mem_offset, NvmlDevice, NvmlOcApi, NVML_CLOCK_GRAPHICS,
    NVML_CLOCK_MEM,
};
use super::guard::{arm_oc_boot_guard, check_oc_boot_safety, disarm_oc_boot_guard};
use super::{
    OverclockApplyReport, OverclockCapabilities, OverclockProfile, OverclockState,
    GPU_CORE_OFFSET_MAX_MHZ, GPU_CORE_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ,
    GPU_MEM_OFFSET_MIN_MHZ,
};
use crate::perf::gpu::{is_dgpu_sleeping, read_gpu_telemetry, GpuPowerState};
use crate::perf::power::{
    read_cpu_power_state, set_cpu_boost_mode, set_cpu_epp, set_cpu_max_frequency_mhz, PowerSource,
    MAX_CPU_FREQ_CAP_MHZ, MIN_CPU_FREQ_CAP_MHZ,
};
use crate::perf::{is_elevated_admin, PerfError, Result};
use std::ffi::{c_char, c_uint, CStr};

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
        notes.push(
            "Bibliothèque nvml.dll introuvable : seul le réglage fréquence/Boost CPU est disponible."
                .to_string(),
        );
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

    let guard_armed = if profile.is_stock() {
        let _ = disarm_oc_boot_guard();
        false
    } else {
        let _ = arm_oc_boot_guard(profile)?;
        true
    };

    set_cpu_max_frequency_mhz(profile.power_source, profile.cpu_max_freq_mhz)?;
    if let Some(boost) = profile.cpu_boost_mode {
        set_cpu_boost_mode(profile.power_source, boost)?;
    }
    if let Some(epp) = profile.cpu_epp {
        set_cpu_epp(profile.power_source, epp)?;
    }
    let cpu_applied = true;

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
