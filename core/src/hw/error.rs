//! Structured hardware domain error definitions and French UI diagnostics (`HwError`).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Unified error type for Gigabyte Gaming A16 hardware operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
pub enum HwError {
    #[error("Administrator privileges required for {operation}")]
    AdminRequired { operation: String },

    #[error("Unsupported by firmware ({feature}): {detail}")]
    UnsupportedByFirmware { feature: String, detail: String },

    #[error("WMI namespace unavailable: {0}")]
    WmiUnavailable(String),

    #[error("WMI call {class}::{method} failed: {detail}")]
    WmiCallFailed {
        class: String,
        method: String,
        detail: String,
    },

    #[error("Keyboard HID device not found: {0}")]
    HidDeviceNotFound(String),

    #[error("Keyboard HID communication error: {0}")]
    HidError(String),

    #[error("Invalid hardware parameter: {0}")]
    InvalidParameter(String),
}

impl HwError {
    pub fn admin_required(operation: &'static str) -> Self {
        Self::AdminRequired {
            operation: operation.to_string(),
        }
    }

    pub fn unsupported(feature: &'static str, detail: impl Into<String>) -> Self {
        Self::UnsupportedByFirmware {
            feature: feature.to_string(),
            detail: detail.into(),
        }
    }

    pub fn is_admin_required(&self) -> bool {
        matches!(self, Self::AdminRequired { .. })
    }

    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::UnsupportedByFirmware { .. })
    }

    /// Concise French error message suitable for UI status banners/toasts.
    pub fn message_fr(&self) -> String {
        match self {
            Self::AdminRequired { operation } => {
                format!("Droits Administrateur (UAC) requis pour : {operation}")
            }
            Self::UnsupportedByFirmware { feature, detail } => {
                format!("Non supporté par le firmware ({feature}) : {detail}")
            }
            Self::WmiUnavailable(detail) => format!("Service ACPI/WMI indisponible : {detail}"),
            Self::WmiCallFailed {
                class,
                method,
                detail,
            } => format!("Échec WMI {class}::{method} : {detail}"),
            Self::HidDeviceNotFound(detail) => {
                format!("Clavier RGB HID introuvable : {detail}")
            }
            Self::HidError(detail) => format!("Erreur communication clavier HID : {detail}"),
            Self::InvalidParameter(detail) => format!("Paramètre invalide : {detail}"),
        }
    }
}
