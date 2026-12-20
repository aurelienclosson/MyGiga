//! Manual Fan Curve Engine (`curve.rs`) for **MyGiga v2.0** (`a16-hw`).
//!
//! Features:
//! - 4..=8 monotonic control points (`20..=100 °C`, `0..=100 %`) for independent or linked
//!   **CPU Fan 1** (`SetFixedFanSpeed`) and **GPU Fan 2** (`SetGPUFanDuty`) control.
//! - **Mandatory Thermal Safety Floor**: `>= 85 °C` clamps to `>= 80%` duty; `>= 90 °C` clamps
//!   to `100%` (`229` raw EC) both on curve points and during live interpolation.
//! - Configurable temperature hysteresis (`1..=8 °C`) and ramp-rate smoothing (`%` per tick,
//!   bypassed upward inside the `>= 85 °C` safety zone).
//! - 4 Material Design 3 presets: `Silencieux`, `Linéaire`, `Gaming`, `Max 100%`.

use serde::{Deserialize, Serialize};

use crate::error::HwError;
use crate::fan::percent_to_ec_duty;

pub const MIN_CURVE_POINTS: usize = 4;
pub const MAX_CURVE_POINTS: usize = 8;
pub const MIN_CURVE_TEMP_C: u8 = 20;
pub const MAX_CURVE_TEMP_C: u8 = 100;
/// Maximum temperature (`< 50 °C`) below which 0-RPM (`0` raw EC duty) fan-stop is permitted.
pub const MAX_FAN_OFF_TEMP_C: f32 = 50.0;
/// Minimum spin percentage (`25%` -> `57` raw EC) enforced whenever `temp_c >= 50.0 °C` and curve asks for `0%`.
pub const MIN_SPIN_DUTY_ABOVE_50C_PCT: u8 = 25;

pub const THERMAL_SAFETY_FLOOR_TEMP_C: f32 = 85.0;
pub const THERMAL_SAFETY_FLOOR_DUTY_PCT: u8 = 80;
pub const THERMAL_SAFETY_CEILING_TEMP_C: f32 = 90.0;
pub const THERMAL_SAFETY_CEILING_DUTY_PCT: u8 = 100;

/// Exact `GB_WMIACPI_Set` Hardware EC Failsafe sequence executed on `stop_manual_fan_curve()` and `Drop`
/// so fans always return to automatic EC thermal governance and can NEVER remain stuck.
pub const EC_FAILSAFE_AUTO_SEQUENCE: &[(&str, u8)] = &[
    ("SetFixedFanStatus", 0),
    ("SetStepFanStatus", 0),
    ("SetAutoFanStatus", 1),
];

/// Exact `GB_WMIACPI_Set` sequence to engage manual fixed/step fan duty mode before writing duties.
pub const EC_MANUAL_ENGAGE_SEQUENCE: &[(&str, u8)] = &[
    ("SetAutoFanStatus", 0),
    ("SetNvThermalTarget", 0),
    ("SetStepFanStatus", 1),
    ("SetFixedFanStatus", 1),
];

/// Single `(temperature °C, fan duty %)` control point on a manual fan curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CurvePoint {
    /// Temperature in °C (`20..=100`).
    pub temp_c: u8,
    /// Fan duty target percentage (`0..=100`).
    pub duty_pct: u8,
}

impl CurvePoint {
    pub const fn new(temp_c: u8, duty_pct: u8) -> Self {
        Self { temp_c, duty_pct }
    }
}

/// Built-in manual fan curve presets for the **Ventilation** Material Design 3 view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FanCurvePreset {
    /// Ultra-quiet 0-RPM idle profile with smooth mid-range ramp and mandatory 85/90 °C safety floor.
    Silent,
    /// Clean linear diagonal across `35..=90 °C`.
    Linear,
    /// Proactive gaming cooling curve keeping dGPU Dynamic Boost headroom unlocked.
    #[default]
    Gaming,
    /// Constant 100% (`229` raw EC) maximum airflow across all temperatures.
    Max100,
}

impl FanCurvePreset {
    pub const ALL: [FanCurvePreset; 4] = [Self::Silent, Self::Linear, Self::Gaming, Self::Max100];

