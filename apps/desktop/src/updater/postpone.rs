//! Update snooze (`Postpone`) & automatic deadline installation (`autoInstallOnDue`) state machine.
//!
//! Persists `{ version, until, mode, autoInstallOnDue }` locally in `%APPDATA%\MyGiga\updater_postpone.json`
//! (a purely UX-level timer file that cannot alter cryptographic keys, URLs, or signatures).
//! Automatically invalidates any snooze as soon as a strictly newer SemVer appears on the CDN.

use super::ParsedSemVer;
use crate::i18n::{tr, Language};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const HOUR_MS: u64 = 3_600_000;

/// Snooze duration options matching Seaow UX parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PostponeMode {
    #[default]
    #[serde(rename = "1h")]
    Hours1,
    #[serde(rename = "4h")]
    Hours4,
    #[serde(rename = "8h")]
    Hours8,
    #[serde(rename = "24h")]
    Hours24,
    #[serde(rename = "never")]
    Never,
}

impl PostponeMode {
    pub const ALL: [PostponeMode; 5] = [
        PostponeMode::Hours1,
        PostponeMode::Hours4,
        PostponeMode::Hours8,
        PostponeMode::Hours24,
        PostponeMode::Never,
    ];

    pub const fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Hours1 => tr(lang, "In 1 hour", "Dans 1 heure"),
            Self::Hours4 => tr(lang, "In 4 hours", "Dans 4 heures"),
            Self::Hours8 => tr(lang, "In 8 hours", "Dans 8 heures"),
            Self::Hours24 => tr(lang, "Tomorrow (24 h)", "Demain (24 h)"),
            Self::Never => tr(lang, "Skip this version", "Ignorer cette version"),
        }
    }

    pub const fn duration_ms(self) -> Option<u64> {
        match self {
            Self::Hours1 => Some(HOUR_MS),
            Self::Hours4 => Some(4 * HOUR_MS),
            Self::Hours8 => Some(8 * HOUR_MS),
            Self::Hours24 => Some(24 * HOUR_MS),
            Self::Never => None,
        }
    }

    pub const fn supports_auto_install_on_due(self) -> bool {
        !matches!(self, Self::Never)
    }
}

/// Persisted postpone record (`{ version, until, mode, autoInstallOnDue }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostponeRecord {
    pub version: String,
    pub until: Option<u64>,
    pub mode: PostponeMode,
    #[serde(default, alias = "auto_install_on_due")]
    pub auto_install_on_due: bool,
}

/// Action prescribed by evaluating a `PostponeRecord` against an `AvailableUpdate` at `now_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostponeDisposition {
    /// No active snooze applies (or snooze expired without `autoInstallOnDue`, or a newer version arrived): show `UpdateDialog`.
    PromptUser { invalidated_record: bool },
    /// Snoozed (`now_ms < until` or `mode == Never` for this exact version): keep silent in background.
    Suppressed,
    /// Timed snooze reached `now_ms >= until` with `autoInstallOnDue == true`: launch `update_install` automatically!
    AutoInstallNow,
}

impl PostponeRecord {
    pub fn new(
        version: impl Into<String>,
        mode: PostponeMode,
        auto_install_on_due: bool,
        now_ms: u64,
    ) -> Self {
        let until = mode.duration_ms().map(|d| now_ms.saturating_add(d));
        let effective_auto = auto_install_on_due && mode.supports_auto_install_on_due();
        Self {
            version: version.into(),
            until,
            mode,
            auto_install_on_due: effective_auto,
        }
    }

    /// Evaluates this snooze record when `remote_version` is detected at `now_ms`.
    pub fn evaluate(&self, remote_version: &str, now_ms: u64) -> PostponeDisposition {
        let Some(rec_ver) = ParsedSemVer::parse(&self.version) else {
            return PostponeDisposition::PromptUser {
                invalidated_record: true,
            };
        };
        let Some(rem_ver) = ParsedSemVer::parse(remote_version) else {
            return PostponeDisposition::PromptUser {
                invalidated_record: true,
            };
        };

        // As soon as a strictly newer version is published on CDN, invalidate old snooze.
        if rem_ver > rec_ver || rem_ver != rec_ver {
            return PostponeDisposition::PromptUser {
                invalidated_record: true,
            };
        }

        match self.mode {
            PostponeMode::Never => PostponeDisposition::Suppressed,
            _ => match self.until {
                Some(deadline) if now_ms < deadline => PostponeDisposition::Suppressed,
                Some(_) if self.auto_install_on_due => PostponeDisposition::AutoInstallNow,
                _ => PostponeDisposition::PromptUser {
                    invalidated_record: true,
                },
            },
        }
    }

    pub fn default_path() -> PathBuf {
        dirs::config_dir()
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("MyGiga")
            .join("updater_postpone.json")
    }

    pub fn load_from_path(path: &Path) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn load_default() -> Option<Self> {
        Self::load_from_path(&Self::default_path())
    }

    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json.as_bytes())?;
        if fs::rename(&tmp, path).is_err() {
            fs::copy(&tmp, path)?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
    }

    pub fn save_default(&self) {
        let _ = self.save_to_path(&Self::default_path());
    }

    pub fn clear_at_path(path: &Path) {
        let _ = fs::remove_file(path);
    }

    pub fn clear_default() {
        Self::clear_at_path(&Self::default_path());
    }
}

pub fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
