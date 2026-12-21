//! Manifest-scoped surgical uninstallation engine for **MyGiga**.

use super::{
    default_appdata_config_dir, InstallManifest, UninstallOptions, UninstallReport,
    INSTALLED_EXE_NAME, MANIFEST_FILE_NAME, UNINSTALLER_EXE_NAME,
};
use crate::platform::{
    is_elevated_admin, known_folder_desktop, known_folder_start_menu_programs,
    normalize_path_for_compare, normalize_win32_path_string, read_shortcut_target,
    remove_uninstall_registry_entry_matching, schedule_self_delete_on_exit,
    stop_running_exe_at_path, unregister_autostart, unregister_igpu_preference,
};
use anyhow::Result;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn execute_uninstall<F>(opts: &UninstallOptions, on_progress: F) -> Result<UninstallReport>
where
    F: FnMut(f32, &str),
{
    let self_exe = std::env::current_exe().unwrap_or_default();
    execute_uninstall_internal(opts, &self_exe, is_elevated_admin(), on_progress)
}

fn is_path_inside_dir(candidate: &Path, dir: &Path) -> bool {
    let dir_norm = normalize_path_for_compare(dir);
    let cand_norm = normalize_path_for_compare(candidate);
    if dir_norm.is_empty() || cand_norm == dir_norm {
        return false;
    }
    let prefix = format!("{dir_norm}\\");
    cand_norm.starts_with(&prefix) || cand_norm.starts_with(&format!("{dir_norm}/"))
}

fn remove_empty_subdirs(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            remove_empty_subdirs(&p);
            let _ = fs::remove_dir(&p);
        }
    }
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
        format!("Inspecting installation in {}...", install_dir.display()),
    );

    let manifest: Option<InstallManifest> = fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());

    record_step(0.22, "Stopping running MyGiga processes...".to_string());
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
                "Removing Desktop and Start Menu shortcuts...".to_string(),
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
        record_step(0.52, "Removing Windows autostart task...".to_string());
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
            record_step(0.65, "Cleaning DirectX iGPU affinity entry...".to_string());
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
                "Removing Windows 11 Installed Apps entry...".to_string(),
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
                        "Deleting saved profiles and curves ({})...",
                        cfg_dir.display()
                    ),
                );
                if fs::remove_dir_all(&cfg_dir).is_ok() {
                    purged_config_dir = Some(normalize_win32_path_string(&cfg_dir));
                }
            }
        }
    }

    record_step(0.93, "Removing MyGiga runtime files...".to_string());
    let mut removed_files = Vec::new();
    let mut removed_set = HashSet::new();

    if let Some(m) = &manifest {
        for recorded in &m.installed_files {
            let p = PathBuf::from(recorded);
            if p.is_file() && is_path_inside_dir(&p, install_dir) {
                let norm = normalize_path_for_compare(&p);
                if removed_set.insert(norm) && fs::remove_file(&p).is_ok() {
                    removed_files.push(normalize_win32_path_string(&p));
                }
            }
        }
    }

    for file in [&target_exe, &manifest_path] {
        if file.is_file() {
            let norm = normalize_path_for_compare(file);
            if removed_set.insert(norm) && fs::remove_file(file).is_ok() {
                removed_files.push(normalize_win32_path_string(file));
            }
        }
    }
    remove_empty_subdirs(install_dir);

    let running_from_target_uninstaller = !current_exe.as_os_str().is_empty()
        && target_uninstaller.is_file()
        && normalize_path_for_compare(current_exe)
            == normalize_path_for_compare(&target_uninstaller);

    let mut scheduled_self_delete = false;
    if opts.defer_uninstaller_self_delete {
        // Deferred to parent Uninstall.exe / MyGiga-Setup.exe after completion flag handshake.
    } else if running_from_target_uninstaller {
        schedule_self_delete_on_exit(&target_uninstaller, install_dir);
        scheduled_self_delete = true;
    } else {
        if target_uninstaller.is_file() && fs::remove_file(&target_uninstaller).is_ok() {
            removed_files.push(normalize_win32_path_string(&target_uninstaller));
        }
        remove_empty_subdirs(install_dir);
        let _ = fs::remove_dir(install_dir);
    }

    record_step(1.0, "MyGiga uninstallation completed cleanly.".to_string());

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
