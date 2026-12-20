//! 51-byte USB-HID Microsoft `LampArray` (`0x0059`) RGB packet builder and animation math for `VID_0414&PID_8105`.

use serde::{Deserialize, Serialize};

/// Gigabyte USB Vendor ID used on Gigabyte Gaming A16 keyboards (`VID_0414`).
pub const GIGABYTE_KEYBOARD_VID: u16 = 0x0414;
/// Verified USB Product ID on `GIGABYTE GAMING A16 CVH` (`GA6CVH`).
pub const GIGABYTE_A16_PID_CVH: u16 = 0x8105;
/// Sibling USB Product ID on `GIGABYTE GAMING A16 CTH`.
pub const GIGABYTE_A16_PID_CTH: u16 = 0x8104;
/// Fallback ITE Tech Vendor ID present on select older Gigabyte RGB controllers.
pub const ITE_KEYBOARD_VID: u16 = 0x048D;

/// USB-IF Lighting and Illumination Usage Page (`0x0059` = Microsoft HID `LampArray`).
pub const HID_USAGE_PAGE_LAMPARRAY: u16 = 0x0059;
/// Top-level collection Usage ID for `LampArray` (`0x0001`).
pub const HID_USAGE_LAMPARRAY: u16 = 0x0001;

/// Exact Windows HID `FeatureReportByteLength` on Gigabyte A16 `MI_04` (`51` bytes).
///
/// Windows `HidD_SetFeature` rejects shorter buffers with `ERROR_INVALID_PARAMETER`,
/// so every LampArray feature report MUST be padded to 51 bytes.
pub const LAMPARRAY_REPORT_LEN: usize = 51;

/// Refresh interval (`4000 ms` = `4 s`) used when `keep_awake_on_idle` is enabled in `Static` mode,
/// keeping `VID_0414&PID_8105` out of Windows USB Selective Suspend (~5–10 s threshold) and
/// resetting the MCU LampArray idle watchdog (~15–60 s) with zero visual flicker.
pub const KEYBOARD_KEEPALIVE_INTERVAL_MS: u64 = 4_000;

/// Animation frame interval (`40 ms` = `25 Hz`) for `Breathing`, `Wave`, and `Cycling`.
pub const KEYBOARD_ANIMATION_INTERVAL_MS: u64 = 40;

/// 24-bit sRGB color for single-zone / multi-zone keyboard backlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Default for RgbColor {
    fn default() -> Self {
        Self::CYAN
    }
}

impl RgbColor {
    pub const OFF: Self = Self::new(0, 0, 0);
    pub const WHITE: Self = Self::new(255, 255, 255);
    pub const CYAN: Self = Self::new(0, 212, 255);
    pub const TEAL: Self = Self::new(20, 184, 166);
    pub const BLUE: Self = Self::new(59, 130, 246);
    pub const AMBER: Self = Self::new(245, 158, 11);
    pub const ORANGE: Self = Self::new(255, 102, 0);
    pub const CRIMSON: Self = Self::new(239, 68, 68);
    pub const GREEN: Self = Self::new(34, 197, 94);
    pub const PURPLE: Self = Self::new(168, 85, 247);

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn to_array(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }

    pub const fn from_array(rgb: [u8; 3]) -> Self {
        Self {
            r: rgb[0],
            g: rgb[1],
            b: rgb[2],
        }
    }

    pub const fn is_black(self) -> bool {
        self.r == 0 && self.g == 0 && self.b == 0
    }

    /// Scales RGB channels proportionally by `brightness_pct` (`0..=100`).
    pub fn scaled(self, brightness_pct: u8) -> Self {
        let pct = brightness_pct.min(100) as u16;
        if pct == 0 || self.is_black() {
            return Self::OFF;
        }
        let mut r = ((self.r as u16 * pct) / 100) as u8;
        let mut g = ((self.g as u16 * pct) / 100) as u8;
        let mut b = ((self.b as u16 * pct) / 100) as u8;

        // Ensure very low non-zero brightness (e.g. 1%) on non-black colors retains at least 1 LSB on peak channel
        if r == 0 && g == 0 && b == 0 {
            if self.r >= self.g && self.r >= self.b {
                r = 1;
            } else if self.g >= self.r && self.g >= self.b {
                g = 1;
            } else {
                b = 1;
            }
        }
        Self { r, g, b }
    }
}

/// Hardware / software keyboard RGB lighting effect mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LightingEffect {
    #[default]
    Static,
    Breathing,
    Wave,
    Cycling,
    Off,
}

