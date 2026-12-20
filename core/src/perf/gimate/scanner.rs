//! Read-only GiMATE process, service, scheduled task, registry `Run` entry, and shortcut scanner.

use super::layout::inspect_layout_xml_files;
use super::{
    has_restore_state_on_disk, is_critical_wmi_or_kernel_component, is_gimate_identifier,
    shortcut_file_references_gimate, GimateAudit, GimateProcessInfo, GimateRunEntry,
    GimateServiceInfo, GimateTaskInfo,
};
use crate::perf::{hidden_command, is_elevated_admin, to_wide_null};
use std::path::{Path, PathBuf};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Services::{
    CloseServiceHandle, EnumServicesStatusExW, OpenSCManagerW, OpenServiceW, QueryServiceConfigW,
    ENUM_SERVICE_STATUS_PROCESSW, QUERY_SERVICE_CONFIGW, SC_ENUM_PROCESS_INFO, SC_MANAGER_CONNECT,
    SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START, SERVICE_DEMAND_START, SERVICE_DISABLED,
    SERVICE_FILE_SYSTEM_DRIVER, SERVICE_KERNEL_DRIVER, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_STATE_ALL, SERVICE_WIN32,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_VM_READ,
};

pub(super) fn scan_install_dirs() -> Vec<String> {
    let roots = [
        PathBuf::from(r"C:\Program Files\GIGABYTE"),
        PathBuf::from(r"C:\Program Files (x86)\GIGABYTE"),
        PathBuf::from(r"C:\ProgramData\GIGABYTE"),
        std::env::var("LOCALAPPDATA")
            .map(|p| PathBuf::from(p).join("GIGABYTE"))
            .unwrap_or_default(),
    ];
    let mut found = Vec::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&root) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    let s = p.to_string_lossy().to_string();
                    if (is_gimate_identifier(&s)
                        || s.to_ascii_lowercase().contains("control center"))
                        && !found.contains(&s)
                    {
                        found.push(s);
                    }
                }
            }
        }
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let pkgs_dir = PathBuf::from(local_app_data).join("Packages");
        if let Ok(entries) = std::fs::read_dir(pkgs_dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.to_ascii_lowercase().starts_with("gimate_") {
                    let s = e.path().to_string_lossy().to_string();
                    if !found.contains(&s) {
                        found.push(s);
                    }
                }
            }
        }
    }
    found
}

fn wide_sz_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

