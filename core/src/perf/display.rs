//! Native Win32 `EnumDisplaySettingsExW` & `ChangeDisplaySettingsExW` display refresh rate
//! controller for the Gigabyte Gaming A16 internal panel.

use crate::perf::{to_wide_null, PerfError, Result};
use serde::{Deserialize, Serialize};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplayDevicesW, EnumDisplaySettingsExW, CDS_UPDATEREGISTRY,
    DEVMODEW, DISPLAY_DEVICEW, DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL, DM_DISPLAYFREQUENCY,
    DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_FLAGS,
    ENUM_DISPLAY_SETTINGS_MODE,
};

const DISPLAY_DEVICE_ATTACHED_TO_DESKTOP: u32 = 0x0000_0001;
const DISPLAY_DEVICE_PRIMARY_DEVICE: u32 = 0x0000_0004;
const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 0x0000_0001;

/// Information and supported refresh rates for an attached display at its active/native resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayInfo {
    /// Win32 GDI device name, e.g. `\\.\DISPLAY1`.
    pub device_name: String,
    /// Human-readable monitor label.
    pub monitor_label: String,
    /// True if identified as the laptop's built-in internal panel.
    pub is_internal: bool,
    /// Current horizontal resolution in pixels.
    pub width: u32,
    /// Current vertical resolution in pixels.
    pub height: u32,
    /// Current active refresh rate (normalized, e.g. 59 -> 60 Hz if 60 is canonical).
    pub current_hz: u32,
    /// Sorted unique supported refresh rates at `(width, height)`, e.g. `[60, 165]`.
    pub supported_hz: Vec<u32>,
    /// Lowest supported refresh rate (typically `60`).
    pub min_hz: u32,
    /// Highest supported refresh rate (e.g. `165` or `240`).
    pub max_hz: u32,
}

/// Automatic AC / Battery display refresh rate switching policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoRefreshPolicy {
    /// When enabled, automatically drops to `dc_hz` (e.g. 60 Hz) on battery and `ac_hz` (e.g. Max Hz) on AC.
    pub enabled: bool,
    pub ac_hz: u32,
    pub dc_hz: u32,
}

impl Default for AutoRefreshPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            ac_hz: 165,
            dc_hz: 60,
        }
    }
}

fn wide_slice_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

/// Heuristic to distinguish the internal laptop eDP/LVDS panel from external HDMI/DP monitors.
pub fn detect_is_internal_panel(
    monitor_device_id: &str,
    monitor_label: &str,
    is_primary: bool,
    total_attached: usize,
) -> bool {
    if total_attached <= 1 {
        return true;
    }
    let id_upper = monitor_device_id.to_ascii_uppercase();
    let label_upper = monitor_label.to_ascii_uppercase();
    if id_upper.contains("EDP")
        || id_upper.contains("LVDS")
        || id_upper.contains("INTERNAL")
        || id_upper.contains("BOE")
        || id_upper.contains("AUO")
        || id_upper.contains("CMN")
        || id_upper.contains("CSO")
        || id_upper.contains("LGD")
        || id_upper.contains("SDC")
        || id_upper.contains("NCP")
        || id_upper.contains("SHP")
        || label_upper.contains("INTERNAL")
        || label_upper.contains("INTEGRATED")
        || label_upper.contains("BUILT-IN")
    {
        return true;
    }
    is_primary
}

/// Extracts the 7-character EDID panel hardware code (e.g. `BOE0B77`) from either a Win32
/// hardware DeviceID (`MONITOR\BOE0B77\{...}\0002`) or a device interface path (`\\?\DISPLAY#BOE0B77#...`).
pub fn extract_panel_edid_code(monitor_device_id: &str) -> Option<String> {
    let trimmed = monitor_device_id.trim();
    if let Some(rest) = trimmed
        .strip_prefix("\\\\?\\DISPLAY#")
        .or_else(|| trimmed.strip_prefix("\\\\?\\display#"))
    {
        let code = rest.split('#').next().unwrap_or("").trim();
        if !code.is_empty() {
            return Some(code.to_string());
        }
    }
    let parts: Vec<&str> = trimmed.split('\\').collect();
    if parts.len() >= 2 && parts[0].eq_ignore_ascii_case("MONITOR") && !parts[1].is_empty() {
        Some(parts[1].to_string())
    } else {
        None
    }
}

