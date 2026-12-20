//! GiMATE Taskbar Auto-Pin Solver & Background Bloat Suppressor (`gimate.rs`).
//!
//! Permanently solves Gigabyte GiMATE's persistent Windows 11 taskbar auto-pinning by auditing
//! and safely cleaning `LayoutModification.xml` (both User and Default profile templates with `.bak`
//! backups), disabling GiMATE auto-pin scheduled tasks / startup helpers, and allowing 1-click
//! reversible disabling & restoration of heavy user-space GiMATE / GiMATE AI background services
//! without ever touching kernel or WMI/ACPI drivers required by `a16-hw`.

use crate::{hidden_command, is_elevated_admin, to_wide_null, PerfError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_EXPAND_SZ,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, EnumServicesStatusExW,
    OpenSCManagerW, OpenServiceW, QueryServiceConfigW, ENUM_SERVICE_STATUS_PROCESSW,
    ENUM_SERVICE_TYPE, QUERY_SERVICE_CONFIGW, SC_ENUM_PROCESS_INFO, SC_MANAGER_CONNECT,
    SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP,
    SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_ERROR, SERVICE_FILE_SYSTEM_DRIVER,
    SERVICE_KERNEL_DRIVER, SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_START, SERVICE_START_TYPE, SERVICE_STATUS, SERVICE_STOP,
    SERVICE_WIN32,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_READ,
};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

/// Running GiMATE / GiMATE AI user-space process details.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GimateProcessInfo {
    pub pid: u32,
    pub name: String,
    pub memory_mb: f64,
    pub exe_path: Option<String>,
}

/// Detected GiMATE / Gigabyte Windows service details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GimateServiceInfo {
    pub name: String,
    pub display_name: String,
    pub state: String,
    pub start_type: String,
    pub binary_path: Option<String>,
    /// True if this is a kernel/WMI/ACPI driver that MUST NEVER be disabled.
    pub is_kernel_or_wmi_critical: bool,
}

/// Detected GiMATE / Gigabyte Scheduled Task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GimateTaskInfo {
    pub task_full_path: String,
    pub state: String,
    pub command: Option<String>,
    pub is_autopin_related: bool,
}

/// Detected Registry `Run` autostart entry for GiMATE.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GimateRunEntry {
    /// `"HKCU"` or `"HKLM"`.
    pub hive: String,
    pub key_path: String,
    pub value_name: String,
    pub command: String,
}

/// Inspection result for a `LayoutModification.xml` (or `.json`) taskbar layout template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutXmlFinding {
    pub path: String,
    pub exists: bool,
    pub contains_gimate_pin: bool,
    pub matched_entries: Vec<String>,
    pub readable: bool,
}

/// Complete read-only audit of GiMATE's footprint and taskbar auto-pin vectors on this machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GimateAudit {
    pub is_admin: bool,
    pub installed: bool,
    pub install_dirs: Vec<String>,
    pub running_processes: Vec<GimateProcessInfo>,
    pub total_ram_mb: f64,
    pub services: Vec<GimateServiceInfo>,
    pub scheduled_tasks: Vec<GimateTaskInfo>,
    pub registry_run_entries: Vec<GimateRunEntry>,
    pub startup_shortcuts: Vec<String>,
    pub taskbar_pinned_shortcuts: Vec<String>,
    pub layout_xml_findings: Vec<LayoutXmlFinding>,
    /// Human-readable French summary of detected taskbar auto-pin root causes.
    pub autopin_sources_summary: Vec<String>,
    /// True if GigaHelper has a saved `gimate_restore_state.json` ready for 1-click Restore.
    pub has_saved_restore_state: bool,
}

/// Report returned by `unpin_gimate_permanently(dry_run)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnpinReport {
    pub dry_run: bool,
    pub requires_admin_for_full_cleanup: bool,
    pub backups_created: Vec<String>,
    pub xml_files_cleaned: Vec<String>,
    pub taskbar_shortcuts_removed: Vec<String>,
    pub autopin_tasks_disabled: Vec<String>,
    pub autopin_run_entries_disabled: Vec<String>,
    pub startup_shortcuts_removed: Vec<String>,
    pub actions_taken: Vec<String>,
    pub warnings: Vec<String>,
}

/// Report returned by `set_gimate_services_disabled(disable)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceToggleReport {
    pub disabled_mode: bool,
    pub requires_admin: bool,
    pub backup_state_path: String,
    pub services_changed: Vec<String>,
    pub tasks_changed: Vec<String>,
    pub run_entries_changed: Vec<String>,
    pub processes_terminated: Vec<String>,
    pub preserved_critical_items: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SavedGimateRestoreState {
    /// Service name -> original Win32 start_type (`2` = Auto, `3` = Manual, `4` = Disabled) & `was_running`.
    services: HashMap<String, SavedServiceState>,
    /// Scheduled task full path -> was enabled before GigaHelper disabled it.
    scheduled_tasks: Vec<String>,
    /// Registry Run entries removed so they can be re-created on Restore.
    run_entries: Vec<GimateRunEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedServiceState {
    start_type_raw: u32,
    was_running: bool,
}

fn appdata_state_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("MyGiga")
    } else {
        std::env::temp_dir().join("MyGiga")
    }
}