    /// French UI pill label matching the MyGiga Material Design 3 Ventilation view.
    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Silent => "Silencieux",
            Self::Linear => "Linéaire",
            Self::Gaming => "Gaming",
            Self::Max100 => "Max 100%",
        }
    }

    /// Canonical 6-point monotonic curve (`20..=100 °C`, safety-floor compliant).
    pub fn points(self) -> Vec<CurvePoint> {
        match self {
            Self::Silent => vec![
                CurvePoint::new(35, 0),
                CurvePoint::new(48, 0),
                CurvePoint::new(56, 25),
                CurvePoint::new(72, 48),
                CurvePoint::new(85, 80),
                CurvePoint::new(90, 100),
            ],
            Self::Linear => vec![
                CurvePoint::new(35, 20),
                CurvePoint::new(50, 35),
                CurvePoint::new(65, 50),
                CurvePoint::new(75, 65),
                CurvePoint::new(85, 80),
                CurvePoint::new(90, 100),
            ],
            Self::Gaming => vec![
                CurvePoint::new(35, 22),
                CurvePoint::new(50, 38),
                CurvePoint::new(65, 58),
                CurvePoint::new(75, 74),
                CurvePoint::new(85, 88),
                CurvePoint::new(90, 100),
            ],
            Self::Max100 => vec![
                CurvePoint::new(30, 100),
                CurvePoint::new(50, 100),
                CurvePoint::new(70, 100),
                CurvePoint::new(80, 100),
                CurvePoint::new(85, 100),
                CurvePoint::new(90, 100),
            ],
        }
    }

    /// Builds a full [`ManualFanCurveConfig`] initialized from this preset.
    pub fn to_config(self) -> ManualFanCurveConfig {
        let pts = self.points();
        ManualFanCurveConfig {
            enabled: false,
            linked: false,
            cpu_curve: pts.clone(),
            gpu_curve: pts,
            hysteresis_c: 3,
            max_ramp_step_pct: 15,
            poll_interval_ms: 1_500,
        }
    }
}

/// Enforces the mandatory thermal safety floor on any `(temp_c, duty_pct)` pair:
/// - `temp_c >= 90.0 °C` -> `100%` (`229` raw EC)
/// - `temp_c >= 85.0 °C` -> `>= 80%`
pub fn apply_thermal_safety_floor(temp_c: f32, duty_pct: u8) -> u8 {
    let clamped = duty_pct.min(100);
    if !temp_c.is_finite() {
        return clamped.max(THERMAL_SAFETY_FLOOR_DUTY_PCT);
    }
    if temp_c >= THERMAL_SAFETY_CEILING_TEMP_C {
        THERMAL_SAFETY_CEILING_DUTY_PCT
    } else if temp_c >= THERMAL_SAFETY_FLOOR_TEMP_C {
        clamped.max(THERMAL_SAFETY_FLOOR_DUTY_PCT)
    } else {
        clamped
    }
}

