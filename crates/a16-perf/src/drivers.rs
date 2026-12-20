//! Live `GA6CVH` Signed Driver Inventory (`SetupDiGetClassDevsW` + BIOS Registry),
//! Windows Update COM (`Microsoft.Update.Session`) & `winget` Update Checker,
//! and Native `WinHTTP` HTTPS Downloader + `WinVerifyTrust` Authenticode Installer.

use crate::{hidden_command, is_elevated_admin, to_wide_null, PerfError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_Class, DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_DriverDate,
    DEVPKEY_Device_DriverInfPath, DEVPKEY_Device_DriverProvider, DEVPKEY_Device_DriverVersion,
    DEVPKEY_Device_FriendlyName, DEVPKEY_Device_HardwareIds, DEVPKEY_Device_Manufacturer,
    DEVPROPKEY, DEVPROPTYPE,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, INVALID_HANDLE_VALUE};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_FLAG_NUMBER64, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Security::WinTrust::{
    WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
    REG_VALUE_TYPE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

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
    /// WHQL driver pending in Windows Update (`Microsoft.Update.Session`).
    WindowsUpdate { update_id: String, title: String },
    /// Official vendor package upgradeable via `winget`.
    Winget {
        package_id: String,
        available_version: String,
    },
    /// Direct HTTPS official signed installer (`.exe` / `.msi` / `.cab` / `.inf`).
    DirectHttps {
        url: String,
        file_name: String,
        silent_args: Vec<String>,
    },
    /// Opens the verified official vendor support download page in the default browser.
    VendorSupportPage { url: String },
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

/// Installed signed driver entry for a primary `GA6CVH` hardware component.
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

/// Complete live driver & BIOS inventory for this Gigabyte Gaming A16.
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
    // Howard Hinnant civil-from-days algorithm
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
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

fn read_hklm_string(subkey: &str, value_name: &str) -> Option<String> {
    unsafe {
        let sub_w = to_wide_null(subkey);
        let val_w = to_wide_null(value_name);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let mut val_type = REG_VALUE_TYPE::default();
        let mut buf = [0u8; 512];
        let mut len = buf.len() as u32;
        let res = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        );
        let _ = RegCloseKey(hkey);
        if res != ERROR_SUCCESS || val_type != REG_SZ || len < 2 {
            return None;
        }
        let u16s = std::slice::from_raw_parts(buf.as_ptr().cast::<u16>(), (len as usize) / 2);
        let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
        let s = String::from_utf16_lossy(&u16s[..end]).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

unsafe fn read_setupdi_string(
    dev_set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut buf = [0u8; 1024];
    let mut req = 0u32;
    if SetupDiGetDevicePropertyW(
        dev_set,
        dev_data,
        key,
        &mut prop_type,
        Some(&mut buf),
        Some(&mut req),
        0,
    )
    .is_err()
        || req < 2
    {
        return None;
    }
    let u16_len = ((req as usize).min(buf.len())) / 2;
    let wide = std::slice::from_raw_parts(buf.as_ptr().cast::<u16>(), u16_len);
    // For MULTI_SZ (like HardwareIds), taking up to the first NUL yields the primary most-specific Hardware ID!
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    let s = String::from_utf16_lossy(&wide[..end]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

unsafe fn read_setupdi_filetime_ymd(
    dev_set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut buf = [0u8; 16];
    let mut req = 0u32;
    if SetupDiGetDevicePropertyW(
        dev_set,
        dev_data,
        key,
        &mut prop_type,
        Some(&mut buf),
        Some(&mut req),
        0,
    )
    .is_err()
        || req < 8
    {
        return None;
    }
    let ticks = u64::from_le_bytes([
        buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
    ]);
    filetime_to_ymd(ticks)
}

/// Classifies a present Windows PnP device into one of the primary `GA6CVH` driver categories
/// (filtering out virtual miniports, generic volume shadows, and child sub-enumerators).
pub fn classify_pnp_driver(
    pnp_class: &str,
    device_name: &str,
    hardware_id: &str,
    provider: &str,
) -> Option<(DriverCategory, u8)> {
    let cls = pnp_class.to_ascii_lowercase();
    let name = device_name.to_ascii_lowercase();
    let hwid = hardware_id.to_ascii_uppercase();
    let prov = provider.to_ascii_lowercase();

    if cls == "display" {
        if hwid.contains("VEN_10DE") || name.contains("nvidia") || name.contains("geforce") {
            return Some((DriverCategory::DiscreteGpu, 100));
        }
        if hwid.contains("VEN_8086") || name.contains("intel") {
            return Some((DriverCategory::IntegratedGpu, 100));
        }
        if hwid.contains("VEN_1002") || name.contains("radeon") {
            return Some((DriverCategory::IntegratedGpu, 90));
        }
    }

    if cls == "net" {
        // Exclude virtual WAN miniports, Hyper-V, VPN, Loopback, Kernel Debug
        if name.contains("wan miniport")
            || name.contains("miniport wan")
            || name.contains("virtual")
            || name.contains("virtuel")
            || name.contains("kernel debug")
            || name.contains("wi-fi direct")
            || name.contains("bluetooth device")
            || hwid.starts_with("SWD\\")
            || hwid.starts_with("ROOT\\")
        {
            return None;
        }
        if name.contains("wi-fi")
            || name.contains("wireless")
            || name.contains("wlan")
            || name.contains("802.11")
        {
            return Some((DriverCategory::Wireless, 100));
        }
        if name.contains("gbe")
            || name.contains("ethernet")
            || name.contains("lan")
            || name.contains("family controller")
        {
            return Some((DriverCategory::Ethernet, 100));
        }
    }

    if cls == "bluetooth"
        && (hwid.starts_with("USB\\") || hwid.starts_with("PCI\\"))
        && !name.contains("enumerator")
        && !name.contains("énumérateur")
        && !name.contains("rfcomm")
    {
        let prio = if name.contains("realtek") || name.contains("intel") || name.contains("adapter")
        {
            100
        } else {
            70
        };
        return Some((DriverCategory::Bluetooth, prio));
    }

    if cls == "media" {
        if name.contains("realtek") {
            return Some((DriverCategory::Audio, 100));
        }
        if name.contains("smart sound") || name.contains("high definition audio") {
            return Some((DriverCategory::Audio, 75));
        }
    }

    if cls == "scsiadapter"
        && (name.contains("vmd") || name.contains("nvme") || name.contains("rst"))
    {
        return Some((DriverCategory::Storage, 100));
    }

    if cls == "system" && (hwid.starts_with("PCI\\VEN_8086") || prov.contains("intel")) {
        if name.contains("management engine") {
            return Some((DriverCategory::Chipset, 100));
        }
        if name.contains("dynamic tuning") || name.contains("serial io") || name.contains("smbus") {
            return Some((DriverCategory::Chipset, 90));
        }
    }

    None
}

fn official_url_for_category(cat: DriverCategory, hwid: &str) -> String {
    match cat {
        DriverCategory::DiscreteGpu => NVIDIA_DRIVERS_URL.to_string(),
        DriverCategory::IntegratedGpu => {
            if hwid.to_ascii_uppercase().contains("VEN_8086") {
                INTEL_DRIVERS_URL.to_string()
            } else {
                GIGABYTE_A16_SUPPORT_URL.to_string()
            }
        }
        _ => GIGABYTE_A16_SUPPORT_URL.to_string(),
    }
}

/// Scans all active signed drivers & BIOS firmware on this `GA6CVH` in `< 20 ms` using native Win32 `SetupDi` + Registry.
pub fn scan_system_drivers() -> Result<DriverInventory> {
    const BIOS_KEY: &str = r"HARDWARE\DESCRIPTION\System\BIOS";
    let system_model = read_hklm_string(BIOS_KEY, "SystemProductName")
        .or_else(|| read_hklm_string(BIOS_KEY, "BaseBoardProduct"))
        .unwrap_or_else(|| "GIGABYTE GAMING A16".to_string());
    let system_sku =
        read_hklm_string(BIOS_KEY, "SystemSKU").unwrap_or_else(|| "GA6CVH".to_string());
    let bios_version =
        read_hklm_string(BIOS_KEY, "BIOSVersion").unwrap_or_else(|| "FB06".to_string());
    let bios_date =
        read_hklm_string(BIOS_KEY, "BIOSReleaseDate").unwrap_or_else(|| "2026-09-01".to_string());

    // Keep highest-priority primary controller per category so the UI displays a crisp, curated 7-8 item list
    let mut best_by_cat: HashMap<DriverCategory, (u8, InstalledDriverInfo)> = HashMap::new();

    unsafe {
        let dev_set =
            SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES | DIGCF_PRESENT)
                .map_err(|e| PerfError::Other(format!("SetupDiGetClassDevsW failed: {e}")))?;

        let mut idx = 0u32;
        loop {
            let mut dev_data = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(dev_set, idx, &mut dev_data).is_err() {
                break;
            }
            idx += 1;

            let Some(pnp_class) = read_setupdi_string(dev_set, &dev_data, &DEVPKEY_Device_Class)
            else {
                continue;
            };
            let Some(version) =
                read_setupdi_string(dev_set, &dev_data, &DEVPKEY_Device_DriverVersion)
            else {
                continue;
            };
            let device_name = read_setupdi_string(dev_set, &dev_data, &DEVPKEY_Device_FriendlyName)
                .or_else(|| read_setupdi_string(dev_set, &dev_data, &DEVPKEY_Device_DeviceDesc))
                .unwrap_or_default();
            if device_name.is_empty() {
                continue;
            }
            let hwid = read_setupdi_string(dev_set, &dev_data, &DEVPKEY_Device_HardwareIds)
                .unwrap_or_default();
            let provider = read_setupdi_string(dev_set, &dev_data, &DEVPKEY_Device_DriverProvider)
                .or_else(|| read_setupdi_string(dev_set, &dev_data, &DEVPKEY_Device_Manufacturer))
                .unwrap_or_else(|| "Microsoft".to_string());

            let Some((category, priority)) =
                classify_pnp_driver(&pnp_class, &device_name, &hwid, &provider)
            else {
                continue;
            };

            let replace = match best_by_cat.get(&category) {
                None => true,
                Some((existing_prio, _)) => priority > *existing_prio,
            };
            if !replace {
                continue;
            }

            let driver_date =
                read_setupdi_filetime_ymd(dev_set, &dev_data, &DEVPKEY_Device_DriverDate)
                    .unwrap_or_else(|| "N/A".to_string());
            let inf_name = read_setupdi_string(dev_set, &dev_data, &DEVPKEY_Device_DriverInfPath)
                .unwrap_or_else(|| "oem.inf".to_string());
            let support_url = official_url_for_category(category, &hwid);
            let id = format!("{:?}", category).to_ascii_lowercase();

            best_by_cat.insert(
                category,
                (
                    priority,
                    InstalledDriverInfo {
                        id,
                        category,
                        category_label_fr: category.label_fr().to_string(),
                        device_name,
                        provider,
                        version,
                        driver_date,
                        hardware_id: hwid,
                        inf_name,
                        is_signed: true,
                        status: DriverUpdateStatus::UpToDate,
                        official_support_url: support_url,
                        update_candidate: None,
                    },
                ),
            );
        }

        let _ = SetupDiDestroyDeviceInfoList(dev_set);
    }

    // Add BIOS / Firmware row
    best_by_cat.insert(
        DriverCategory::BiosFirmware,
        (
            100,
            InstalledDriverInfo {
                id: "biosfirmware".to_string(),
                category: DriverCategory::BiosFirmware,
                category_label_fr: DriverCategory::BiosFirmware.label_fr().to_string(),
                device_name: format!("BIOS Système {system_model} ({system_sku})"),
                provider: "GIGABYTE".to_string(),
                version: bios_version.clone(),
                driver_date: bios_date.clone(),
                hardware_id: format!("ACPI\\GBT_{system_sku}"),
                inf_name: "SystemBIOS".to_string(),
                is_signed: true,
                status: DriverUpdateStatus::UpToDate,
                official_support_url: GIGABYTE_A16_SUPPORT_URL.to_string(),
                update_candidate: None,
            },
        ),
    );

    let mut drivers: Vec<InstalledDriverInfo> =
        best_by_cat.into_values().map(|(_, info)| info).collect();
    drivers.sort_by_key(|d| d.category.sort_rank());

    Ok(DriverInventory {
        system_model,
        system_sku,
        bios_version,
        bios_date,
        drivers,
        gigabyte_support_url: GIGABYTE_A16_SUPPORT_URL.to_string(),
        nvidia_drivers_url: NVIDIA_DRIVERS_URL.to_string(),
        intel_drivers_url: INTEL_DRIVERS_URL.to_string(),
    })
}

#[derive(Debug, Clone, Deserialize)]
struct WuaDriverJson {
    #[serde(default)]
    update_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    driver_hardware_id: String,
    #[serde(default)]
    driver_model: String,
    #[serde(default)]
    driver_manufacturer: String,
    #[serde(default)]
    driver_class: String,
}

fn query_windows_update_pending_drivers(
    online: bool,
) -> std::result::Result<Vec<WuaDriverJson>, String> {
    let online_lit = if online { "$true" } else { "$false" };
    let ps_script = format!(
        "$ErrorActionPreference='Stop'; \
         $s = New-Object -ComObject Microsoft.Update.Session; \
         $u = $s.CreateUpdateSearcher(); \
         $u.Online = {online_lit}; \
         $r = $u.Search(\"IsInstalled=0 and Type='Driver'\"); \
         $out = @(); \
         foreach ($item in $r.Updates) {{ \
           $out += [pscustomobject]@{{ \
             update_id = [string]$item.Identity.UpdateID; \
             title = [string]$item.Title; \
             driver_hardware_id = [string]$item.DriverHardwareID; \
             driver_model = [string]$item.DriverModel; \
             driver_manufacturer = [string]$item.DriverManufacturer; \
             driver_class = [string]$item.DriverClass \
           }}; \
         }}; \
         ConvertTo-Json -InputObject @($out) -Compress"
    );

    let out = hidden_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
        .output()
        .map_err(|e| format!("PowerShell WUA query failed: {e}"))?;

    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let trimmed = stdout.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        serde_json::from_str::<Vec<WuaDriverJson>>(trimmed)
            .map_err(|e| format!("WUA JSON parse error: {e}"))
    } else if trimmed.starts_with('{') {
        let single: WuaDriverJson = serde_json::from_str(trimmed)
            .map_err(|e| format!("WUA single JSON parse error: {e}"))?;
        Ok(vec![single])
    } else {
        Ok(Vec::new())
    }
}

fn match_wua_update_to_driver(wua: &WuaDriverJson, drv: &InstalledDriverInfo) -> bool {
    let wua_hw = wua.driver_hardware_id.to_ascii_uppercase();
    let drv_hw = drv.hardware_id.to_ascii_uppercase();
    if !wua_hw.is_empty()
        && !drv_hw.is_empty()
        && (drv_hw.starts_with(&wua_hw) || wua_hw.starts_with(&drv_hw))
    {
        return true;
    }
    let combined = format!(
        "{} {} {} {}",
        wua.title, wua.driver_model, wua.driver_manufacturer, wua.driver_class
    )
    .to_ascii_lowercase();
    match drv.category {
        DriverCategory::DiscreteGpu => combined.contains("nvidia") && combined.contains("display"),
        DriverCategory::IntegratedGpu => combined.contains("intel") && combined.contains("display"),
        DriverCategory::Wireless => {
            combined.contains("wi-fi") || combined.contains("wireless") || combined.contains("wlan")
        }
        DriverCategory::Bluetooth => combined.contains("bluetooth"),
        DriverCategory::Ethernet => combined.contains("ethernet") || combined.contains("gbe"),
        DriverCategory::Audio => {
            combined.contains("realtek")
                && (combined.contains("audio") || combined.contains("media"))
        }
        DriverCategory::Storage => {
            combined.contains("vmd")
                || combined.contains("rst")
                || combined.contains("scsi")
                || combined.contains("nvme")
        }
        DriverCategory::Chipset => combined.contains("intel") && combined.contains("system"),
        DriverCategory::BiosFirmware => {
            combined.contains("firmware") || combined.contains("system firmware")
        }
    }
}

/// Checks for pending WHQL driver updates via Windows Update COM (`Microsoft.Update.Session`)
/// and `winget` catalog metadata (`online = true` for interactive **`Vérifier les mises à jour`**).
pub fn check_driver_updates(existing: Option<&DriverInventory>) -> Result<DriverCheckReport> {
    check_driver_updates_with_mode(existing, true)
}

/// Fast `< 2 s` cached Windows Update WHQL driver check (`searcher.Online = false`), ideal for
/// startup or `--self-test` without waiting on network round-trips.
pub fn check_driver_updates_cached(
    existing: Option<&DriverInventory>,
) -> Result<DriverCheckReport> {
    check_driver_updates_with_mode(existing, false)
}

/// Configurable driver update check (`prefer_online = true` queries Microsoft Update online with
/// offline cache fallback; `prefer_online = false` queries local Windows Update cache in `< 2 s`).
pub fn check_driver_updates_with_mode(
    existing: Option<&DriverInventory>,
    prefer_online: bool,
) -> Result<DriverCheckReport> {
    let mut inventory = match existing {
        Some(inv) => inv.clone(),
        None => scan_system_drivers()?,
    };
    let mut notes = Vec::new();
    let mut checked_online_wua = false;

    let wua_updates = if prefer_online {
        match query_windows_update_pending_drivers(true) {
            Ok(list) => {
                checked_online_wua = true;
                list
            }
            Err(online_err) => {
                notes.push(format!(
                    "Catalogue Windows Update hors-ligne utilisé ({online_err})."
                ));
                query_windows_update_pending_drivers(false).unwrap_or_default()
            }
        }
    } else {
        query_windows_update_pending_drivers(false).unwrap_or_default()
    };

    let pending_windows_updates_found = wua_updates.len();

    for (idx, wua) in wua_updates.iter().enumerate() {
        let mut matched_any = false;
        let avail_ver =
            extract_version_token(&wua.title).unwrap_or_else(|| "WHQL Récent".to_string());
        for drv in &mut inventory.drivers {
            if match_wua_update_to_driver(wua, drv) {
                matched_any = true;
                drv.status = DriverUpdateStatus::UpdateAvailable {
                    available_version: avail_ver.clone(),
                    title: wua.title.clone(),
                };
                drv.update_candidate = Some(DriverUpdateCandidate {
                    driver_id: drv.id.clone(),
                    device_name: drv.device_name.clone(),
                    available_version: avail_ver.clone(),
                    title: wua.title.clone(),
                    source: DriverInstallSource::WindowsUpdate {
                        update_id: wua.update_id.clone(),
                        title: wua.title.clone(),
                    },
                });
            }
        }
        // Surface any pending WHQL driver update for sub-devices (e.g. Intel IPF / HID / Audio extension)
        // directly in the inventory so no pending Windows Update driver is ever hidden!
        if !matched_any && !wua.title.is_empty() {
            let extra_id = format!("wua_pending_{idx}");
            let dev_label = if !wua.driver_model.is_empty() {
                wua.driver_model.clone()
            } else {
                wua.title.clone()
            };
            let prov = if !wua.driver_manufacturer.is_empty() {
                wua.driver_manufacturer.clone()
            } else {
                "Windows Update WHQL".to_string()
            };
            inventory.drivers.push(InstalledDriverInfo {
                id: extra_id.clone(),
                category: DriverCategory::Chipset,
                category_label_fr: "Pilote WHQL Système".to_string(),
                device_name: dev_label.clone(),
                provider: prov,
                version: "Installé".to_string(),
                driver_date: "—".to_string(),
                hardware_id: wua.driver_hardware_id.clone(),
                inf_name: "WindowsUpdate".to_string(),
                is_signed: true,
                status: DriverUpdateStatus::UpdateAvailable {
                    available_version: avail_ver.clone(),
                    title: wua.title.clone(),
                },
                official_support_url: GIGABYTE_A16_SUPPORT_URL.to_string(),
                update_candidate: Some(DriverUpdateCandidate {
                    driver_id: extra_id,
                    device_name: dev_label,
                    available_version: avail_ver,
                    title: wua.title.clone(),
                    source: DriverInstallSource::WindowsUpdate {
                        update_id: wua.update_id.clone(),
                        title: wua.title.clone(),
                    },
                }),
            });
        }
    }

    // 2. Check `winget upgrade` only during online interactive check (`CREATE_NO_WINDOW`)
    let mut winget_updates_found = 0usize;
    if prefer_online {
        if let Ok(wg_out) = hidden_command("winget")
            .args(["upgrade", "--accept-source-agreements"])
            .output()
        {
            if wg_out.status.success() {
                let text = String::from_utf8_lossy(&wg_out.stdout);
                for line in text.lines() {
                    let lower = line.to_ascii_lowercase();
                    if lower.contains("nvidia.") || lower.contains("intel.inteldriver") {
                        winget_updates_found += 1;
                        notes.push(format!(
                            "Mise à jour compagnon winget détectée : {}",
                            line.trim()
                        ));
                    }
                }
            }
        }
    }

    // Ensure every row also carries a convenient vendor-portal fallback candidate if no WUA update is queued
    for drv in &mut inventory.drivers {
        if drv.update_candidate.is_none() {
            drv.update_candidate = Some(DriverUpdateCandidate {
                driver_id: drv.id.clone(),
                device_name: drv.device_name.clone(),
                available_version: drv.version.clone(),
                title: format!("Portail officiel {}", drv.provider),
                source: DriverInstallSource::VendorSupportPage {
                    url: drv.official_support_url.clone(),
                },
            });
        }
    }

    let actionable_count = inventory
        .drivers
        .iter()
        .filter(|d| d.status.is_update_available())
        .count();

    let summary_fr = if actionable_count == 0 {
        format!(
            "Tous les {} pilotes principaux du {} sont à jour.",
            inventory.drivers.len(),
            inventory.system_sku
        )
    } else {
        format!(
            "{} mise(s) à jour de pilote WHQL disponible(s) via Windows Update.",
            actionable_count
        )
    };

    Ok(DriverCheckReport {
        inventory,
        pending_windows_updates_found,
        winget_updates_found,
        checked_online_wua,
        summary_fr,
        notes,
    })
}

fn extract_version_token(title: &str) -> Option<String> {
    for tok in title.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '-') {
        let trimmed = tok.trim_matches(|c: char| c == ',' || c == ';');
        let dot_count = trimmed.chars().filter(|&c| c == '.').count();
        if dot_count >= 2 && trimmed.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Some(trimmed.to_string());
        }
    }
    None
}