fn legacy_appdata_state_dir() -> Option<PathBuf> {
    std::env::var("APPDATA")
        .ok()
        .map(|appdata| PathBuf::from(appdata).join("GigaHelperA16"))
}

fn restore_state_file_path() -> PathBuf {
    appdata_state_dir().join("gimate_restore_state.json")
}

fn has_restore_state_on_disk() -> bool {
    restore_state_file_path().is_file()
        || legacy_appdata_state_dir().is_some_and(|d| d.join("gimate_restore_state.json").is_file())
}

/// Identifies whether a string (process name, path, XML pin, service, task, Run entry) refers
/// to Gigabyte's GiMATE / Control Center / GiMATE AI background software suite on the A16.
///
/// Verified against live `GA6CVH` host inventory (`docs/HARDWARE_SPEC.md` Section 6):
/// - MSIX `GiMATE_1mmjbktjj1mkp!App` (`GiMATE_26.904.1.0_x64__1mmjbktjj1mkp`)
/// - `C:\Program Files\GIGABYTE\Control Center\**` (`GCC.exe`, `GimateServiceHelper.exe`, `OSDwindow.exe`,
///   `GprocSrvc.exe`, `Gbt.GpuPowerGear.Service.exe`, `Gbt.GpuPowerGear.Proxy.exe`)
/// - `C:\Program Files\GIGABYTE\AudioCaptureService\**` (`AudioCaptureService.exe`)
/// - `C:\Program Files\GIGABYTE\GiMATE_ai\**` & `GiMATECoder\**`
/// - Strictly excludes Intel Graphics Command Center (`OneApp.IGCC.WinService` / `igcc`).
pub fn is_gimate_identifier(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("igcc") || lower.contains("oneapp.igcc") {
        return false;
    }
    lower.contains("gimate")
        || lower.contains(r"gigabyte\control center")
        || lower.contains(r"gigabyte\gigabyte control center")
        || lower.contains(r"gigabyte\audiocaptureservice")
        || lower.contains("gbt.gpupowergear")
        || lower.contains("gprocsrvc")
        || lower.contains("gccosd")
        || lower.contains("gbtpgosd")
        || lower.contains("osdwindow.exe")
        || lower.contains(r"\gcc.exe")
        || lower == "gcc.exe"
}

