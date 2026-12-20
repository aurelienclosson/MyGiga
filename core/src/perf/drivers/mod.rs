//! Signed driver inventory, Windows Update COM (`Microsoft.Update.Session`) & `winget` update
//! checker, and `WinHTTP` + `WinVerifyTrust` Authenticode installer facade.

mod installer;
mod inventory;
mod updates;

pub use installer::{
    download_and_install_driver, download_https_with_progress, open_official_driver_url,
    parse_https_url, run_driver_install_blocking, verify_authenticode_signature,
};
pub use inventory::{classify_pnp_driver, scan_system_drivers};
pub use updates::{
    check_driver_updates, check_driver_updates_cached, check_driver_updates_with_mode,
};

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Official Gigabyte Gaming A16 CVH (`GA6H` / `GA6CVH`) driver & BIOS support page.
pub const GIGABYTE_A16_SUPPORT_URL: &str =
    "https://www.gigabyte.com/Laptop/GIGABYTE-GAMING-A16-GA6H/Support";
/// Official NVIDIA GeForce RTX 50-Series Notebook driver download portal.
pub const NVIDIA_DRIVERS_URL: &str = "https://www.nvidia.com/fr-fr/geforce/drivers/";
/// Official Intel Graphics, Wireless & Chipset support portal.
pub const INTEL_DRIVERS_URL: &str =
    "https://www.intel.com/content/www/us/en/download-center/home.html";

/// Logical hardware category for the **Pilotes** Material Design 3 tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DriverCategory {
    DiscreteGpu,
    IntegratedGpu,
    Wireless,
    Bluetooth,
    Ethernet,
    Audio,
    Storage,
    Chipset,
    BiosFirmware,
}

impl DriverCategory {
    pub fn label_fr(self) -> &'static str {
        match self {
            Self::DiscreteGpu => "GPU Dédié (NVIDIA)",
            Self::IntegratedGpu => "iGPU Intégré (Intel)",
            Self::Wireless => "Wi-Fi Sans Fil",
            Self::Bluetooth => "Bluetooth",
            Self::Ethernet => "Réseau Ethernet",
            Self::Audio => "Audio & Son",
            Self::Storage => "Stockage NVMe / VMD",
            Self::Chipset => "Chipset & Système",
            Self::BiosFirmware => "BIOS / Firmware",
        }
    }

    pub fn sort_rank(self) -> u8 {
        match self {
            Self::DiscreteGpu => 0,
            Self::IntegratedGpu => 1,
            Self::Wireless => 2,
            Self::Bluetooth => 3,
            Self::Ethernet => 4,
            Self::Audio => 5,
            Self::Storage => 6,
            Self::Chipset => 7,
            Self::BiosFirmware => 8,
        }
    }
}

/// Source mechanism capable of updating or downloading a driver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverInstallSource {
    WindowsUpdate {
        update_id: String,
        title: String,
    },
    Winget {
        package_id: String,
        available_version: String,
    },
    DirectHttps {
        url: String,
        file_name: String,
        silent_args: Vec<String>,
    },
    VendorSupportPage {
        url: String,
    },
}

/// Actionable update candidate attached to a driver row when an update or vendor package is available.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverUpdateCandidate {
    pub driver_id: String,
    pub device_name: String,
    pub available_version: String,
    pub title: String,
    pub source: DriverInstallSource,
}

/// Up-to-date vs Update-Available M3 chip status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverUpdateStatus {
    UpToDate,
    UpdateAvailable {
        available_version: String,
        title: String,
    },
}

impl DriverUpdateStatus {
    pub fn label_fr(&self) -> &'static str {
        match self {
            Self::UpToDate => "À jour",
            Self::UpdateAvailable { .. } => "Mise à jour disponible",
        }
    }

    pub fn is_update_available(&self) -> bool {
        matches!(self, Self::UpdateAvailable { .. })
    }
}

