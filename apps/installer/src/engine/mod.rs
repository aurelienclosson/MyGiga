//! Transactional installation and uninstallation engine for **MyGiga**.
//!
//! Owns `MyGiga.exe` + `Uninstall.exe` extraction, Windows 11 `Uninstall\MyGiga` registry metadata
//! formatting, and manifest-scoped surgical uninstallation guaranteeing zero host mutation in isolated tests.

#[cfg(test)]
mod tests;

use crate::payload::{
    is_payload_real, validate_production_payload, APP_NAME, APP_PUBLISHER, APP_VERSION,
    EMBEDDED_PAYLOAD,
};
use crate::platform::{
    cleanup_legacy_gigahelper_autostart, create_shortcut_lnk, detect_registered_install_location,
    hidden_command, is_elevated_admin, known_folder_desktop, known_folder_start_menu_programs,
    normalize_path_for_compare, normalize_win32_path_string, read_shortcut_target,
    register_autostart, register_igpu_preference, remove_uninstall_registry_entry_matching,
    schedule_self_delete_on_exit, stop_running_exe_at_path, stop_running_instances_by_names,
    unregister_autostart, unregister_igpu_preference, write_uninstall_registry_entry,
    UninstallRegistryMetadata,
};
use crate::sha256::sha256_hex;
use anyhow::{Context, Result};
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
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallManifest {
    pub app_name: String,
    pub version: String,
    pub install_dir: String,
    pub payload_sha256: String,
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

pub fn execute_install<F>(opts: &InstallOptions, on_progress: F) -> Result<InstallReport>
where
    F: FnMut(f32, &str),
{
    let self_exe =
        std::env::current_exe().context("Impossible de déterminer l'exécutable courant")?;
    execute_install_internal(
        opts,
        is_payload_real(),
        EMBEDDED_PAYLOAD,
        &self_exe,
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
        "Vérification de l'intégrité de la charge utile MyGiga.exe...".to_string(),
    );
    validate_production_payload(payload_real_flag, payload_bytes)?;
    let payload_sha = sha256_hex(payload_bytes);

    let install_dir = &opts.install_dir;
    record_step(
        0.15,
        format!("Préparation du dossier {}...", install_dir.display()),
    );
    fs::create_dir_all(install_dir).with_context(|| {
        format!(
            "Impossible de créer le dossier d'installation {} (droits Administrateur requis ?)",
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
            format!("Instances MyGiga / GigaHelper arrêtées ({stopped} processus)."),
        );
    }

    record_step(
        0.38,
        format!(
            "Extraction de MyGiga.exe ({:.2} Mo)...",
            (payload_bytes.len() as f64) / (1024.0 * 1024.0)
        ),
    );
    fs::write(&target_exe, payload_bytes)
        .with_context(|| format!("Impossible d'écrire {}", target_exe.display()))?;

    record_step(
        0.52,
        "Installation du désinstallateur Uninstall.exe...".to_string(),
    );
    if normalize_path_for_compare(installer_source_exe)
        != normalize_path_for_compare(&target_uninstaller)
    {
        fs::copy(installer_source_exe, &target_uninstaller)
            .with_context(|| format!("Impossible de copier {}", target_uninstaller.display()))?;
    }

    let mut manifest = InstallManifest {
        app_name: APP_NAME.to_string(),
        version: APP_VERSION.to_string(),
        install_dir: normalize_win32_path_string(install_dir),
        payload_sha256: payload_sha.clone(),
        ..Default::default()
    };

    if opts.start_menu_shortcut {
        if let Some(programs_dir) = known_folder_start_menu_programs(is_admin) {
            let lnk = programs_dir.join("MyGiga.lnk");
            record_step(
                0.62,
                "Création du raccourci dans le Menu Démarrer...".to_string(),
            );
            create_shortcut_lnk(
                &lnk,
                &target_exe,
                install_dir,
                "MyGiga — Suite matérielle, ventilateurs & overclocking Gigabyte Gaming A16",
            )?;
            manifest.created_start_menu_shortcut = Some(normalize_win32_path_string(&lnk));
        }
    }

    if opts.desktop_shortcut {
        if let Some(desktop_dir) = known_folder_desktop() {
            let lnk = desktop_dir.join("MyGiga.lnk");
            record_step(0.70, "Création du raccourci sur le Bureau...".to_string());
            create_shortcut_lnk(
                &lnk,
                &target_exe,
                install_dir,
                "MyGiga — Suite matérielle, ventilateurs & overclocking Gigabyte Gaming A16",
            )?;
            manifest.created_desktop_shortcut = Some(normalize_win32_path_string(&lnk));
        }
    }

    if opts.autostart_windows {
        record_step(
            0.78,
            "Configuration du démarrage automatique Windows sans popup UAC...".to_string(),
        );
        let method = register_autostart(&target_exe, is_admin)?;
        manifest.registered_autostart = true;
        manifest.autostart_method = Some(method.to_string());
    }

    if opts.force_igpu {
        record_step(
            0.85,
            "Enregistrement de l'affinité graphique iGPU (GpuPreference=1;)...".to_string(),
        );
        register_igpu_preference(&target_exe)?;
        manifest.registered_igpu = true;
    }

    if opts.register_uninstall {
        record_step(
            0.91,
            "Enregistrement dans les Applications installées Windows 11...".to_string(),
        );
        let uninst_size = fs::metadata(&target_uninstaller)
            .map(|m| m.len())
            .unwrap_or(0);
        let total_bytes = (payload_bytes.len() as u64).saturating_add(uninst_size);
        let meta = format_uninstall_registry_metadata(install_dir, total_bytes);
        let hive = write_uninstall_registry_entry(&meta, is_admin)?;
        manifest.registered_uninstall_key = true;
        manifest.uninstall_hive = Some(hive.to_string());
    }

    let manifest_path = install_dir.join(MANIFEST_FILE_NAME);
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(&manifest_path, manifest_json.as_bytes())
        .with_context(|| format!("Impossible d'écrire {}", manifest_path.display()))?;

    let mut gimate_unpinned = false;
    if opts.unpin_gimate {
        record_step(
            0.95,
            "Désépinglage automatique de GiMATE de la barre des tâches...".to_string(),
        );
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
        record_step(0.98, "Lancement de MyGiga...".to_string());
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
        "Installation de MyGiga terminée avec succès.".to_string(),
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

pub fn execute_uninstall<F>(opts: &UninstallOptions, on_progress: F) -> Result<UninstallReport>
where
    F: FnMut(f32, &str),
{
    let self_exe = std::env::current_exe().unwrap_or_default();
    execute_uninstall_internal(opts, &self_exe, is_elevated_admin(), on_progress)
}

pub(super) fn execute_uninstall_internal<F>(
    opts: &UninstallOptions,
    current_exe: &Path,
    is_admin: bool,
    mut on_progress: F,
) -> Result<UninstallReport>
where
    F: FnMut(f32, &str),
{
    let mut steps = Vec::new();
    let mut record_step = |pct: f32, msg: String| {
        on_progress(pct, &msg);
        steps.push(msg);
    };

    let install_dir = &opts.install_dir;
    let target_exe = install_dir.join(INSTALLED_EXE_NAME);
    let target_uninstaller = install_dir.join(UNINSTALLER_EXE_NAME);
    let manifest_path = install_dir.join(MANIFEST_FILE_NAME);

    record_step(
        0.10,
        format!(
            "Inspection de l'installation dans {}...",
            install_dir.display()
        ),
    );

    let manifest: Option<InstallManifest> = fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());

    record_step(
        0.22,
        "Arrêt de MyGiga s'il est en cours d'exécution...".to_string(),
    );
    let stopped_processes = stop_running_exe_at_path(&target_exe);

    let mut removed_shortcuts = Vec::new();
    if !opts.no_shortcuts {
        let should_check_shortcuts = manifest
            .as_ref()
            .map(|m| {
                m.created_start_menu_shortcut.is_some() || m.created_desktop_shortcut.is_some()
            })
            .unwrap_or(true);

        if should_check_shortcuts {
            record_step(
                0.38,
                "Suppression des raccourcis Bureau et Menu Démarrer...".to_string(),
            );
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Some(m) = &manifest {
                if let Some(sm) = &m.created_start_menu_shortcut {
                    candidates.push(PathBuf::from(sm));
                }
                if let Some(dk) = &m.created_desktop_shortcut {
                    candidates.push(PathBuf::from(dk));
                }
            } else {
                if let Some(dk) = known_folder_desktop() {
                    candidates.push(dk.join("MyGiga.lnk"));
                }
                if let Some(sm) = known_folder_start_menu_programs(is_admin) {
                    candidates.push(sm.join("MyGiga.lnk"));
                }
                if let Some(sm_user) = known_folder_start_menu_programs(false) {
                    candidates.push(sm_user.join("MyGiga.lnk"));
                }
            }

            let target_exe_norm = normalize_path_for_compare(&target_exe);
            for lnk in candidates {
                if lnk.is_file() {
                    let matches_target = read_shortcut_target(&lnk)
                        .map(|t| normalize_path_for_compare(&t) == target_exe_norm)
                        .unwrap_or(manifest.is_some());
                    if matches_target && fs::remove_file(&lnk).is_ok() {
                        removed_shortcuts.push(normalize_win32_path_string(&lnk));
                    }
                }
            }
        }
    }

    let mut removed_autostart = false;
    if !opts.no_autostart
        && manifest
            .as_ref()
            .map(|m| m.registered_autostart)
            .unwrap_or(false)
    {
        record_step(
            0.52,
            "Suppression de la tâche de démarrage automatique...".to_string(),
        );
        unregister_autostart(is_admin);
        removed_autostart = true;
    }

    let mut removed_igpu_pref = false;
    let mut removed_uninstall_registry = false;
    if !opts.no_register {
        if manifest
            .as_ref()
            .map(|m| m.registered_igpu)
            .unwrap_or(false)
        {
            record_step(
                0.65,
                "Nettoyage de la préférence graphique DirectX iGPU...".to_string(),
            );
            unregister_igpu_preference(&target_exe);
            removed_igpu_pref = true;
        }

        if manifest
            .as_ref()
            .map(|m| m.registered_uninstall_key)
            .unwrap_or(true)
        {
            record_step(
                0.76,
                "Suppression de l'entrée Applications installées Windows 11...".to_string(),
            );
            removed_uninstall_registry = remove_uninstall_registry_entry_matching(install_dir);
        }
    }

    let mut purged_config_dir = None;
    if opts.purge_config {
        if let Some(cfg_dir) = opts
            .custom_config_dir
            .clone()
            .or_else(default_appdata_config_dir)
        {
            if cfg_dir.is_dir() {
                record_step(
                    0.85,
                    format!(
                        "Suppression des profils et courbes enregistrés ({})...",
                        cfg_dir.display()
                    ),
                );
                if fs::remove_dir_all(&cfg_dir).is_ok() {
                    purged_config_dir = Some(normalize_win32_path_string(&cfg_dir));
                }
            }
        }
    }

    record_step(0.93, "Suppression des exécutables MyGiga...".to_string());
    let mut removed_files = Vec::new();
    for file in [&target_exe, &manifest_path] {
        if file.is_file() && fs::remove_file(file).is_ok() {
            removed_files.push(normalize_win32_path_string(file));
        }
    }

    let running_from_target_uninstaller = !current_exe.as_os_str().is_empty()
        && target_uninstaller.is_file()
        && normalize_path_for_compare(current_exe)
            == normalize_path_for_compare(&target_uninstaller);

    let mut scheduled_self_delete = false;
    if running_from_target_uninstaller {
        schedule_self_delete_on_exit(&target_uninstaller, install_dir);
        scheduled_self_delete = true;
    } else {
        if target_uninstaller.is_file() && fs::remove_file(&target_uninstaller).is_ok() {
            removed_files.push(normalize_win32_path_string(&target_uninstaller));
        }
        let _ = fs::remove_dir(install_dir);
    }

    record_step(
        1.0,
        "Désinstallation de MyGiga terminée proprement.".to_string(),
    );

    Ok(UninstallReport {
        success: true,
        install_dir: normalize_win32_path_string(install_dir),
        stopped_processes,
        removed_files,
        removed_shortcuts,
        removed_autostart,
        removed_igpu_pref,
        removed_uninstall_registry,
        purged_config_dir,
        scheduled_self_delete,
        steps,
    })
}
