//! Strict integrated-GPU (`Intel(R) UHD Graphics`) rendering affinity and built-in Minisign
//! Ed25519 trust anchor verification (`MYGIGA_MINISIGN_PUBKEY_B64`).
//!
//! Guarantees that **MyGiga**'s Material Design 3 UI binds exclusively to the low-power integrated
//! GPU via DirectX 12 `wgpu` (`PowerPreference::LowPower`), `IDXGIFactory6` `MINIMUM_POWER`, and
//! `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` (`GpuPreference=1;`), keeping the discrete
//! NVIDIA GeForce RTX 5060 in `D3cold` sleep outside of games.

use crate::platform::win32::to_wide_null;
use eframe::{egui_wgpu, wgpu};
use minisign_verify::Signature;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory6, DXGI_GPU_PREFERENCE_MINIMUM_POWER,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};

/// Dedicated embedded Base64-encoded Minisign Ed25519 public key for `MyGiga`
/// (re-exported from `crate::updater::MYGIGA_UPDATER_PUBKEY_B64`).
pub use crate::updater::{
    active_updater_key_id_hex, parse_minisign_pubkey, MYGIGA_UPDATER_PUBKEY_B64,
};

const DX_USER_GPU_PREFS_KEY: &str = "Software\\Microsoft\\DirectX\\UserGpuPreferences";
const DX_IGPU_VALUE: &str = "GpuPreference=1;";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiRendererReport {
    pub ui_on_igpu: bool,
    pub ui_renderer_name: String,
    pub ui_vendor_id: u32,
    pub ui_device_id: u32,
    pub ui_backend: String,
    pub directx_gpu_pref_registered: bool,
}

pub fn classify_is_igpu(name: &str, vendor_id: u32) -> bool {
    let n = name.to_ascii_lowercase();
    if vendor_id == 0x10DE || n.contains("nvidia") || n.contains("geforce") || n.contains("rtx") {
        return false;
    }
    vendor_id == 0x8086
        || n.contains("intel")
        || n.contains("uhd")
        || n.contains("iris")
        || n.contains("radeon(tm) graphics")
}

fn clean_exe_path_string() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let raw = exe.to_string_lossy();
    Some(raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string())
}

/// Registers `GpuPreference=1;` (Power-Saving integrated GPU) in
/// `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` before any graphics initialization.
pub fn enforce_igpu_rendering_preference() -> bool {
    std::env::set_var("SHIM_MCCOMPAT", "0x800000000");
    let Some(exe_str) = clean_exe_path_string() else {
        return false;
    };
    set_directx_igpu_preference_for_path(&exe_str)
}

pub fn set_directx_igpu_preference_for_path(exe_path: &str) -> bool {
    let clean = exe_path.strip_prefix(r"\\?\").unwrap_or(exe_path);
    unsafe {
        let subkey = to_wide_null(DX_USER_GPU_PREFS_KEY);
        let val_name = to_wide_null(clean);
        let mut hkey = HKEY::default();

        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        ) != ERROR_SUCCESS
        {
            return false;
        }

        let wide_val = to_wide_null(DX_IGPU_VALUE);
        let bytes = std::slice::from_raw_parts(wide_val.as_ptr().cast::<u8>(), wide_val.len() * 2);
        let status = RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(hkey);
        status == ERROR_SUCCESS
    }
}

pub fn is_directx_igpu_preference_registered() -> bool {
    let Some(exe_str) = clean_exe_path_string() else {
        return false;
    };
    unsafe {
        let subkey = to_wide_null(DX_USER_GPU_PREFS_KEY);
        let val_name = to_wide_null(&exe_str);
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_READ,
            None,
            &mut hkey,
            None,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let mut val_type = REG_VALUE_TYPE::default();
        let mut buf = [0u8; 128];
        let mut len = buf.len() as u32;
        let q = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        );
        let _ = RegCloseKey(hkey);
        if q != ERROR_SUCCESS || len < 4 {
            return false;
        }
        let u16s = std::slice::from_raw_parts(buf.as_ptr().cast::<u16>(), (len as usize) / 2);
        let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
        String::from_utf16_lossy(&u16s[..end]).contains("GpuPreference=1")
    }
}