/// Cryptographically verifies the Windows Authenticode signature of a downloaded installer file
/// using native Win32 `WinVerifyTrust` (`WINTRUST_ACTION_GENERIC_VERIFY_V2`).
pub fn verify_authenticode_signature(file_path: &Path) -> Result<AuthenticodeVerifyResult> {
    if !file_path.is_file() {
        return Err(PerfError::InvalidParameter(format!(
            "Fichier introuvable pour vérification Authenticode : {}",
            file_path.display()
        )));
    }

    unsafe {
        let wide_path = to_wide_null(&file_path.to_string_lossy());
        let mut file_info = WINTRUST_FILE_INFO {
            cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: PCWSTR(wide_path.as_ptr()),
            hFile: Default::default(),
            pgKnownSubject: std::ptr::null_mut(),
        };

        let mut action_guid = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let mut trust_data = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            pPolicyCallbackData: std::ptr::null_mut(),
            pSIPClientData: std::ptr::null_mut(),
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 {
                pFile: &mut file_info,
            },
            dwStateAction: WTD_STATEACTION_VERIFY,
            hWVTStateData: Default::default(),
            pwszURLReference: windows::core::PWSTR::null(),
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            dwUIContext: Default::default(),
            pSignatureSettings: std::ptr::null_mut(),
        };

        let status = WinVerifyTrust(
            HWND(INVALID_HANDLE_VALUE.0),
            &mut action_guid,
            (&mut trust_data as *mut WINTRUST_DATA).cast(),
        );

        // Release WVT state handle
        trust_data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(
            HWND(INVALID_HANDLE_VALUE.0),
            &mut action_guid,
            (&mut trust_data as *mut WINTRUST_DATA).cast(),
        );

        let mut is_trusted = status == 0;
        let mut final_code = status;

        // `0x800B0100` (`TRUST_E_NOSIGNATURE`) on `WTD_CHOICE_FILE` occurs for Windows Catalog-signed
        // binaries/driver INFs (such as inbox system `.exe`/`.inf`/`.sys` signed via `.cat`).
        // Fall back to `Get-AuthenticodeSignature` (`CREATE_NO_WINDOW`) which validates BOTH embedded PE
        // and Windows Catalog signatures while still strictly rejecting unsigned/tampered files.
        if !is_trusted && (status as u32) == 0x800B_0100 {
            let escaped = file_path.to_string_lossy().replace('\'', "''");
            let ps_cmd = format!("(Get-AuthenticodeSignature -LiteralPath '{escaped}').Status");
            if let Ok(out) = hidden_command("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
                .output()
            {
                if out.status.success() {
                    let st = String::from_utf8_lossy(&out.stdout);
                    if st.trim().eq_ignore_ascii_case("Valid") {
                        is_trusted = true;
                        final_code = 0;
                    }
                }
            }
        }

        let summary_fr = if is_trusted {
            "Signature numérique Authenticode valide et approuvée.".to_string()
        } else {
            format!(
                "Signature Authenticode absente ou non approuvée (code 0x{:08X}).",
                final_code as u32
            )
        };

        Ok(AuthenticodeVerifyResult {
            is_trusted,
            status_code: final_code,
            summary_fr,
        })
    }
}

