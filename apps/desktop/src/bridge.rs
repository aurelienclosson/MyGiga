//! Domain bridge connecting **MyGiga** UI state to `mygigacore::hw` (ACPI/WMI, manual fan curves,
//! battery thresholds, HID LampArray RGB) and `mygigacore::perf` (power profiles, RTX 5060 OC, drivers).
//!
//! Includes the background 2-second sensor poller that sleeps at **0.0% CPU** on a `Condvar`
//! whenever the window is hidden in the system tray.

use crate::config::{
    BatteryLimitChoice, CpuBoostChoice, KbEffectChoice, KeyboardConfig, PerfMode,
    SavedManualFanCurve, SavedOverclock,
};
use crate::i18n::{hw_error_text, tr, Language};
use mygigacore::hw::{
    BatteryChargeLimit, CurvePoint, FanMode, HardwareCapabilities, HardwareController,
    HardwareTelemetry, KeyboardBacklightConfig, LightingEffect, ManualCurveStatus,
    ManualFanCurveConfig, RgbColor,
};
use mygigacore::perf::{
    apply_perf_preset, get_internal_display_info, is_on_ac_power, read_cpu_max_frequency_mhz,
    read_cpu_power_state, read_gpu_telemetry, CpuBoostMode, CpuPowerState, DisplayInfo,
    GpuPowerState, GpuTelemetry, GpuTelemetrySource, OverclockProfile, PerfTuningPreset,
    PowerSource,
};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub fn to_hw_fan_mode(mode: PerfMode) -> FanMode {
    match mode {
        PerfMode::Silent => FanMode::Silent,
        PerfMode::Balanced => FanMode::Balanced,
        PerfMode::Performance => FanMode::Performance,
        PerfMode::TurboMax => FanMode::TurboMax,
    }
}

pub fn from_hw_fan_mode(mode: FanMode) -> PerfMode {
    match mode {
        FanMode::Silent => PerfMode::Silent,
        FanMode::Balanced => PerfMode::Balanced,
        FanMode::Performance => PerfMode::Performance,
        FanMode::TurboMax => PerfMode::TurboMax,
    }
}

pub fn to_perf_preset(mode: PerfMode) -> PerfTuningPreset {
    match mode {
        PerfMode::Silent => PerfTuningPreset::SilentBattery,
        PerfMode::Balanced => PerfTuningPreset::Balanced,
        PerfMode::Performance => PerfTuningPreset::GamingOptimal,
        PerfMode::TurboMax => PerfTuningPreset::MaxTurbo,
    }
}

pub fn to_perf_boost(choice: CpuBoostChoice) -> CpuBoostMode {
    match choice {
        CpuBoostChoice::Disabled => CpuBoostMode::Disabled,
        CpuBoostChoice::EfficientGaming => CpuBoostMode::EfficientAggressive,
        CpuBoostChoice::Aggressive => CpuBoostMode::Aggressive,
    }
}

pub fn from_perf_boost(mode: CpuBoostMode) -> CpuBoostChoice {
    match mode {
        CpuBoostMode::Disabled => CpuBoostChoice::Disabled,
        CpuBoostMode::EfficientEnabled
        | CpuBoostMode::EfficientAggressive
        | CpuBoostMode::EfficientAggressiveAtGuaranteed => CpuBoostChoice::EfficientGaming,
        CpuBoostMode::Enabled | CpuBoostMode::Aggressive | CpuBoostMode::AggressiveAtGuaranteed => {
            CpuBoostChoice::Aggressive
        }
    }
}

pub fn to_hw_keyboard_config(cfg: &KeyboardConfig) -> KeyboardBacklightConfig {
    let effect = match cfg.effect {
        KbEffectChoice::Static => LightingEffect::Static,
        KbEffectChoice::Breathing => LightingEffect::Breathing,
        KbEffectChoice::Wave => LightingEffect::Wave,
        KbEffectChoice::Cycling => LightingEffect::Cycling,
        KbEffectChoice::Off => LightingEffect::Off,
    };
    KeyboardBacklightConfig {
        effect,
        color: RgbColor {
            r: cfg.r,
            g: cfg.g,
            b: cfg.b,
        },
        brightness: cfg.brightness.min(100),
        speed: 5,
        restore_on_wake: true,
        keep_awake_on_idle: cfg.keep_awake_on_idle,
    }
}

