//! Hardware EC fan duty tables (`0..=229`), `FanMode` WMI sequences, and `SmartAutoProfile` hysteresis.

use serde::{Deserialize, Serialize};

use crate::hw::telemetry::HardwareTelemetry;

/// Official 16-step hardware fan duty register table (`0..=229`) extracted from Gigabyte `ComData.dll`.
pub const GIGABYTE_EC_DUTY_TABLE: [u8; 16] = [
    57, 68, 80, 91, 103, 114, 125, 137, 148, 160, 171, 183, 194, 206, 217, 229,
];

/// Maximum raw EC fan duty value (`0xE5` = `229` = 100% fan speed).
pub const GIGABYTE_MAX_FAN_DUTY: u8 = 229;

/// Maps a `0..=100` percentage to Gigabyte's 16-step hardware duty register value (`0` or `57..=229`).
///
/// - `0%` -> `0` (fan stopped)
/// - `1..=25%` -> `57` (minimum reliable fan spin floor; `1..=56` can stall the motor)
/// - `80%` -> `183` (`0xB7`, mandatory `>= 85 °C` safety floor)
/// - `100%` -> `229` (`0xE5`, mandatory `>= 90 °C` full speed)
pub fn percent_to_ec_duty(percent: u8) -> u8 {
    let pct = percent.min(100);
    if pct == 0 {
        return 0;
    }
    if pct >= 100 {
        return GIGABYTE_MAX_FAN_DUTY;
    }
    let clamped = pct.clamp(25, 100) as usize;
    let idx = ((clamped - 25) * (GIGABYTE_EC_DUTY_TABLE.len() - 1) + 37) / 75;
    GIGABYTE_EC_DUTY_TABLE[idx.min(GIGABYTE_EC_DUTY_TABLE.len() - 1)]
}

/// Converts a raw Gigabyte EC duty byte (`0..=229`) to a normalized `0..=100` percentage.
pub fn ec_duty_to_percent(raw_duty: u8) -> u8 {
    if raw_duty == 0 {
        return 0;
    }
    let clamped = raw_duty.min(GIGABYTE_MAX_FAN_DUTY) as u32;
    ((clamped * 100 + (GIGABYTE_MAX_FAN_DUTY as u32 / 2)) / GIGABYTE_MAX_FAN_DUTY as u32).min(100)
        as u8
}

/// Gigabyte Gaming A16 hardware fan & platform TGP profile preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FanMode {
    /// Quiet / Silent / Eco mode (50W dGPU TGP cap, silent acoustic curve)
    Silent,
    /// Normal / Balanced automatic EC profile
    #[default]
    Balanced,
    /// Gaming / High-performance cooling profile (unlocks 85W RTX Dynamic Boost + Gaming EC curve)
    Performance,
    /// 100% Maximum Turbo fan duty (`229` on CPU & GPU fans + 85W max platform budget)
    TurboMax,
}

/// Exact `GB_WMIACPI_Set` `(MethodName, Data: u8)` command sequences verified on `GIGABYTE GAMING A16 CVH` (`GA6CVH`).
///
/// Combines `SetFanModeNotify` (`MethodId 237` / `0xED` controlling 50W..85W platform TGP)
/// with the 4 EC fan governance registers in exact OEM execution order.
pub fn fan_mode_wmi_sequence(mode: FanMode) -> &'static [(&'static str, u8)] {
    const SILENT_SEQ: &[(&str, u8)] = &[
        ("SetFanModeNotify", 0),
        ("SetFixedFanStatus", 0),
        ("SetStepFanStatus", 0),
        ("SetAutoFanStatus", 0),
        ("SetNvThermalTarget", 1),
    ];
    const BALANCED_SEQ: &[(&str, u8)] = &[
        ("SetFanModeNotify", 1),
        ("SetFixedFanStatus", 0),
        ("SetStepFanStatus", 0),
        ("SetAutoFanStatus", 0),
        ("SetNvThermalTarget", 0),
    ];
    const PERFORMANCE_SEQ: &[(&str, u8)] = &[
        ("SetFanModeNotify", 2),
        ("SetFixedFanStatus", 0),
        ("SetStepFanStatus", 0),
        ("SetAutoFanStatus", 1),
        ("SetNvThermalTarget", 0),
    ];
    const TURBO_MAX_SEQ: &[(&str, u8)] = &[
        ("SetFanModeNotify", 3),
        ("SetAutoFanStatus", 0),
        ("SetNvThermalTarget", 0),
        ("SetFixedFanSpeed", GIGABYTE_MAX_FAN_DUTY),
        ("SetGPUFanDuty", GIGABYTE_MAX_FAN_DUTY),
        ("SetStepFanStatus", 1),
        ("SetFixedFanStatus", 1),
    ];

    match mode {
        FanMode::Silent => SILENT_SEQ,
        FanMode::Balanced => BALANCED_SEQ,
        FanMode::Performance => PERFORMANCE_SEQ,
        FanMode::TurboMax => TURBO_MAX_SEQ,
    }
}

