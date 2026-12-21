//! Persistent `%APPDATA%\MyGiga\config.json` user preferences, performance profiles, manual fan
//! curves, overclocking presets, and Material Design 3 Espresso theme state.

use crate::i18n::{tr, Language};
use crate::updater::ReleaseChannel;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Material Design 3 Espresso theme preference (`Clair · Sombre · Système`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            ThemePreference::System => tr(lang, "System", "Système"),
            ThemePreference::Light => tr(lang, "Light", "Clair"),
            ThemePreference::Dark => tr(lang, "Dark", "Sombre"),
        }
    }

    pub fn next(self) -> Self {
        match self {
            ThemePreference::Dark => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::System,
            ThemePreference::System => ThemePreference::Dark,
        }
    }

    pub fn from_cli_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_lowercase().as_str() {
            "light" | "clair" => Some(Self::Light),
            "dark" | "sombre" => Some(Self::Dark),
            "system" | "systeme" | "système" | "auto" => Some(Self::System),
            _ => None,
        }
    }
}

/// Les 5 vues de la barre de navigation latérale Material Design 3 (`Navigation Rail`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NavTab {
    #[default]
    Accueil,
    Ventilation,
    Overclocking,
    Pilotes,
    Systeme,
}

impl NavTab {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            NavTab::Accueil => tr(lang, "Home", "Accueil"),
            NavTab::Ventilation => tr(lang, "Cooling", "Ventilation"),
            NavTab::Overclocking => tr(lang, "Overclock", "Overclock"),
            NavTab::Pilotes => tr(lang, "Drivers", "Pilotes"),
            NavTab::Systeme => tr(lang, "System", "Système"),
        }
    }

    pub fn page_title(self, lang: Language) -> &'static str {
        match self {
            NavTab::Accueil => tr(lang, "Dashboard", "Tableau de bord"),
            NavTab::Ventilation => tr(lang, "Manual Fan Curve", "Courbe de ventilation manuelle"),
            NavTab::Overclocking => tr(
                lang,
                "GPU & CPU Overclocking Studio",
                "Studio Overclocking GPU & CPU",
            ),
            NavTab::Pilotes => tr(
                lang,
                "Drivers & System Updates",
                "Pilotes & Mises à jour système",
            ),
            NavTab::Systeme => tr(lang, "System & RGB Keyboard", "Système & Clavier RGB"),
        }
    }

    pub fn from_cli_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_lowercase().as_str() {
            "accueil" | "home" | "dashboard" => Some(Self::Accueil),
            "ventilation" | "cooling" | "fan" | "fans" | "curve" => Some(Self::Ventilation),
            "overclocking" | "overclock" | "oc" => Some(Self::Overclocking),
            "pilotes" | "drivers" | "driver" => Some(Self::Pilotes),
            "systeme" | "système" | "system" => Some(Self::Systeme),
            _ => None,
        }
    }
}

/// Les 4 modes principaux de performance (Ventilation + Alimentation synchronisées).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerfMode {
    Silent,
    Balanced,
    Performance,
    TurboMax,
}