/// Normalizes raw Windows refresh rate lists by collapsing NTSC fractional duplicates
/// (e.g. collapsing `[59, 60, 164, 165]` -> `[60, 165]`, while keeping `[59]` if `60` is absent).
pub fn normalize_supported_refresh_rates(raw_rates: &[u32]) -> Vec<u32> {
    let mut sorted: Vec<u32> = raw_rates.iter().copied().filter(|&hz| hz >= 24).collect();
    sorted.sort_unstable();
    sorted.dedup();

    let mut cleaned = Vec::with_capacity(sorted.len());
    for &hz in &sorted {
        // Skip NTSC N-1 duplicates (59 when 60 exists, 119 when 120 exists, 143/144, 164/165, 239/240)
        if sorted.contains(&(hz + 1))
            && matches!(hz + 1, 60 | 75 | 90 | 120 | 144 | 165 | 240 | 300 | 360)
        {
            continue;
        }
        cleaned.push(hz);
    }
    cleaned
}

/// Normalizes a single active Hz reading against the normalized list (e.g. `59` -> `60` when `60` is in `supported`).
pub fn normalize_active_hz(raw_current_hz: u32, normalized_supported: &[u32]) -> u32 {
    if normalized_supported.contains(&raw_current_hz) {
        return raw_current_hz;
    }
    if normalized_supported.contains(&(raw_current_hz + 1)) {
        return raw_current_hz + 1;
    }
    raw_current_hz
}

fn enumerate_raw_modes_at_resolution(
    dev_name_wide: &[u16],
    width: u32,
    height: u32,
    bits_per_pel: u32,
) -> Vec<u32> {
    let mut rates = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let ok = unsafe {
            EnumDisplaySettingsExW(
                PCWSTR(dev_name_wide.as_ptr()),
                ENUM_DISPLAY_SETTINGS_MODE(idx),
                &mut dm,
                ENUM_DISPLAY_SETTINGS_FLAGS(0),
            )
            .as_bool()
        };
        if !ok {
            break;
        }
        if dm.dmPelsWidth == width
            && dm.dmPelsHeight == height
            && (bits_per_pel == 0 || dm.dmBitsPerPel == bits_per_pel)
            && dm.dmDisplayFrequency > 1
        {
            rates.push(dm.dmDisplayFrequency);
        }
        idx += 1;
    }
    rates.sort_unstable();
    rates.dedup();
    rates
}