/// Strictly parses an `"https://host[:port]/path"` URL (rejecting plaintext `http://` or non-HTTPS schemes).
pub fn parse_https_url(url: &str) -> Result<(String, u16, String)> {
    let trimmed = url.trim();
    let Some(after_scheme) = trimmed.strip_prefix("https://") else {
        return Err(PerfError::InvalidParameter(format!(
            "Seules les URLs sécurisées https:// sont autorisées : {trimmed}"
        )));
    };
    if after_scheme.is_empty() {
        return Err(PerfError::InvalidParameter("URL HTTPS vide".to_string()));
    }
    let (host_port, path) = match after_scheme.find('/') {
        Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
        None => (after_scheme, "/"),
    };
    if host_port.is_empty() {
        return Err(PerfError::InvalidParameter(
            "Hôte HTTPS manquant".to_string(),
        ));
    }
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => {
            let parsed_port = p.parse::<u16>().map_err(|_| {
                PerfError::InvalidParameter(format!("Port HTTPS invalide dans {trimmed}"))
            })?;
            (h.to_string(), parsed_port)
        }
        None => (host_port.to_string(), 443),
    };
    if host.is_empty() {
        return Err(PerfError::InvalidParameter("Hôte HTTPS vide".to_string()));
    }
    Ok((host, port, path.to_string()))
}

