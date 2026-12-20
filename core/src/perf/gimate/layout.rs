//! `.bak`-safe Windows 11 `LayoutModification.xml` and `LayoutModification.json` GiMATE pin
//! stripping and inspection utilities.

use super::{is_gimate_pin_entry, LayoutXmlFinding};
use crate::perf::Result;
use std::path::{Path, PathBuf};

/// Pure function that strips all GiMATE taskbar pin elements from a Windows `LayoutModification.xml`
/// string while preserving formatting, XML headers, and all other pinned applications.
pub fn strip_gimate_from_layout_xml(xml_content: &str) -> (String, Vec<String>) {
    let mut removed = Vec::new();
    let mut output = String::with_capacity(xml_content.len());
    let mut cursor = 0usize;
    let bytes = xml_content.as_bytes();

    while cursor < bytes.len() {
        let Some(rel_lt) = xml_content[cursor..].find('<') else {
            output.push_str(&xml_content[cursor..]);
            break;
        };
        let tag_start = cursor + rel_lt;

        let after_lt = &xml_content[tag_start..];
        if after_lt.starts_with("<!--") || after_lt.starts_with("<?") || after_lt.starts_with("</")
        {
            let step = after_lt.find('>').map(|p| p + 1).unwrap_or(1);
            output.push_str(&xml_content[cursor..tag_start + step]);
            cursor = tag_start + step;
            continue;
        }

        let Some(rel_gt) = after_lt.find('>') else {
            output.push_str(&xml_content[cursor..]);
            break;
        };
        let open_tag_end = tag_start + rel_gt + 1;
        let open_tag_str = &xml_content[tag_start..open_tag_end];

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

                let prefix_before_tag = &xml_content[cursor..tag_start];
                if let Some(last_nl) = prefix_before_tag.rfind('\n') {
                    let indent = &prefix_before_tag[last_nl + 1..];
                    if indent.chars().all(|c| c == ' ' || c == '\t') {
                        output.push_str(&prefix_before_tag[..=last_nl]);
                    } else {
                        output.push_str(prefix_before_tag);
                    }
                } else if !prefix_before_tag.chars().all(|c| c == ' ' || c == '\t') {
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

/// Pure function that strips GiMATE entries from Windows 11 `LayoutModification.json`.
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

/// Safely creates an original `.bak` backup of `layout_path` (preserving any existing `.bak` so
/// repeated runs never overwrite the pristine factory backup) and writes stripped content.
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

pub(super) fn candidate_layout_xml_paths() -> Vec<PathBuf> {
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

pub(super) fn inspect_layout_xml_files() -> Vec<LayoutXmlFinding> {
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