/// Sanitizes an arbitrary slice of [`CurvePoint`]s into a valid `4..=8` point monotonic curve
/// within `20..=100 °C` and `0..=100 %`, strictly enforcing the `>= 85 °C` (`>= 80%`) and
/// `>= 90 °C` (`100%`) mandatory thermal safety floors.
pub fn sanitize_curve_points(points: &[CurvePoint]) -> Vec<CurvePoint> {
    if points.is_empty() {
        return FanCurvePreset::Gaming.points();
    }

    let mut pts: Vec<CurvePoint> = points
        .iter()
        .map(|p| {
            let t = p.temp_c.clamp(MIN_CURVE_TEMP_C, MAX_CURVE_TEMP_C);
            let d = apply_thermal_safety_floor(t as f32, p.duty_pct.min(100));
            CurvePoint::new(t, d)
        })
        .collect();

    // Sort by ascending temperature, breaking ties by higher duty
    pts.sort_by(|a, b| {
        a.temp_c
            .cmp(&b.temp_c)
            .then_with(|| b.duty_pct.cmp(&a.duty_pct))
    });
    // Deduplicate identical temperatures (keeping first = highest duty)
    pts.dedup_by(|a, b| a.temp_c == b.temp_c);

    // Pad up to MIN_CURVE_POINTS (4) if user supplied fewer than 4 distinct points
    const FALLBACK_TEMPS: [u8; 6] = [35, 55, 70, 80, 85, 90];
    for &anchor_t in &FALLBACK_TEMPS {
        if pts.len() >= MIN_CURVE_POINTS {
            break;
        }
        if !pts.iter().any(|p| p.temp_c == anchor_t) {
            let interp = interpolate_sorted_raw(&pts, anchor_t as f32);
            let safe_d = apply_thermal_safety_floor(anchor_t as f32, interp);
            pts.push(CurvePoint::new(anchor_t, safe_d));
            pts.sort_by_key(|p| p.temp_c);
        }
    }

    // Still < 4 (e.g. clustered around fallback anchors)? Scan 20..=100 for free slots.
    if pts.len() < MIN_CURVE_POINTS {
        for anchor_t in MIN_CURVE_TEMP_C..=MAX_CURVE_TEMP_C {
            if pts.len() >= MIN_CURVE_POINTS {
                break;
            }
            if !pts.iter().any(|p| p.temp_c == anchor_t) {
                let interp = interpolate_sorted_raw(&pts, anchor_t as f32);
                let safe_d = apply_thermal_safety_floor(anchor_t as f32, interp);
                pts.push(CurvePoint::new(anchor_t, safe_d));
                pts.sort_by_key(|p| p.temp_c);
            }
        }
    }

    // Downsample to MAX_CURVE_POINTS (8) while preserving first, last, and safety-critical high points
    if pts.len() > MAX_CURVE_POINTS {
        let total = pts.len();
        let mut reduced = Vec::with_capacity(MAX_CURVE_POINTS);
        for i in 0..MAX_CURVE_POINTS {
            let idx = (i * (total - 1) + (MAX_CURVE_POINTS - 1) / 2) / (MAX_CURVE_POINTS - 1);
            reduced.push(pts[idx]);
        }
        reduced.dedup_by(|a, b| a.temp_c == b.temp_c);
        pts = reduced;
    }

    // Enforce monotonic non-decreasing duty_pct + safety floor left-to-right
    let mut running_duty = 0u8;
    for p in &mut pts {
        let d = apply_thermal_safety_floor(p.temp_c as f32, p.duty_pct);
        running_duty = running_duty.max(d);
        p.duty_pct = running_duty;
    }

    pts
}

/// Validates that `points` already meets all invariants (4..=8 strictly increasing temperatures
/// in `20..=100 °C`, monotonic non-decreasing duties in `0..=100 %`, and 85/90 °C safety floor).
pub fn validate_curve_points(points: &[CurvePoint]) -> Result<(), HwError> {
    if !(MIN_CURVE_POINTS..=MAX_CURVE_POINTS).contains(&points.len()) {
        return Err(HwError::InvalidParameter(format!(
            "La courbe doit contenir entre {MIN_CURVE_POINTS} et {MAX_CURVE_POINTS} points ({} fournis)",
            points.len()
        )));
    }

    for (idx, p) in points.iter().enumerate() {
        if !(MIN_CURVE_TEMP_C..=MAX_CURVE_TEMP_C).contains(&p.temp_c) {
            return Err(HwError::InvalidParameter(format!(
                "Point #{idx}: température {} °C hors plage [{MIN_CURVE_TEMP_C}..={MAX_CURVE_TEMP_C}]",
                p.temp_c
            )));
        }
        if p.duty_pct > 100 {
            return Err(HwError::InvalidParameter(format!(
                "Point #{idx}: vitesse {} % supérieure à 100 %",
                p.duty_pct
            )));
        }
        if p.temp_c >= 90 && p.duty_pct < 100 {
            return Err(HwError::InvalidParameter(format!(
                "Plancher thermique sécurité : à {} °C (>= 90 °C), la vitesse doit être 100 %",
                p.temp_c
            )));
        }
        if p.temp_c >= 85 && p.duty_pct < 80 {
            return Err(HwError::InvalidParameter(format!(
                "Plancher thermique sécurité : à {} °C (>= 85 °C), la vitesse doit être >= 80 %",
                p.temp_c
            )));
        }
        if idx > 0 {
            let prev = points[idx - 1];
            if p.temp_c <= prev.temp_c {
                return Err(HwError::InvalidParameter(
                    "Les températures des points de la courbe doivent être strictement croissantes"
                        .to_string(),
                ));
            }
            if p.duty_pct < prev.duty_pct {
                return Err(HwError::InvalidParameter(
                    "La courbe de ventilation doit être monotone croissante".to_string(),
                ));
            }
        }
    }

    Ok(())
}