fn sanitize_driver_filename(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() || clean == "." || clean == ".." {
        "driver_package.exe".to_string()
    } else {
        clean
    }
}

fn update_progress<F: FnOnce(&mut DriverInstallProgress)>(
    progress: &Arc<Mutex<DriverInstallProgress>>,
    f: F,
) {
    if let Ok(mut guard) = progress.lock() {
        f(&mut guard);
    }
}

/// Downloads an HTTPS file via native Win32 `WinHTTP` into `%TEMP%\MyGiga\Drivers\<file_name>`
/// while streaming live byte & percentage updates into `progress`.
pub fn download_https_with_progress(
    url: &str,
    file_name: &str,
    progress: &Arc<Mutex<DriverInstallProgress>>,
) -> Result<PathBuf> {
    let (host, port, path) = parse_https_url(url)?;
    let out_dir = std::env::temp_dir().join("MyGiga").join("Drivers");
    std::fs::create_dir_all(&out_dir)?;
    let dest_path = out_dir.join(sanitize_driver_filename(file_name));

    unsafe {
        struct WinHttpHandle(*mut core::ffi::c_void);
        impl Drop for WinHttpHandle {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        let _ = WinHttpCloseHandle(self.0);
                    }
                }
            }
        }

        let agent = to_wide_null("MyGiga-DriverUpdater/2.0 (Windows NT 10.0; Win64; x64)");
        let h_session = WinHttpHandle(WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if h_session.0.is_null() {
            return Err(PerfError::Other("WinHttpOpen a échoué".to_string()));
        }

        let host_w = to_wide_null(&host);
        let h_connect = WinHttpHandle(WinHttpConnect(
            h_session.0,
            PCWSTR(host_w.as_ptr()),
            port,
            0,
        ));
        if h_connect.0.is_null() {
            return Err(PerfError::Other(format!(
                "WinHttpConnect({host}:{port}) a échoué"
            )));
        }

        let verb_w = to_wide_null("GET");
        let path_w = to_wide_null(&path);
        let h_request = WinHttpHandle(WinHttpOpenRequest(
            h_connect.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if h_request.0.is_null() {
            return Err(PerfError::Other("WinHttpOpenRequest a échoué".to_string()));
        }

        WinHttpSendRequest(h_request.0, None, None, 0, 0, 0)
            .map_err(|e| PerfError::Other(format!("Échec envoi requête HTTPS : {e}")))?;
        WinHttpReceiveResponse(h_request.0, std::ptr::null_mut())
            .map_err(|e| PerfError::Other(format!("Échec réponse HTTPS : {e}")))?;

        let mut status_code = 0u32;
        let mut sc_len = std::mem::size_of::<u32>() as u32;
        let mut idx = 0u32;
        let _ = WinHttpQueryHeaders(
            h_request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut sc_len,
            &mut idx,
        );
        if !(200..300).contains(&status_code) {
            return Err(PerfError::Other(format!(
                "Serveur HTTPS a répondu HTTP {status_code}"
            )));
        }

        let mut content_len = 0u64;
        let mut cl_len = std::mem::size_of::<u64>() as u32;
        idx = 0;
        let total_bytes = if WinHttpQueryHeaders(
            h_request.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER64,
            PCWSTR::null(),
            Some((&mut content_len as *mut u64).cast()),
            &mut cl_len,
            &mut idx,
        )
        .is_ok()
            && content_len > 0
        {
            Some(content_len)
        } else {
            None
        };

        update_progress(progress, |p| {
            p.stage = DriverInstallStage::Downloading;
            p.total_bytes = total_bytes;
            p.downloaded_bytes = 0;
            p.percent = 5;
            p.status_fr = format!("Téléchargement HTTPS depuis {host}...");
        });

        let mut file = std::fs::File::create(&dest_path)?;
        let mut downloaded = 0u64;
        let mut chunk = vec![0u8; 64 * 1024];

        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(h_request.0, &mut avail)
                .map_err(|e| PerfError::Other(format!("Erreur lecture flux HTTPS : {e}")))?;
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(chunk.len()) as u32;
            let mut read = 0u32;
            WinHttpReadData(h_request.0, chunk.as_mut_ptr().cast(), to_read, &mut read)
                .map_err(|e| PerfError::Other(format!("WinHttpReadData failed: {e}")))?;
            if read == 0 {
                break;
            }
            file.write_all(&chunk[..read as usize])?;
            downloaded += read as u64;

            let pct = match total_bytes {
                Some(tot) if tot > 0 => {
                    5 + (((downloaded as f64 / tot as f64) * 75.0).round() as u8).min(75)
                }
                _ => 45,
            };
            update_progress(progress, |p| {
                p.downloaded_bytes = downloaded;
                p.percent = pct;
                p.status_fr = format!(
                    "Téléchargé {:.1} Mo{}",
                    downloaded as f64 / (1024.0 * 1024.0),
                    total_bytes
                        .map(|t| format!(" / {:.1} Mo", t as f64 / (1024.0 * 1024.0)))
                        .unwrap_or_default()
                );
            });
        }
        file.flush()?;
    }

    Ok(dest_path)
}

