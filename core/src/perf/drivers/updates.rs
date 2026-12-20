//! Windows Update COM (`Microsoft.Update.Session`) WHQL driver audit and `winget` companion update
//! detection (`CREATE_NO_WINDOW`).

use super::{
    scan_system_drivers, DriverCategory, DriverCheckReport, DriverInstallSource, DriverInventory,
    DriverUpdateCandidate, DriverUpdateStatus, InstalledDriverInfo, GIGABYTE_A16_SUPPORT_URL,
};
use crate::perf::{hidden_command, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub(super) struct WuaDriverJson {
    #[serde(default)]
    pub update_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub driver_hardware_id: String,
    #[serde(default)]
    pub driver_model: String,
    #[serde(default)]
    pub driver_manufacturer: String,
    #[serde(default)]
    pub driver_class: String,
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

pub(super) fn match_wua_update_to_driver(wua: &WuaDriverJson, drv: &InstalledDriverInfo) -> bool {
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

pub(super) fn extract_version_token(title: &str) -> Option<String> {
    for tok in title.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '-') {
        let trimmed = tok.trim_matches(|c: char| c == ',' || c == ';');
        let dot_count = trimmed.chars().filter(|&c| c == '.').count();
        if dot_count >= 2 && trimmed.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Some(trimmed.to_string());
        }
    }
    None
}

/// Checks for pending WHQL driver updates via Windows Update COM (`Microsoft.Update.Session`)
/// and `winget` catalog metadata (`online = true` for interactive **`Vérifier les mises à jour`**).
pub fn check_driver_updates(existing: Option<&DriverInventory>) -> Result<DriverCheckReport> {
    check_driver_updates_with_mode(existing, true)
}

/// Fast `< 2 s` cached Windows Update WHQL driver check (`searcher.Online = false`).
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