/// Installed signed driver entry for a primary hardware component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledDriverInfo {
    pub id: String,
    pub category: DriverCategory,
    pub category_label_fr: String,
    pub device_name: String,
    pub provider: String,
    pub version: String,
    pub driver_date: String,
    pub hardware_id: String,
    pub inf_name: String,
    pub is_signed: bool,
    pub status: DriverUpdateStatus,
    pub official_support_url: String,
    pub update_candidate: Option<DriverUpdateCandidate>,
}

/// Complete live driver & BIOS inventory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverInventory {
    pub system_model: String,
    pub system_sku: String,
    pub bios_version: String,
    pub bios_date: String,
    pub drivers: Vec<InstalledDriverInfo>,
    pub gigabyte_support_url: String,
    pub nvidia_drivers_url: String,
    pub intel_drivers_url: String,
}

/// Result of `check_driver_updates(...)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverCheckReport {
    pub inventory: DriverInventory,
    pub pending_windows_updates_found: usize,
    pub winget_updates_found: usize,
    pub checked_online_wua: bool,
    pub summary_fr: String,
    pub notes: Vec<String>,
}

/// Live stage of a background `download_and_install_driver` job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverInstallStage {
    Idle,
    Preparing,
    Downloading,
    VerifyingSignature,
    Installing,
    Completed,
    Failed(String),
}

/// Thread-safe progress state shared (`Arc<Mutex<DriverInstallProgress>>`) with the M3 UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverInstallProgress {
    pub driver_name: String,
    pub stage: DriverInstallStage,
    pub percent: u8,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub status_fr: String,
    pub finished: bool,
    pub success: Option<bool>,
    pub downloaded_file: Option<String>,
    pub log_lines: Vec<String>,
}

impl Default for DriverInstallProgress {
    fn default() -> Self {
        Self {
            driver_name: String::new(),
            stage: DriverInstallStage::Idle,
            percent: 0,
            downloaded_bytes: 0,
            total_bytes: None,
            status_fr: "Prêt".to_string(),
            finished: false,
            success: None,
            downloaded_file: None,
            log_lines: Vec::new(),
        }
    }
}

/// Final outcome of a driver download/install operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverInstallResult {
    pub success: bool,
    pub reboot_recommended: bool,
    pub downloaded_path: Option<PathBuf>,
    pub signature_verified: bool,
    pub message_fr: String,
}

/// Result of Win32 `WinVerifyTrust` Authenticode verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthenticodeVerifyResult {
    pub is_trusted: bool,
    pub status_code: i32,
    pub summary_fr: String,
}

/// Converts a Win32 `FILETIME` (100-ns intervals since 1601-01-01 UTC) into `"YYYY-MM-DD"`.
pub fn filetime_to_ymd(filetime_100ns: u64) -> Option<String> {
    const TICKS_PER_DAY: u64 = 864_000_000_000;
    const DAYS_1601_TO_1970: i64 = 134_774;
    if filetime_100ns == 0 {
        return None;
    }
    let days_since_1601 = (filetime_100ns / TICKS_PER_DAY) as i64;
    let z = days_since_1601 - DAYS_1601_TO_1970 + 719_468;
    if z < 0 {
        return None;
    }
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    if !(1990..=2100).contains(&year) {
        return None;
    }
    Some(format!("{year:04}-{m:02}-{d:02}"))
}