impl FanMode {
    pub const ALL: [FanMode; 4] = [
        Self::Silent,
        Self::Balanced,
        Self::Performance,
        Self::TurboMax,
    ];

    /// French UI label matching G-Helper style cards.
    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Silent => "Silencieux",
            Self::Balanced => "Équilibré",
            Self::Performance => "Performance",
            Self::TurboMax => "Turbo 100%",
        }
    }

    /// English technical label matching Gigabyte EC terminology.
    pub fn label_en(self) -> &'static str {
        match self {
            Self::Silent => "Quiet",
            Self::Balanced => "Normal",
            Self::Performance => "Gaming",
            Self::TurboMax => "Turbo Max (100%)",
        }
    }

    /// Numeric tier rank (`0..=3`) used by hysteresis comparisons.
    pub fn rank(self) -> u8 {
        match self {
            Self::Silent => 0,
            Self::Balanced => 1,
            Self::Performance => 2,
            Self::TurboMax => 3,
        }
    }

    /// Exact `GB_WMIACPI_Set` command sequence for this mode.
    pub fn wmi_sequence(self) -> &'static [(&'static str, u8)] {
        fan_mode_wmi_sequence(self)
    }
}

/// Configurable temperature thresholds (°C) and dwell timers (ms) for [`SmartAutoProfile`].
///
/// Because Gigabyte A16 EC firmware rejects arbitrary continuous PWM curves, `SmartAutoProfile`
/// provides smooth, oscillation-free software hysteresis across the native hardware presets based
/// on `max(CPU °C, GPU °C)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmartAutoConfig {
    pub silent_to_balanced_c: f32,
    pub balanced_to_silent_c: f32,
    pub balanced_to_perf_c: f32,
    pub perf_to_balanced_c: f32,
    pub perf_to_turbo_c: f32,
    pub turbo_to_perf_c: f32,
    /// Minimum time (ms) temperature must remain above upward threshold before ramping up
    /// (bypassed immediately if temp reaches `perf_to_turbo_c`).
    pub min_rampup_dwell_ms: u64,
    /// Minimum time (ms) temperature must remain below downward threshold before stepping down.
    pub min_cooldown_dwell_ms: u64,
}

impl Default for SmartAutoConfig {
    fn default() -> Self {
        Self {
            silent_to_balanced_c: 62.0,
            balanced_to_silent_c: 54.0,
            balanced_to_perf_c: 78.0,
            perf_to_balanced_c: 70.0,
            perf_to_turbo_c: 90.0,
            turbo_to_perf_c: 82.0,
            min_rampup_dwell_ms: 2_000,
            min_cooldown_dwell_ms: 8_000,
        }
    }
}

/// Stateful smart-hysteresis fan controller preventing rapid fan mode hunting/oscillation.
#[derive(Debug, Clone)]
pub struct SmartAutoProfile {
    config: SmartAutoConfig,
    current_mode: FanMode,
    pending_target: Option<(FanMode, u64)>,
    initialized: bool,
}

impl Default for SmartAutoProfile {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl SmartAutoProfile {
    pub fn new(config: SmartAutoConfig) -> Self {
        Self {
            config,
            current_mode: FanMode::Balanced,
            pending_target: None,
            initialized: false,
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(SmartAutoConfig::default())
    }

    pub fn config(&self) -> &SmartAutoConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: SmartAutoConfig) {
        self.config = config;
        self.pending_target = None;
    }

    pub fn current_mode(&self) -> FanMode {
        self.current_mode
    }

