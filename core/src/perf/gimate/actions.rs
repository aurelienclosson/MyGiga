//! Reversible GiMATE taskbar auto-pin removal (`unpin_gimate_permanently`) and user-space
//! service/task/process toggle (`set_gimate_services_disabled`), preserving kernel WMI/ACPI drivers.

use super::layout::{
    candidate_layout_xml_paths, clean_layout_xml_file, strip_gimate_from_layout_xml,
};
use super::scanner::{
    audit_gimate, scan_all_gimate_run_entries, scan_gimate_processes, scan_gimate_scheduled_tasks,
    scan_install_dirs, scan_startup_shortcuts, scan_taskbar_pinned_shortcuts,
};
use super::{
    appdata_state_dir, is_gimate_identifier, is_task_state_disabled, legacy_appdata_state_dir,
    restore_state_file_path, GimateRunEntry, ServiceToggleReport, UnpinReport,
};
use crate::perf::{hidden_command, is_elevated_admin, to_wide_null, PerfError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW,
    StartServiceW, ENUM_SERVICE_TYPE, SC_MANAGER_CONNECT, SERVICE_AUTO_START,
    SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP, SERVICE_DEMAND_START, SERVICE_DISABLED,
    SERVICE_ERROR, SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG, SERVICE_START, SERVICE_START_TYPE,
    SERVICE_STATUS, SERVICE_STOP,
};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SavedGimateRestoreState {
    services: HashMap<String, SavedServiceState>,
    scheduled_tasks: Vec<String>,
    run_entries: Vec<GimateRunEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedServiceState {
    start_type_raw: u32,
    was_running: bool,
}

fn load_or_default_restore_state() -> SavedGimateRestoreState {
    let path = restore_state_file_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(parsed) = serde_json::from_str(&text) {
            return parsed;
        }
    }
    if let Some(legacy_dir) = legacy_appdata_state_dir() {
        let legacy_path = legacy_dir.join("gimate_restore_state.json");
        if let Ok(text) = std::fs::read_to_string(legacy_path) {
            if let Ok(parsed) = serde_json::from_str(&text) {
                return parsed;
            }
        }
    }
    SavedGimateRestoreState::default()
}

fn save_restore_state(state: &SavedGimateRestoreState) -> Result<PathBuf> {
    let dir = appdata_state_dir();
    std::fs::create_dir_all(&dir)?;
    let path = restore_state_file_path();
    let json = serde_json::to_string_pretty(state)?;
    std::fs::write(&path, json.as_bytes())?;
    Ok(path)
}

fn delete_registry_run_entry(entry: &GimateRunEntry) -> std::result::Result<(), u32> {
    unsafe {
        let hive = if entry.hive == "HKLM" {
            HKEY_LOCAL_MACHINE
        } else {
            HKEY_CURRENT_USER
        };
        let key_wide = to_wide_null(&entry.key_path);
        let val_wide = to_wide_null(&entry.value_name);
        let mut hkey = HKEY::default();
        let err = RegOpenKeyExW(hive, PCWSTR(key_wide.as_ptr()), 0, KEY_SET_VALUE, &mut hkey);
        if err != ERROR_SUCCESS {
            return Err(err.0);
        }
        let del = RegDeleteValueW(hkey, PCWSTR(val_wide.as_ptr()));
        let _ = RegCloseKey(hkey);
        if del == ERROR_SUCCESS || del.0 == 2 {
            Ok(())
        } else {
            Err(del.0)
        }
    }
}

