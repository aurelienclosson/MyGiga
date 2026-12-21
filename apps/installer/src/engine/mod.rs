//! Transactional installation and uninstallation engine for **MyGiga**.
//!
//! Owns `MGPKV1` bundle / `MyGiga.exe` + `Uninstall.exe` extraction, Windows 11 `Uninstall\MyGiga`
//! registry metadata formatting, manifest-scoped surgical uninstallation (`installed_files`), and
//! deferred `Uninstall.exe` self-deletion when orchestrated by the out-of-process Flutter UI.

#[cfg(test)]
mod tests;
mod uninstall;

pub use uninstall::execute_uninstall;
#[cfg(test)]
use uninstall::execute_uninstall_internal;

use crate::bundle::{is_mgpk_v1, pack_directory, unpack_mgpk_to_dir};
use crate::payload::{
    validate_production_payload, APP_NAME, APP_PUBLISHER, APP_VERSION, PLACEHOLDER_MARKER,
};
use crate::platform::{
    cleanup_legacy_gigahelper_autostart, create_shortcut_lnk, detect_registered_install_location,
    hidden_command, is_elevated_admin, known_folder_desktop, known_folder_start_menu_programs,
    normalize_path_for_compare, normalize_win32_path_string, register_autostart,
    register_igpu_preference, stop_running_exe_at_path, stop_running_instances_by_names,
    write_uninstall_registry_entry, UninstallRegistryMetadata,
};
use crate::sha256::sha256_hex;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const INSTALLED_EXE_NAME: &str = "MyGiga.exe";
pub const UNINSTALLER_EXE_NAME: &str = "Uninstall.exe";
pub const MANIFEST_FILE_NAME: &str = "install-manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallOptions {
    pub install_dir: PathBuf,
    pub start_menu_shortcut: bool,
    pub desktop_shortcut: bool,
    pub autostart_windows: bool,
    pub force_igpu: bool,
    pub register_uninstall: bool,
    pub unpin_gimate: bool,
    pub launch_after_install: bool,
    #[serde(default)]
    pub payload_path: Option<PathBuf>,
}

impl InstallOptions {
    pub fn default_for_privilege(is_admin: bool) -> Self {
        Self {
            install_dir: default_install_dir(is_admin),
            start_menu_shortcut: true,
            desktop_shortcut: true,
            autostart_windows: true,
            force_igpu: true,
            register_uninstall: true,
            unpin_gimate: false,
            launch_after_install: true,
            payload_path: None,
        }
    }
}