impl PerfMode {
    pub const ALL: [PerfMode; 4] = [
        PerfMode::Silent,
        PerfMode::Balanced,
        PerfMode::Performance,
        PerfMode::TurboMax,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            PerfMode::Silent => tr(lang, "Silent", "Silencieux"),
            PerfMode::Balanced => tr(lang, "Balanced", "Équilibré"),
            PerfMode::Performance => tr(lang, "Performance", "Performance"),
            PerfMode::TurboMax => tr(lang, "Turbo", "Turbo"),
        }
    }

    pub fn short_desc(self, lang: Language) -> &'static str {
        match self {
            PerfMode::Silent => tr(
                lang,
                "50 W Eco envelope • Quiet acoustics and maximum battery life",
                "Enveloppe Eco 50 W • Ventilation discrète et autonomie maximale",
            ),
            PerfMode::Balanced => tr(
                lang,
                "Smooth, cool, and quiet everyday operation",
                "Usage quotidien fluide, frais et silencieux",
            ),
            PerfMode::Performance => tr(
                lang,
                "85 W Dynamic Boost unlocked • Efficient CPU Boost (-10 °C in games)",
                "Dynamic Boost 85 W débloqué • CPU Boost efficace (-10 °C en jeu)",
            ),
            PerfMode::TurboMax => tr(
                lang,
                "100% fan cooling & maximum CPU/GPU sustained power",
                "Refroidissement 100 % & puissance CPU/GPU maximale",
            ),
        }
    }

    pub fn default_cpu_tuning(self, on_ac: bool) -> (CpuBoostChoice, u8) {
        match (self, on_ac) {
            (PerfMode::Silent, _) => (CpuBoostChoice::Disabled, 80),
            (PerfMode::Balanced, true) => (CpuBoostChoice::EfficientGaming, 45),
            (PerfMode::Balanced, false) => (CpuBoostChoice::Disabled, 70),
            (PerfMode::Performance, _) => (CpuBoostChoice::EfficientGaming, 20),
            (PerfMode::TurboMax, _) => (CpuBoostChoice::Aggressive, 0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuBoostChoice {
    Disabled,
    EfficientGaming,
    Aggressive,
}

impl CpuBoostChoice {
    pub const ALL: [CpuBoostChoice; 3] = [
        CpuBoostChoice::Disabled,
        CpuBoostChoice::EfficientGaming,
        CpuBoostChoice::Aggressive,
    ];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            CpuBoostChoice::Disabled => tr(lang, "Disabled", "Désactivé"),
            CpuBoostChoice::EfficientGaming => tr(lang, "Efficient (-10 °C)", "Efficace (-10°C)"),
            CpuBoostChoice::Aggressive => tr(lang, "Aggressive", "Agressif"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KbEffectChoice {
    Static,
    Breathing,
    Wave,
    Cycling,
    Off,
}

impl KbEffectChoice {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            KbEffectChoice::Static => tr(lang, "Static", "Statique"),
            KbEffectChoice::Breathing => tr(lang, "Breathing", "Respiration"),
            KbEffectChoice::Wave => tr(lang, "Wave", "Vague"),
            KbEffectChoice::Cycling => tr(lang, "Cycle", "Cycle"),
            KbEffectChoice::Off => tr(lang, "Off", "Éteint"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardConfig {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub brightness: u8,
    pub effect: KbEffectChoice,
    #[serde(default)]
    pub keep_awake_on_idle: bool,
}

impl Default for KeyboardConfig {
    fn default() -> Self {
        Self {
            r: 229,
            g: 191,
            b: 160,
            brightness: 80,
            effect: KbEffectChoice::Static,
            keep_awake_on_idle: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatteryLimitChoice {
    Desktop60,
    Balanced80,
    Travel100,
}

impl BatteryLimitChoice {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            BatteryLimitChoice::Desktop60 => tr(lang, "60% Desktop", "60 % Bureau"),
            BatteryLimitChoice::Balanced80 => tr(lang, "80% Balanced", "80 % Équilibré"),
            BatteryLimitChoice::Travel100 => tr(lang, "100% Travel", "100 % Voyage"),
        }
    }
}

/// Préréglages de courbe de ventilation manuelle (avec plancher thermique de sécurité >=85°C -> >=80%, >=90°C -> 100%).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FanCurvePresetChoice {
    Silent,
    Linear,
    Gaming,
    Max100,
}

impl FanCurvePresetChoice {
    pub fn points(self) -> Vec<[u8; 2]> {
        match self {
            FanCurvePresetChoice::Silent => {
                vec![[35, 0], [50, 15], [65, 32], [75, 52], [85, 80], [92, 100]]
            }
            FanCurvePresetChoice::Linear => {
                vec![[35, 20], [50, 35], [65, 55], [75, 70], [85, 85], [90, 100]]
            }
            FanCurvePresetChoice::Gaming => {
                vec![[35, 25], [50, 42], [62, 60], [74, 78], [85, 90], [90, 100]]
            }
            FanCurvePresetChoice::Max100 => {
                vec![
                    [35, 100],
                    [50, 100],
                    [65, 100],
                    [75, 100],
                    [85, 100],
                    [95, 100],
                ]
            }
        }
    }
}

/// Enforces mandatory thermal safety floor (`>= 85 °C` -> `>= 80 %`, `>= 90 °C` -> `100 %`)
/// and monotonic abscissa/ordinate invariants.
pub fn sanitize_curve_points(points: &mut Vec<[u8; 2]>) {
    if points.len() < 4 {
        let _ = [
            FanCurvePresetChoice::Silent,
            FanCurvePresetChoice::Linear,
            FanCurvePresetChoice::Max100,
        ];
        *points = FanCurvePresetChoice::Gaming.points();
    }
    if points.len() > 8 {
        points.truncate(8);
    }
    points.sort_by_key(|p| p[0]);

    let mut prev_t = 28u8;
    let mut prev_d = 0u8;
    let len = points.len();
    for (idx, pt) in points.iter_mut().enumerate() {
        let max_t = 100u8.saturating_sub(((len - 1 - idx) * 2) as u8);
        let min_t = if idx == 0 {
            30
        } else {
            (prev_t + 2).min(max_t)
        };
        pt[0] = pt[0].clamp(min_t, max_t);

        let safety_floor = if pt[0] >= 90 {
            100
        } else if pt[0] >= 85 {
            80
        } else {
            0
        };
        pt[1] = pt[1].clamp(prev_d.max(safety_floor), 100);
        prev_t = pt[0];
        prev_d = pt[1];
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedManualFanCurve {
    pub enabled: bool,
    pub linked_fans: bool,
    pub hysteresis_c: u8,
    pub cpu_points: Vec<[u8; 2]>,
    pub gpu_points: Vec<[u8; 2]>,
}

impl Default for SavedManualFanCurve {
    fn default() -> Self {
        Self {
            enabled: false,
            linked_fans: true,
            hysteresis_c: 3,
            cpu_points: FanCurvePresetChoice::Gaming.points(),
            gpu_points: FanCurvePresetChoice::Gaming.points(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedOverclock {
    pub gpu_core_offset_mhz: i32,
    pub gpu_mem_offset_mhz: i32,
    /// `0` = fréquence Turbo non bridée, sinon plafond en MHz (`2000..=4800`).
    pub cpu_max_freq_mhz: u32,
}

/// Active fan curve target edited in the Cooling view (`Fan 1 (CPU)` or `Fan 2 (GPU)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditingFanTarget {
    #[default]
    CpuFan1,
    GpuFan2,
}

/// Configuration persistante stockée dans `%APPDATA%\MyGiga\config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: Language,
    pub theme: ThemePreference,
    pub ac_profile: PerfMode,
    pub battery_profile: PerfMode,
    pub smart_auto_fan: bool,
    pub ac_cpu_boost: CpuBoostChoice,
    pub ac_epp: u8,
    pub battery_cpu_boost: CpuBoostChoice,
    pub battery_epp: u8,
    pub auto_60hz_on_battery: bool,
    pub prefer_max_hz_on_ac: bool,
    pub keyboard: KeyboardConfig,
    pub battery_limit: BatteryLimitChoice,
    pub manual_curve: SavedManualFanCurve,
    pub overclock: SavedOverclock,
    pub apply_on_startup: bool,
    pub update_channel: ReleaseChannel,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: Language::En,
            theme: ThemePreference::System,
            ac_profile: PerfMode::Balanced,
            battery_profile: PerfMode::Silent,
            smart_auto_fan: false,
            ac_cpu_boost: CpuBoostChoice::EfficientGaming,
            ac_epp: 35,
            battery_cpu_boost: CpuBoostChoice::Disabled,
            battery_epp: 80,
            auto_60hz_on_battery: true,
            prefer_max_hz_on_ac: true,
            keyboard: KeyboardConfig::default(),
            battery_limit: BatteryLimitChoice::Balanced80,
            manual_curve: SavedManualFanCurve::default(),
            overclock: SavedOverclock::default(),
            apply_on_startup: true,
            update_channel: ReleaseChannel::Release,
        }
    }
}

impl AppConfig {
    fn appdata_base() -> PathBuf {
        dirs::config_dir()
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// Retourne `%APPDATA%\MyGiga\config.json`.
    pub fn default_path() -> PathBuf {
        Self::appdata_base().join("MyGiga").join("config.json")
    }

    fn legacy_path() -> PathBuf {
        Self::appdata_base()
            .join("GigaHelperA16")
            .join("config.json")
    }

    pub fn exists_on_disk() -> bool {
        Self::default_path().exists() || Self::legacy_path().exists()
    }

    pub fn load() -> Self {
        let primary = Self::default_path();
        if let Ok(cfg) = Self::load_from_path(&primary) {
            return cfg;
        }
        let legacy = Self::legacy_path();
        Self::load_from_path(&legacy).unwrap_or_default()
    }

    pub fn load_from_path(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("Impossible de lire {}", path.display()))?;
        let mut cfg: Self = serde_json::from_str(&raw)
            .with_context(|| format!("JSON invalide dans {}", path.display()))?;
        cfg.sanitize();
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::default_path();
        self.save_to_path(&path)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Impossible de créer le dossier {}", parent.display()))?;
        }
        let mut clean = self.clone();
        clean.sanitize();
        let json = serde_json::to_string_pretty(&clean)?;
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, json.as_bytes())
            .with_context(|| format!("Échec écriture temporaire {}", tmp_path.display()))?;
        if fs::rename(&tmp_path, path).is_err() {
            fs::copy(&tmp_path, path)?;
            let _ = fs::remove_file(&tmp_path);
        }
        Ok(())
    }

    pub fn sanitize(&mut self) {
        self.ac_epp = self.ac_epp.min(100);
        self.battery_epp = self.battery_epp.min(100);
        self.keyboard.brightness = self.keyboard.brightness.min(100);
        self.manual_curve.hysteresis_c = self.manual_curve.hysteresis_c.clamp(1, 8);
        sanitize_curve_points(&mut self.manual_curve.cpu_points);
        sanitize_curve_points(&mut self.manual_curve.gpu_points);
        self.overclock.gpu_core_offset_mhz = self.overclock.gpu_core_offset_mhz.clamp(-200, 250);
        self.overclock.gpu_mem_offset_mhz = self.overclock.gpu_mem_offset_mhz.clamp(-500, 1000);
        if self.overclock.cpu_max_freq_mhz != 0 {
            self.overclock.cpu_max_freq_mhz = self.overclock.cpu_max_freq_mhz.clamp(2000, 4800);
        }
    }

    pub fn active_profile(&self, on_ac: bool) -> PerfMode {
        if on_ac {
            self.ac_profile
        } else {
            self.battery_profile
        }
    }

    pub fn set_active_profile(&mut self, on_ac: bool, mode: PerfMode) {
        let (boost, epp) = mode.default_cpu_tuning(on_ac);
        if on_ac {
            self.ac_profile = mode;
            self.ac_cpu_boost = boost;
            self.ac_epp = epp;
        } else {
            self.battery_profile = mode;
            self.battery_cpu_boost = boost;
            self.battery_epp = epp;
        }
    }

    pub fn active_cpu_tuning(&self, on_ac: bool) -> (CpuBoostChoice, u8) {
        if on_ac {
            (self.ac_cpu_boost, self.ac_epp)
        } else {
            (self.battery_cpu_boost, self.battery_epp)
        }
    }

    pub fn set_active_cpu_boost(&mut self, on_ac: bool, boost: CpuBoostChoice) {
        if on_ac {
            self.ac_cpu_boost = boost;
        } else {
            self.battery_cpu_boost = boost;
        }
    }

    pub fn set_active_epp(&mut self, on_ac: bool, epp: u8) {
        let clamped = epp.min(100);
        if on_ac {
            self.ac_epp = clamped;
        } else {
            self.battery_epp = clamped;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_config_json_and_sanitize() {
        let dir = std::env::temp_dir().join(format!("mygiga_cfg_test_{}", std::process::id()));
        let path = dir.join("config.json");

        let mut cfg = AppConfig::default();
        cfg.set_active_profile(true, PerfMode::Performance);
        cfg.set_active_profile(false, PerfMode::Silent);
        cfg.ac_epp = 150;
        cfg.keyboard.brightness = 250;
        cfg.keyboard.keep_awake_on_idle = true;
        cfg.overclock.gpu_core_offset_mhz = 999;
        cfg.overclock.gpu_mem_offset_mhz = -999;
        cfg.manual_curve.cpu_points = vec![[35, 10], [60, 30], [86, 40], [92, 50]];

        cfg.save_to_path(&path).expect("save_to_path failed");
        let loaded = AppConfig::load_from_path(&path).expect("load_from_path failed");

        assert_eq!(loaded.ac_profile, PerfMode::Performance);
        assert_eq!(loaded.battery_profile, PerfMode::Silent);
        assert_eq!(loaded.ac_epp, 100);
        assert_eq!(loaded.keyboard.brightness, 100);
        assert!(loaded.keyboard.keep_awake_on_idle);
        assert_eq!(loaded.overclock.gpu_core_offset_mhz, 250);
        assert_eq!(loaded.overclock.gpu_mem_offset_mhz, -500);
        // Plancher thermique sécurité : >=85°C -> >=80%, >=90°C -> 100%
        assert!(loaded.manual_curve.cpu_points[2][1] >= 80);
        assert_eq!(loaded.manual_curve.cpu_points[3][1], 100);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nav_tab_slug_parsing_covers_all_five_tabs() {
        assert_eq!(NavTab::from_cli_slug("accueil"), Some(NavTab::Accueil));
        assert_eq!(
            NavTab::from_cli_slug("ventilation"),
            Some(NavTab::Ventilation)
        );
        assert_eq!(
            NavTab::from_cli_slug("overclocking"),
            Some(NavTab::Overclocking)
        );
        assert_eq!(NavTab::from_cli_slug("pilotes"), Some(NavTab::Pilotes));
        assert_eq!(NavTab::from_cli_slug("systeme"), Some(NavTab::Systeme));
        assert_eq!(NavTab::from_cli_slug("système"), Some(NavTab::Systeme));
        assert_eq!(NavTab::from_cli_slug("inconnu"), None);
        assert_eq!(
            ThemePreference::from_cli_slug("light"),
            Some(ThemePreference::Light)
        );
        assert_eq!(
            ThemePreference::from_cli_slug("dark"),
            Some(ThemePreference::Dark)
        );
        assert_eq!(
            ThemePreference::from_cli_slug("system"),
            Some(ThemePreference::System)
        );
    }
}
