//! Safe GPU (NVIDIA RTX 5060 via dynamic `nvml.dll`) & CPU (`powrprof` `PROCFREQMAX` / Boost / EPP)
//! overclocking models, hardware safety bounds, and facade.

mod ffi;
mod guard;
mod nvml;

pub use guard::{
    acknowledge_oc_crash_recovery, arm_oc_boot_guard, check_oc_boot_safety, disarm_oc_boot_guard,
    oc_guard_file_path,
};
pub use nvml::{
    apply_overclock_profile, probe_overclock_capabilities, read_overclock_state,
    reset_overclock_to_stock,
};

use crate::perf::power::{
    CpuBoostMode, CpuPowerState, PowerSource, MAX_CPU_FREQ_CAP_MHZ, MIN_CPU_FREQ_CAP_MHZ,
};
use crate::perf::{PerfError, Result};
use serde::{Deserialize, Serialize};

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

#[cfg(test)]
mod tests {
    use super::guard::{evaluate_oc_guard_at_path, write_oc_guard_to_path};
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

        let unsafe_core = OverclockProfile {
            gpu_core_offset_mhz: 450,
            ..OverclockProfile::stock()
        };
        assert!(matches!(
            unsafe_core.validate(),
            Err(PerfError::InvalidParameter(_))
        ));

        let unsafe_mem = OverclockProfile {
            gpu_mem_offset_mhz: 1500,
            ..OverclockProfile::stock()
        };
        assert!(matches!(
            unsafe_mem.validate(),
            Err(PerfError::InvalidParameter(_))
        ));

        let inverted_lock = OverclockProfile {
            gpu_locked_core_range_mhz: Some((2200, 1500)),
            ..OverclockProfile::stock()
        };
        assert!(matches!(
            inverted_lock.validate(),
            Err(PerfError::InvalidParameter(_))
        ));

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

        let s0 = evaluate_oc_guard_at_path(&guard_path, 1000, 500_000, |_| false);
        assert!(!s0.guard_present);
        assert!(!s0.unclean_shutdown_detected);
        assert!(s0.safe_to_auto_apply);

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

        let s2 = evaluate_oc_guard_at_path(&guard_path, 2048, 509_000, |_| false);
        assert!(s2.guard_present);
        assert!(s2.unclean_shutdown_detected);
        assert!(!s2.safe_to_auto_apply);

        let s3 = evaluate_oc_guard_at_path(&guard_path, 2048, 500_001, |_| false);
        assert!(s3.unclean_shutdown_detected);
        assert!(!s3.safe_to_auto_apply);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_readonly_probe_rtx5060_overclock_capabilities() {
        let state = read_overclock_state(false);
        assert!(!state.capabilities.gpu_name.is_empty());
        assert!(state.capabilities.cpu_freq_cap_supported);
    }
}