    pub fn reset(&mut self, initial_mode: FanMode) {
        self.current_mode = initial_mode;
        self.pending_target = None;
        self.initialized = true;
    }

    /// Evaluates live CPU and GPU temperatures at timestamp `now_ms` (monotonic milliseconds).
    /// Returns `Some(new_mode)` ONLY when a hysteresis transition completes and hardware should be updated.
    pub fn evaluate(
        &mut self,
        cpu_temp_c: Option<f32>,
        gpu_temp_c: Option<f32>,
        now_ms: u64,
    ) -> Option<FanMode> {
        let peak_temp = match (cpu_temp_c, gpu_temp_c) {
            (Some(c), Some(g)) => c.max(g),
            (Some(c), None) => c,
            (None, Some(g)) => g,
            (None, None) => return None,
        };

        if !peak_temp.is_finite() {
            return None;
        }

        if !self.initialized {
            let initial = self.instant_bucket(peak_temp);
            self.current_mode = initial;
            self.initialized = true;
            self.pending_target = None;
            return Some(initial);
        }

        let desired = self.desired_next_mode(peak_temp);
        if desired == self.current_mode {
            self.pending_target = None;
            return None;
        }

        // Emergency thermal ceiling: jump immediately without waiting for dwell timer.
        if desired == FanMode::TurboMax && peak_temp >= self.config.perf_to_turbo_c {
            self.current_mode = FanMode::TurboMax;
            self.pending_target = None;
            return Some(FanMode::TurboMax);
        }

        let required_dwell = if desired.rank() > self.current_mode.rank() {
            self.config.min_rampup_dwell_ms
        } else {
            self.config.min_cooldown_dwell_ms
        };

        match self.pending_target {
            Some((pending_mode, since_ms)) if pending_mode == desired => {
                if now_ms.saturating_sub(since_ms) >= required_dwell {
                    self.current_mode = desired;
                    self.pending_target = None;
                    Some(desired)
                } else {
                    None
                }
            }
            _ => {
                if required_dwell == 0 {
                    self.current_mode = desired;
                    self.pending_target = None;
                    Some(desired)
                } else {
                    self.pending_target = Some((desired, now_ms));
                    None
                }
            }
        }
    }

    pub fn evaluate_telemetry(
        &mut self,
        telemetry: &HardwareTelemetry,
        now_ms: u64,
    ) -> Option<FanMode> {
        self.evaluate(telemetry.cpu_temp_c, telemetry.gpu_temp_c, now_ms)
    }

    fn instant_bucket(&self, temp_c: f32) -> FanMode {
        if temp_c >= self.config.perf_to_turbo_c {
            FanMode::TurboMax
        } else if temp_c >= self.config.balanced_to_perf_c {
            FanMode::Performance
        } else if temp_c >= self.config.silent_to_balanced_c {
            FanMode::Balanced
        } else {
            FanMode::Silent
        }
    }

    fn desired_next_mode(&self, temp_c: f32) -> FanMode {
        match self.current_mode {
            FanMode::Silent => {
                if temp_c >= self.config.perf_to_turbo_c {
                    FanMode::TurboMax
                } else if temp_c >= self.config.balanced_to_perf_c {
                    FanMode::Performance
                } else if temp_c >= self.config.silent_to_balanced_c {
                    FanMode::Balanced
                } else {
                    FanMode::Silent
                }
            }
            FanMode::Balanced => {
                if temp_c >= self.config.perf_to_turbo_c {
                    FanMode::TurboMax
                } else if temp_c >= self.config.balanced_to_perf_c {
                    FanMode::Performance
                } else if temp_c <= self.config.balanced_to_silent_c {
                    FanMode::Silent
                } else {
                    FanMode::Balanced
                }
            }
            FanMode::Performance => {
                if temp_c >= self.config.perf_to_turbo_c {
                    FanMode::TurboMax
                } else if temp_c <= self.config.perf_to_balanced_c {
                    FanMode::Balanced
                } else {
                    FanMode::Performance
                }
            }
            FanMode::TurboMax => {
                if temp_c <= self.config.turbo_to_perf_c {
                    FanMode::Performance
                } else {
                    FanMode::TurboMax
                }
            }
        }
    }
}