pub fn to_hw_battery_limit(choice: BatteryLimitChoice) -> BatteryChargeLimit {
    match choice {
        BatteryLimitChoice::Desktop60 => BatteryChargeLimit::Desktop60,
        BatteryLimitChoice::Balanced80 => BatteryChargeLimit::Balanced80,
        BatteryLimitChoice::Travel100 => BatteryChargeLimit::Full100,
    }
}

pub fn from_hw_battery_limit(limit: BatteryChargeLimit) -> BatteryLimitChoice {
    match limit {
        BatteryChargeLimit::Desktop60 => BatteryLimitChoice::Desktop60,
        BatteryChargeLimit::Balanced80 => BatteryLimitChoice::Balanced80,
        BatteryChargeLimit::Full100 => BatteryLimitChoice::Travel100,
    }
}

pub fn to_hw_manual_curve(saved: &SavedManualFanCurve) -> ManualFanCurveConfig {
    let cpu_curve = saved
        .cpu_points
        .iter()
        .map(|p| CurvePoint::new(p[0], p[1]))
        .collect();
    let gpu_curve = saved
        .gpu_points
        .iter()
        .map(|p| CurvePoint::new(p[0], p[1]))
        .collect();
    ManualFanCurveConfig {
        enabled: saved.enabled,
        linked: saved.linked_fans,
        cpu_curve,
        gpu_curve,
        hysteresis_c: saved.hysteresis_c.clamp(1, 8),
        max_ramp_step_pct: 15,
        poll_interval_ms: 1500,
    }
    .sanitized()
}

pub fn from_hw_manual_curve(hw_cfg: &ManualFanCurveConfig) -> SavedManualFanCurve {
    SavedManualFanCurve {
        enabled: hw_cfg.enabled,
        linked_fans: hw_cfg.linked,
        hysteresis_c: hw_cfg.hysteresis_c,
        cpu_points: hw_cfg
            .cpu_curve
            .iter()
            .map(|p| [p.temp_c, p.duty_pct])
            .collect(),
        gpu_points: hw_cfg
            .gpu_curve
            .iter()
            .map(|p| [p.temp_c, p.duty_pct])
            .collect(),
    }
}

pub fn build_overclock_profile(
    saved: &SavedOverclock,
    boost: CpuBoostChoice,
    epp: u8,
    on_ac: bool,
) -> OverclockProfile {
    OverclockProfile {
        gpu_core_offset_mhz: saved.gpu_core_offset_mhz.clamp(-200, 250),
        gpu_mem_offset_mhz: saved.gpu_mem_offset_mhz.clamp(-500, 1000),
        gpu_locked_core_range_mhz: None,
        cpu_boost_mode: Some(to_perf_boost(boost)),
        cpu_max_freq_mhz: if saved.cpu_max_freq_mhz == 0 {
            0
        } else {
            saved.cpu_max_freq_mhz.clamp(2000, 4800)
        },
        cpu_epp: Some(epp.min(100) as u32),
        power_source: if on_ac {
            PowerSource::Ac
        } else {
            PowerSource::Dc
        },
    }
}

