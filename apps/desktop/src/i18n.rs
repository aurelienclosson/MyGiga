//! Bilingual UI localization (`English` default / priority + `Français`) for `mygigadesktop`.
//!
//! Keeps English as the primary language across `MyGiga.exe` while offering instant runtime
//! switching to French without restarting the application.

use mygigacore::hw::{BatteryLimitSupport, FanCurvePreset, HardwareTelemetry, HwError};
use mygigacore::perf::{DriverCategory, StartupMethod};
use serde::{Deserialize, Serialize};

/// User interface language preference (**English** by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    En,
    Fr,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::En, Language::Fr];

    pub const fn code(self) -> &'static str {
        match self {
            Language::En => "EN",
            Language::Fr => "FR",
        }
    }

    pub const fn native_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::Fr => "Français",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Language::En => Language::Fr,
            Language::Fr => Language::En,
        }
    }

    pub fn from_cli_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en_us" | "en-gb" | "english" | "anglais" => Some(Self::En),
            "fr" | "fr-fr" | "fr_fr" | "french" | "francais" | "français" => Some(Self::Fr),
            _ => None,
        }
    }
}

/// Zero-allocation bilingual string selector (**English** first, **French** second).
#[inline]
pub const fn tr<'a>(lang: Language, en: &'a str, fr: &'a str) -> &'a str {
    match lang {
        Language::En => en,
        Language::Fr => fr,
    }
}

pub fn fan_curve_preset_label(lang: Language, preset: FanCurvePreset) -> &'static str {
    match (lang, preset) {
        (Language::En, FanCurvePreset::Silent) => "Silent",
        (Language::En, FanCurvePreset::Linear) => "Linear",
        (Language::En, FanCurvePreset::Gaming) => "Gaming",
        (Language::En, FanCurvePreset::Max100) => "Max 100%",
        (Language::Fr, _) => preset.label_fr(),
    }
}

pub fn driver_category_label(lang: Language, cat: DriverCategory) -> &'static str {
    match (lang, cat) {
        (Language::En, DriverCategory::DiscreteGpu) => "Discrete GPU",
        (Language::En, DriverCategory::IntegratedGpu) => "Integrated GPU",
        (Language::En, DriverCategory::Wireless) => "Wi-Fi",
        (Language::En, DriverCategory::Bluetooth) => "Bluetooth",
        (Language::En, DriverCategory::Ethernet) => "Ethernet",
        (Language::En, DriverCategory::Audio) => "Audio",
        (Language::En, DriverCategory::Storage) => "NVMe Storage",
        (Language::En, DriverCategory::Chipset) => "Chipset",
        (Language::En, DriverCategory::BiosFirmware) => "BIOS / Firmware",
        (Language::Fr, _) => cat.label_fr(),
    }
}

pub fn startup_method_label(lang: Language, method: StartupMethod) -> &'static str {
    match (lang, method) {
        (Language::En, StartupMethod::ElevatedScheduledTask) => {
            "Elevated Scheduled Task (no UAC prompt)"
        }
        (Language::En, StartupMethod::RegistryRunFallback) => "User Registry (HKCU\\Run)",
        (Language::En, StartupMethod::Disabled) => "Disabled",
        (Language::Fr, _) => method.label_fr(),
    }
}

pub fn power_pill_text(lang: Language, tel: &HardwareTelemetry, on_ac: bool) -> String {
    match lang {
        Language::Fr => {
            let pwr = tel.power_pill_fr();
            if pwr == "N/A" {
                if on_ac {
                    "Secteur".to_string()
                } else {
                    "Batterie".to_string()
                }
            } else {
                pwr
            }
        }
        Language::En => match (tel.ac_online.or(Some(on_ac)), tel.battery_rate_watts) {
            (Some(false), Some(w)) if w.abs() > 0.05 => format!("-{:.1} W", w.abs()),
            (Some(true), Some(w)) if w > 0.5 => format!("AC (+{w:.1} W)"),
            (Some(true), _) => "AC Power".to_string(),
            (Some(false), _) => "Battery".to_string(),
            (None, Some(w)) => format!("{w:+.1} W"),
            (None, None) => "N/A".to_string(),
        },
    }
}

pub fn battery_support_text(lang: Language, sup: &BatteryLimitSupport) -> String {
    match lang {
        Language::Fr => sup.status_fr.clone(),
        Language::En => {
            if sup.supported {
                match sup.backend.as_deref() {
                    Some(b) => format!("Hardware threshold active via {b}"),
                    None => "Hardware battery charge threshold active".to_string(),
                }
            } else if sup.bios_locked {
                "Locked in BIOS/UEFI on this firmware (SetChargeStop unavailable)".to_string()
            } else {
                "Not detected (managed by BIOS or WMI not probed yet)".to_string()
            }
        }
    }
}

pub fn hw_error_text(lang: Language, err: &HwError) -> String {
    match lang {
        Language::En => err.to_string(),
        Language::Fr => err.message_fr(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_language_is_english_and_slugs_parse_both() {
        assert_eq!(Language::default(), Language::En);
        assert_eq!(Language::from_cli_slug("en"), Some(Language::En));
        assert_eq!(Language::from_cli_slug("english"), Some(Language::En));
        assert_eq!(Language::from_cli_slug("fr"), Some(Language::Fr));
        assert_eq!(Language::from_cli_slug("français"), Some(Language::Fr));
        assert_eq!(Language::from_cli_slug("de"), None);
        assert_eq!(tr(Language::En, "Home", "Accueil"), "Home");
        assert_eq!(tr(Language::Fr, "Home", "Accueil"), "Accueil");
    }
}
