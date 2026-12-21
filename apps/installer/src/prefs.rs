//! Read-only preference loading and non-destructive `%APPDATA%\MyGiga\config.json` persistence.
//!
//! Never creates `config.json` during setup startup or `--screenshot-mode`, and only updates
//! existing user configuration files when explicitly toggled by the user.

use crate::cli::ThemePreference;
use crate::engine::default_appdata_config_dir;
use crate::i18n::Language;
use std::fs;

/// Reads an existing `%APPDATA%\MyGiga\config.json` (read-only) to respect the user's saved theme.
pub fn read_persisted_theme_preference() -> Option<ThemePreference> {
    let cfg_path = default_appdata_config_dir()?.join("config.json");
    let raw = fs::read_to_string(cfg_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    for key in ["theme", "theme_mode", "theme_preference"] {
        if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
            if let Ok(pref) = ThemePreference::parse_str(s) {
                return Some(pref);
            }
        }
    }
    None
}

/// Reads `"language"` from an existing `%APPDATA%\MyGiga\config.json` (read-only).
pub fn read_persisted_language() -> Option<Language> {
    let cfg_path = default_appdata_config_dir()?.join("config.json");
    let raw = fs::read_to_string(cfg_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let s = val.get("language").and_then(|v| v.as_str())?;
    Language::parse_str(s).ok()
}

/// Updates a string key inside `%APPDATA%\MyGiga\config.json` ONLY if `config.json` already exists
/// and `screenshot_mode` is `false`.
pub fn persist_config_string_if_exists(key: &str, value: &str, screenshot_mode: bool) {
    if screenshot_mode {
        return;
    }
    let Some(cfg_dir) = default_appdata_config_dir() else {
        return;
    };
    let cfg_path = cfg_dir.join("config.json");
    if !cfg_path.is_file() {
        return;
    }
    if let Ok(raw) = fs::read_to_string(&cfg_path) {
        if let Ok(mut root) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(obj) = root.as_object_mut() {
                obj.insert(
                    key.to_string(),
                    serde_json::Value::String(value.to_string()),
                );
                if let Ok(serialized) = serde_json::to_string_pretty(&root) {
                    let _ = fs::write(&cfg_path, serialized.as_bytes());
                }
            }
        }
    }
}

pub fn persist_theme_if_config_exists(pref: ThemePreference, screenshot_mode: bool) {
    persist_config_string_if_exists("theme", pref.as_config_str(), screenshot_mode);
}

pub fn persist_lang_if_config_exists(lang: Language, screenshot_mode: bool) {
    persist_config_string_if_exists("language", lang.as_config_str(), screenshot_mode);
}