/// Synchronously applies a hardware WMI fan mode (`mygigacore::hw`) + CPU Boost/EPP preset (`mygigacore::perf`).
pub fn apply_synchronized_mode(
    hw: &HardwareController,
    mode: PerfMode,
    on_ac: bool,
    lang: Language,
) -> (bool, String) {
    let source = if on_ac {
        PowerSource::Ac
    } else {
        PowerSource::Dc
    };
    let preset = to_perf_preset(mode);
    let cpu_res = apply_perf_preset(preset, source);
    let fan_res = hw.apply_fan_mode(to_hw_fan_mode(mode));
    let power_tag = if on_ac {
        tr(lang, "AC", "Secteur")
    } else {
        tr(lang, "Battery", "Batterie")
    };
    let mode_lbl = mode.label(lang);

    match (fan_res, cpu_res) {
        (Ok(()), Ok(_)) => (
            true,
            match lang {
                Language::En => format!(
                    "{mode_lbl} profile ({power_tag}) applied: WMI Cooling + CPU Boost/EPP synchronized."
                ),
                Language::Fr => format!(
                    "Profil {mode_lbl} ({power_tag}) appliqué : Ventilation WMI + CPU Boost/EPP synchronisés."
                ),
            },
        ),
        (Err(hw_err), Ok(_)) => (
            false,
            match lang {
                Language::En => format!(
                    "CPU Boost/EPP {mode_lbl} applied ({power_tag}) • Cooling: {}",
                    hw_error_text(lang, &hw_err)
                ),
                Language::Fr => format!(
                    "CPU Boost/EPP {mode_lbl} appliqué ({power_tag}) • Ventilation : {}",
                    hw_error_text(lang, &hw_err)
                ),
            },
        ),
        (Ok(()), Err(cpu_err)) => (
            false,
            match lang {
                Language::En => format!("Cooling {mode_lbl} applied • CPU Power: {cpu_err}"),
                Language::Fr => {
                    format!("Ventilation {mode_lbl} appliquée • Alimentation CPU : {cpu_err}")
                }
            },
        ),
        (Err(hw_err), Err(cpu_err)) => (
            false,
            format!("{} | CPU: {cpu_err}", hw_error_text(lang, &hw_err)),
        ),
    }
}

#[derive(Debug, Clone)]
pub struct LiveTelemetrySnapshot {
    pub hw: HardwareTelemetry,
    pub curve_status: ManualCurveStatus,
    pub gpu: GpuTelemetry,
    pub display: Option<DisplayInfo>,
    pub cpu_power: Option<CpuPowerState>,
    pub cpu_max_freq_ac_mhz: u32,
    pub on_ac: bool,
    pub updated_at: Option<Instant>,
}

impl Default for LiveTelemetrySnapshot {
    fn default() -> Self {
        Self {
            hw: HardwareTelemetry::default(),
            curve_status: ManualCurveStatus {
                active: false,
                linked: true,
                cpu_temp_c: None,
                gpu_temp_c: None,
                target_cpu_duty_pct: 0,
                target_gpu_duty_pct: 0,
                applied_cpu_raw_duty: 0,
                applied_gpu_raw_duty: 0,
                fan1_rpm: None,
                fan2_rpm: None,
                safety_override_active: false,
                last_error: None,
            },
            gpu: GpuTelemetry {
                name: "GPU NVIDIA".to_string(),
                vendor: "NVIDIA".to_string(),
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
            },
            display: None,
            cpu_power: None,
            cpu_max_freq_ac_mhz: 0,
            on_ac: is_on_ac_power().unwrap_or(true),
            updated_at: None,
        }
    }
}

struct PollerControl {
    visible: bool,
    force_wake: bool,
    shutdown: bool,
}

pub struct SensorPoller {
    state: Arc<Mutex<LiveTelemetrySnapshot>>,
    ctrl: Arc<(Mutex<PollerControl>, Condvar)>,
}