/// Compares dotted Windows driver version strings (e.g. `"32.0.15.7216"` vs `"32.0.15.6614"`).
pub fn compare_driver_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse_parts = |s: &str| -> Vec<u64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<u64>().ok())
            .collect()
    };
    let pa = parse_parts(a);
    let pb = parse_parts(b);
    let max_len = pa.len().max(pb.len());
    for i in 0..max_len {
        let va = pa.get(i).copied().unwrap_or(0);
        let vb = pb.get(i).copied().unwrap_or(0);
        match va.cmp(&vb) {
            std::cmp::Ordering::Equal => continue,
            other => return other,
        }
    }
    std::cmp::Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::updates::{extract_version_token, match_wua_update_to_driver, WuaDriverJson};
    use super::*;
    use std::path::Path;

    #[test]
    fn filetime_conversion_and_version_comparison() {
        let ticks_2026_09_01 = 155_471u64 * 864_000_000_000u64;
        assert_eq!(
            filetime_to_ymd(ticks_2026_09_01),
            Some("2026-09-01".to_string())
        );
        assert_eq!(filetime_to_ymd(0), None);

        assert_eq!(
            compare_driver_versions("32.0.15.7216", "32.0.15.6614"),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            compare_driver_versions("32.0.101.6556", "32.0.101.6556"),
            std::cmp::Ordering::Equal
        );
        assert_eq!(
            compare_driver_versions("10.0.19041.1", "10.0.26100.2"),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn https_url_parser_enforces_tls_only() {
        let (host, port, path) =
            parse_https_url("https://download.gigabyte.com/FileList/Driver/nb-driver.exe").unwrap();
        assert_eq!(host, "download.gigabyte.com");
        assert_eq!(port, 443);
        assert_eq!(path, "/FileList/Driver/nb-driver.exe");

        assert!(parse_https_url("http://insecure.example.com/drv.exe").is_err());
        assert!(parse_https_url("file:///C:/Windows/System32/calc.exe").is_err());
    }

    #[test]
    fn authenticode_winverifytrust_accepts_signed_system_binary_and_rejects_unsigned() {
        for signed_candidate in [
            r"C:\Windows\System32\nvml.dll",
            r"C:\Windows\System32\notepad.exe",
        ] {
            let p = Path::new(signed_candidate);
            if p.is_file() {
                let res = verify_authenticode_signature(p).unwrap();
                assert!(
                    res.is_trusted,
                    "Signed binary {signed_candidate} should pass Authenticode verification: {res:?}"
                );
            }
        }

        let unsigned_tmp =
            std::env::temp_dir().join(format!("mygiga_unsigned_test_{}.exe", std::process::id()));
        std::fs::write(&unsigned_tmp, b"MZ\x90\x00_unsigned_dummy_payload").unwrap();
        let bad = verify_authenticode_signature(&unsigned_tmp).unwrap();
        let _ = std::fs::remove_file(&unsigned_tmp);
        assert!(
            !bad.is_trusted,
            "Unsigned dummy binary must be rejected by WinVerifyTrust"
        );
    }

    #[test]
    fn live_scan_system_drivers_readonly_and_wua_matching() {
        let inv = scan_system_drivers().expect("SetupDi live driver scan should succeed");
        assert!(
            !inv.drivers.is_empty(),
            "Inventory must include at least BIOS firmware"
        );
        assert!(
            inv.drivers
                .iter()
                .any(|d| d.category == DriverCategory::BiosFirmware),
            "Should include BIOS firmware entry"
        );

        let sample_wua = WuaDriverJson {
            update_id: "12345678-abcd-1234-abcd-1234567890ab".to_string(),
            title: "Intel Corporation - Display - 32.0.101.6732".to_string(),
            driver_hardware_id: "PCI\\VEN_8086&DEV_A7A8".to_string(),
            driver_model: "Intel(R) UHD Graphics".to_string(),
            driver_manufacturer: "Intel Corporation".to_string(),
            driver_class: "Display".to_string(),
        };
        assert_eq!(
            extract_version_token(&sample_wua.title),
            Some("32.0.101.6732".to_string())
        );
        let synthetic_igpu = InstalledDriverInfo {
            id: "integratedgpu".to_string(),
            category: DriverCategory::IntegratedGpu,
            category_label_fr: DriverCategory::IntegratedGpu.label_fr().to_string(),
            device_name: "Intel(R) UHD Graphics".to_string(),
            provider: "Intel Corporation".to_string(),
            version: "32.0.101.6556".to_string(),
            driver_date: "2026-09-01".to_string(),
            hardware_id: "PCI\\VEN_8086&DEV_A7A8&SUBSYS_60191458".to_string(),
            inf_name: "iigd_dch.inf".to_string(),
            is_signed: true,
            status: DriverUpdateStatus::UpToDate,
            official_support_url: INTEL_DRIVERS_URL.to_string(),
            update_candidate: None,
        };
        assert!(match_wua_update_to_driver(&sample_wua, &synthetic_igpu));
    }
}