pub(super) fn scan_gimate_processes(install_dirs: &[String]) -> Vec<GimateProcessInfo> {
    let mut list = Vec::new();
    let self_pid = std::process::id();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return list;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid > 4 && pid != self_pid {
                    let name = wide_sz_to_string(&entry.szExeFile);
                    let mut exe_path: Option<String> = None;
                    let mut mem_mb = 0.0f64;

                    if let Ok(hproc) = OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                        false,
                        pid,
                    )
                    .or_else(|_| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid))
                    {
                        let mut path_buf = [0u16; 1024];
                        let mut sz = path_buf.len() as u32;
                        if QueryFullProcessImageNameW(
                            hproc,
                            PROCESS_NAME_WIN32,
                            PWSTR(path_buf.as_mut_ptr()),
                            &mut sz,
                        )
                        .is_ok()
                            && sz > 0
                        {
                            exe_path = Some(
                                String::from_utf16_lossy(&path_buf[..sz as usize]).to_string(),
                            );
                        }

                        let mut pmc = PROCESS_MEMORY_COUNTERS {
                            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                            ..Default::default()
                        };
                        if K32GetProcessMemoryInfo(
                            hproc,
                            &mut pmc,
                            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                        )
                        .as_bool()
                        {
                            mem_mb = (pmc.WorkingSetSize as f64) / (1024.0 * 1024.0);
                        }
                        let _ = CloseHandle(hproc);
                    }

                    let matched_by_name = is_gimate_identifier(&name);
                    let matched_by_path = exe_path.as_ref().is_some_and(|p| {
                        is_gimate_identifier(p)
                            || install_dirs.iter().any(|d| {
                                p.to_ascii_lowercase().starts_with(&d.to_ascii_lowercase())
                            })
                    });

                    if matched_by_name || matched_by_path {
                        list.push(GimateProcessInfo {
                            pid,
                            name,
                            memory_mb: (mem_mb * 10.0).round() / 10.0,
                            exe_path,
                        });
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    list.sort_by(|a, b| {
        b.memory_mb
            .partial_cmp(&a.memory_mb)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    list
}

pub(super) fn scan_gimate_services() -> Vec<GimateServiceInfo> {
    let mut results = Vec::new();
    unsafe {
        let Ok(scm) = OpenSCManagerW(
            PCWSTR::null(),
            PCWSTR::null(),
            SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE,
        ) else {
            return results;
        };

        let mut bytes_needed = 0u32;
        let mut services_returned = 0u32;
        let mut resume_handle = 0u32;

        let _ = EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            None,
            &mut bytes_needed,
            &mut services_returned,
            Some(&mut resume_handle),
            PCWSTR::null(),
        );

        if bytes_needed > 0 {
            let mut buffer = vec![0u8; bytes_needed as usize + 256];
            resume_handle = 0;
            if EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                Some(&mut buffer),
                &mut bytes_needed,
                &mut services_returned,
                Some(&mut resume_handle),
                PCWSTR::null(),
            )
            .is_ok()
            {
                let entries = std::slice::from_raw_parts(
                    buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                    services_returned as usize,
                );

                for item in entries {
                    let svc_name = item.lpServiceName.to_string().unwrap_or_default();
                    let disp_name = item.lpDisplayName.to_string().unwrap_or_default();

                    let name_cand = format!(
                        "{} {}",
                        svc_name.to_ascii_lowercase(),
                        disp_name.to_ascii_lowercase()
                    );
                    if !(name_cand.contains("gimate") || name_cand.contains("gigabyte")) {
                        continue;
                    }

                    let svc_wide = to_wide_null(&svc_name);
                    let mut start_type_label = "Unknown".to_string();
                    let mut bin_path = None;
                    let mut is_kernel_type = (item.ServiceStatusProcess.dwServiceType
                        & (SERVICE_KERNEL_DRIVER | SERVICE_FILE_SYSTEM_DRIVER))
                        .0
                        != 0;

                    if let Ok(hsvc) = OpenServiceW(
                        scm,
                        PCWSTR(svc_wide.as_ptr()),
                        SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS,
                    ) {
                        let mut cb_needed = 0u32;
                        let _ = QueryServiceConfigW(hsvc, None, 0, &mut cb_needed);
                        if cb_needed > 0 {
                            let mut cfg_buf = vec![0u8; cb_needed as usize + 64];
                            let cfg_ptr = cfg_buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
                            if QueryServiceConfigW(
                                hsvc,
                                Some(cfg_ptr),
                                cfg_buf.len() as u32,
                                &mut cb_needed,
                            )
                            .is_ok()
                            {
                                let cfg = &*cfg_ptr;
                                start_type_label = match cfg.dwStartType {
                                    SERVICE_AUTO_START => "Auto".to_string(),
                                    SERVICE_DEMAND_START => "Manual".to_string(),
                                    SERVICE_DISABLED => "Disabled".to_string(),
                                    other => format!("Type({})", other.0),
                                };
                                if (cfg.dwServiceType
                                    & (SERVICE_KERNEL_DRIVER | SERVICE_FILE_SYSTEM_DRIVER))
                                    .0
                                    != 0
                                {
                                    is_kernel_type = true;
                                }
                                if let Ok(bp) = cfg.lpBinaryPathName.to_string() {
                                    if !bp.is_empty() {
                                        bin_path = Some(bp);
                                    }
                                }
                            }
                        }
                        let _ = CloseServiceHandle(hsvc);
                    }

                    let bin_ref = bin_path.as_deref().unwrap_or("");
                    if !(is_gimate_identifier(&svc_name)
                        || is_gimate_identifier(&disp_name)
                        || is_gimate_identifier(bin_ref)
                        || name_cand.contains("gigabyte"))
                    {
                        continue;
                    }

                    let state = if item.ServiceStatusProcess.dwCurrentState == SERVICE_RUNNING {
                        "Running".to_string()
                    } else {
                        "Stopped".to_string()
                    };

                    let is_critical = is_critical_wmi_or_kernel_component(
                        &svc_name,
                        &disp_name,
                        bin_ref,
                        is_kernel_type,
                    );

                    results.push(GimateServiceInfo {
                        name: svc_name,
                        display_name: disp_name,
                        state,
                        start_type: start_type_label,
                        binary_path: bin_path,
                        is_kernel_or_wmi_critical: is_critical,
                    });
                }
            }
        }

        let _ = CloseServiceHandle(scm);
    }
    results
}

