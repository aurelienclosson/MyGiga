//! Bilingual UI localization (`English` default / priority + `Français`) for `mygigainstaller`.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

/// Installer & Uninstaller UI language (**English** by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    En,
    Fr,
}

impl Language {
    pub const fn code(self) -> &'static str {
        match self {
            Language::En => "EN",
            Language::Fr => "FR",
        }
    }

    pub const fn as_config_str(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Fr => "fr",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Language::En => Language::Fr,
            Language::Fr => Language::En,
        }
    }

    pub fn parse_str(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en_us" | "en-gb" | "english" | "anglais" => Ok(Self::En),
            "fr" | "fr-fr" | "fr_fr" | "french" | "francais" | "français" => Ok(Self::Fr),
            other => bail!("Unknown language: '{other}'. Expected values for --lang: en or fr."),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_installer_language_is_english_and_parses_both() {
        assert_eq!(Language::default(), Language::En);
        assert_eq!(Language::parse_str("en").unwrap(), Language::En);
        assert_eq!(Language::parse_str("fr").unwrap(), Language::Fr);
        assert!(Language::parse_str("es").is_err());
        assert_eq!(tr(Language::En, "Install", "Installer"), "Install");
        assert_eq!(tr(Language::Fr, "Install", "Installer"), "Installer");
    }
}
