//! EC battery charge threshold models (`60% / 80% / 100%`) and `GB_WMIACPI_Set` sequences.

use serde::{Deserialize, Serialize};

/// Target battery charge threshold for battery health preservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BatteryChargeLimit {
    /// 60% maximum charge (always plugged-in desktop replacement mode).
    Desktop60,
    /// 80% maximum charge (balanced daily longevity mode).
    Balanced80,
    /// 100% full charge (travel / maximum runtime mode).
    #[default]
    Full100,
}

impl BatteryChargeLimit {
    pub const ALL: [BatteryChargeLimit; 3] = [Self::Desktop60, Self::Balanced80, Self::Full100];

    pub fn percent(self) -> u8 {
        match self {
            Self::Desktop60 => 60,
            Self::Balanced80 => 80,
            Self::Full100 => 100,
        }
    }

    pub fn from_percent(pct: u8) -> Option<Self> {
        match pct {
            50..=65 => Some(Self::Desktop60),
            66..=94 => Some(Self::Balanced80),
            95..=100 => Some(Self::Full100),
            _ => None,
        }
    }

    /// Parses raw `GB_WMIACPI_Get::GetChargePolicy` (`0` = Full100, `4` = Custom threshold)
    /// and `GB_WMIACPI_Get::GetChargeStop` (`60`, `80`, `100`) values verified on `GA6CVH`.
    pub fn from_wmi_policy_and_stop(policy: i64, charge_stop: i64) -> Option<Self> {
        if policy == 0 || charge_stop >= 95 {
            Some(Self::Full100)
        } else if (50..=65).contains(&charge_stop) {
            Some(Self::Desktop60)
        } else if (66..=94).contains(&charge_stop) {
            Some(Self::Balanced80)
        } else {
            None
        }
    }

    /// Exact `GB_WMIACPI_Set` `(MethodName, Data: u8)` pair verified from `ucNotebook` MSIL & live `GA6CVH`.
    ///
    /// Note: Gigabyte A16 EC uses `ChargePolicy = 4` (custom threshold mode) for 60% / 80%,
    /// and `ChargePolicy = 0` for standard 100% charging.
    pub fn wmi_sequence(self) -> [(&'static str, u8); 2] {
        match self {
            Self::Desktop60 => [("SetChargePolicy", 4), ("SetChargeStop", 60)],
            Self::Balanced80 => [("SetChargePolicy", 4), ("SetChargeStop", 80)],
            Self::Full100 => [("SetChargePolicy", 0), ("SetChargeStop", 100)],
        }
    }

    /// French UI button label matching G-Helper battery health options.
    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Desktop60 => "60% Bureau",
            Self::Balanced80 => "80% Équilibré",
            Self::Full100 => "100% Voyage",
        }
    }
}

/// Runtime capability report for Gigabyte EC/WMI battery charge threshold support.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryLimitSupport {
    /// `true` when writable WMI/EC battery threshold methods exist on this BIOS.
    pub supported: bool,
    /// `true` when battery charge limiting is locked to UEFI/BIOS Setup or unsupported in OS WMI.
    pub bios_locked: bool,
    /// WMI method pair detected (e.g., `"GB_WMIACPI_Set::SetChargePolicy(4/0) + SetChargeStop"`), if any.
    pub backend: Option<String>,
    /// Human-readable French explanation for the UI badge.
    pub status_fr: String,
}

impl Default for BatteryLimitSupport {
    fn default() -> Self {
        Self {
            supported: false,
            bios_locked: true,
            backend: None,
            status_fr: "Non détecté (géré par le BIOS ou WMI non sondé)".to_string(),
        }
    }
}