fn interpolate_sorted_raw(sorted_pts: &[CurvePoint], temp_c: f32) -> u8 {
    if sorted_pts.is_empty() {
        return THERMAL_SAFETY_FLOOR_DUTY_PCT;
    }
    let first = sorted_pts[0];
    if temp_c <= first.temp_c as f32 {
        return first.duty_pct;
    }
    let last = sorted_pts[sorted_pts.len() - 1];
    if temp_c >= last.temp_c as f32 {
        return last.duty_pct;
    }

    for pair in sorted_pts.windows(2) {
        let p0 = pair[0];
        let p1 = pair[1];
        let t0 = p0.temp_c as f32;
        let t1 = p1.temp_c as f32;
        if temp_c >= t0 && temp_c <= t1 {
            let span = (t1 - t0).max(f32::EPSILON);
            let frac = ((temp_c - t0) / span).clamp(0.0, 1.0);
            let d = p0.duty_pct as f32 + frac * (p1.duty_pct as f32 - p0.duty_pct as f32);
            return d.round().clamp(0.0, 100.0) as u8;
        }
    }

    last.duty_pct
}

/// Evaluates piecewise-linear fan duty (`0..=100 %`) at `temp_c` across `points`,
/// unconditionally enforcing the mandatory `>= 85 °C => >= 80%` and `>= 90 °C => 100%` safety floor.
pub fn interpolate_curve_duty(points: &[CurvePoint], temp_c: f32) -> u8 {
    if !temp_c.is_finite() {
        return THERMAL_SAFETY_FLOOR_DUTY_PCT;
    }
    if temp_c >= THERMAL_SAFETY_CEILING_TEMP_C {
        return THERMAL_SAFETY_CEILING_DUTY_PCT;
    }
    let sanitized = sanitize_curve_points(points);
    let raw = interpolate_sorted_raw(&sanitized, temp_c);
    apply_thermal_safety_floor(temp_c, raw)
}

/// User-configurable manual fan curve profile for CPU Fan 1 and GPU Fan 2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualFanCurveConfig {
    /// Whether manual fan curve control is active.
    pub enabled: bool,
    /// When `true`, `cpu_curve` drives both CPU Fan 1 and GPU Fan 2 synchronously using `max(CPU °C, GPU °C)`.
    pub linked: bool,
    /// 4..=8 monotonic points for CPU Fan 1 (`SetFixedFanSpeed`).
    pub cpu_curve: Vec<CurvePoint>,
    /// 4..=8 monotonic points for GPU Fan 2 (`SetGPUFanDuty`).
    pub gpu_curve: Vec<CurvePoint>,
    /// Downward temperature hysteresis deadband in °C (`1..=8 °C`, default `3`).
    pub hysteresis_c: u8,
    /// Maximum duty percentage step per update tick for smooth acoustic transitions (`1..=100`, default `15`;
    /// bypassed upward whenever `temp >= 85 °C`).
    pub max_ramp_step_pct: u8,
    /// Sensor polling interval in milliseconds (`500..=5000`, default `1500`).
    pub poll_interval_ms: u64,
}

impl Default for ManualFanCurveConfig {
    fn default() -> Self {
        FanCurvePreset::Gaming.to_config()
    }
}

impl ManualFanCurveConfig {
    pub fn from_preset(preset: FanCurvePreset) -> Self {
        preset.to_config()
    }

    /// Returns a normalized copy with `4..=8` monotonic safety-clamped points, `hysteresis_c` in `1..=8`,
    /// `max_ramp_step_pct` in `1..=100`, and `poll_interval_ms` in `500..=5000`.
    pub fn sanitized(&self) -> Self {
        let cpu_curve = sanitize_curve_points(&self.cpu_curve);
        let gpu_curve = if self.linked {
            cpu_curve.clone()
        } else {
            sanitize_curve_points(&self.gpu_curve)
        };
        Self {
            enabled: self.enabled,
            linked: self.linked,
            cpu_curve,
            gpu_curve,
            hysteresis_c: self.hysteresis_c.clamp(1, 8),
            max_ramp_step_pct: self.max_ramp_step_pct.clamp(1, 100),
            poll_interval_ms: self.poll_interval_ms.clamp(500, 5_000),
        }
    }