/// Builds `InstallOptions` for the minimalist 3-toggle GUI wizard while keeping no-UAC Windows
/// autostart (`\MyGiga` Scheduled Task) and Intel UHD iGPU rendering affinity enabled by default.
pub fn build_gui_install_options(
    install_dir: PathBuf,
    start_menu_shortcut: bool,
    desktop_shortcut: bool,
    launch_after_install: bool,
) -> InstallOptions {
    InstallOptions {
        install_dir,
        start_menu_shortcut,
        desktop_shortcut,
        autostart_windows: true,
        force_igpu: true,
        register_uninstall: true,
        unpin_gimate: false,
        launch_after_install,
        payload_path: None,
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallManifest {
    pub app_name: String,
    pub version: String,
    pub install_dir: String,
    pub payload_sha256: String,
    #[serde(default)]
    pub installed_files: Vec<String>,
    pub created_start_menu_shortcut: Option<String>,
    pub created_desktop_shortcut: Option<String>,
    pub registered_autostart: bool,
    pub autostart_method: Option<String>,
    pub registered_igpu: bool,
    pub registered_uninstall_key: bool,
    pub uninstall_hive: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReport {
    pub success: bool,
    pub version: String,
    pub is_admin: bool,
    pub install_dir: String,
    pub installed_exe: String,
    pub uninstaller_exe: String,
    pub payload_size_bytes: usize,
    pub payload_sha256: String,
    pub installed_files: Vec<String>,
    pub start_menu_shortcut: Option<String>,
    pub desktop_shortcut: Option<String>,
    pub autostart_method: Option<String>,
    pub igpu_registered: bool,
    pub uninstall_registry_hive: Option<String>,
    pub gimate_unpinned: bool,
    pub launched: bool,
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallOptions {
    pub install_dir: PathBuf,
    pub purge_config: bool,
    pub no_shortcuts: bool,
    pub no_autostart: bool,
    pub no_register: bool,
    pub custom_config_dir: Option<PathBuf>,
    #[serde(default)]
    pub defer_uninstaller_self_delete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallReport {
    pub success: bool,
    pub install_dir: String,
    pub stopped_processes: usize,
    pub removed_files: Vec<String>,
    pub removed_shortcuts: Vec<String>,
    pub removed_autostart: bool,
    pub removed_igpu_pref: bool,
    pub removed_uninstall_registry: bool,
    pub purged_config_dir: Option<String>,
    pub scheduled_self_delete: bool,
    pub steps: Vec<String>,
}

/// Default target directory (`C:\Program Files\MyGiga` when Admin, `%LOCALAPPDATA%\Programs\MyGiga` otherwise).
pub fn default_install_dir(is_admin: bool) -> PathBuf {
    if is_admin {
        let pf = std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
        pf.join(APP_NAME)
    } else {
        let local = dirs::data_local_dir().unwrap_or_else(|| {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\MyGiga"))
        });
        local.join("Programs").join(APP_NAME)
    }
}

/// Resolves the installed directory to remove during uninstallation.
pub fn resolve_uninstall_target_dir(override_dir: Option<PathBuf>, is_admin: bool) -> PathBuf {
    if let Some(d) = override_dir {
        return d;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let stem_is_uninst = exe
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("uninstall"))
                .unwrap_or(false);
            if stem_is_uninst || parent.join(INSTALLED_EXE_NAME).is_file() {
                return parent.to_path_buf();
            }
        }
    }
    if let Some(reg_dir) = detect_registered_install_location() {
        return reg_dir;
    }
    let pf_candidate = default_install_dir(true);
    if pf_candidate.exists() {
        return pf_candidate;
    }
    let user_candidate = default_install_dir(false);
    if user_candidate.exists() {
        return user_candidate;
    }
    default_install_dir(is_admin)
}

/// Confined user configuration directory `%APPDATA%\MyGiga`.
pub fn default_appdata_config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join(APP_NAME))
}

/// Formats Windows 11 `Uninstall\MyGiga` registry values (`EstimatedSize` in KiB, `NoModify=1`, `NoRepair=1`).
pub fn format_uninstall_registry_metadata(
    install_dir: &Path,
    total_installed_bytes: u64,
) -> UninstallRegistryMetadata {
    let clean_dir = normalize_win32_path_string(install_dir);
    let exe_path = format!(r"{clean_dir}\{INSTALLED_EXE_NAME}");
    let uninst_path = format!(r"{clean_dir}\{UNINSTALLER_EXE_NAME}");
    let estimated_size_kb = total_installed_bytes.div_ceil(1024).max(1) as u32;

    UninstallRegistryMetadata {
        display_name: APP_NAME.to_string(),
        display_version: APP_VERSION.to_string(),
        publisher: APP_PUBLISHER.to_string(),
        display_icon: format!("{exe_path},0"),
        install_location: clean_dir,
        uninstall_string: format!("\"{uninst_path}\" --uninstall"),
        quiet_uninstall_string: format!("\"{uninst_path}\" --uninstall --silent"),
        estimated_size_kb,
        no_modify: 1,
        no_repair: 1,
    }
}

/// Installs MyGiga from an in-memory payload slice (`MGPKV1` archive or raw `MZ` PE executable).
pub fn execute_install_from_bytes<F>(
    opts: &InstallOptions,
    payload_real_flag: bool,
    payload_bytes: &[u8],
    installer_source_exe: &Path,
    on_progress: F,
) -> Result<InstallReport>
where
    F: FnMut(f32, &str),
{
    execute_install_internal(
        opts,
        payload_real_flag,
        payload_bytes,
        installer_source_exe,
        is_elevated_admin(),
        on_progress,
    )
}

/// Installs MyGiga from a staged `MGPKV1` bundle file, raw PE file, or unpacked directory path.
pub fn execute_install_from_path<F>(
    opts: &InstallOptions,
    payload_path: &Path,
    installer_source_exe: &Path,
    on_progress: F,
) -> Result<InstallReport>
where
    F: FnMut(f32, &str),
{
    let payload_bytes = if payload_path.is_dir() {
        pack_directory(payload_path)?
    } else if payload_path.is_file() {
        fs::read(payload_path)
            .with_context(|| format!("Failed to read payload at {}", payload_path.display()))?
    } else {
        bail!("Payload path does not exist: {}", payload_path.display());
    };
    let payload_real_flag = payload_bytes != PLACEHOLDER_MARKER;
    execute_install_internal(
        opts,
        payload_real_flag,
        &payload_bytes,
        installer_source_exe,
        is_elevated_admin(),
        on_progress,
    )
}

pub(super) fn execute_install_internal<F>(
    opts: &InstallOptions,
    payload_real_flag: bool,
    payload_bytes: &[u8],
    installer_source_exe: &Path,
    is_admin: bool,
    mut on_progress: F,
) -> Result<InstallReport>
where
    F: FnMut(f32, &str),
{
    let mut steps = Vec::new();
    let mut record_step = |pct: f32, msg: String| {
        on_progress(pct, &msg);
        steps.push(msg);
    };

    record_step(
        0.05,
        "Verifying MyGiga release payload integrity...".to_string(),
    );
    validate_production_payload(payload_real_flag, payload_bytes)?;
    let payload_sha = sha256_hex(payload_bytes);

    let install_dir = &opts.install_dir;
    record_step(
        0.15,
        format!(
            "Preparing installation directory {}...",
            install_dir.display()
        ),
    );
    fs::create_dir_all(install_dir).with_context(|| {
        format!(
            "Unable to create installation directory {} (Administrator rights required?)",
            install_dir.display()
        )
    })?;

    let target_exe = install_dir.join(INSTALLED_EXE_NAME);
    let target_uninstaller = install_dir.join(UNINSTALLER_EXE_NAME);

    let mut stopped = stop_running_exe_at_path(&target_exe);
    stopped += stop_running_exe_at_path(&install_dir.join("giga-helper-a16.exe"));
    if opts.register_uninstall || opts.autostart_windows {
        stopped += stop_running_instances_by_names(&["mygiga.exe", "giga-helper-a16.exe"]);
        cleanup_legacy_gigahelper_autostart(is_admin);
    }
    if stopped > 0 {
        record_step(
            0.25,
            format!("Stopped running MyGiga / legacy instances ({stopped} process(es))."),
        );
    }

    record_step(
        0.38,
        format!(
            "Extracting MyGiga runtime ({:.2} MB)...",
            (payload_bytes.len() as f64) / (1024.0 * 1024.0)
        ),
    );
    let (installed_files, total_extracted_bytes) = if is_mgpk_v1(payload_bytes) {
        let extracted = unpack_mgpk_to_dir(payload_bytes, install_dir)?;
        let mut total = 0u64;
        let mut paths = Vec::with_capacity(extracted.len());
        for p in extracted {
            total = total.saturating_add(fs::metadata(&p).map(|m| m.len()).unwrap_or(0));
            paths.push(normalize_win32_path_string(&p));
        }
        (paths, total)
    } else {
        fs::write(&target_exe, payload_bytes)
            .with_context(|| format!("Unable to write {}", target_exe.display()))?;
        (
            vec![normalize_win32_path_string(&target_exe)],
            payload_bytes.len() as u64,
        )
    };

    record_step(0.52, "Installing Uninstall.exe...".to_string());
    if installer_source_exe.is_file()
        && normalize_path_for_compare(installer_source_exe)
            != normalize_path_for_compare(&target_uninstaller)
    {
        fs::copy(installer_source_exe, &target_uninstaller)
            .with_context(|| format!("Unable to copy {}", target_uninstaller.display()))?;
    }

    let mut manifest = InstallManifest {
        app_name: APP_NAME.to_string(),
        version: APP_VERSION.to_string(),
        install_dir: normalize_win32_path_string(install_dir),
        payload_sha256: payload_sha.clone(),
        installed_files: installed_files.clone(),
        ..Default::default()
    };

    if opts.start_menu_shortcut {
        if let Some(programs_dir) = known_folder_start_menu_programs(is_admin) {
            let lnk = programs_dir.join("MyGiga.lnk");
            record_step(0.62, "Creating Start Menu shortcut...".to_string());
            create_shortcut_lnk(
                &lnk,
                &target_exe,
                install_dir,
                "MyGiga — Hardware, fan curves & overclocking suite for Gigabyte Gaming A16",
            )?;
            manifest.created_start_menu_shortcut = Some(normalize_win32_path_string(&lnk));
        }
    }

    if opts.desktop_shortcut {
        if let Some(desktop_dir) = known_folder_desktop() {
            let lnk = desktop_dir.join("MyGiga.lnk");
            record_step(0.70, "Creating Desktop shortcut...".to_string());
            create_shortcut_lnk(
                &lnk,
                &target_exe,
                install_dir,
                "MyGiga — Hardware, fan curves & overclocking suite for Gigabyte Gaming A16",
            )?;
            manifest.created_desktop_shortcut = Some(normalize_win32_path_string(&lnk));
        }
    }

    if opts.autostart_windows {
        record_step(
            0.78,
            "Configuring UAC-free Windows autostart...".to_string(),
        );
        let method = register_autostart(&target_exe, is_admin)?;
        manifest.registered_autostart = true;
        manifest.autostart_method = Some(method.to_string());
    }

    if opts.force_igpu {
        record_step(
            0.85,
            "Registering Intel UHD iGPU rendering affinity (GpuPreference=1;)...".to_string(),
        );
        register_igpu_preference(&target_exe)?;
        manifest.registered_igpu = true;
    }

    if opts.register_uninstall {
        record_step(
            0.91,
            "Registering in Windows 11 Installed Apps...".to_string(),
        );
        let uninst_size = fs::metadata(&target_uninstaller)
            .map(|m| m.len())
            .unwrap_or(0);
        let total_bytes = total_extracted_bytes.saturating_add(uninst_size);
        let meta = format_uninstall_registry_metadata(install_dir, total_bytes);
        let hive = write_uninstall_registry_entry(&meta, is_admin)?;
        manifest.registered_uninstall_key = true;
        manifest.uninstall_hive = Some(hive.to_string());
    }

    let manifest_path = install_dir.join(MANIFEST_FILE_NAME);
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(&manifest_path, manifest_json.as_bytes())
        .with_context(|| format!("Unable to write {}", manifest_path.display()))?;

    let mut gimate_unpinned = false;
    if opts.unpin_gimate {
        record_step(0.95, "Unpinning GiMATE from taskbar...".to_string());
        if let Ok(out) = hidden_command(&target_exe.to_string_lossy())
            .arg("--unpin-gimate")
            .current_dir(install_dir)
            .output()
        {
            gimate_unpinned = out.status.success();
        }
    }

    let mut launched = false;
    if opts.launch_after_install {
        record_step(0.98, "Launching MyGiga...".to_string());
        if hidden_command(&target_exe.to_string_lossy())
            .current_dir(install_dir)
            .spawn()
            .is_ok()
        {
            launched = true;
        }
    }

    record_step(
        1.0,
        "MyGiga installation completed successfully.".to_string(),
    );

    Ok(InstallReport {
        success: true,
        version: APP_VERSION.to_string(),
        is_admin,
        install_dir: normalize_win32_path_string(install_dir),
        installed_exe: normalize_win32_path_string(&target_exe),
        uninstaller_exe: normalize_win32_path_string(&target_uninstaller),
        payload_size_bytes: payload_bytes.len(),
        payload_sha256: payload_sha,
        installed_files,
        start_menu_shortcut: manifest.created_start_menu_shortcut,
        desktop_shortcut: manifest.created_desktop_shortcut,
        autostart_method: manifest.autostart_method,
        igpu_registered: manifest.registered_igpu,
        uninstall_registry_hive: manifest.uninstall_hive,
        gimate_unpinned,
        launched,
        steps,
    })
}