fn restore_registry_run_entry(entry: &GimateRunEntry) -> std::result::Result<(), u32> {
    unsafe {
        let hive = if entry.hive == "HKLM" {
            HKEY_LOCAL_MACHINE
        } else {
            HKEY_CURRENT_USER
        };
        let key_wide = to_wide_null(&entry.key_path);
        let val_wide = to_wide_null(&entry.value_name);
        let cmd_wide = to_wide_null(&entry.command);
        let mut hkey = HKEY::default();
        let err = RegCreateKeyExW(
            hive,
            PCWSTR(key_wide.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if err != ERROR_SUCCESS {
            return Err(err.0);
        }
        let bytes = std::slice::from_raw_parts(cmd_wide.as_ptr().cast::<u8>(), cmd_wide.len() * 2);
        let res = RegSetValueExW(hkey, PCWSTR(val_wide.as_ptr()), 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(hkey);
        if res == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(res.0)
        }
    }
}

/// Permanently stops GiMATE from re-pinning itself to the Windows 11 taskbar (`dry_run = true`
/// performs zero filesystem, task, or registry modifications).
pub fn unpin_gimate_permanently(dry_run: bool) -> Result<UnpinReport> {
    let is_admin = is_elevated_admin();
    let mut report = UnpinReport {
        dry_run,
        requires_admin_for_full_cleanup: false,
        backups_created: Vec::new(),
        xml_files_cleaned: Vec::new(),
        taskbar_shortcuts_removed: Vec::new(),
        autopin_tasks_disabled: Vec::new(),
        autopin_run_entries_disabled: Vec::new(),
        startup_shortcuts_removed: Vec::new(),
        actions_taken: Vec::new(),
        warnings: Vec::new(),
    };

    let mut restore_state = load_or_default_restore_state();
    let mut restore_dirty = false;

    for xml_path in candidate_layout_xml_paths() {
        if !xml_path.exists() {
            continue;
        }
        let is_protected_system_template = {
            let lower = xml_path.to_string_lossy().to_ascii_lowercase();
            lower.contains(r"\users\default\") || lower.contains(r"\windows\oem\")
        };
        if is_protected_system_template && !is_admin {
            if let Ok(content) = std::fs::read_to_string(&xml_path) {
                let (_, matches) = strip_gimate_from_layout_xml(&content);
                if !matches.is_empty() {
                    report.requires_admin_for_full_cleanup = true;
                    report.warnings.push(format!(
                        "Droits Administrateur requis pour nettoyer le modèle système {}",
                        xml_path.display()
                    ));
                }
            }
            continue;
        }

        match clean_layout_xml_file(&xml_path, dry_run) {
            Ok(Some((bak_path, removed))) => {
                let bak_str = bak_path.to_string_lossy().to_string();
                let xml_str = xml_path.to_string_lossy().to_string();
                report.backups_created.push(bak_str.clone());
                report.xml_files_cleaned.push(xml_str.clone());
                report.actions_taken.push(format!(
                    "{}Nettoyage de {} entrée(s) GiMATE dans {} (sauvegarde : {})",
                    if dry_run { "[DRY-RUN] " } else { "" },
                    removed.len(),
                    xml_str,
                    bak_str
                ));
            }
            Ok(None) => {}
            Err(e) => {
                report.requires_admin_for_full_cleanup = true;
                report.warnings.push(format!(
                    "Impossible de modifier {}: {e}",
                    xml_path.display()
                ));
            }
        }
    }

    let backup_dir = appdata_state_dir().join("backups");
    for lnk_str in scan_taskbar_pinned_shortcuts() {
        let lnk_path = PathBuf::from(&lnk_str);
        if dry_run {
            report.taskbar_shortcuts_removed.push(lnk_str.clone());
            report.actions_taken.push(format!(
                "[DRY-RUN] Suppression du raccourci barre des tâches {lnk_str}"
            ));
        } else {
            let _ = std::fs::create_dir_all(&backup_dir);
            if let Some(fname) = lnk_path.file_name() {
                let dst = backup_dir.join(fname);
                if std::fs::copy(&lnk_path, &dst).is_ok() {
                    report
                        .backups_created
                        .push(dst.to_string_lossy().to_string());
                }
            }
            match std::fs::remove_file(&lnk_path) {
                Ok(()) => {
                    report.taskbar_shortcuts_removed.push(lnk_str.clone());
                    report
                        .actions_taken
                        .push(format!("Raccourci épinglé supprimé : {lnk_str}"));
                }
                Err(e) => report
                    .warnings
                    .push(format!("Échec suppression {lnk_str}: {e}")),
            }
        }
    }

    for lnk_str in scan_startup_shortcuts() {
        let lnk_path = PathBuf::from(&lnk_str);
        let needs_admin = lnk_str.to_ascii_lowercase().contains(r"c:\programdata\");
        if needs_admin && !is_admin {
            report.requires_admin_for_full_cleanup = true;
            report.warnings.push(format!(
                "Mode Admin requis pour retirer le raccourci système {lnk_str}"
            ));
            continue;
        }
        if dry_run {
            report.startup_shortcuts_removed.push(lnk_str.clone());
            report.actions_taken.push(format!(
                "[DRY-RUN] Retrait du raccourci Démarrage {lnk_str}"
            ));
        } else {
            let _ = std::fs::create_dir_all(&backup_dir);
            if let Some(fname) = lnk_path.file_name() {
                let dst = backup_dir.join(format!("startup_{}", fname.to_string_lossy()));
                if std::fs::copy(&lnk_path, &dst).is_ok() {
                    report
                        .backups_created
                        .push(dst.to_string_lossy().to_string());
                }
            }
            if std::fs::remove_file(&lnk_path).is_ok() {
                report.startup_shortcuts_removed.push(lnk_str.clone());
                report
                    .actions_taken
                    .push(format!("Raccourci Démarrage retiré : {lnk_str}"));
            }
        }
    }

    for proc_info in scan_gimate_processes(&scan_install_dirs()) {
        if proc_info
            .name
            .to_ascii_lowercase()
            .contains("gimateservicehelper")
        {
            if dry_run {
                report.actions_taken.push(format!(
                    "[DRY-RUN] Arrêt du watchdog {} (PID {})",
                    proc_info.name, proc_info.pid
                ));
            } else {
                unsafe {
                    if let Ok(hproc) = OpenProcess(PROCESS_TERMINATE, false, proc_info.pid) {
                        if TerminateProcess(hproc, 0).is_ok() {
                            report.actions_taken.push(format!(
                                "Watchdog arrêté : {} (PID {})",
                                proc_info.name, proc_info.pid
                            ));
                        }
                        let _ = CloseHandle(hproc);
                    }
                }
            }
        }
    }

    for task in scan_gimate_scheduled_tasks() {
        if !task.is_autopin_related || is_task_state_disabled(&task.state) {
            continue;
        }
        if !is_admin {
            report.requires_admin_for_full_cleanup = true;
        }
        if dry_run {
            report
                .autopin_tasks_disabled
                .push(task.task_full_path.clone());
            report.actions_taken.push(format!(
                "[DRY-RUN] Désactivation de la tâche planifiée {}{}",
                task.task_full_path,
                if !is_admin { " (requiert Admin)" } else { "" }
            ));
        } else if !is_admin {
            report.requires_admin_for_full_cleanup = true;
            report.warnings.push(format!(
                "Mode Admin requis pour désactiver la tâche planifiée {}",
                task.task_full_path
            ));
        } else {
            let out = hidden_command("schtasks")
                .args(["/Change", "/TN", &task.task_full_path, "/Disable"])
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    if !restore_state.scheduled_tasks.contains(&task.task_full_path) {
                        restore_state
                            .scheduled_tasks
                            .push(task.task_full_path.clone());
                        restore_dirty = true;
                    }
                    report
                        .autopin_tasks_disabled
                        .push(task.task_full_path.clone());
                    report.actions_taken.push(format!(
                        "Tâche planifiée désactivée : {}",
                        task.task_full_path
                    ));
                }
                _ => report.warnings.push(format!(
                    "Échec désactivation tâche planifiée {}",
                    task.task_full_path
                )),
            }
        }
    }

    for entry in scan_all_gimate_run_entries() {
        let lower_entry = format!(
            "{} {}",
            entry.value_name.to_ascii_lowercase(),
            entry.command.to_ascii_lowercase()
        );
        if !(lower_entry.contains("gimate")
            || lower_entry.contains("pin")
            || lower_entry.contains("taskbar")
            || lower_entry.contains("layout"))
        {
            continue;
        }
        if entry.hive == "HKLM" && !is_admin {
            report.requires_admin_for_full_cleanup = true;
            report.warnings.push(format!(
                "Mode Admin requis pour retirer HKLM\\{}\\{}",
                entry.key_path, entry.value_name
            ));
            continue;
        }
        let label = format!("{}\\{}::{}", entry.hive, entry.key_path, entry.value_name);
        if dry_run {
            report.autopin_run_entries_disabled.push(label.clone());
            report
                .actions_taken
                .push(format!("[DRY-RUN] Suppression clé Run {label}"));
        } else if delete_registry_run_entry(&entry).is_ok() {
            if !restore_state
                .run_entries
                .iter()
                .any(|e| e.hive == entry.hive && e.value_name == entry.value_name)
            {
                restore_state.run_entries.push(entry);
                restore_dirty = true;
            }
            report.autopin_run_entries_disabled.push(label.clone());
            report
                .actions_taken
                .push(format!("Entrée de démarrage retirée : {label}"));
        }
    }

    if !dry_run {
        if restore_dirty {
            let _ = save_restore_state(&restore_state);
        }
        if !report.taskbar_shortcuts_removed.is_empty() || !report.xml_files_cleaned.is_empty() {
            unsafe {
                SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
            }
        }
    }

    if report.actions_taken.is_empty() && report.warnings.is_empty() {
        report.actions_taken.push(
            "Aucune entrée d'épinglage automatique GiMATE active détectée (déjà propre)."
                .to_string(),
        );
    }

    Ok(report)
}

/// Disables (`disable = true`) or restores (`disable = false`) heavy user-space GiMATE & GiMATE AI
/// background services, scheduled tasks, and processes while strictly preserving kernel/WMI drivers.
pub fn set_gimate_services_disabled(disable: bool) -> Result<ServiceToggleReport> {
    let is_admin = is_elevated_admin();
    let state_path = restore_state_file_path();
    let mut report = ServiceToggleReport {
        disabled_mode: disable,
        requires_admin: !is_admin,
        backup_state_path: state_path.to_string_lossy().to_string(),
        services_changed: Vec::new(),
        tasks_changed: Vec::new(),
        run_entries_changed: Vec::new(),
        processes_terminated: Vec::new(),
        preserved_critical_items: Vec::new(),
        warnings: Vec::new(),
    };

    if !is_admin {
        return Err(PerfError::AdminRequired(
            "La gestion des services Windows GiMATE nécessite le Mode Administrateur (UAC)."
                .to_string(),
        ));
    }

    let mut restore_state = load_or_default_restore_state();

    if disable {
        let audit = audit_gimate();

        let mut terminated_pids = std::collections::HashSet::new();
        for proc_info in &audit.running_processes {
            if proc_info
                .name
                .to_ascii_lowercase()
                .contains("gimateservicehelper")
            {
                unsafe {
                    if let Ok(hproc) = OpenProcess(PROCESS_TERMINATE, false, proc_info.pid) {
                        if TerminateProcess(hproc, 0).is_ok() {
                            terminated_pids.insert(proc_info.pid);
                            report.processes_terminated.push(format!(
                                "{} (PID {}, {:.1} Mo libérés)",
                                proc_info.name, proc_info.pid, proc_info.memory_mb
                            ));
                        }
                        let _ = CloseHandle(hproc);
                    }
                }
            }
        }

        unsafe {
            if let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) {
                for svc in &audit.services {
                    if svc.is_kernel_or_wmi_critical {
                        report.preserved_critical_items.push(format!(
                            "{} ({}) [pilote WMI/noyau préservé]",
                            svc.name, svc.display_name
                        ));
                        continue;
                    }
                    let combined = format!(
                        "{} {} {}",
                        svc.name,
                        svc.display_name,
                        svc.binary_path.as_deref().unwrap_or("")
                    );
                    if !is_gimate_identifier(&combined) {
                        report.preserved_critical_items.push(format!(
                            "{} [service système non-GiMATE préservé]",
                            svc.name
                        ));
                        continue;
                    }

                    let wide_name = to_wide_null(&svc.name);
                    if let Ok(hsvc) = OpenServiceW(
                        scm,
                        PCWSTR(wide_name.as_ptr()),
                        SERVICE_QUERY_CONFIG | SERVICE_CHANGE_CONFIG | SERVICE_STOP,
                    ) {
                        if !restore_state.services.contains_key(&svc.name) {
                            let orig_raw = match svc.start_type.as_str() {
                                "Auto" => SERVICE_AUTO_START.0,
                                "Disabled" => SERVICE_DISABLED.0,
                                _ => SERVICE_DEMAND_START.0,
                            };
                            restore_state.services.insert(
                                svc.name.clone(),
                                SavedServiceState {
                                    start_type_raw: orig_raw,
                                    was_running: svc.state == "Running",
                                },
                            );
                        }

                        if svc.state == "Running" {
                            let mut st = SERVICE_STATUS::default();
                            let _ = ControlService(hsvc, SERVICE_CONTROL_STOP, &mut st);
                        }

                        if ChangeServiceConfigW(
                            hsvc,
                            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                            SERVICE_DISABLED,
                            SERVICE_ERROR(SERVICE_NO_CHANGE),
                            PCWSTR::null(),
                            PCWSTR::null(),
                            None,
                            PCWSTR::null(),
                            PCWSTR::null(),
                            PCWSTR::null(),
                            PCWSTR::null(),
                        )
                        .is_ok()
                        {
                            report
                                .services_changed
                                .push(format!("{} -> Désactivé", svc.name));
                        } else {
                            report
                                .warnings
                                .push(format!("Impossible de désactiver le service {}", svc.name));
                        }
                        let _ = CloseServiceHandle(hsvc);
                    }
                }
                let _ = CloseServiceHandle(scm);
            }
        }

        for task in &audit.scheduled_tasks {
            if is_task_state_disabled(&task.state) {
                continue;
            }
            if let Ok(o) = hidden_command("schtasks")
                .args(["/Change", "/TN", &task.task_full_path, "/Disable"])
                .output()
            {
                if o.status.success() {
                    if !restore_state.scheduled_tasks.contains(&task.task_full_path) {
                        restore_state
                            .scheduled_tasks
                            .push(task.task_full_path.clone());
                    }
                    report
                        .tasks_changed
                        .push(format!("{} -> Désactivée", task.task_full_path));
                }
            }
        }

        for entry in audit.registry_run_entries {
            if delete_registry_run_entry(&entry).is_ok() {
                let label = format!("{}\\{}::{}", entry.hive, entry.key_path, entry.value_name);
                if !restore_state
                    .run_entries
                    .iter()
                    .any(|e| e.hive == entry.hive && e.value_name == entry.value_name)
                {
                    restore_state.run_entries.push(entry);
                }
                report.run_entries_changed.push(label);
            }
        }

        for proc_info in &audit.running_processes {
            if terminated_pids.contains(&proc_info.pid) {
                continue;
            }
            unsafe {
                if let Ok(hproc) = OpenProcess(PROCESS_TERMINATE, false, proc_info.pid) {
                    if TerminateProcess(hproc, 0).is_ok() {
                        report.processes_terminated.push(format!(
                            "{} (PID {}, {:.1} Mo libérés)",
                            proc_info.name, proc_info.pid, proc_info.memory_mb
                        ));
                    }
                    let _ = CloseHandle(hproc);
                }
            }
        }

        let saved_path = save_restore_state(&restore_state)?;
        report.backup_state_path = saved_path.to_string_lossy().to_string();
    } else {
        unsafe {
            if let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) {
                for (svc_name, saved) in &restore_state.services {
                    let wide_name = to_wide_null(svc_name);
                    if let Ok(hsvc) = OpenServiceW(
                        scm,
                        PCWSTR(wide_name.as_ptr()),
                        SERVICE_CHANGE_CONFIG | SERVICE_START,
                    ) {
                        if ChangeServiceConfigW(
                            hsvc,
                            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                            SERVICE_START_TYPE(saved.start_type_raw),
                            SERVICE_ERROR(SERVICE_NO_CHANGE),
                            PCWSTR::null(),
                            PCWSTR::null(),
                            None,
                            PCWSTR::null(),
                            PCWSTR::null(),
                            PCWSTR::null(),
                            PCWSTR::null(),
                        )
                        .is_ok()
                        {
                            report
                                .services_changed
                                .push(format!("{svc_name} -> Restauré"));
                        }
                        if saved.was_running {
                            let _ = StartServiceW(hsvc, None);
                        }
                        let _ = CloseServiceHandle(hsvc);
                    }
                }
                let _ = CloseServiceHandle(scm);
            }
        }

        for task_path in &restore_state.scheduled_tasks {
            if let Ok(o) = hidden_command("schtasks")
                .args(["/Change", "/TN", task_path, "/Enable"])
                .output()
            {
                if o.status.success() {
                    report
                        .tasks_changed
                        .push(format!("{task_path} -> Réactivée"));
                }
            }
        }

        for entry in &restore_state.run_entries {
            if restore_registry_run_entry(entry).is_ok() {
                report.run_entries_changed.push(format!(
                    "{}\\{}::{} -> Restaurée",
                    entry.hive, entry.key_path, entry.value_name
                ));
            }
        }

        let _ = std::fs::remove_file(&state_path);
        if let Some(legacy_dir) = legacy_appdata_state_dir() {
            let _ = std::fs::remove_file(legacy_dir.join("gimate_restore_state.json"));
        }
    }

    Ok(report)
}
