//! Native Win32 `powrprof` CPU Boost Mode, Energy Performance Preference (EPP),
//! and Processor Min/Max Throttle State controller.

use crate::perf::{to_wide_null, PerfError, Result};
use serde::{Deserialize, Serialize};
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL};
use windows::Win32::System::Power::{
    PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex, PowerSetActiveScheme,
    PowerWriteACValueIndex, PowerWriteDCValueIndex,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_DWORD,
};

/// Processor Power Management Subgroup GUID (`SUB_PROCESSOR`): `54533251-82be-4824-96c1-47b60b740d00`.
pub const GUID_SUB_PROCESSOR: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);

/// Hidden Windows Processor Performance Boost Mode GUID (`PERFBOOSTMODE`): `be337238-0d82-4146-a960-4f3749d470c7`.
pub const GUID_PERFBOOSTMODE: GUID = GUID::from_u128(0xbe337238_0d82_4146_a960_4f3749d470c7);

/// Processor Energy Performance Preference Policy GUID (`PERFEPP`): `36687f9e-e3a5-4dbf-b1dc-15eb381c6863`.
pub const GUID_PERFEPP: GUID = GUID::from_u128(0x36687f9e_e3a5_4dbf_b1dc_15eb381c6863);

/// Minimum Processor State (`PROCTHROTTLEMIN`): `893dee8e-2bef-41e0-89c6-b55d0929964c`.
pub const GUID_PROCTHROTTLEMIN: GUID = GUID::from_u128(0x893dee8e_2bef_41e0_89c6_b55d0929964c);

/// Maximum Processor State (`PROCTHROTTLEMAX`): `bc5038f7-23e0-4960-96da-33abaf5935ec`.
pub const GUID_PROCTHROTTLEMAX: GUID = GUID::from_u128(0xbc5038f7_23e0_4960_96da_33abaf5935ec);

/// Maximum Processor Frequency in MHz (`PROCFREQMAX`, E-core cluster on hybrid Intel): `75b0ae3f-bce0-45a7-8c89-c9611c25e100` (`0` = uncapped).
pub const GUID_PROCFREQMAX: GUID = GUID::from_u128(0x75b0ae3f_bce0_45a7_8c89_c9611c25e100);

/// Maximum Processor Frequency for P-core cluster (`PROCFREQMAX1` on hybrid Intel 12th/13th/14th Gen): `75b0ae3f-bce0-45a7-8c89-c9611c25e101` (`0` = uncapped).
pub const GUID_PROCFREQMAX1: GUID = GUID::from_u128(0x75b0ae3f_bce0_45a7_8c89_c9611c25e101);

/// Safe lower bound for manual CPU max frequency cap (`PROCFREQMAX`, when non-zero).
pub const MIN_CPU_FREQ_CAP_MHZ: u32 = 2000;

/// Safe upper bound for manual CPU max frequency cap (`PROCFREQMAX`, when non-zero).
pub const MAX_CPU_FREQ_CAP_MHZ: u32 = 4800;

/// Windows Processor Performance Boost Mode (`PERFBOOSTMODE`).
///
/// Setting `EfficientAggressive` or `Disabled` in GPU-bound games prevents unnecessary 95°C CPU
/// voltage spikes on shared heatpipes, unlocking extra NVIDIA Dynamic Boost thermal headroom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CpuBoostMode {
    /// `0` - Turbo Boost disabled (base clock max; lowest temps & battery power).
    Disabled = 0,
    /// `1` - Standard boost enabled.
    Enabled = 1,
    /// `2` - Aggressive boost (Windows default; causes high voltage/temp spikes).
    Aggressive = 2,
    /// `3` - Efficient Enabled (hardware P-state efficient boost).
    EfficientEnabled = 3,
    /// `4` - Efficient Aggressive (sweet spot for gaming: full boost when efficient, ~8-12°C cooler).
    EfficientAggressive = 4,
    /// `5` - Aggressive At Guaranteed.
    AggressiveAtGuaranteed = 5,
    /// `6` - Efficient Aggressive At Guaranteed.
    EfficientAggressiveAtGuaranteed = 6,
}