impl LightingEffect {
    pub const ALL: [LightingEffect; 5] = [
        Self::Static,
        Self::Breathing,
        Self::Wave,
        Self::Cycling,
        Self::Off,
    ];

    /// French UI label matching the Clavier RGB selector.
    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Static => "Statique",
            Self::Breathing => "Respiration",
            Self::Wave => "Vague",
            Self::Cycling => "Cycle",
            Self::Off => "Éteint",
        }
    }

    /// Returns `true` when this effect requires the ~25 Hz software animation worker on LampArray devices.
    pub fn is_animated(self) -> bool {
        matches!(self, Self::Breathing | Self::Wave | Self::Cycling)
    }
}

/// Desired keyboard backlight state (persisted across boot, idle, and sleep wake).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardBacklightConfig {
    pub effect: LightingEffect,
    pub color: RgbColor,
    /// Brightness percentage `0..=100`.
    pub brightness: u8,
    /// Effect speed `1..=10` (1 = slowest, 10 = fastest).
    pub speed: u8,
    /// Whether to re-apply automatically after dark-boot or sleep/hibernate resume.
    pub restore_on_wake: bool,
    /// Keeps the keyboard backlight continuously illuminated during typing inactivity
    /// (prevents Windows USB Selective Suspend & MCU idle timeout every 4 s while the screen is on,
    /// pausing automatically when the display turns off or the system enters sleep).
    #[serde(default)]
    pub keep_awake_on_idle: bool,
}

impl Default for KeyboardBacklightConfig {
    fn default() -> Self {
        Self {
            effect: LightingEffect::Static,
            color: RgbColor::CYAN,
            brightness: 80,
            speed: 5,
            restore_on_wake: true,
            keep_awake_on_idle: false,
        }
    }
}

impl KeyboardBacklightConfig {
    pub fn clamped_brightness(&self) -> u8 {
        if self.effect == LightingEffect::Off {
            0
        } else {
            self.brightness.min(100)
        }
    }

    pub fn clamped_speed(&self) -> u8 {
        self.speed.clamp(1, 10)
    }

    /// Returns `true` when a background worker thread is required (either 25 Hz software animation
    /// or 4-second `Static` USB Selective Suspend keep-alive).
    ///
    /// Returns `false` (`0` threads, `0%` CPU) for `Off`, `brightness == 0`, black `Static`,
    /// or `Static` with `keep_awake_on_idle == false`.
    pub fn needs_background_worker(&self) -> bool {
        self.worker_tick_interval_ms().is_some()
    }

    /// Returns the background worker wake interval in milliseconds (`Some(40)` for animated effects,
    /// `Some(4000)` for `Static` with `keep_awake_on_idle == true`, or `None` when no thread is needed).
    pub fn worker_tick_interval_ms(&self) -> Option<u64> {
        if self.effect == LightingEffect::Off || self.clamped_brightness() == 0 {
            return None;
        }
        if self.effect.is_animated() {
            Some(KEYBOARD_ANIMATION_INTERVAL_MS)
        } else if self.effect == LightingEffect::Static
            && self.keep_awake_on_idle
            && !self.color.is_black()
        {
            Some(KEYBOARD_KEEPALIVE_INTERVAL_MS)
        } else {
            None
        }
    }
}

/// Detected USB-HID / LampArray keyboard controller metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardDeviceInfo {
    pub vendor_id: u16,
    pub product_id: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub product_string: String,
    pub backend: String,
}

/// Parsed `ReportID 0x01` (`LampArrayAttributesReport`) from `MI_04` (`UsagePage 0x0059`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LampArrayAttributes {
    pub lamp_count: u16,
    pub width_um: u32,
    pub height_um: u32,
    pub depth_um: u32,
    pub lamp_array_kind: u32,
    pub min_update_interval_us: u32,
}

/// Parses a 51-byte `ReportID 0x01` (`LampArrayAttributesReport`) buffer read via `HidD_GetFeature`.
pub fn parse_lamparray_attributes(report: &[u8]) -> Option<LampArrayAttributes> {
    if report.len() < 23 || report[0] != 0x01 {
        return None;
    }
    let lamp_count = u16::from_le_bytes([report[1], report[2]]);
    if lamp_count == 0 {
        return None;
    }
    Some(LampArrayAttributes {
        lamp_count,
        width_um: u32::from_le_bytes([report[3], report[4], report[5], report[6]]),
        height_um: u32::from_le_bytes([report[7], report[8], report[9], report[10]]),
        depth_um: u32::from_le_bytes([report[11], report[12], report[13], report[14]]),
        lamp_array_kind: u32::from_le_bytes([report[15], report[16], report[17], report[18]]),
        min_update_interval_us: u32::from_le_bytes([
            report[19], report[20], report[21], report[22],
        ]),
    })
}