    /// Evaluates instantaneous CPU Fan 1 target duty (`0..=100 %`) at `temp_c` (for 2D canvas plotting).
    pub fn evaluate_cpu_duty(&self, temp_c: f32) -> u8 {
        interpolate_curve_duty(&self.cpu_curve, temp_c)
    }

    /// Evaluates instantaneous GPU Fan 2 target duty (`0..=100 %`) at `temp_c` (for 2D canvas plotting).
    pub fn evaluate_gpu_duty(&self, temp_c: f32) -> u8 {
        if self.linked {
            interpolate_curve_duty(&self.cpu_curve, temp_c)
        } else {
            interpolate_curve_duty(&self.gpu_curve, temp_c)
        }
    }
}

/// Live status snapshot of the background manual fan curve controller.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ManualCurveStatus {
    pub active: bool,
    pub linked: bool,
    pub cpu_temp_c: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    /// Current smoothed target duty for CPU Fan 1 (`0..=100 %`).
    pub target_cpu_duty_pct: u8,
    /// Current smoothed target duty for GPU Fan 2 (`0..=100 %`).
    pub target_gpu_duty_pct: u8,
    /// Raw Gigabyte EC duty register byte (`0..=229`) last sent via `SetFixedFanSpeed`.
    pub applied_cpu_raw_duty: u8,
    /// Raw Gigabyte EC duty register byte (`0..=229`) last sent via `SetGPUFanDuty`.
    pub applied_gpu_raw_duty: u8,
    pub fan1_rpm: Option<u32>,
    pub fan2_rpm: Option<u32>,
    /// `true` when either sensor is `>= 85.0 °C` and the mandatory thermal safety floor is engaged.
    pub safety_override_active: bool,
    pub last_error: Option<String>,
}

/// Per-fan stateful hysteresis + ramp-smoothing tracker.
#[derive(Debug, Clone, Default)]
struct ChannelHysteresisState {
    effective_temp_c: Option<f32>,
    current_duty_pct: Option<u8>,
}

impl ChannelHysteresisState {
    fn reset(&mut self) {
        self.effective_temp_c = None;
        self.current_duty_pct = None;
    }

    fn step(
        &mut self,
        curve: &[CurvePoint],
        live_temp_c: f32,
        hysteresis_c: u8,
        max_ramp_step_pct: u8,
    ) -> u8 {
        let hyst = hysteresis_c.clamp(1, 8) as f32;

        let eff_temp = match self.effective_temp_c {
            None => live_temp_c,
            Some(prev_t) => {
                if live_temp_c >= prev_t {
                    // Immediate upward response when heating up
                    live_temp_c
                } else if prev_t - live_temp_c > hyst {
                    // Temperature dropped below hysteresis deadband -> step down smoothly
                    live_temp_c + hyst
                } else {
                    // Inside downward hysteresis deadband -> hold effective temperature
                    prev_t
                }
            }
        };
        self.effective_temp_c = Some(eff_temp);

        let raw_target = interpolate_curve_duty(curve, eff_temp);
        // Always check live_temp_c directly against safety floor too
        let target = apply_thermal_safety_floor(live_temp_c, raw_target);

        let next_duty = match self.current_duty_pct {
            None => target,
            Some(prev_duty) => {
                // Emergency safety zone (>= 85°C): jump UP immediately without ramp lag!
                if live_temp_c >= THERMAL_SAFETY_FLOOR_TEMP_C && target > prev_duty {
                    target
                } else {
                    let step = max_ramp_step_pct.clamp(1, 100);
                    if target > prev_duty {
                        prev_duty.saturating_add(step).min(target)
                    } else if target < prev_duty {
                        prev_duty.saturating_sub(step).max(target)
                    } else {
                        prev_duty
                    }
                }
            }
        };

        let safe_duty = apply_thermal_safety_floor(live_temp_c, next_duty);
        self.current_duty_pct = Some(safe_duty);
        safe_duty
    }
}

/// Pure, deterministic dual-fan manual curve evaluator (used by both the live background worker and unit tests).
#[derive(Debug, Clone)]
pub struct ManualCurveEvaluator {
    config: ManualFanCurveConfig,
    cpu_state: ChannelHysteresisState,
    gpu_state: ChannelHysteresisState,
}