impl CpuBoostMode {
    pub fn from_u32(val: u32) -> Self {
        match val {
            0 => Self::Disabled,
            1 => Self::Enabled,
            2 => Self::Aggressive,
            3 => Self::EfficientEnabled,
            4 => Self::EfficientAggressive,
            5 => Self::AggressiveAtGuaranteed,
            6 => Self::EfficientAggressiveAtGuaranteed,
            _ => Self::Aggressive,
        }
    }

    pub fn as_u32(self) -> u32 {
        self as u32
    }

    /// Concise French label tailored for GigaHelper A16 UI.
    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Disabled => "Désactivé",
            Self::Enabled => "Activé",
            Self::Aggressive => "Agressif",
            Self::EfficientEnabled => "Efficace",
            Self::EfficientAggressive => "Efficace Agressif (-10°C Gaming)",
            Self::AggressiveAtGuaranteed => "Agressif Garanti",
            Self::EfficientAggressiveAtGuaranteed => "Efficace Garanti",
        }
    }
}

/// Target power source for reading/writing power scheme indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerSource {
    Ac,
    Dc,
    Both,
}

/// Composite G-Helper-style CPU tuning presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PerfTuningPreset {
    /// Silent / Battery: Boost Disabled, EPP 85% (Eco), Min 5%, Max 99%.
    SilentBattery,
    /// Balanced daily use: Boost EfficientEnabled, EPP 50%, Min 5%, Max 100%.
    Balanced,
    /// Gaming Optimal: Boost EfficientAggressive (-10°C shared heatpipe win!), EPP 20%, Min 10%, Max 100%.
    GamingOptimal,
    /// Max Turbo benchmark mode: Boost Aggressive, EPP 0% (Max Perf), Min 25%, Max 100%.
    MaxTurbo,
}

impl PerfTuningPreset {
    /// Returns `(boost_mode, epp_percent, min_throttle, max_throttle)` for this preset.
    pub fn parameters(self) -> (CpuBoostMode, u32, u32, u32) {
        match self {
            Self::SilentBattery => (CpuBoostMode::Disabled, 85, 5, 99),
            Self::Balanced => (CpuBoostMode::EfficientEnabled, 50, 5, 100),
            Self::GamingOptimal => (CpuBoostMode::EfficientAggressive, 20, 10, 100),
            Self::MaxTurbo => (CpuBoostMode::Aggressive, 0, 25, 100),
        }
    }
}

/// Live snapshot of the active Windows Power Scheme processor settings for AC & Battery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuPowerState {
    pub active_scheme_guid: String,
    pub ac_boost: CpuBoostMode,
    pub dc_boost: CpuBoostMode,
    pub ac_epp: u32,
    pub dc_epp: u32,
    pub ac_min_processor_state: u32,
    pub ac_max_processor_state: u32,
    pub dc_min_processor_state: u32,
    pub dc_max_processor_state: u32,
    /// Maximum CPU frequency cap on AC in MHz (`0` = uncapped full Turbo).
    pub ac_max_freq_mhz: u32,
    /// Maximum CPU frequency cap on Battery in MHz (`0` = uncapped full Turbo).
    pub dc_max_freq_mhz: u32,
}