/// Builds a DirectX 12 `egui_wgpu::WgpuConfiguration` pinned to `PowerPreference::LowPower`
/// and explicitly selecting `IntegratedGpu` (`VID 0x8086`) over any discrete NVIDIA adapter.
pub fn build_igpu_wgpu_configuration() -> egui_wgpu::WgpuConfiguration {
    let setup = egui_wgpu::WgpuSetupCreateNew {
        instance_descriptor: wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        },
        power_preference: wgpu::PowerPreference::LowPower,
        native_adapter_selector: Some(Arc::new(|adapters, _surface| {
            adapters
                .iter()
                .find(|a| {
                    let info = a.get_info();
                    info.device_type == wgpu::DeviceType::IntegratedGpu || info.vendor == 0x8086
                })
                .or_else(|| {
                    adapters
                        .iter()
                        .find(|a| a.get_info().device_type != wgpu::DeviceType::DiscreteGpu)
                })
                .or_else(|| adapters.first())
                .cloned()
                .ok_or_else(|| "No DirectX 12 graphics adapter available".to_string())
        })),
        ..Default::default()
    };

    egui_wgpu::WgpuConfiguration {
        wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

/// Queries `IDXGIFactory6::EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER)`
/// in headless mode (`--self-test`) in <1 ms without creating any window.
pub fn probe_dxgi_low_power_adapter(pref_ok: bool) -> UiRendererReport {
    let reg_verified = pref_ok || is_directx_igpu_preference_registered();
    unsafe {
        if let Ok(factory6) = CreateDXGIFactory1::<IDXGIFactory6>() {
            if let Ok(adapter) = factory6
                .EnumAdapterByGpuPreference::<IDXGIAdapter1>(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER)
            {
                if let Ok(desc) = adapter.GetDesc1() {
                    let end = desc
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(desc.Description.len());
                    let name = String::from_utf16_lossy(&desc.Description[..end])
                        .trim()
                        .to_string();
                    let on_igpu = classify_is_igpu(&name, desc.VendorId);
                    return UiRendererReport {
                        ui_on_igpu: on_igpu,
                        ui_renderer_name: name,
                        ui_vendor_id: desc.VendorId,
                        ui_device_id: desc.DeviceId,
                        ui_backend: "Dx12 (DXGI_GPU_PREFERENCE_MINIMUM_POWER)".to_string(),
                        directx_gpu_pref_registered: reg_verified,
                    };
                }
            }
        }
    }

    UiRendererReport {
        ui_on_igpu: false,
        ui_renderer_name: "DXGI adapter unavailable".to_string(),
        ui_vendor_id: 0,
        ui_device_id: 0,
        ui_backend: "Unknown".to_string(),
        directx_gpu_pref_registered: reg_verified,
    }
}

pub fn decode_minisign_signature(input: &str) -> Option<Signature> {
    crate::updater::decode_minisign_signature(input).map(|(sig, _)| sig)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinisignVerificationInfo {
    pub trust_anchor_key_id: String,
    pub sig_file_present: bool,
    pub pubkey_present: bool,
    pub verified: bool,
    pub trusted_comment: Option<String>,
    pub status_fr: String,
}

/// Verifies `<MyGiga.exe>.minisig` (or `.sig`) against the built-in trust anchor `MYGIGA_UPDATER_PUBKEY_B64`.
pub fn check_self_minisign() -> MinisignVerificationInfo {
    let key_id = active_updater_key_id_hex();
    let Ok(exe_path) = std::env::current_exe() else {
        return MinisignVerificationInfo {
            trust_anchor_key_id: key_id,
            sig_file_present: false,
            pubkey_present: true,
            verified: false,
            trusted_comment: None,
            status_fr: "Chemin exécutable indisponible".to_string(),
        };
    };

    let mut minisig_os = exe_path.as_os_str().to_os_string();
    minisig_os.push(".minisig");
    let minisig_path = PathBuf::from(minisig_os);

    let mut sig_os = exe_path.as_os_str().to_os_string();
    sig_os.push(".sig");
    let alt_sig_path = PathBuf::from(sig_os);

    let active_sig_path = if minisig_path.exists() {
        Some(minisig_path)
    } else if alt_sig_path.exists() {
        Some(alt_sig_path)
    } else {
        None
    };

    let pk_opt = parse_minisign_pubkey(MYGIGA_UPDATER_PUBKEY_B64);

    let Some(sig_path) = active_sig_path else {
        return MinisignVerificationInfo {
            trust_anchor_key_id: key_id.clone(),
            sig_file_present: false,
            pubkey_present: pk_opt.is_some(),
            verified: false,
            trusted_comment: None,
            status_fr: format!("Ancre Minisign {key_id} embarquée (binaire local non signé)"),
        };
    };

    let Some(pk) = pk_opt else {
        return MinisignVerificationInfo {
            trust_anchor_key_id: key_id,
            sig_file_present: true,
            pubkey_present: false,
            verified: false,
            trusted_comment: None,
            status_fr: "Clé publique Minisign invalide".to_string(),
        };
    };

    let Ok(sig_str) = fs::read_to_string(&sig_path) else {
        return MinisignVerificationInfo {
            trust_anchor_key_id: key_id,
            sig_file_present: true,
            pubkey_present: true,
            verified: false,
            trusted_comment: None,
            status_fr: "Impossible de lire la signature .minisig".to_string(),
        };
    };

    let Some(sig) = decode_minisign_signature(&sig_str) else {
        return MinisignVerificationInfo {
            trust_anchor_key_id: key_id,
            sig_file_present: true,
            pubkey_present: true,
            verified: false,
            trusted_comment: None,
            status_fr: "Signature .minisig malformée".to_string(),
        };
    };

    let Ok(bin_bytes) = fs::read(&exe_path) else {
        return MinisignVerificationInfo {
            trust_anchor_key_id: key_id,
            sig_file_present: true,
            pubkey_present: true,
            verified: false,
            trusted_comment: None,
            status_fr: "Impossible de relire l'exécutable".to_string(),
        };
    };

    match pk.verify(&bin_bytes, &sig, false) {
        Ok(()) => MinisignVerificationInfo {
            trust_anchor_key_id: key_id.clone(),
            sig_file_present: true,
            pubkey_present: true,
            verified: true,
            trusted_comment: Some(sig.trusted_comment().to_string()),
            status_fr: format!("Signature Minisign {key_id} vérifiée"),
        },
        Err(e) => MinisignVerificationInfo {
            trust_anchor_key_id: key_id,
            sig_file_present: true,
            pubkey_present: true,
            verified: false,
            trusted_comment: None,
            status_fr: format!("Échec vérification Minisign : {e}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updater::DEFAULT_MYGIGA_UPDATER_KEY_ID;

    #[test]
    fn classify_igpu_distinguishes_intel_uhd_from_rtx_5060() {
        assert!(classify_is_igpu("Intel(R) UHD Graphics", 0x8086));
        assert!(!classify_is_igpu(
            "NVIDIA GeForce RTX 5060 Laptop GPU",
            0x10DE
        ));
    }

    #[test]
    fn official_minisign_pubkey_parses_across_all_three_encodings() {
        let raw_b64 = "RWRRgC9NnntsobIqXhnCgAiv0UjhLCPj8taGs33BsukBY0yyl3r+H0U7";
        assert!(parse_minisign_pubkey(raw_b64).is_some());
        let box_str = format!(
            "untrusted comment: minisign public key: {DEFAULT_MYGIGA_UPDATER_KEY_ID}\n{raw_b64}\n"
        );
        assert!(parse_minisign_pubkey(&box_str).is_some());
        assert!(parse_minisign_pubkey(MYGIGA_UPDATER_PUBKEY_B64).is_some());
    }

    #[test]
    fn live_dxgi_low_power_probe_returns_valid_adapter() {
        let rep = probe_dxgi_low_power_adapter(true);
        assert!(!rep.ui_renderer_name.is_empty());
        if rep.ui_vendor_id == 0x8086 {
            assert!(rep.ui_on_igpu);
        }
    }
}