/// Identifies whether an XML/JSON taskbar pin entry pins GiMATE or Gigabyte Control Center.
pub fn is_gimate_pin_entry(text: &str) -> bool {
    if is_gimate_identifier(text) {
        return true;
    }
    let lower = text.to_ascii_lowercase();
    lower.contains(r"\gigabyte\") || lower.contains("gigabyte.")
}

/// Identifies whether a Gigabyte/GiMATE service or binary is a critical kernel/WMI/ACPI driver
/// (specifically `WmiAcpi`, `wmiacpi.sys`, `C:\Windows\SysWOW64\acpimof.dll`, or any kernel driver)
/// that `a16-hw` depends on and MUST NEVER be stopped or disabled.
pub fn is_critical_wmi_or_kernel_component(
    service_name: &str,
    display_name: &str,
    binary_path: &str,
    is_kernel_driver_type: bool,
) -> bool {
    if is_kernel_driver_type {
        return true;
    }
    let combined = format!(
        "{} {} {}",
        service_name.to_ascii_lowercase(),
        display_name.to_ascii_lowercase(),
        binary_path.to_ascii_lowercase()
    );
    combined.contains(".sys")
        || combined.contains("wmiacpi")
        || combined.contains("acpimof")
        || combined.contains("gb_wmi")
        || combined.contains("acpibridge")
        || combined.contains("winring0")
        || combined.contains("inpout")
        || combined.contains("eneio")
        || combined.contains("acpidrv")
}

/// Checks whether a binary `.lnk` shortcut file targets or references GiMATE (checking filename,
/// ASCII strings, and UTF-16LE embedded target path inside the `.lnk` binary payload).
pub fn shortcut_file_references_gimate(path: &Path) -> bool {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if is_gimate_identifier(name) {
            return true;
        }
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    // Check ASCII substring
    let ascii_lossy = String::from_utf8_lossy(&bytes);
    if is_gimate_identifier(&ascii_lossy) {
        return true;
    }
    // Check UTF-16LE (both even and odd byte alignments inside .lnk structures!)
    for offset in [0usize, 1usize] {
        if bytes.len() > offset + 2 {
            let (pairs, _) = bytes[offset..].as_chunks::<2>();
            let u16s: Vec<u16> = pairs.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
            let wide_str = String::from_utf16_lossy(&u16s);
            if is_gimate_identifier(&wide_str) {
                return true;
            }
        }
    }
    false
}

/// Pure function that strips all GiMATE taskbar pin elements (`<taskbar:DesktopApp .../>`,
/// `<taskbar:UWA .../>`, `<start:DesktopApplicationTile .../>`, etc.) from a Windows
/// `LayoutModification.xml` string while preserving formatting, XML headers, and all other pinned apps!
///
/// Returns `(cleaned_xml, removed_entries)`. If no GiMATE pins exist, `cleaned_xml == xml_content`
/// and `removed_entries` is empty.
pub fn strip_gimate_from_layout_xml(xml_content: &str) -> (String, Vec<String>) {
    let mut removed = Vec::new();
    let mut output = String::with_capacity(xml_content.len());
    let mut cursor = 0usize;
    let bytes = xml_content.as_bytes();

    while cursor < bytes.len() {
        // Find next '<'
        let Some(rel_lt) = xml_content[cursor..].find('<') else {
            output.push_str(&xml_content[cursor..]);
            break;
        };
        let tag_start = cursor + rel_lt;

        // Ignore comments `<!-- ... -->`, declarations `<? ... ?>`, or closing tags `</...>`
        let after_lt = &xml_content[tag_start..];
        if after_lt.starts_with("<!--") || after_lt.starts_with("<?") || after_lt.starts_with("</")
        {
            let step = after_lt.find('>').map(|p| p + 1).unwrap_or(1);
            output.push_str(&xml_content[cursor..tag_start + step]);
            cursor = tag_start + step;
            continue;
        }

        // Find matching '>' of this opening/self-closing tag
        let Some(rel_gt) = after_lt.find('>') else {
            output.push_str(&xml_content[cursor..]);
            break;
        };
        let open_tag_end = tag_start + rel_gt + 1;
        let open_tag_str = &xml_content[tag_start..open_tag_end];

        // Extract tag name (e.g. `taskbar:DesktopApp`)
        let tag_name_slice = &open_tag_str[1..open_tag_str.len() - 1].trim_start();
        let tag_name_end = tag_name_slice
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(tag_name_slice.len());
        let tag_name = &tag_name_slice[..tag_name_end];

        let is_pin_leaf_tag = tag_name.eq_ignore_ascii_case("taskbar:DesktopApp")
            || tag_name.eq_ignore_ascii_case("taskbar:UWA")
            || tag_name.eq_ignore_ascii_case("DesktopApp")
            || tag_name.eq_ignore_ascii_case("start:DesktopApplicationTile")
            || tag_name.eq_ignore_ascii_case("taskbar:TaskbarPin");

        let is_self_closing = open_tag_str.trim_end().ends_with("/>");

        if is_pin_leaf_tag {
            let full_elem_end = if is_self_closing {
                open_tag_end
            } else {
                let close_marker = format!("</{tag_name}>");
                if let Some(rel_close) = xml_content[open_tag_end..].find(&close_marker) {
                    open_tag_end + rel_close + close_marker.len()
                } else {
                    open_tag_end
                }
            };

            let full_elem = &xml_content[tag_start..full_elem_end];
            if is_gimate_pin_entry(full_elem) {
                removed.push(full_elem.trim().to_string());

                // Also trim horizontal indentation before `<taskbar:...` and trailing `\r?\n` on the same line
                let prefix_before_tag = &xml_content[cursor..tag_start];
                if let Some(last_nl) = prefix_before_tag.rfind('\n') {
                    let indent = &prefix_before_tag[last_nl + 1..];
                    if indent.chars().all(|c| c == ' ' || c == '\t') {
                        output.push_str(&prefix_before_tag[..=last_nl]);
                    } else {
                        output.push_str(prefix_before_tag);
                    }
                } else if prefix_before_tag.chars().all(|c| c == ' ' || c == '\t') {
                    // Beginning of file whitespace only
                } else {
                    output.push_str(prefix_before_tag);
                }

                let mut next_pos = full_elem_end;
                let rest = &xml_content[next_pos..];
                if rest.starts_with("\r\n") {
                    next_pos += 2;
                } else if rest.starts_with('\n') {
                    next_pos += 1;
                }
                cursor = next_pos;
                continue;
            }
        }

        output.push_str(&xml_content[cursor..open_tag_end]);
        cursor = open_tag_end;
    }

    if removed.is_empty() {
        (xml_content.to_string(), removed)
    } else {
        (output, removed)
    }
}

/// Pure function that strips GiMATE entries from Windows 11 `LayoutModification.json` (`pinnedList` / `primaryOEMPins`).
pub fn strip_gimate_from_layout_json(json_content: &str) -> (String, Vec<String>) {
    let Ok(mut root) = serde_json::from_str::<serde_json::Value>(json_content) else {
        return (json_content.to_string(), Vec::new());
    };
    let mut removed = Vec::new();
    if let Some(obj) = root.as_object_mut() {
        for key in ["pinnedList", "primaryOEMPins", "secondaryOEMPins"] {
            if let Some(arr) = obj.get_mut(key).and_then(|v| v.as_array_mut()) {
                arr.retain(|item| {
                    let s = item.to_string();
                    if is_gimate_pin_entry(&s) {
                        removed.push(s);
                        false
                    } else {
                        true
                    }
                });
            }
        }
    }
    if removed.is_empty() {
        (json_content.to_string(), removed)
    } else {
        let formatted =
            serde_json::to_string_pretty(&root).unwrap_or_else(|_| json_content.to_string());
        (formatted, removed)
    }
}

/// Safely creates an original `.bak` backup of `layout_path` (`.xml` or `.json`, preserving any
/// existing `.gigahelper.bak` so repeated runs never overwrite the pristine factory backup!) and
/// writes the stripped content. Supports `dry_run` mode and arbitrary paths for unit testing!
pub fn clean_layout_xml_file(
    layout_path: &Path,
    dry_run: bool,
) -> Result<Option<(PathBuf, Vec<String>)>> {
    if !layout_path.exists() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(layout_path)?;
    let is_json = layout_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let (cleaned, removed) = if is_json {
        strip_gimate_from_layout_json(&content)
    } else {
        strip_gimate_from_layout_xml(&content)
    };
    if removed.is_empty() {
        return Ok(None);
    }

    let file_name = layout_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("LayoutModification.xml");
    let bak_path = layout_path.with_file_name(format!("{file_name}.bak"));

    if !dry_run {
        if !bak_path.exists() {
            std::fs::copy(layout_path, &bak_path)?;
        }
        std::fs::write(layout_path, cleaned.as_bytes())?;
    }

    Ok(Some((bak_path, removed)))
}

fn candidate_layout_xml_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let file_names = [
        "LayoutModification.xml",
        "LayoutModification.json",
        "DefaultLayouts.xml",
    ];
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let shell_dir = PathBuf::from(local_app_data)
            .join("Microsoft")
            .join("Windows")
            .join("Shell");
        for name in file_names {
            let p = shell_dir.join(name);
            if name == "LayoutModification.xml" || p.exists() {
                paths.push(p);
            }
        }
    }
    let default_shell_dir =
        PathBuf::from(r"C:\Users\Default\AppData\Local\Microsoft\Windows\Shell");
    for name in file_names {
        let p = default_shell_dir.join(name);
        if name == "LayoutModification.xml" || p.exists() {
            paths.push(p);
        }
    }
    let oem_taskbar_xml = PathBuf::from(r"C:\Windows\OEM\TaskbarLayoutModification.xml");
    if oem_taskbar_xml.exists() {
        paths.push(oem_taskbar_xml);
    }
    paths
}