pub fn format_guid(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

fn get_active_scheme_guid() -> Result<GUID> {
    unsafe {
        let mut ptr: *mut GUID = std::ptr::null_mut();
        let err = PowerGetActiveScheme(None, &mut ptr);
        if err != ERROR_SUCCESS || ptr.is_null() {
            return Err(PerfError::Win32 {
                context: "PowerGetActiveScheme",
                code: err.0,
            });
        }
        let guid = *ptr;
        let _ = LocalFree(HLOCAL(ptr.cast()));
        Ok(guid)
    }
}

fn read_ac_dc_index(
    scheme: &GUID,
    subgroup: &GUID,
    setting: &GUID,
    default_val: u32,
) -> (u32, u32) {
    unsafe {
        let mut ac_val = default_val;
        let _ = PowerReadACValueIndex(
            None,
            Some(scheme),
            Some(subgroup),
            Some(setting),
            &mut ac_val,
        );
        let mut dc_val = default_val;
        let _ = PowerReadDCValueIndex(
            None,
            Some(scheme),
            Some(subgroup),
            Some(setting),
            &mut dc_val,
        );
        (ac_val, dc_val)
    }
}

fn write_setting_and_activate(
    scheme: &GUID,
    subgroup: &GUID,
    setting: &GUID,
    source: PowerSource,
    value: u32,
) -> Result<()> {
    unsafe {
        if matches!(source, PowerSource::Ac | PowerSource::Both) {
            let err = PowerWriteACValueIndex(None, scheme, Some(subgroup), Some(setting), value);
            if err != ERROR_SUCCESS {
                return Err(PerfError::Win32 {
                    context: "PowerWriteACValueIndex",
                    code: err.0,
                });
            }
        }
        if matches!(source, PowerSource::Dc | PowerSource::Both) {
            let code = PowerWriteDCValueIndex(None, scheme, Some(subgroup), Some(setting), value);
            if code != ERROR_SUCCESS.0 {
                return Err(PerfError::Win32 {
                    context: "PowerWriteDCValueIndex",
                    code,
                });
            }
        }
        let err = PowerSetActiveScheme(None, Some(scheme));
        if err != ERROR_SUCCESS {
            return Err(PerfError::Win32 {
                context: "PowerSetActiveScheme",
                code: err.0,
            });
        }
        Ok(())
    }
}

/// Reads the live CPU Boost mode, EPP, and min/max processor states for AC & Battery.
pub fn read_cpu_power_state() -> Result<CpuPowerState> {
    let scheme = get_active_scheme_guid()?;
    let (ac_boost_raw, dc_boost_raw) =
        read_ac_dc_index(&scheme, &GUID_SUB_PROCESSOR, &GUID_PERFBOOSTMODE, 2);
    let (ac_epp, dc_epp) = read_ac_dc_index(&scheme, &GUID_SUB_PROCESSOR, &GUID_PERFEPP, 50);
    let (ac_min, dc_min) = read_ac_dc_index(&scheme, &GUID_SUB_PROCESSOR, &GUID_PROCTHROTTLEMIN, 5);
    let (ac_max, dc_max) =
        read_ac_dc_index(&scheme, &GUID_SUB_PROCESSOR, &GUID_PROCTHROTTLEMAX, 100);
    let (ac_freq0, dc_freq0) = read_ac_dc_index(&scheme, &GUID_SUB_PROCESSOR, &GUID_PROCFREQMAX, 0);
    let (ac_freq1, dc_freq1) =
        read_ac_dc_index(&scheme, &GUID_SUB_PROCESSOR, &GUID_PROCFREQMAX1, 0);
    let ac_max_freq_mhz = ac_freq1.max(ac_freq0);
    let dc_max_freq_mhz = dc_freq1.max(dc_freq0);

    Ok(CpuPowerState {
        active_scheme_guid: format_guid(&scheme),
        ac_boost: CpuBoostMode::from_u32(ac_boost_raw),
        dc_boost: CpuBoostMode::from_u32(dc_boost_raw),
        ac_epp: ac_epp.min(100),
        dc_epp: dc_epp.min(100),
        ac_min_processor_state: ac_min.min(100),
        ac_max_processor_state: ac_max.min(100),
        dc_min_processor_state: dc_min.min(100),
        dc_max_processor_state: dc_max.min(100),
        ac_max_freq_mhz,
        dc_max_freq_mhz,
    })
}

/// Reads the current `(ac_max_freq_mhz, dc_max_freq_mhz)` processor frequency cap (`0` = uncapped),
/// checking both `PROCFREQMAX1` (P-cores) and `PROCFREQMAX` (E-cores) on hybrid Intel CPUs.
pub fn read_cpu_max_frequency_mhz() -> Result<(u32, u32)> {
    let scheme = get_active_scheme_guid()?;
    let (ac0, dc0) = read_ac_dc_index(&scheme, &GUID_SUB_PROCESSOR, &GUID_PROCFREQMAX, 0);
    let (ac1, dc1) = read_ac_dc_index(&scheme, &GUID_SUB_PROCESSOR, &GUID_PROCFREQMAX1, 0);
    Ok((ac1.max(ac0), dc1.max(dc0)))
}

/// Sets the Windows Processor Maximum Frequency cap (`0` = uncapped, or `2000..=4800 MHz`)
/// across BOTH `PROCFREQMAX` (E-cores) and `PROCFREQMAX1` (P-cores) for hybrid Intel `i5-13420H` effectiveness.
pub fn set_cpu_max_frequency_mhz(source: PowerSource, max_mhz: u32) -> Result<()> {
    if max_mhz != 0 && !(MIN_CPU_FREQ_CAP_MHZ..=MAX_CPU_FREQ_CAP_MHZ).contains(&max_mhz) {
        return Err(PerfError::InvalidParameter(format!(
            "CPU frequency cap must be 0 (uncapped) or {MIN_CPU_FREQ_CAP_MHZ}..={MAX_CPU_FREQ_CAP_MHZ} MHz, got {max_mhz}"
        )));
    }
    let scheme = get_active_scheme_guid()?;
    write_setting_and_activate(
        &scheme,
        &GUID_SUB_PROCESSOR,
        &GUID_PROCFREQMAX,
        source,
        max_mhz,
    )?;
    write_setting_and_activate(
        &scheme,
        &GUID_SUB_PROCESSOR,
        &GUID_PROCFREQMAX1,
        source,
        max_mhz,
    )
}

/// Sets the Windows Processor Performance Boost Mode (`PERFBOOSTMODE`) and immediately activates it.
pub fn set_cpu_boost_mode(source: PowerSource, mode: CpuBoostMode) -> Result<()> {
    let scheme = get_active_scheme_guid()?;
    write_setting_and_activate(
        &scheme,
        &GUID_SUB_PROCESSOR,
        &GUID_PERFBOOSTMODE,
        source,
        mode.as_u32(),
    )
}

/// Sets Energy Performance Preference (`PERFEPP`, `0..=100` where `0` = max performance, `100` = max battery saving).
pub fn set_cpu_epp(source: PowerSource, epp_percent: u32) -> Result<()> {
    if epp_percent > 100 {
        return Err(PerfError::InvalidParameter(format!(
            "EPP must be 0..=100, got {epp_percent}"
        )));
    }
    let scheme = get_active_scheme_guid()?;
    write_setting_and_activate(
        &scheme,
        &GUID_SUB_PROCESSOR,
        &GUID_PERFEPP,
        source,
        epp_percent,
    )
}

/// Sets Processor Minimum and Maximum Throttle States (`0..=100%`) for AC, DC, or Both.
pub fn set_processor_throttle_limits(
    source: PowerSource,
    min_percent: u32,
    max_percent: u32,
) -> Result<()> {
    if min_percent > 100 || max_percent > 100 || min_percent > max_percent {
        return Err(PerfError::InvalidParameter(format!(
            "Invalid processor throttle range: {min_percent}%..={max_percent}%"
        )));
    }
    let scheme = get_active_scheme_guid()?;
    write_setting_and_activate(
        &scheme,
        &GUID_SUB_PROCESSOR,
        &GUID_PROCTHROTTLEMIN,
        source,
        min_percent,
    )?;
    write_setting_and_activate(
        &scheme,
        &GUID_SUB_PROCESSOR,
        &GUID_PROCTHROTTLEMAX,
        source,
        max_percent,
    )
}

/// Applies a composite G-Helper tuning preset (`SilentBattery`, `Balanced`, `GamingOptimal`, `MaxTurbo`)
/// to `source` and returns the updated `CpuPowerState`.
pub fn apply_perf_preset(preset: PerfTuningPreset, source: PowerSource) -> Result<CpuPowerState> {
    let (boost, epp, min_pct, max_pct) = preset.parameters();
    set_cpu_boost_mode(source, boost)?;
    set_cpu_epp(source, epp)?;
    set_processor_throttle_limits(source, min_pct, max_pct)?;
    read_cpu_power_state()
}

/// Optional helper (requires Admin) that unhides `PERFBOOSTMODE` (`Attributes = 2`) in the legacy
/// Windows Control Panel Power Options dialog. Note: `set_cpu_boost_mode` works via `powrprof`
/// even when this registry attribute remains hidden!
pub fn unhide_processor_boost_setting() -> Result<bool> {
    const REG_PATH: &str = "SYSTEM\\CurrentControlSet\\Control\\Power\\PowerSettings\\54533251-82be-4824-96c1-47b60b740d00\\be337238-0d82-4146-a960-4f3749d470c7";
    unsafe {
        let subkey = to_wide_null(REG_PATH);
        let mut hkey = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if status != ERROR_SUCCESS {
            if status.0 == 5 {
                return Err(PerfError::AdminRequired(
                    "Unhiding PERFBOOSTMODE in HKLM requires Administrator".to_string(),
                ));
            }
            return Ok(false);
        }
        let val_name = to_wide_null("Attributes");
        let attr_val: u32 = 2;
        let bytes = attr_val.to_le_bytes();
        let res = RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_DWORD, Some(&bytes));
        let _ = RegCloseKey(hkey);
        Ok(res == ERROR_SUCCESS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_windows_processor_power_guids() {
        assert_eq!(
            format_guid(&GUID_SUB_PROCESSOR),
            "54533251-82be-4824-96c1-47b60b740d00"
        );
        assert_eq!(
            format_guid(&GUID_PERFBOOSTMODE),
            "be337238-0d82-4146-a960-4f3749d470c7"
        );
        assert_eq!(
            format_guid(&GUID_PERFEPP),
            "36687f9e-e3a5-4dbf-b1dc-15eb381c6863"
        );
        assert_eq!(
            format_guid(&GUID_PROCTHROTTLEMIN),
            "893dee8e-2bef-41e0-89c6-b55d0929964c"
        );
        assert_eq!(
            format_guid(&GUID_PROCTHROTTLEMAX),
            "bc5038f7-23e0-4960-96da-33abaf5935ec"
        );
        assert_eq!(
            format_guid(&GUID_PROCFREQMAX),
            "75b0ae3f-bce0-45a7-8c89-c9611c25e100"
        );
        assert_eq!(
            format_guid(&GUID_PROCFREQMAX1),
            "75b0ae3f-bce0-45a7-8c89-c9611c25e101"
        );
    }

    #[test]
    fn cpu_boost_mode_roundtrip_and_labels() {
        for raw in 0..=6 {
            let mode = CpuBoostMode::from_u32(raw);
            assert_eq!(mode.as_u32(), raw);
            assert!(!mode.label_fr().is_empty());
        }
        // Unknown out-of-range index defaults safely to Aggressive
        assert_eq!(CpuBoostMode::from_u32(99), CpuBoostMode::Aggressive);
    }

    #[test]
    fn perf_tuning_preset_invariants() {
        let presets = [
            PerfTuningPreset::SilentBattery,
            PerfTuningPreset::Balanced,
            PerfTuningPreset::GamingOptimal,
            PerfTuningPreset::MaxTurbo,
        ];
        for p in presets {
            let (boost, epp, min_pct, max_pct) = p.parameters();
            assert!(epp <= 100);
            assert!(min_pct <= max_pct);
            assert!(max_pct <= 100);
            if p == PerfTuningPreset::GamingOptimal {
                assert_eq!(boost, CpuBoostMode::EfficientAggressive);
            }
            if p == PerfTuningPreset::SilentBattery {
                assert_eq!(boost, CpuBoostMode::Disabled);
            }
        }
    }

    #[test]
    fn parameter_validation_rejects_out_of_bounds_without_mutating_os() {
        assert!(matches!(
            set_cpu_epp(PowerSource::Ac, 101),
            Err(PerfError::InvalidParameter(_))
        ));
        assert!(matches!(
            set_processor_throttle_limits(PowerSource::Dc, 85, 40),
            Err(PerfError::InvalidParameter(_))
        ));
        assert!(matches!(
            set_processor_throttle_limits(PowerSource::Both, 0, 105),
            Err(PerfError::InvalidParameter(_))
        ));
        assert!(matches!(
            set_cpu_max_frequency_mhz(PowerSource::Ac, 1200),
            Err(PerfError::InvalidParameter(_))
        ));
        assert!(matches!(
            set_cpu_max_frequency_mhz(PowerSource::Ac, 5500),
            Err(PerfError::InvalidParameter(_))
        ));
    }

    #[test]
    fn live_read_cpu_power_state_readonly() {
        let state = read_cpu_power_state().expect("PowerGetActiveScheme should succeed on Windows");
        println!("Live CPU Power State: {state:?}");
        assert_eq!(state.active_scheme_guid.len(), 36);
        assert!(state.ac_epp <= 100);
        assert!(state.dc_epp <= 100);
        assert!(state.ac_min_processor_state <= state.ac_max_processor_state);
        assert!(state.dc_min_processor_state <= state.dc_max_processor_state);
    }
}