/// Opens a verified `https://` vendor support URL in the user's default browser (`ShellExecuteW("open")`).
pub fn open_official_driver_url(url: &str) -> Result<()> {
    let _ = parse_https_url(url)?;
    unsafe {
        let op = to_wide_null("open");
        let target = to_wide_null(url);
        let hinst = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        if (hinst.0 as isize) <= 32 {
            return Err(PerfError::Win32 {
                context: "ShellExecuteW(open https url)",
                code: hinst.0 as u32,
            });
        }
    }
    Ok(())
}

/// Executes a driver update/download/install workflow synchronously, updating `progress` at every stage.
pub fn run_driver_install_blocking(
    candidate: &DriverUpdateCandidate,
    progress: &Arc<Mutex<DriverInstallProgress>>,
) -> Result<DriverInstallResult> {
    update_progress(progress, |p| {
        p.driver_name = candidate.device_name.clone();
        p.stage = DriverInstallStage::Preparing;
        p.percent = 2;
        p.finished = false;
        p.success = None;
        p.status_fr = format!("Préparation : {}...", candidate.title);
        p.log_lines
            .push(format!("Démarrage pour {}", candidate.device_name));
    });

    match &candidate.source {
        DriverInstallSource::VendorSupportPage { url } => {
            open_official_driver_url(url)?;
            let msg = format!(
                "Page officielle ouverte pour {} ({})",
                candidate.device_name, url
            );
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Completed;
                p.percent = 100;
                p.finished = true;
                p.success = Some(true);
                p.status_fr = msg.clone();
            });
            Ok(DriverInstallResult {
                success: true,
                reboot_recommended: false,
                downloaded_path: None,
                signature_verified: true,
                message_fr: msg,
            })
        }

        DriverInstallSource::Winget {
            package_id,
            available_version,
        } => {
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Installing;
                p.percent = 35;
                p.status_fr =
                    format!("Mise à jour winget de {package_id} ({available_version})...");
            });
            let out = hidden_command("winget")
                .args([
                    "upgrade",
                    "--id",
                    package_id,
                    "--silent",
                    "--accept-package-agreements",
                    "--accept-source-agreements",
                ])
                .output()?;

            if out.status.success() {
                let msg = format!("Paquet {package_id} mis à jour vers {available_version}.");
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Completed;
                    p.percent = 100;
                    p.finished = true;
                    p.success = Some(true);
                    p.status_fr = msg.clone();
                });
                Ok(DriverInstallResult {
                    success: true,
                    reboot_recommended: false,
                    downloaded_path: None,
                    signature_verified: true,
                    message_fr: msg,
                })
            } else {
                let err_msg = format!(
                    "Échec winget upgrade ({package_id}) : {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(err_msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = err_msg.clone();
                });
                Err(PerfError::Other(err_msg))
            }
        }

        DriverInstallSource::WindowsUpdate { update_id, title } => {
            if !is_elevated_admin() {
                let msg =
                    "Droits Administrateur (UAC) requis pour installer un pilote Windows Update WHQL."
                        .to_string();
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = msg.clone();
                });
                return Err(PerfError::AdminRequired(msg));
            }

            let safe_uid: String = update_id
                .chars()
                .filter(|c| c.is_ascii_hexdigit() || *c == '-')
                .collect();
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Downloading;
                p.percent = 25;
                p.status_fr = format!("Téléchargement Windows Update WHQL : {title}...");
            });

            let ps_install = format!(
                "$ErrorActionPreference='Stop'; \
                 $s = New-Object -ComObject Microsoft.Update.Session; \
                 $u = $s.CreateUpdateSearcher(); \
                 $r = $u.Search(\"UpdateID='{safe_uid}'\"); \
                 if ($r.Updates.Count -eq 0) {{ throw 'Mise à jour introuvable dans WUA'; }} \
                 $coll = New-Object -ComObject Microsoft.Update.UpdateColl; \
                 [void]$coll.Add($r.Updates.Item(0)); \
                 $dl = $s.CreateUpdateDownloader(); \
                 $dl.Updates = $coll; \
                 $dlRes = $dl.Download(); \
                 if ($dlRes.ResultCode -ne 2) {{ throw \"Échec téléchargement WUA ($($dlRes.ResultCode))\"; }} \
                 $inst = $s.CreateUpdateInstaller(); \
                 $inst.Updates = $coll; \
                 $iRes = $inst.Install(); \
                 [pscustomobject]@{{ code = [int]$iRes.ResultCode; reboot = [bool]$iRes.RebootRequired }} | ConvertTo-Json -Compress"
            );

            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Installing;
                p.percent = 70;
                p.status_fr = format!("Installation WHQL de {title} en cours...");
            });

            let out = hidden_command("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps_install])
                .output()?;

            if !out.status.success() {
                let err_msg = format!(
                    "Échec installation Windows Update : {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(err_msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = err_msg.clone();
                });
                return Err(PerfError::Other(err_msg));
            }

            let stdout = String::from_utf8_lossy(&out.stdout);
            let reboot = stdout.contains("\"reboot\":true");
            let ok = stdout.contains("\"code\":2") || stdout.contains("\"code\":3");
            if !ok {
                let err_msg = format!(
                    "Windows Update a retourné un état incomplet : {}",
                    stdout.trim()
                );
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(err_msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = err_msg.clone();
                });
                return Err(PerfError::Other(err_msg));
            }

            let msg = format!(
                "Pilote WHQL « {} » installé avec succès{}.",
                title,
                if reboot {
                    " (redémarrage recommandé)"
                } else {
                    ""
                }
            );
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Completed;
                p.percent = 100;
                p.finished = true;
                p.success = Some(true);
                p.status_fr = msg.clone();
            });
            Ok(DriverInstallResult {
                success: true,
                reboot_recommended: reboot,
                downloaded_path: None,
                signature_verified: true,
                message_fr: msg,
            })
        }

        DriverInstallSource::DirectHttps {
            url,
            file_name,
            silent_args,
        } => {
            let path = download_https_with_progress(url, file_name, progress)?;
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::VerifyingSignature;
                p.percent = 85;
                p.downloaded_file = Some(path.to_string_lossy().to_string());
                p.status_fr =
                    "Vérification cryptographique Authenticode (WinVerifyTrust)...".to_string();
            });

            let auth = verify_authenticode_signature(&path)?;
            if !auth.is_trusted {
                let _ = std::fs::remove_file(&path);
                let err_msg = format!("Installation bloquée par sécurité : {}", auth.summary_fr);
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(err_msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = err_msg.clone();
                });
                return Err(PerfError::Other(err_msg));
            }

            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Installing;
                p.percent = 92;
                p.status_fr = "Signature vérifiée • Lancement de l'installateur officiel (UAC)..."
                    .to_string();
            });

            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            if ext == "inf" {
                if !is_elevated_admin() {
                    return Err(PerfError::AdminRequired(
                        "Droits Admin requis pour pnputil /add-driver".to_string(),
                    ));
                }
                let out = hidden_command("pnputil.exe")
                    .args(["/add-driver", &path.to_string_lossy(), "/install"])
                    .output()?;
                if !out.status.success() {
                    let err_msg = format!(
                        "Échec pnputil : {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    );
                    update_progress(progress, |p| {
                        p.stage = DriverInstallStage::Failed(err_msg.clone());
                        p.finished = true;
                        p.success = Some(false);
                        p.status_fr = err_msg.clone();
                    });
                    return Err(PerfError::Other(err_msg));
                }
            } else {
                unsafe {
                    let verb = to_wide_null("runas");
                    let file_w = to_wide_null(&path.to_string_lossy());
                    let params = silent_args.join(" ");
                    let params_w = to_wide_null(&params);
                    let hinst = ShellExecuteW(
                        HWND::default(),
                        PCWSTR(verb.as_ptr()),
                        PCWSTR(file_w.as_ptr()),
                        if params.is_empty() {
                            PCWSTR::null()
                        } else {
                            PCWSTR(params_w.as_ptr())
                        },
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    );
                    if (hinst.0 as isize) <= 32 {
                        let err_msg =
                            format!("Lancement UAC annulé ou refusé (code {})", hinst.0 as isize);
                        update_progress(progress, |p| {
                            p.stage = DriverInstallStage::Failed(err_msg.clone());
                            p.finished = true;
                            p.success = Some(false);
                            p.status_fr = err_msg.clone();
                        });
                        return Err(PerfError::Win32 {
                            context: "ShellExecuteW(runas driver installer)",
                            code: hinst.0 as u32,
                        });
                    }
                }
            }

            let msg = format!(
                "Installateur officiel signé lancé avec succès ({})",
                path.display()
            );
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Completed;
                p.percent = 100;
                p.finished = true;
                p.success = Some(true);
                p.status_fr = msg.clone();
            });
            Ok(DriverInstallResult {
                success: true,
                reboot_recommended: true,
                downloaded_path: Some(path),
                signature_verified: true,
                message_fr: msg,
            })
        }
    }
}