/// Builds the 51-byte `ReportID 0x06` (`LampArrayControlReport`) feature report.
///
/// - `autonomous_mode = false` (`0x00`): Host software claims RGB control.
/// - `autonomous_mode = true`  (`0x01`): Returns keyboard to firmware autonomous control.
pub fn build_lamparray_control_report(autonomous_mode: bool) -> [u8; LAMPARRAY_REPORT_LEN] {
    let mut buf = [0u8; LAMPARRAY_REPORT_LEN];
    buf[0] = 0x06;
    buf[1] = u8::from(autonomous_mode);
    buf
}

/// Builds the 51-byte `ReportID 0x05` (`LampRangeUpdateReport`) feature report verified on `VID_0414&PID_8105`.
///
/// Byte layout (`51` bytes total):
/// - `buf[0] = 0x05` (`ReportID = LampRangeUpdateReport`)
/// - `buf[1] = 0x01` (`LampUpdateFlags = LAMP_UPDATE_COMPLETE`)
/// - `buf[2..=3]` = `LampIdStart` (`0u16` LE)
/// - `buf[4..=5]` = `LampIdEnd` (`(lamp_count.max(1) - 1)` LE; `0` on single-zone A16)
/// - `buf[6..=8]` = `[r_scaled, g_scaled, b_scaled]`
/// - `buf[9]`     = `intensity` (`0xFF` when active & brightness > 0, `0x00` when Off)
/// - `buf[10..51]` = `0x00` padding
pub fn build_lamparray_range_update_report(
    color: RgbColor,
    brightness_pct: u8,
    active: bool,
    lamp_count: u16,
) -> [u8; LAMPARRAY_REPORT_LEN] {
    let mut buf = [0u8; LAMPARRAY_REPORT_LEN];
    buf[0] = 0x05;
    buf[1] = 0x01; // LAMP_UPDATE_COMPLETE

    let start_id: u16 = 0;
    let end_id: u16 = lamp_count.max(1).saturating_sub(1);
    buf[2..=3].copy_from_slice(&start_id.to_le_bytes());
    buf[4..=5].copy_from_slice(&end_id.to_le_bytes());

    let pct = brightness_pct.min(100);
    if active && pct > 0 && !color.is_black() {
        let scaled = color.scaled(pct);
        buf[6] = scaled.r;
        buf[7] = scaled.g;
        buf[8] = scaled.b;
        buf[9] = 0xFF;
    } else {
        buf[6] = 0;
        buf[7] = 0;
        buf[8] = 0;
        buf[9] = 0x00;
    }
    buf
}

/// Builds the 51-byte `ReportID 0x04` (`LampMultiUpdateReport`) alternative LampArray feature report.
pub fn build_lamparray_multi_update_report(
    color: RgbColor,
    brightness_pct: u8,
    active: bool,
) -> [u8; LAMPARRAY_REPORT_LEN] {
    let mut buf = [0u8; LAMPARRAY_REPORT_LEN];
    buf[0] = 0x04;
    buf[1] = 0x01; // LampCount = 1 (slot 0)
    buf[2] = 0x01; // LAMP_UPDATE_COMPLETE
                   // Bytes 3..=4: LampIds[0] = 0u16 LE (already 0)
    let pct = brightness_pct.min(100);
    if active && pct > 0 && !color.is_black() {
        let scaled = color.scaled(pct);
        buf[19] = scaled.r;
        buf[20] = scaled.g;
        buf[21] = scaled.b;
        buf[22] = 0xFF;
    }
    buf
}