fn scan_registry_run_key(hive: HKEY, hive_label: &str, key_path: &str) -> Vec<GimateRunEntry> {
    let mut found = Vec::new();
    unsafe {
        let wide_path = to_wide_null(key_path);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(hive, PCWSTR(wide_path.as_ptr()), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
        {
            return found;
        }
        let mut index = 0u32;
        loop {
            let mut name_buf = [0u16; 512];
            let mut name_len = name_buf.len() as u32;
            let mut val_type_raw = 0u32;
            let mut data_buf = [0u8; 2048];
            let mut data_len = data_buf.len() as u32;

            let res = RegEnumValueW(
                hkey,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                Some(&mut val_type_raw),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            );
            if res != ERROR_SUCCESS {
                break;
            }
            index += 1;

            let val_type = REG_VALUE_TYPE(val_type_raw);

            if (val_type == REG_SZ || val_type == REG_EXPAND_SZ) && data_len >= 2 {
                let value_name =
                    String::from_utf16_lossy(&name_buf[..name_len as usize]).to_string();
                let u16_slice = std::slice::from_raw_parts(
                    data_buf.as_ptr().cast::<u16>(),
                    (data_len as usize) / 2,
                );
                let command = wide_sz_to_string(u16_slice);
                if is_gimate_identifier(&value_name) || is_gimate_identifier(&command) {
                    found.push(GimateRunEntry {
                        hive: hive_label.to_string(),
                        key_path: key_path.to_string(),
                        value_name,
                        command,
                    });
                }
            }
        }
        let _ = RegCloseKey(hkey);
    }
    found
}

pub(super) fn scan_all_gimate_run_entries() -> Vec<GimateRunEntry> {
    let mut entries = scan_registry_run_key(
        HKEY_CURRENT_USER,
        "HKCU",
        r"Software\Microsoft\Windows\CurrentVersion\Run",
    );
    entries.extend(scan_registry_run_key(
        HKEY_LOCAL_MACHINE,
        "HKLM",
        r"Software\Microsoft\Windows\CurrentVersion\Run",
    ));
    entries.extend(scan_registry_run_key(
        HKEY_LOCAL_MACHINE,
        "HKLM",
        r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
    ));
    entries
}

const CP850_UPPER: [char; 128] = [
    'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å', 'É', 'æ', 'Æ',
    'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', 'ø', '£', 'Ø', '×', 'ƒ', 'á', 'í', 'ó', 'ú', 'ñ', 'Ñ',
    'ª', 'º', '¿', '®', '¬', '½', '¼', '¡', '«', '»', '░', '▒', '▓', '│', '┤', 'Á', 'Â', 'À', '©',
    '╣', '║', '╗', '╝', '¢', '¥', '┐', '└', '┴', '┬', '├', '─', '┼', 'ã', 'Ã', '╚', '╔', '╩', '╦',
    '╠', '═', '╬', '¤', 'ð', 'Ð', 'Ê', 'Ë', 'È', 'ı', 'Í', 'Î', 'Ï', '┘', '┌', '█', '▄', '¦', 'Ì',
    '▀', 'Ó', 'ß', 'Ô', 'Ò', 'õ', 'Õ', 'µ', 'þ', 'Þ', 'Ú', 'Û', 'Ù', 'ý', 'Ý', '¯', '´',
    '\u{00AD}', '±', '‗', '¾', '¶', '§', '÷', '¸', '°', '¨', '·', '¹', '³', '²', '■', '\u{00A0}',
];

fn decode_console_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_string();
    }
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b < 0x80 {
            out.push(b as char);
        } else {
            out.push(CP850_UPPER[(b - 0x80) as usize]);
        }
    }
    out
}

/// Parses CSV lines from `schtasks /Query /FO CSV /V /NH` for unit testability and live scanning.
pub fn parse_schtasks_csv_for_gimate(csv_output: &str) -> Vec<GimateTaskInfo> {
    let mut tasks = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for line in csv_output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !is_gimate_identifier(trimmed) {
            continue;
        }
        let fields = split_quoted_csv_line(trimmed);
        if fields.len() < 4 {
            continue;
        }
        let task_full_path = fields[1].clone();
        if !task_full_path.starts_with('\\') || !seen.insert(task_full_path.clone()) {
            continue;
        }
        let state = fields[3].clone();
        let command = fields.get(8).cloned().filter(|s| !s.is_empty());
        let lower_name_cmd = format!(
            "{} {}",
            task_full_path.to_ascii_lowercase(),
            command.as_deref().unwrap_or("").to_ascii_lowercase()
        );
        let is_autopin_related = lower_name_cmd.contains("pin")
            || lower_name_cmd.contains("taskbar")
            || lower_name_cmd.contains("layout")
            || lower_name_cmd.contains("gimateservicehelper")
            || lower_name_cmd.contains("gimate service")
            || lower_name_cmd.contains(r"\gcc.exe");

        tasks.push(GimateTaskInfo {
            task_full_path,
            state,
            command,
            is_autopin_related,
        });
    }
    tasks
}