impl SensorPoller {
    pub fn start(hw_ctrl: HardwareController, initial_visible: bool) -> Self {
        let initial_display = get_internal_display_info().ok();
        let initial_cpu_power = read_cpu_power_state().ok();
        let initial_freq_cap = read_cpu_max_frequency_mhz().map(|(ac, _)| ac).unwrap_or(0);
        let initial_ac = is_on_ac_power().unwrap_or(true);

        let init_snap = LiveTelemetrySnapshot {
            display: initial_display,
            cpu_power: initial_cpu_power,
            cpu_max_freq_ac_mhz: initial_freq_cap,
            on_ac: initial_ac,
            updated_at: Some(Instant::now()),
            ..LiveTelemetrySnapshot::default()
        };

        let state = Arc::new(Mutex::new(init_snap));
        let ctrl = Arc::new((
            Mutex::new(PollerControl {
                visible: initial_visible,
                force_wake: initial_visible,
                shutdown: false,
            }),
            Condvar::new(),
        ));

        let state_bg = Arc::clone(&state);
        let ctrl_bg = Arc::clone(&ctrl);

        std::thread::Builder::new()
            .name("mygiga-sensors-2s".into())
            .spawn(move || loop {
                {
                    let (lock, cvar) = &*ctrl_bg;
                    let mut guard = match lock.lock() {
                        Ok(g) => g,
                        Err(p) => p.into_inner(),
                    };
                    while !guard.shutdown && !guard.visible && !guard.force_wake {
                        guard = match cvar.wait(guard) {
                            Ok(g) => g,
                            Err(p) => p.into_inner(),
                        };
                    }
                    if guard.shutdown {
                        break;
                    }
                    if !guard.force_wake {
                        let (g2, _) = match cvar.wait_timeout(guard, Duration::from_secs(2)) {
                            Ok(res) => res,
                            Err(p) => p.into_inner(),
                        };
                        guard = g2;
                        if guard.shutdown {
                            break;
                        }
                        if !guard.visible && !guard.force_wake {
                            continue;
                        }
                    }
                    guard.force_wake = false;
                }

                let hw_tel = hw_ctrl.read_telemetry().unwrap_or_default();
                let curve_st = hw_ctrl.manual_curve_status();
                let on_ac = hw_tel.ac_online.or_else(is_on_ac_power).unwrap_or(true);
                let gpu_tel = read_gpu_telemetry(false);
                let disp = get_internal_display_info().ok();
                let cpu_pwr = read_cpu_power_state().ok();

                if let Ok(mut snap) = state_bg.lock() {
                    snap.hw = hw_tel;
                    snap.curve_status = curve_st;
                    snap.gpu = gpu_tel;
                    if disp.is_some() {
                        snap.display = disp;
                    }
                    if cpu_pwr.is_some() {
                        snap.cpu_power = cpu_pwr;
                    }
                    snap.on_ac = on_ac;
                    snap.updated_at = Some(Instant::now());
                }
            })
            .ok();

        Self { state, ctrl }
    }

    #[cfg(test)]
    pub fn stopped_for_test() -> Self {
        Self {
            state: Arc::new(Mutex::new(LiveTelemetrySnapshot::default())),
            ctrl: Arc::new((
                Mutex::new(PollerControl {
                    visible: false,
                    force_wake: false,
                    shutdown: true,
                }),
                Condvar::new(),
            )),
        }
    }

    pub fn snapshot(&self) -> LiveTelemetrySnapshot {
        match self.state.lock() {
            Ok(g) => g.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    pub fn set_visible(&self, visible: bool) {
        let (lock, cvar) = &*self.ctrl;
        if let Ok(mut g) = lock.lock() {
            let became_visible = visible && !g.visible;
            g.visible = visible;
            if became_visible {
                g.force_wake = true;
            }
            cvar.notify_all();
        }
    }

    pub fn request_immediate_refresh(&self) {
        let (lock, cvar) = &*self.ctrl;
        if let Ok(mut g) = lock.lock() {
            g.force_wake = true;
            cvar.notify_all();
        }
    }

    pub fn shutdown(&self) {
        let (lock, cvar) = &*self.ctrl;
        if let Ok(mut g) = lock.lock() {
            g.shutdown = true;
            cvar.notify_all();
        }
    }

    pub fn shutdown_handle(&self) -> impl FnOnce() + Send + 'static {
        let ctrl = Arc::clone(&self.ctrl);
        move || {
            let (lock, cvar) = &*ctrl;
            if let Ok(mut g) = lock.lock() {
                g.shutdown = true;
                cvar.notify_all();
            }
        }
    }
}

impl Drop for SensorPoller {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn format_header_device_badge(
    caps: &HardwareCapabilities,
    fallback_model: &str,
    gpu_name: &str,
) -> String {
    let raw_model = if !caps.model_name.trim().is_empty() && caps.model_name != "Unknown" {
        caps.model_name.trim()
    } else {
        fallback_model.trim()
    };

    let clean_gpu = gpu_name
        .replace("NVIDIA GeForce ", "")
        .replace("Laptop GPU", "")
        .trim()
        .to_string();

    if !clean_gpu.is_empty()
        && !clean_gpu.contains("non détecté")
        && !clean_gpu.eq_ignore_ascii_case("GPU NVIDIA")
    {
        format!("{raw_model} • {clean_gpu}")
    } else {
        raw_model.to_string()
    }
}