fn scan_install_dirs() -> Vec<String> {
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
    // Check MSIX user package data dir (`%LOCALAPPDATA%\Packages\GiMATE_*`)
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

fn scan_gimate_processes(install_dirs: &[String]) -> Vec<GimateProcessInfo> {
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

fn scan_gimate_services() -> Vec<GimateServiceInfo> {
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
            windows::Win32::System::Services::SERVICE_STATE_ALL,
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
                windows::Win32::System::Services::SERVICE_STATE_ALL,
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

                    // Query binary path + start type for services mentioning GiMATE or GIGABYTE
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

fn scan_all_gimate_run_entries() -> Vec<GimateRunEntry> {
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

/// Decodes console output from `schtasks.exe` cleanly across both UTF-8 and Windows OEM CP850
/// (e.g. on French Windows so `"Prêt"` / `"Désactivé"` decode cleanly without truncation).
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

fn is_task_state_disabled(state: &str) -> bool {
    let lower = state.to_ascii_lowercase();
    lower.contains("disabled") || lower.contains("sactiv")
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
        // Parse quoted CSV fields: `"HostName","TaskName","Next Run Time","Status",...,"Task To Run",...`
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
        // Specifically `\GimateServiceHelper` (60s LiveUpdate/package re-register watchdog),
        // `\GiMATE Service` (`GCC.exe -h`), and any explicit pin/taskbar/layout task drive auto-pinning,
        // while `\AI` (`GiMATE_ai.exe`) and `GiMATECoder` are AI bloat tasks disabled by service toggle.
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

fn scan_gimate_scheduled_tasks() -> Vec<GimateTaskInfo> {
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

fn scan_startup_shortcuts() -> Vec<String> {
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

fn scan_taskbar_pinned_shortcuts() -> Vec<String> {
    user_taskbar_pinned_dir()
        .map(|d| scan_shortcuts_in_dir(&d))
        .unwrap_or_default()
}

fn inspect_layout_xml_files() -> Vec<LayoutXmlFinding> {
    let mut findings = Vec::new();
    for path in candidate_layout_xml_paths() {
        let path_str = path.to_string_lossy().to_string();
        if !path.exists() {
            findings.push(LayoutXmlFinding {
                path: path_str,
                exists: false,
                contains_gimate_pin: false,
                matched_entries: Vec::new(),
                readable: true,
            });
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(content) => {
                let is_json = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"));
                let (_, removed) = if is_json {
                    strip_gimate_from_layout_json(&content)
                } else {
                    strip_gimate_from_layout_xml(&content)
                };
                findings.push(LayoutXmlFinding {
                    path: path_str,
                    exists: true,
                    contains_gimate_pin: !removed.is_empty(),
                    matched_entries: removed,
                    readable: true,
                });
            }
            Err(_) => {
                findings.push(LayoutXmlFinding {
                    path: path_str,
                    exists: true,
                    contains_gimate_pin: false,
                    matched_entries: Vec::new(),
                    readable: false,
                });
            }
        }
    }
    findings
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

/// Permanently stops GiMATE from re-pinning itself to the Windows 11 taskbar!
///
/// - When `dry_run == true`: performs ZERO filesystem, task, or registry modifications and returns
///   the exact preview report of everything that would be backed up and cleaned.
/// - When `dry_run == false`: creates `.gigahelper.bak` backups first, strips GiMATE pin entries
///   from `LayoutModification.xml` files, removes pinned taskbar/startup `.lnk` files (backing them
///   up under `%APPDATA%\GigaHelperA16\backups`), disables GiMATE auto-pin scheduled tasks & `Run`
///   helpers, and notifies the Windows Shell.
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

    // 1. Strip GiMATE from LayoutModification.xml files (with .gigahelper.bak backup first!)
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

    // 2. Remove pinned Taskbar GiMATE .lnk files (after copying backup to %APPDATA%\GigaHelperA16\backups)
    let backup_dir = appdata_state_dir().join("backups");
    for lnk_str in scan_taskbar_pinned_shortcuts() {
        let lnk_path = PathBuf::from(&lnk_str);
        if dry_run {
            report.taskbar_shortcuts_removed.push(lnk_str.clone());
            report.actions_taken.push(format!(
                "[DRY-RUN] Suppression du raccourci barre des tâches {}",
                lnk_str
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
                        .push(format!("Raccourci épinglé supprimé : {}", lnk_str));
                }
                Err(e) => report
                    .warnings
                    .push(format!("Échec suppression {}: {e}", lnk_str)),
            }
        }
    }

    // 3. Remove Startup folder GiMATE shortcuts (with backup)
    for lnk_str in scan_startup_shortcuts() {
        let lnk_path = PathBuf::from(&lnk_str);
        let needs_admin = lnk_str.to_ascii_lowercase().contains(r"c:\programdata\");
        if needs_admin && !is_admin {
            report.requires_admin_for_full_cleanup = true;
            report.warnings.push(format!(
                "Mode Admin requis pour retirer le raccourci système {}",
                lnk_str
            ));
            continue;
        }
        if dry_run {
            report.startup_shortcuts_removed.push(lnk_str.clone());
            report.actions_taken.push(format!(
                "[DRY-RUN] Retrait du raccourci Démarrage {}",
                lnk_str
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
                    .push(format!("Raccourci Démarrage retiré : {}", lnk_str));
            }
        }
    }

    // 4. Stop running `GimateServiceHelper.exe` (user-session 60s LiveUpdate watchdog) so it cannot
    // re-register `GiMATE_1mmjbktjj1mkp` or recreate `\GimateServiceHelper`!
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

    // 5. Disable GiMATE auto-pin scheduled tasks (`\GimateServiceHelper`, `\GiMATE Service`, etc.)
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

    // 5. Disable Registry Run autostart entries that specifically re-launch GiMATE / auto-pinner on login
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
                .push(format!("[DRY-RUN] Suppression clé Run {}", label));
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
                .push(format!("Entrée de démarrage retirée : {}", label));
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
/// background services, scheduled tasks, and processes — saving prior state to JSON so 1-click
/// **Restaurer GiMATE** restores everything cleanly, while NEVER disabling kernel/WMI/ACPI drivers!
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

        // 0. CRITICAL (`docs/HARDWARE_SPEC.md` 6.2.3): Terminate `GimateServiceHelper.exe` FIRST
        // so its self-healing `Form1::Check_Task()` watchdog cannot interfere while disabling tasks!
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

        // 1. Stop & disable non-critical user-space GiMATE services (preserving kernel/WMI drivers!)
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
                    // Only disable services that are specifically GiMATE user-space services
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
                        // Record original state once before disabling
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

        // 2. Disable GiMATE scheduled tasks (NEVER delete, because GimateServiceHelper recreates deleted tasks!)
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

        // 3. Remove GiMATE Run entries (saved for Restore)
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

        // 4. Terminate remaining running user-space GiMATE / Control Center / GiMATE AI bloat processes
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
        // RESTORE GiMATE from saved JSON state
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
                                .push(format!("{} -> Restauré", svc_name));
                        }
                        if saved.was_running {
                            let _ = windows::Win32::System::Services::StartServiceW(hsvc, None);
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
                        .push(format!("{} -> Réactivée", task_path));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn new(prefix: &str) -> Self {
            let id = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
            let dir = std::env::temp_dir().join(format!(
                "a16_perf_test_{}_{}_{}",
                prefix,
                std::process::id(),
                id
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const SAMPLE_OEM_LAYOUT_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<LayoutModificationTemplate
    xmlns="http://schemas.microsoft.com/Start/2014/LayoutModification"
    xmlns:defaultlayout="http://schemas.microsoft.com/Start/2014/FullDefaultLayout"
    xmlns:start="http://schemas.microsoft.com/Start/2014/StartLayout"
    xmlns:taskbar="http://schemas.microsoft.com/Start/2014/TaskbarLayout"
    Version="1">
  <CustomTaskbarLayoutCollection PinListPlacement="Replace">
    <defaultlayout:TaskbarLayout>
      <taskbar:TaskbarPinList>
        <taskbar:DesktopApp DesktopApplicationID="MSEdge"/>
        <taskbar:DesktopApp DesktopApplicationLinkPath="%ALLUSERSPROFILE%\Microsoft\Windows\Start Menu\Programs\GIGABYTE\GiMATE.lnk"/>
        <taskbar:UWA AppUserModelID="Microsoft.WindowsStore_8wekyb3d8bbwe!App"/>
        <taskbar:DesktopApp DesktopApplicationID="GIGABYTE.GiMATE.AI">
        </taskbar:DesktopApp>
        <taskbar:DesktopApp DesktopApplicationLinkPath="%APPDATA%\Microsoft\Windows\Start Menu\Programs\System Tools\File Explorer.lnk"/>
      </taskbar:TaskbarPinList>
    </defaultlayout:TaskbarLayout>
  </CustomTaskbarLayoutCollection>
</LayoutModificationTemplate>
"#;

    #[test]
    fn strip_gimate_from_layout_xml_removes_only_gimate_and_is_idempotent() {
        let (cleaned, removed) = strip_gimate_from_layout_xml(SAMPLE_OEM_LAYOUT_XML);
        assert_eq!(removed.len(), 2, "Should strip both GiMATE pin elements");
        assert!(!cleaned.to_ascii_lowercase().contains("gimate"));
        // Must preserve Edge, Store, File Explorer, and XML root/header!
        assert!(cleaned.contains(r#"<?xml version="1.0" encoding="utf-8"?>"#));
        assert!(cleaned.contains(r#"DesktopApplicationID="MSEdge""#));
        assert!(cleaned.contains(r#"Microsoft.WindowsStore_8wekyb3d8bbwe!App"#));
        assert!(cleaned.contains(r#"File Explorer.lnk"#));
        assert!(cleaned.contains("</LayoutModificationTemplate>"));

        // Second pass must be an exact no-op
        let (cleaned_twice, removed_twice) = strip_gimate_from_layout_xml(&cleaned);
        assert!(removed_twice.is_empty());
        assert_eq!(cleaned_twice, cleaned);
    }

    #[test]
    fn strip_gimate_from_win11_layout_json_preserves_other_pins() {
        let sample_json = r#"{
  "pinnedList": [
    { "desktopAppId": "MSEdge" },
    { "desktopAppLink": "%ALLUSERSPROFILE%\\Microsoft\\Windows\\Start Menu\\Programs\\GIGABYTE\\GiMATE.lnk" },
    { "packagedAppId": "Microsoft.WindowsStore_8wekyb3d8bbwe!App" }
  ]
}"#;
        let (cleaned, removed) = strip_gimate_from_layout_json(sample_json);
        assert_eq!(removed.len(), 1);
        assert!(!cleaned.to_ascii_lowercase().contains("gimate"));
        assert!(cleaned.contains("MSEdge"));
        assert!(cleaned.contains("Microsoft.WindowsStore_8wekyb3d8bbwe!App"));
    }

    #[test]
    fn clean_layout_xml_file_respects_dry_run_and_preserves_original_backup() {
        let tmp = TempTestDir::new("layout_xml");
        let xml_path = tmp.0.join("LayoutModification.xml");
        std::fs::write(&xml_path, SAMPLE_OEM_LAYOUT_XML).unwrap();

        // 1. Dry-run must NOT touch original file or write .bak
        let dry_res = clean_layout_xml_file(&xml_path, true).unwrap();
        let (expected_bak, dry_removed) = dry_res.expect("should find GiMATE entries");
        assert_eq!(dry_removed.len(), 2);
        assert!(!expected_bak.exists(), "dry_run must not create .bak file");
        assert_eq!(
            std::fs::read_to_string(&xml_path).unwrap(),
            SAMPLE_OEM_LAYOUT_XML
        );

        // 2. Real run on temp file creates .gigahelper.bak and cleans XML
        let live_res = clean_layout_xml_file(&xml_path, false).unwrap();
        let (bak_path, removed) = live_res.expect("should clean GiMATE entries");
        assert_eq!(removed.len(), 2);
        assert!(bak_path.exists(), "backup file must exist");
        assert_eq!(
            std::fs::read_to_string(&bak_path).unwrap(),
            SAMPLE_OEM_LAYOUT_XML,
            ".gigahelper.bak must preserve exact pristine factory XML"
        );
        let cleaned_disk = std::fs::read_to_string(&xml_path).unwrap();
        assert!(!cleaned_disk.to_ascii_lowercase().contains("gimate"));

        // 3. Simulate GiMATE update re-injecting a pin: re-cleaning must NOT overwrite pristine .bak!
        let mut reinjected = cleaned_disk.clone();
        reinjected.push_str("\n<taskbar:DesktopApp DesktopApplicationID=\"GiMATE.Reinjected\"/>\n");
        std::fs::write(&xml_path, &reinjected).unwrap();

        let second_clean = clean_layout_xml_file(&xml_path, false).unwrap();
        assert!(second_clean.is_some());
        assert_eq!(
            std::fs::read_to_string(&bak_path).unwrap(),
            SAMPLE_OEM_LAYOUT_XML,
            "Original factory .bak must never be clobbered by subsequent runs"
        );
    }

    #[test]
    fn shortcut_binary_utf16le_gimate_detection() {
        let tmp = TempTestDir::new("lnk_detect");
        let disguised_lnk = tmp.0.join("PinnedHelper.lnk");
        // Embed odd-offset UTF-16LE target path inside simulated .lnk binary header
        let mut bytes = vec![0x4C, 0x00, 0x00, 0x00, 0xFF];
        for code_unit in r"C:\Program Files\GIGABYTE\GiMATE\GiMATE.exe".encode_utf16() {
            bytes.extend_from_slice(&code_unit.to_le_bytes());
        }
        std::fs::write(&disguised_lnk, &bytes).unwrap();
        assert!(shortcut_file_references_gimate(&disguised_lnk));

        let benign_lnk = tmp.0.join("Firefox.lnk");
        let mut benign_bytes = vec![0x4C, 0x00, 0x00, 0x00];
        for code_unit in r"C:\Program Files\Mozilla Firefox\firefox.exe".encode_utf16() {
            benign_bytes.extend_from_slice(&code_unit.to_le_bytes());
        }
        std::fs::write(&benign_lnk, &benign_bytes).unwrap();
        assert!(!shortcut_file_references_gimate(&benign_lnk));
    }

    #[test]
    fn strip_gimate_from_real_ga6cvh_uwa_layout_xml() {
        let real_host_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<LayoutModificationTemplate xmlns:defaultlayout="http://schemas.microsoft.com/Start/2014/FullDefaultLayout" xmlns:taskbar="http://schemas.microsoft.com/Start/2014/TaskbarLayout" Version="1" xmlns="http://schemas.microsoft.com/Start/2014/LayoutModification">
  <CustomTaskbarLayoutCollection PinListPlacement="Append">
    <defaultlayout:TaskbarLayout>
      <taskbar:TaskbarPinList>
        <taskbar:UWA AppUserModelID="GiMATE_1mmjbktjj1mkp!App" />
      </taskbar:TaskbarPinList>
    </defaultlayout:TaskbarLayout>
  </CustomTaskbarLayoutCollection>
</LayoutModificationTemplate>"#;
        let (cleaned, removed) = strip_gimate_from_layout_xml(real_host_xml);
        assert_eq!(
            removed,
            vec![r#"<taskbar:UWA AppUserModelID="GiMATE_1mmjbktjj1mkp!App" />"#]
        );
        assert!(!cleaned.to_ascii_lowercase().contains("gimate"));
        assert!(cleaned.contains("<taskbar:TaskbarPinList>"));
        assert!(cleaned.contains("</taskbar:TaskbarPinList>"));
        assert!(cleaned.contains("</LayoutModificationTemplate>"));
    }

    #[test]
    fn critical_wmi_and_kernel_drivers_are_never_flagged_disableable() {
        assert!(is_critical_wmi_or_kernel_component(
            "WmiAcpi",
            "Microsoft Windows Management Interface for ACPI",
            r"C:\Windows\System32\drivers\wmiacpi.sys",
            true
        ));
        assert!(is_critical_wmi_or_kernel_component(
            "WmiAcpiMof",
            "ACPI MOF Resource",
            r"C:\Windows\SysWOW64\acpimof.dll",
            false
        ));
        assert!(is_critical_wmi_or_kernel_component(
            "AcpiBridge",
            "GIGABYTE ACPI Bridge",
            r"C:\Windows\System32\drivers\acpibridge.sys",
            false
        ));
        // Real GA6CVH user-space Gigabyte bloat services MUST be toggleable (non-critical)
        assert!(!is_critical_wmi_or_kernel_component(
            "Gbt.GpuPowerGear.Service",
            "GIGABYTE PowerGear Service",
            r"C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\PgSvc\Gbt.GpuPowerGear.Service.exe",
            false
        ));
        assert!(!is_critical_wmi_or_kernel_component(
            "GprocSrvc",
            "GIGABYTE GPROC SERVICE",
            r#""C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\GprocSrvc.exe""#,
            false
        ));
        // Intel Graphics Command Center must NOT be misidentified as GiMATE
        assert!(!is_gimate_identifier(
            r"C:\WINDOWS\System32\DriverStore\FileRepository\igcc_dch.inf\OneApp.IGCC.WinService.exe"
        ));
    }

    #[test]
    fn schtasks_csv_parser_extracts_gimate_autopin_tasks() {
        let csv = concat!(
            "\"A16-PC\",\"\\Microsoft\\Windows\\Defrag\\ScheduledDefrag\",\"N/A\",\"Ready\",\"Interactive\",\"0\",\"0\",\"SYSTEM\",\"C:\\Windows\\system32\\defrag.exe\"\n",
            "\"A16-PC\",\"\\GIGABYTE\\GiMATE_TaskbarPin\",\"At logon\",\"Ready\",\"Interactive\",\"0\",\"0\",\"SYSTEM\",\"C:\\Program Files\\GIGABYTE\\GiMATE\\PinHelper.exe --pin\"\n"
        );
        let parsed = parse_schtasks_csv_for_gimate(csv);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].task_full_path, r"\GIGABYTE\GiMATE_TaskbarPin");
        assert_eq!(parsed[0].state, "Ready");
        assert!(parsed[0].is_autopin_related);

        // Also test exact French GA6CVH schtasks lines with unescaped inner quotes
        let ga6cvh_csv = concat!(
            "\"GIGABYTE-A16\",\"\\AI\",\"N/A\",\"Prêt\",\"Interactif /Arrière-plan\",\"20/12/2026 00:42:40\",\"-2147024894\",\"LAPTOP\\user\",\"\"C:\\Program Files\\GIGABYTE\\GiMATE_ai\\GiMATE_ai.exe\" \",\"N/A\"\n",
            "\"GIGABYTE-A16\",\"\\GiMATE Service\",\"N/A\",\"Prêt\",\"Interactif /Arrière-plan\",\"30/11/1999 00:00:00\",\"267011\",\"N/A\",\"\"C:\\Program Files\\GIGABYTE\\Control Center\\GCC.exe\" -h\",\"C:\\Program Files\\GIGABYTE\\Control Center\\\"\n",
            "\"GIGABYTE-A16\",\"\\GimateServiceHelper\",\"N/A\",\"En cours\",\"Interactive uniquement\",\"20/12/2026 00:42:40\",\"267009\",\"N/A\",\"\"C:\\Program Files\\GIGABYTE\\Control Center\\GimateServiceHelper.exe\" \",\"N/A\"\n",
            "\"GIGABYTE-A16\",\"\\MyAIService\\RecoverOnWake\",\"N/A\",\"Prêt\",\"Interactif /Arrière-plan\",\"20/12/2026 01:13:20\",\"1\",\"GIGABYTE-A16\\aurel\",\"\"C:\\WINDOWS\\System32\\cmd.exe\" /c \"\"C:\\Program Files\\GIGABYTE\\GiMATECoder\\wake_recover.bat\"\"\",\"N/A\"\n"
        );
        let parsed_ga6 = parse_schtasks_csv_for_gimate(ga6cvh_csv);
        assert_eq!(parsed_ga6.len(), 4);
        assert!(!parsed_ga6[0].is_autopin_related); // \AI
        assert!(parsed_ga6[1].is_autopin_related); // \GiMATE Service
        assert!(parsed_ga6[2].is_autopin_related); // \GimateServiceHelper
        assert!(!parsed_ga6[3].is_autopin_related); // \MyAIService\RecoverOnWake
    }

    #[test]
    fn live_readonly_audit_and_dry_run_unpin() {
        let audit = audit_gimate();
        println!(
            "Live GiMATE Audit: installed={}, total_ram_mb={}, procs={:?}, services={:?}, tasks={:?}, runs={:?}, taskbar_lnks={:?}, xml={:?}",
            audit.installed,
            audit.total_ram_mb,
            audit.running_processes,
            audit.services,
            audit.scheduled_tasks,
            audit.registry_run_entries,
            audit.taskbar_pinned_shortcuts,
            audit.layout_xml_findings
        );
        let json = serde_json::to_string(&audit).expect("GimateAudit JSON serialize");
        let _roundtrip: GimateAudit = serde_json::from_str(&json).expect("GimateAudit deserialize");

        // Strictly dry_run = true (zero side effects!)
        let dry_report = unpin_gimate_permanently(true).expect("dry_run unpin should succeed");
        assert!(dry_report.dry_run);
        println!("Live GiMATE Dry-Run Unpin Report: {dry_report:?}");
    }
}