/// Result of a single [`ManualCurveEvaluator::evaluate`] tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurveTickOutput {
    pub cpu_duty_pct: u8,
    pub gpu_duty_pct: u8,
    pub cpu_raw_duty: u8,
    pub gpu_raw_duty: u8,
    pub safety_override_active: bool,
}

impl ManualCurveEvaluator {
    pub fn new(config: ManualFanCurveConfig) -> Self {
        Self {
            config: config.sanitized(),
            cpu_state: ChannelHysteresisState::default(),
            gpu_state: ChannelHysteresisState::default(),
        }
    }

    pub fn config(&self) -> &ManualFanCurveConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: ManualFanCurveConfig) {
        let sanitized = config.sanitized();
        if sanitized.linked != self.config.linked {
            self.cpu_state.reset();
            self.gpu_state.reset();
        }
        self.config = sanitized;
    }

    /// Evaluates CPU Fan 1 and GPU Fan 2 target duties (`%` and `0..=229` raw EC bytes) from live temperatures.
    pub fn evaluate(
        &mut self,
        cpu_temp_c: Option<f32>,
        gpu_temp_c: Option<f32>,
    ) -> CurveTickOutput {
        // Safe fallback if EC temp read transiently unavailable: 60°C moderate cooling
        let cpu_t = cpu_temp_c.filter(|t| t.is_finite()).unwrap_or(60.0);
        // When dGPU is in D3cold sleep (`None`), do not spin GPU fan aggressively unless linked or CPU is hot
        let gpu_t_independent = match gpu_temp_c.filter(|t| t.is_finite()) {
            Some(g) => {
                // If CPU reaches >= 85°C safety zone, recruit GPU fan on shared thermal chassis too!
                if cpu_t >= THERMAL_SAFETY_FLOOR_TEMP_C {
                    g.max(cpu_t)
                } else {
                    g
                }
            }
            None => {
                if cpu_t >= THERMAL_SAFETY_FLOOR_TEMP_C {
                    cpu_t
                } else {
                    // Sleeping dGPU: gentle baseline temperature
                    35.0
                }
            }
        };

        let peak_t = match gpu_temp_c.filter(|t| t.is_finite()) {
            Some(g) => cpu_t.max(g),
            None => cpu_t,
        };

        let safety_override_active = peak_t >= THERMAL_SAFETY_FLOOR_TEMP_C;

        let (cpu_duty_pct, gpu_duty_pct, cpu_eff_t, gpu_eff_t) = if self.config.linked {
            let d = self.cpu_state.step(
                &self.config.cpu_curve,
                peak_t,
                self.config.hysteresis_c,
                self.config.max_ramp_step_pct,
            );
            self.gpu_state = self.cpu_state.clone();
            (d, d, peak_t, peak_t)
        } else {
            let cd = self.cpu_state.step(
                &self.config.cpu_curve,
                cpu_t,
                self.config.hysteresis_c,
                self.config.max_ramp_step_pct,
            );
            let gd = self.gpu_state.step(
                &self.config.gpu_curve,
                gpu_t_independent,
                self.config.hysteresis_c,
                self.config.max_ramp_step_pct,
            );
            (cd, gd, cpu_t, gpu_t_independent)
        };

        // V2_SPEC §2.1 safety rule: 0-RPM fan-off (`0` raw EC) is allowed ONLY when temp < 50 °C;
        // at >= 50 °C enforce minimum reliable motor spin floor (`57` raw EC / ~25%).
        let final_cpu_pct = if cpu_duty_pct == 0 && cpu_eff_t >= MAX_FAN_OFF_TEMP_C {
            MIN_SPIN_DUTY_ABOVE_50C_PCT
        } else {
            cpu_duty_pct
        };
        let final_gpu_pct = if gpu_duty_pct == 0 && gpu_eff_t >= MAX_FAN_OFF_TEMP_C {
            MIN_SPIN_DUTY_ABOVE_50C_PCT
        } else {
            gpu_duty_pct
        };

        CurveTickOutput {
            cpu_duty_pct: final_cpu_pct,
            gpu_duty_pct: final_gpu_pct,
            cpu_raw_duty: percent_to_ec_duty(final_cpu_pct),
            gpu_raw_duty: percent_to_ec_duty(final_gpu_pct),
            safety_override_active,
        }
    }
}