/// Enumerates all active desktop displays and their supported refresh rates at current resolution.
pub fn list_displays() -> Result<Vec<DisplayInfo>> {
    struct RawAdapter {
        dev_name: String,
        adapter_label: String,
        monitor_label: String,
        monitor_id: String,
        is_primary: bool,
    }

    let mut adapters = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut dd = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        let ok = unsafe { EnumDisplayDevicesW(PCWSTR::null(), idx, &mut dd, 0).as_bool() };
        if !ok {
            break;
        }
        if (dd.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) != 0 {
            let dev_name = wide_slice_to_string(&dd.DeviceName);
            let adapter_label = wide_slice_to_string(&dd.DeviceString);
            let is_primary = (dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE) != 0;

            let mut mon = DISPLAY_DEVICEW {
                cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            let dev_wide = to_wide_null(&dev_name);
            let has_mon = unsafe {
                EnumDisplayDevicesW(
                    PCWSTR(dev_wide.as_ptr()),
                    0,
                    &mut mon,
                    EDD_GET_DEVICE_INTERFACE_NAME,
                )
                .as_bool()
            };
            let monitor_label = if has_mon {
                let s = wide_slice_to_string(&mon.DeviceString);
                if s.is_empty() {
                    adapter_label.clone()
                } else {
                    s
                }
            } else {
                adapter_label.clone()
            };
            let monitor_id = if has_mon {
                wide_slice_to_string(&mon.DeviceID)
            } else {
                String::new()
            };

            adapters.push(RawAdapter {
                dev_name,
                adapter_label,
                monitor_label,
                monitor_id,
                is_primary,
            });
        }
        idx += 1;
    }

    if adapters.is_empty() {
        return Err(PerfError::Display(
            "No active desktop display devices found".to_string(),
        ));
    }

    let total_attached = adapters.len();
    let mut results = Vec::with_capacity(total_attached);

    for a in adapters {
        let dev_wide = to_wide_null(&a.dev_name);
        let mut current_dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let ok = unsafe {
            EnumDisplaySettingsExW(
                PCWSTR(dev_wide.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut current_dm,
                ENUM_DISPLAY_SETTINGS_FLAGS(0),
            )
            .as_bool()
        };
        if !ok {
            continue;
        }

        let width = current_dm.dmPelsWidth;
        let height = current_dm.dmPelsHeight;
        let raw_hz = current_dm.dmDisplayFrequency;
        let raw_rates =
            enumerate_raw_modes_at_resolution(&dev_wide, width, height, current_dm.dmBitsPerPel);
        let mut supported_hz = normalize_supported_refresh_rates(&raw_rates);
        let current_hz = normalize_active_hz(raw_hz, &supported_hz);
        if supported_hz.is_empty() && current_hz > 1 {
            supported_hz.push(current_hz);
        }
        let min_hz = supported_hz.first().copied().unwrap_or(current_hz);
        let max_hz = supported_hz.last().copied().unwrap_or(current_hz);
        let is_internal = detect_is_internal_panel(
            &a.monitor_id,
            &a.monitor_label,
            a.is_primary,
            total_attached,
        );
        let base_label = if a.monitor_label.is_empty() {
            a.adapter_label
        } else {
            a.monitor_label
        };
        let label = if let Some(edid) = extract_panel_edid_code(&a.monitor_id) {
            if base_label.eq_ignore_ascii_case("Generic PnP Monitor")
                || base_label.eq_ignore_ascii_case("Moniteur Plug-and-Play générique")
            {
                if is_internal {
                    format!("Écran interne A16 ({edid})")
                } else {
                    format!("{base_label} ({edid})")
                }
            } else {
                base_label
            }
        } else {
            base_label
        };

        results.push(DisplayInfo {
            device_name: a.dev_name,
            monitor_label: label,
            is_internal,
            width,
            height,
            current_hz,
            supported_hz,
            min_hz,
            max_hz,
        });
    }

    if results.is_empty() {
        return Err(PerfError::Display(
            "Failed to read current display mode via EnumDisplaySettingsExW".to_string(),
        ));
    }

    Ok(results)
}

/// Returns the laptop's internal display info (falling back to primary/first display if docked headless).
pub fn get_internal_display_info() -> Result<DisplayInfo> {
    let displays = list_displays()?;
    Ok(displays
        .iter()
        .find(|d| d.is_internal)
        .cloned()
        .unwrap_or_else(|| displays[0].clone()))
}

/// Switches the internal laptop display to `target_hz` (matching exact or ±1 Hz NTSC equivalent at current resolution).
pub fn set_refresh_rate(target_hz: u32) -> Result<DisplayInfo> {
    let internal = get_internal_display_info()?;
    let dev_wide = to_wide_null(&internal.device_name);

    let mut current_dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let ok = unsafe {
        EnumDisplaySettingsExW(
            PCWSTR(dev_wide.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut current_dm,
            ENUM_DISPLAY_SETTINGS_FLAGS(0),
        )
        .as_bool()
    };
    if !ok {
        return Err(PerfError::Display(format!(
            "EnumDisplaySettingsExW failed on {}",
            internal.device_name
        )));
    }

    let raw_rates = enumerate_raw_modes_at_resolution(
        &dev_wide,
        current_dm.dmPelsWidth,
        current_dm.dmPelsHeight,
        current_dm.dmBitsPerPel,
    );

    // Match exact Hz first, then ±1 Hz NTSC fractional counterpart (e.g. 60 -> 59)
    let matched_raw_hz = if raw_rates.contains(&target_hz) {
        target_hz
    } else if target_hz > 1 && raw_rates.contains(&(target_hz - 1)) {
        target_hz - 1
    } else if raw_rates.contains(&(target_hz + 1)) {
        target_hz + 1
    } else {
        return Err(PerfError::Display(format!(
            "Refresh rate {} Hz is not supported on {} at {}x{} (supported: {:?})",
            target_hz, internal.device_name, internal.width, internal.height, internal.supported_hz
        )));
    };

    if current_dm.dmDisplayFrequency == matched_raw_hz {
        return get_internal_display_info();
    }

    current_dm.dmDisplayFrequency = matched_raw_hz;
    current_dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;

    let res = unsafe {
        ChangeDisplaySettingsExW(
            PCWSTR(dev_wide.as_ptr()),
            Some(&current_dm),
            None,
            CDS_UPDATEREGISTRY,
            None,
        )
    };

    if res != DISP_CHANGE_SUCCESSFUL {
        return Err(PerfError::Display(format!(
            "ChangeDisplaySettingsExW({} Hz) failed with code {}",
            matched_raw_hz, res.0
        )));
    }

    get_internal_display_info()
}

/// Switches the internal display to its lowest supported refresh rate (e.g. 60 Hz for battery saving).
pub fn set_min_hz() -> Result<DisplayInfo> {
    let info = get_internal_display_info()?;
    set_refresh_rate(info.min_hz)
}

/// Switches the internal display to its highest supported refresh rate (e.g. 165 Hz / 240 Hz for gaming).
pub fn set_max_hz() -> Result<DisplayInfo> {
    let info = get_internal_display_info()?;
    set_refresh_rate(info.max_hz)
}

/// Evaluates `policy` against `on_ac` power state and switches refresh rate only if needed.
/// Returns `Ok(Some(DisplayInfo))` if a switch occurred, or `Ok(None)` if policy is disabled or already at target Hz.
pub fn apply_power_refresh_policy(
    policy: &AutoRefreshPolicy,
    on_ac: bool,
) -> Result<Option<DisplayInfo>> {
    if !policy.enabled {
        return Ok(None);
    }
    let info = get_internal_display_info()?;
    let desired = if on_ac { policy.ac_hz } else { policy.dc_hz };
    // Clamp desired Hz to an actual supported rate (e.g. if policy says 165 or u32::MAX, pick closest/max)
    let target = if info.supported_hz.contains(&desired) {
        desired
    } else if on_ac {
        info.max_hz
    } else {
        info.min_hz
    };

    if info.current_hz == target {
        return Ok(None);
    }
    let updated = set_refresh_rate(target)?;
    Ok(Some(updated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_rate_normalization_collapses_ntsc_fractional_duplicates() {
        assert_eq!(
            normalize_supported_refresh_rates(&[1, 59, 60, 164, 165, 60]),
            vec![60, 165]
        );
        assert_eq!(
            normalize_supported_refresh_rates(&[59, 60, 119, 120, 239, 240]),
            vec![60, 120, 240]
        );
        // Keep 59 Hz if 60 Hz is genuinely absent
        assert_eq!(normalize_supported_refresh_rates(&[59, 165]), vec![59, 165]);
    }

    #[test]
    fn active_hz_normalization_matches_canonical_rate() {
        let supported = vec![60, 165];
        assert_eq!(normalize_active_hz(59, &supported), 60);
        assert_eq!(normalize_active_hz(60, &supported), 60);
        assert_eq!(normalize_active_hz(164, &supported), 165);
        assert_eq!(normalize_active_hz(165, &supported), 165);
    }

    #[test]
    fn internal_panel_detection_heuristics() {
        assert!(detect_is_internal_panel(
            "MONITOR\\DEL1234",
            "Generic PnP Monitor",
            false,
            1
        ));
        assert!(detect_is_internal_panel(
            "MONITOR\\BOE0B77\\{4d36e96e}",
            "Generic PnP Monitor",
            false,
            2
        ));
        assert!(detect_is_internal_panel(
            "MONITOR\\SDC4188\\{4d36e96e}",
            "Generic PnP Monitor",
            false,
            2
        ));
        assert!(detect_is_internal_panel(
            "DISPLAY\\EDP_PANEL",
            "Monitor",
            false,
            2
        ));
        assert!(!detect_is_internal_panel(
            "MONITOR\\SAM7000",
            "Samsung HDMI",
            false,
            2
        ));
        assert!(detect_is_internal_panel(
            "MONITOR\\GENERIC",
            "Generic PnP Monitor",
            true,
            2
        ));
        assert_eq!(
            extract_panel_edid_code(
                "MONITOR\\BOE0B77\\{4d36e96e-e325-11ce-bfc1-08002be10318}\\0002"
            ),
            Some("BOE0B77".to_string())
        );
        assert_eq!(
            extract_panel_edid_code("\\\\?\\DISPLAY#BOE0B77#4&1a2b3c4d&0&UID265988#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"),
            Some("BOE0B77".to_string())
        );
    }

    #[test]
    fn live_get_internal_display_info_readonly() {
        let info =
            get_internal_display_info().expect("Internal display enumeration should succeed");
        println!("Live Internal Display Info: {info:?}");
        assert!(info.width >= 640);
        assert!(info.height >= 480);
        assert!(info.current_hz >= 24);
        assert!(info.min_hz <= info.max_hz);
        assert!(!info.supported_hz.is_empty());
    }
}