fn split_quoted_csv_line(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        return trimmed[1..trimmed.len() - 1]
            .split("\",\"")
            .map(|s| s.trim().to_string())
            .collect();
    }
    trimmed
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .collect()
}

pub(super) fn scan_gimate_scheduled_tasks() -> Vec<GimateTaskInfo> {
    let Ok(out) = hidden_command("schtasks")
        .args(["/Query", "/FO", "CSV", "/V", "/NH"])
        .output()
    else {
        return Vec::new();
    };
    let text = decode_console_output(&out.stdout);
    parse_schtasks_csv_for_gimate(&text)
}

fn scan_shortcuts_in_dir(dir: &Path) -> Vec<String> {
    let mut matches = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return matches;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && shortcut_file_references_gimate(&p) {
            matches.push(p.to_string_lossy().to_string());
        }
    }
    matches
}

pub(super) fn scan_startup_shortcuts() -> Vec<String> {
    let mut res = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        let user_startup = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup");
        res.extend(scan_shortcuts_in_dir(&user_startup));
    }
    let common_startup =
        PathBuf::from(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\StartUp");
    res.extend(scan_shortcuts_in_dir(&common_startup));
    res
}

fn user_taskbar_pinned_dir() -> Option<PathBuf> {
    std::env::var("APPDATA").ok().map(|appdata| {
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Internet Explorer")
            .join("Quick Launch")
            .join("User Pinned")
            .join("TaskBar")
    })
}

pub(super) fn scan_taskbar_pinned_shortcuts() -> Vec<String> {
    user_taskbar_pinned_dir()
        .map(|d| scan_shortcuts_in_dir(&d))
        .unwrap_or_default()
}

/// Performs a 100% read-only audit of GiMATE processes, RAM footprint, services, scheduled tasks,
/// registry `Run` keys, startup shortcuts, pinned taskbar `.lnk` files, and `LayoutModification.xml`.
pub fn audit_gimate() -> GimateAudit {
    let is_admin = is_elevated_admin();
    let install_dirs = scan_install_dirs();
    let running_processes = scan_gimate_processes(&install_dirs);
    let total_ram_mb =
        (running_processes.iter().map(|p| p.memory_mb).sum::<f64>() * 10.0).round() / 10.0;
    let services = scan_gimate_services();
    let scheduled_tasks = scan_gimate_scheduled_tasks();
    let registry_run_entries = scan_all_gimate_run_entries();
    let startup_shortcuts = scan_startup_shortcuts();
    let taskbar_pinned_shortcuts = scan_taskbar_pinned_shortcuts();
    let layout_xml_findings = inspect_layout_xml_files();

    let mut autopin_sources_summary = Vec::new();
    for xml in &layout_xml_findings {
        if xml.contains_gimate_pin {
            autopin_sources_summary.push(format!(
                "LayoutModification.xml ({}) ré-épingle automatiquement GiMATE",
                xml.path
            ));
        }
    }
    if !taskbar_pinned_shortcuts.is_empty() {
        autopin_sources_summary.push(format!(
            "{} raccourci(s) GiMATE épinglé(s) dans User Pinned\\TaskBar",
            taskbar_pinned_shortcuts.len()
        ));
    }
    for task in &scheduled_tasks {
        if task.is_autopin_related {
            autopin_sources_summary.push(format!(
                "Tâche planifiée {} ({})",
                task.task_full_path, task.state
            ));
        }
    }
    for run in &registry_run_entries {
        autopin_sources_summary.push(format!(
            "Démarrage auto {}\\{} ({})",
            run.hive, run.key_path, run.value_name
        ));
    }
    if !startup_shortcuts.is_empty() {
        autopin_sources_summary.push(format!(
            "{} raccourci(s) dans le dossier Démarrage",
            startup_shortcuts.len()
        ));
    }

    let installed = !install_dirs.is_empty()
        || !running_processes.is_empty()
        || !services.is_empty()
        || !scheduled_tasks.is_empty()
        || layout_xml_findings.iter().any(|x| x.contains_gimate_pin);

    GimateAudit {
        is_admin,
        installed,
        install_dirs,
        running_processes,
        total_ram_mb,
        services,
        scheduled_tasks,
        registry_run_entries,
        startup_shortcuts,
        taskbar_pinned_shortcuts,
        layout_xml_findings,
        autopin_sources_summary,
        has_saved_restore_state: has_restore_state_on_disk(),
    }
}
