//! GiMATE taskbar auto-pin solver and user-space bloat suppressor (`mygigacore::perf::gimate`).
//!
//! Permanently prevents Gigabyte GiMATE's persistent Windows 11 taskbar auto-pinning by auditing
//! and safely cleaning `LayoutModification.xml` / `.json` with `.bak` backups, disabling GiMATE
//! auto-pin scheduled tasks / startup helpers, and enabling 1-click reversible disabling and
//! restoration of user-space GiMATE services while strictly preserving kernel WMI/ACPI drivers.

mod actions;
mod layout;
mod scanner;

pub use actions::{set_gimate_services_disabled, unpin_gimate_permanently};
pub use layout::{
    clean_layout_xml_file, strip_gimate_from_layout_json, strip_gimate_from_layout_xml,
};
pub use scanner::{audit_gimate, parse_schtasks_csv_for_gimate};

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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
    pub autopin_sources_summary: Vec<String>,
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

pub(super) fn appdata_state_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("MyGiga")
    } else {
        std::env::temp_dir().join("MyGiga")
    }
}

pub(super) fn legacy_appdata_state_dir() -> Option<PathBuf> {
    std::env::var("APPDATA")
        .ok()
        .map(|appdata| PathBuf::from(appdata).join("GigaHelperA16"))
}

pub(super) fn restore_state_file_path() -> PathBuf {
    appdata_state_dir().join("gimate_restore_state.json")
}

pub(super) fn has_restore_state_on_disk() -> bool {
    restore_state_file_path().is_file()
        || legacy_appdata_state_dir().is_some_and(|d| d.join("gimate_restore_state.json").is_file())
}

/// Identifies whether a string (process name, path, XML pin, service, task, Run entry) refers
/// to Gigabyte's GiMATE / Control Center / GiMATE AI background software suite on the A16.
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
/// (`WmiAcpi`, `wmiacpi.sys`, `C:\Windows\SysWOW64\acpimof.dll`) that MUST NEVER be stopped or disabled.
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

/// Checks whether a binary `.lnk` shortcut file targets or references GiMATE.
pub fn shortcut_file_references_gimate(path: &Path) -> bool {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if is_gimate_identifier(name) {
            return true;
        }
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let ascii_lossy = String::from_utf8_lossy(&bytes);
    if is_gimate_identifier(&ascii_lossy) {
        return true;
    }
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

pub(super) fn is_task_state_disabled(state: &str) -> bool {
    let lower = state.to_ascii_lowercase();
    lower.contains("disabled") || lower.contains("sactiv")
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
                "mygigacore_perf_test_{}_{}_{}",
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
        assert_eq!(removed.len(), 2);
        assert!(!cleaned.to_ascii_lowercase().contains("gimate"));
        assert!(cleaned.contains(r#"<?xml version="1.0" encoding="utf-8"?>"#));
        assert!(cleaned.contains(r#"DesktopApplicationID="MSEdge""#));
        assert!(cleaned.contains(r#"Microsoft.WindowsStore_8wekyb3d8bbwe!App"#));
        assert!(cleaned.contains(r#"File Explorer.lnk"#));
        assert!(cleaned.contains("</LayoutModificationTemplate>"));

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

        let dry_res = clean_layout_xml_file(&xml_path, true).unwrap();
        let (expected_bak, dry_removed) = dry_res.expect("should find GiMATE entries");
        assert_eq!(dry_removed.len(), 2);
        assert!(!expected_bak.exists());
        assert_eq!(
            std::fs::read_to_string(&xml_path).unwrap(),
            SAMPLE_OEM_LAYOUT_XML
        );

        let live_res = clean_layout_xml_file(&xml_path, false).unwrap();
        let (bak_path, removed) = live_res.expect("should clean GiMATE entries");
        assert_eq!(removed.len(), 2);
        assert!(bak_path.exists());
        assert_eq!(
            std::fs::read_to_string(&bak_path).unwrap(),
            SAMPLE_OEM_LAYOUT_XML
        );
        let cleaned_disk = std::fs::read_to_string(&xml_path).unwrap();
        assert!(!cleaned_disk.to_ascii_lowercase().contains("gimate"));

        let mut reinjected = cleaned_disk.clone();
        reinjected.push_str("\n<taskbar:DesktopApp DesktopApplicationID=\"GiMATE.Reinjected\"/>\n");
        std::fs::write(&xml_path, &reinjected).unwrap();

        let second_clean = clean_layout_xml_file(&xml_path, false).unwrap();
        assert!(second_clean.is_some());
        assert_eq!(
            std::fs::read_to_string(&bak_path).unwrap(),
            SAMPLE_OEM_LAYOUT_XML
        );
    }

    #[test]
    fn shortcut_binary_utf16le_gimate_detection() {
        let tmp = TempTestDir::new("lnk_detect");
        let disguised_lnk = tmp.0.join("PinnedHelper.lnk");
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

        let ga6cvh_csv = concat!(
            "\"GIGABYTE-A16\",\"\\AI\",\"N/A\",\"Prêt\",\"Interactif /Arrière-plan\",\"20/12/2026 00:42:40\",\"-2147024894\",\"LAPTOP\\user\",\"\"C:\\Program Files\\GIGABYTE\\GiMATE_ai\\GiMATE_ai.exe\" \",\"N/A\"\n",
            "\"GIGABYTE-A16\",\"\\GiMATE Service\",\"N/A\",\"Prêt\",\"Interactif /Arrière-plan\",\"30/11/1999 00:00:00\",\"267011\",\"N/A\",\"\"C:\\Program Files\\GIGABYTE\\Control Center\\GCC.exe\" -h\",\"C:\\Program Files\\GIGABYTE\\Control Center\\\"\n",
            "\"GIGABYTE-A16\",\"\\GimateServiceHelper\",\"N/A\",\"En cours\",\"Interactive uniquement\",\"20/12/2026 00:42:40\",\"267009\",\"N/A\",\"\"C:\\Program Files\\GIGABYTE\\Control Center\\GimateServiceHelper.exe\" \",\"N/A\"\n",
            "\"GIGABYTE-A16\",\"\\MyAIService\\RecoverOnWake\",\"N/A\",\"Prêt\",\"Interactif /Arrière-plan\",\"20/12/2026 01:13:20\",\"1\",\"GIGABYTE-A16\\aurel\",\"\"C:\\WINDOWS\\System32\\cmd.exe\" /c \"\"C:\\Program Files\\GIGABYTE\\GiMATECoder\\wake_recover.bat\"\"\",\"N/A\"\n"
        );
        let parsed_ga6 = parse_schtasks_csv_for_gimate(ga6cvh_csv);
        assert_eq!(parsed_ga6.len(), 4);
        assert!(!parsed_ga6[0].is_autopin_related);
        assert!(parsed_ga6[1].is_autopin_related);
        assert!(parsed_ga6[2].is_autopin_related);
        assert!(!parsed_ga6[3].is_autopin_related);
    }

    #[test]
    fn live_readonly_audit_and_dry_run_unpin() {
        let audit = audit_gimate();
        let json = serde_json::to_string(&audit).expect("GimateAudit JSON serialize");
        let _roundtrip: GimateAudit = serde_json::from_str(&json).expect("GimateAudit deserialize");

        let dry_report = unpin_gimate_permanently(true).expect("dry_run unpin should succeed");
        assert!(dry_report.dry_run);
    }
}