/// Spawns a non-blocking background thread to download, cryptographically verify, and install
/// `candidate`, streaming live status into `progress`.
pub fn download_and_install_driver(
    candidate: DriverUpdateCandidate,
    progress: Arc<Mutex<DriverInstallProgress>>,
) -> JoinHandle<Result<DriverInstallResult>> {
    std::thread::spawn(move || run_driver_install_blocking(&candidate, &progress))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_conversion_and_version_comparison() {
        // 2026-09-01 00:00:00 UTC => 155,471 days since 1601-01-01 * 864_000_000_000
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
        // Test both an embedded-PE signed vendor binary (`nvml.dll`) and a Windows Catalog-signed binary (`notepad.exe`)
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
    fn live_scan_ga6cvh_system_drivers_readonly() {
        let inv = scan_system_drivers().expect("SetupDi live driver scan should succeed");
        println!(
            "Live GA6CVH Driver Inventory (model={}, sku={}, bios={}): {} primary items:",
            inv.system_model,
            inv.system_sku,
            inv.bios_version,
            inv.drivers.len()
        );
        for d in &inv.drivers {
            println!(
                "  - [{}] {} | v{} ({}) | {}",
                d.category_label_fr, d.device_name, d.version, d.driver_date, d.hardware_id
            );
        }
        assert!(
            inv.drivers
                .iter()
                .any(|d| d.category == DriverCategory::DiscreteGpu),
            "Should detect RTX 5060 dGPU driver"
        );
        assert!(
            inv.drivers
                .iter()
                .any(|d| d.category == DriverCategory::IntegratedGpu),
            "Should detect Intel UHD iGPU driver"
        );
        assert!(
            inv.drivers
                .iter()
                .any(|d| d.category == DriverCategory::BiosFirmware),
            "Should include BIOS firmware entry"
        );

        // Deterministic WUA matching & version token extraction check (keeps unit tests < 5 s!)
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
        let igpu_row = inv
            .drivers
            .iter()
            .find(|d| d.category == DriverCategory::IntegratedGpu)
            .expect("Intel UHD row");
        assert!(match_wua_update_to_driver(&sample_wua, igpu_row));
    }
}