/// Computes an instantaneous `(color, brightness_pct, active)` frame for software-driven
/// LampArray effects (`Static`, `Breathing`, `Wave`, `Cycling`, `Off`) at `elapsed_ms`.
pub fn compute_animation_frame(
    cfg: &KeyboardBacklightConfig,
    elapsed_ms: u64,
) -> (RgbColor, u8, bool) {
    let base_brightness = cfg.clamped_brightness();
    if cfg.effect == LightingEffect::Off || base_brightness == 0 {
        return (RgbColor::OFF, 0, false);
    }

    let speed = cfg.clamped_speed() as f32; // 1.0 ..= 10.0

    match cfg.effect {
        LightingEffect::Off => (RgbColor::OFF, 0, false),
        LightingEffect::Static => {
            if cfg.color.is_black() {
                (RgbColor::OFF, 0, false)
            } else {
                (cfg.color, base_brightness, true)
            }
        }
        LightingEffect::Breathing => {
            let base_color = if cfg.color.is_black() {
                RgbColor::CYAN
            } else {
                cfg.color
            };
            // Period ranges from 5200 ms (speed=1) down to 1150 ms (speed=10)
            let period_ms = 5650.0 - (speed * 450.0);
            let phase = ((elapsed_ms as f32 % period_ms) / period_ms) * std::f32::consts::TAU;
            // Smooth raised cosine 0.0 -> 1.0 -> 0.0
            let envelope = 0.5 - 0.5 * phase.cos();
            let dyn_brightness = ((base_brightness as f32) * envelope)
                .round()
                .clamp(0.0, 100.0) as u8;
            if dyn_brightness == 0 {
                (RgbColor::OFF, 0, false)
            } else {
                (base_color, dyn_brightness, true)
            }
        }
        LightingEffect::Wave => {
            let base_color = if cfg.color.is_black() {
                RgbColor::CYAN
            } else {
                cfg.color
            };
            let (h, s, v) = rgb_to_hsv(base_color);
            // Period ranges from 4800 ms (speed=1) down to 1200 ms (speed=10)
            let period_ms = 5200.0 - (speed * 400.0);
            let phase = ((elapsed_ms as f32 % period_ms) / period_ms) * std::f32::consts::TAU;
            let hue_shifted = (h + 36.0 * phase.sin()).rem_euclid(360.0);
            let sat = if s < 0.25 { 0.75 } else { s };
            let val_wave = (v.max(0.5) * (0.45 + 0.55 * (0.5 + 0.5 * phase.cos()))).clamp(0.1, 1.0);
            let wave_color = hsv_to_rgb(hue_shifted, sat, val_wave);
            (wave_color, base_brightness, true)
        }
        LightingEffect::Cycling => {
            // Full 360-degree rainbow cycle: 11000 ms (speed=1) down to 2000 ms (speed=10)
            let period_ms = 12_000.0 - (speed * 1000.0);
            let hue = (((elapsed_ms as f32) % period_ms) / period_ms) * 360.0;
            let cycle_color = hsv_to_rgb(hue, 1.0, 1.0);
            (cycle_color, base_brightness, true)
        }
    }
}

/// Converts HSV (`h_deg` in `0..360`, `s` in `0..=1`, `v` in `0..=1`) to `RgbColor`.
pub fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> RgbColor {
    let h = h_deg.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);

    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;

    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    RgbColor {
        r: ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        g: ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        b: ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    }
}

/// Converts `RgbColor` to `(hue_deg 0..360, saturation 0..=1, value 0..=1)`.
pub fn rgb_to_hsv(color: RgbColor) -> (f32, f32, f32) {
    let r = color.r as f32 / 255.0;
    let g = color.g as f32 / 255.0;
    let b = color.b as f32 / 255.0;

    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let h = if delta <= f32::EPSILON {
        0.0
    } else if (max - r).abs() <= f32::EPSILON {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= f32::EPSILON {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };

    let s = if max <= f32::EPSILON {
        0.0
    } else {
        delta / max
    };
    (h.rem_euclid(360.0), s, max)
}

/// Legacy ITE/Gigabyte 9-byte vendor HID feature report builder (retained as fallback for non-LampArray `0x048D` controllers).
pub fn build_gigabyte_hid_feature_packet(cfg: &KeyboardBacklightConfig) -> [u8; 9] {
    let brightness_pct = cfg.clamped_brightness();
    if cfg.effect == LightingEffect::Off || brightness_pct == 0 {
        return [0x00, 0x08, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    }

    let hw_brightness = ((brightness_pct as u16 * 50 + 50) / 100) as u8;
    let hw_speed = 11u8.saturating_sub(cfg.clamped_speed()).clamp(1, 10);
    let effect_byte = match cfg.effect {
        LightingEffect::Static => 0x01,
        LightingEffect::Breathing => 0x02,
        LightingEffect::Wave => 0x03,
        LightingEffect::Cycling => 0x04,
        LightingEffect::Off => 0x00,
    };

    [
        0x00,
        0x08,
        0x02,
        effect_byte,
        hw_speed,
        hw_brightness,
        0x08,
        0x01,
        0x01,
    ]
}

/// Legacy ITE/Gigabyte 9-byte custom RGB palette packet (`0x14` set-color slot frame).
pub fn build_gigabyte_hid_color_packet(cfg: &KeyboardBacklightConfig) -> [u8; 9] {
    let color = if cfg.effect == LightingEffect::Off {
        RgbColor::OFF
    } else {
        cfg.color
    };
    [
        0x00, 0x14, 0x00, 0x08, color.r, color.g, color.b, 0x00, 0x00,
    ]
}
