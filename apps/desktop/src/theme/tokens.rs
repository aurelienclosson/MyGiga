//! Official Google **Material 3** `md.sys.color.*` Espresso Dark & Light token tables,
//! WCAG 2.1 contrast verification, embedded **Roboto** & **Material Symbols Rounded** fonts,
//! and M3 Type Scale definitions.

use crate::config::ThemePreference;
use crate::platform::win32::is_windows_light_theme_enabled;
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

pub const ROBOTO_REGULAR_TTF: &[u8] = include_bytes!("../../assets/fonts/roboto_regular.ttf");
pub const ROBOTO_MEDIUM_TTF: &[u8] = include_bytes!("../../assets/fonts/roboto_medium.ttf");
pub const MATERIAL_SYMBOLS_ROUNDED_TTF: &[u8] =
    include_bytes!("../../assets/fonts/material_symbols_rounded.ttf");

pub const FAMILY_MEDIUM: &str = "RobotoMedium";
pub const FAMILY_SYMBOLS: &str = "MaterialSymbols";

/// Verified codepoints from Google `MaterialSymbolsRounded` (`24dp` 400 Regular).
pub mod sym {
    pub const SPACE_DASHBOARD: char = '\u{e66b}';
    pub const MODE_FAN: char = '\u{f168}';
    pub const SPEED: char = '\u{e9e4}';
    pub const SYSTEM_UPDATE_ALT: char = '\u{e8d7}';
    pub const TUNE: char = '\u{e429}';
    pub const CHECK: char = '\u{e668}';
    pub const LIGHT_MODE: char = '\u{e518}';
    pub const DARK_MODE: char = '\u{e51c}';
    pub const CONTRAST: char = '\u{eb37}';
    pub const SHIELD: char = '\u{e9e0}';
    pub const VERIFIED: char = '\u{ef76}';
    pub const REFRESH: char = '\u{e5d5}';
    pub const RESTART_ALT: char = '\u{f053}';
    pub const OPEN_IN_NEW: char = '\u{e89e}';
    pub const MEMORY: char = '\u{e322}';
    pub const POWER: char = '\u{e63c}';
    pub const BATTERY_CHARGING_FULL: char = '\u{e1a3}';
    pub const MONITOR: char = '\u{ef5b}';
    pub const BLOCK: char = '\u{f08c}';
    pub const DOWNLOAD: char = '\u{f090}';
    pub const BOLT: char = '\u{ea0b}';
    pub const KEYBOARD: char = '\u{e312}';
    pub const DEVELOPER_BOARD: char = '\u{e30d}';
    pub const THERMOSTAT: char = '\u{f076}';
}

/// Official Material 3 Type Scale helpers.
pub fn m3_headline_small() -> FontId {
    FontId::proportional(24.0)
}
pub fn m3_title_large() -> FontId {
    FontId::proportional(22.0)
}
pub fn m3_title_medium() -> FontId {
    FontId::new(16.0, FontFamily::Name(FAMILY_MEDIUM.into()))
}
pub fn m3_title_small() -> FontId {
    FontId::new(14.0, FontFamily::Name(FAMILY_MEDIUM.into()))
}
pub fn m3_body_large() -> FontId {
    FontId::proportional(16.0)
}
pub fn m3_body_medium() -> FontId {
    FontId::proportional(14.0)
}
pub fn m3_body_small() -> FontId {
    FontId::proportional(12.0)
}
pub fn m3_label_large() -> FontId {
    FontId::new(14.0, FontFamily::Name(FAMILY_MEDIUM.into()))
}
pub fn m3_label_medium() -> FontId {
    FontId::new(12.0, FontFamily::Name(FAMILY_MEDIUM.into()))
}
pub fn m3_symbol_font(dp: f32) -> FontId {
    FontId::new(dp, FontFamily::Name(FAMILY_SYMBOLS.into()))
}

/// Installs embedded `Roboto-Regular`, `Roboto-Medium`, and `MaterialSymbolsRounded` fonts
/// (with Windows `Segoe UI` fallback) into `egui::Context`.
pub fn install_m3_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "roboto_regular".to_owned(),
        Arc::new(FontData::from_static(ROBOTO_REGULAR_TTF)),
    );
    fonts.font_data.insert(
        "roboto_medium".to_owned(),
        Arc::new(FontData::from_static(ROBOTO_MEDIUM_TTF)),
    );
    fonts.font_data.insert(
        "material_symbols_rounded".to_owned(),
        Arc::new(FontData::from_static(MATERIAL_SYMBOLS_ROUNDED_TTF)),
    );

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "roboto_regular".to_owned());
    }

    if let Ok(segoe_bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts.font_data.insert(
            "segoe_ui_fallback".to_owned(),
            Arc::new(FontData::from_owned(segoe_bytes)),
        );
        if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
            prop.insert(1, "segoe_ui_fallback".to_owned());
        }
    }

    let mut med_list = vec!["roboto_medium".to_owned(), "roboto_regular".to_owned()];
    if fonts.font_data.contains_key("segoe_ui_fallback") {
        med_list.push("segoe_ui_fallback".to_owned());
    }
    fonts
        .families
        .insert(FontFamily::Name(FAMILY_MEDIUM.into()), med_list);

    fonts.families.insert(
        FontFamily::Name(FAMILY_SYMBOLS.into()),
        vec![
            "material_symbols_rounded".to_owned(),
            "roboto_regular".to_owned(),
        ],
    );

    ctx.set_fonts(fonts);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedTheme {
    Dark,
    Light,
}

impl ThemePreference {
    pub const fn resolve(self, system_prefers_dark: bool) -> ResolvedTheme {
        match self {
            ThemePreference::Dark => ResolvedTheme::Dark,
            ThemePreference::Light => ResolvedTheme::Light,
            ThemePreference::System => {
                if system_prefers_dark {
                    ResolvedTheme::Dark
                } else {
                    ResolvedTheme::Light
                }
            }
        }
    }
}

/// Complete `const`-constructible Material 3 `md.sys.color.*` RGB token table.
#[derive(Debug, Clone, Copy)]
pub struct M3ColorTokens {
    pub is_dark: bool,
    pub surface: [u8; 3],
    pub surface_container_lowest: [u8; 3],
    pub surface_container_low: [u8; 3],
    pub surface_container: [u8; 3],
    pub surface_container_high: [u8; 3],
    pub surface_container_highest: [u8; 3],

    pub primary: [u8; 3],
    pub on_primary: [u8; 3],
    pub primary_container: [u8; 3],
    pub on_primary_container: [u8; 3],

    pub secondary: [u8; 3],
    pub on_secondary: [u8; 3],
    pub secondary_container: [u8; 3],
    pub on_secondary_container: [u8; 3],

    pub tertiary: [u8; 3],
    pub on_tertiary: [u8; 3],
    pub tertiary_container: [u8; 3],
    pub on_tertiary_container: [u8; 3],

    pub error: [u8; 3],
    pub on_error: [u8; 3],
    pub error_container: [u8; 3],
    pub on_error_container: [u8; 3],

    pub on_surface: [u8; 3],
    pub on_surface_variant: [u8; 3],
    pub outline: [u8; 3],
    pub outline_variant: [u8; 3],

    pub inverse_surface: [u8; 3],
    pub inverse_on_surface: [u8; 3],
    pub inverse_primary: [u8; 3],
}

pub const DARK_ESPRESSO_TOKENS: M3ColorTokens = M3ColorTokens {
    is_dark: true,
    surface: [0x15, 0x11, 0x0F],
    surface_container_lowest: [0x10, 0x0C, 0x0A],
    surface_container_low: [0x1D, 0x17, 0x14],
    surface_container: [0x24, 0x1D, 0x19],
    surface_container_high: [0x2F, 0x26, 0x21],
    surface_container_highest: [0x3A, 0x2F, 0x29],

    primary: [0xE5, 0xBF, 0xA0],
    on_primary: [0x42, 0x2B, 0x16],
    primary_container: [0x5B, 0x41, 0x2A],
    on_primary_container: [0xFF, 0xDC, 0xBE],

    secondary: [0xD7, 0xC2, 0xB4],
    on_secondary: [0x3A, 0x2D, 0x24],
    secondary_container: [0x4D, 0x41, 0x39],
    on_secondary_container: [0xF5, 0xDF, 0xD1],

    tertiary: [0xCB, 0xC7, 0x95],
    on_tertiary: [0x32, 0x31, 0x0B],
    tertiary_container: [0x49, 0x47, 0x20],
    on_tertiary_container: [0xE8, 0xE3, 0xAF],

    error: [0xFF, 0xB4, 0xAB],
    on_error: [0x69, 0x00, 0x05],
    error_container: [0x93, 0x00, 0x0A],
    on_error_container: [0xFF, 0xDA, 0xD6],

    on_surface: [0xED, 0xE0, 0xDA],
    on_surface_variant: [0xD4, 0xC3, 0xB8],
    outline: [0x9D, 0x8E, 0x84],
    outline_variant: [0x51, 0x44, 0x3C],

    inverse_surface: [0xED, 0xE0, 0xDA],
    inverse_on_surface: [0x36, 0x2F, 0x2B],
    inverse_primary: [0x72, 0x54, 0x3C],
};

pub const LIGHT_ESPRESSO_TOKENS: M3ColorTokens = M3ColorTokens {
    is_dark: false,
    surface: [0xFB, 0xF5, 0xF1],
    surface_container_lowest: [0xFF, 0xFF, 0xFF],
    surface_container_low: [0xF5, 0xEC, 0xE6],
    surface_container: [0xEF, 0xE5, 0xDE],
    surface_container_high: [0xE7, 0xDC, 0xD4],
    surface_container_highest: [0xDF, 0xD2, 0xC8],

    primary: [0x72, 0x54, 0x3C],
    on_primary: [0xFF, 0xFF, 0xFF],
    primary_container: [0xFD, 0xDC, 0xC0],
    on_primary_container: [0x29, 0x16, 0x05],

    secondary: [0x6A, 0x5B, 0x50],
    on_secondary: [0xFF, 0xFF, 0xFF],
    secondary_container: [0xEB, 0xDD, 0xD3],
    on_secondary_container: [0x25, 0x19, 0x11],

    tertiary: [0x61, 0x60, 0x36],
    on_tertiary: [0xFF, 0xFF, 0xFF],
    tertiary_container: [0xE7, 0xE4, 0xB0],
    on_tertiary_container: [0x1D, 0x1C, 0x00],

    error: [0xBA, 0x1A, 0x1A],
    on_error: [0xFF, 0xFF, 0xFF],
    error_container: [0xFF, 0xDA, 0xD6],
    on_error_container: [0x41, 0x00, 0x02],

    on_surface: [0x20, 0x1A, 0x17],
    on_surface_variant: [0x51, 0x44, 0x3C],
    outline: [0x84, 0x74, 0x6A],
    outline_variant: [0xD7, 0xC2, 0xB8],

    inverse_surface: [0x36, 0x2F, 0x2B],
    inverse_on_surface: [0xFA, 0xEE, 0xE8],
    inverse_primary: [0xE5, 0xBF, 0xA0],
};

impl ResolvedTheme {
    pub const fn tokens(self) -> &'static M3ColorTokens {
        match self {
            ResolvedTheme::Dark => &DARK_ESPRESSO_TOKENS,
            ResolvedTheme::Light => &LIGHT_ESPRESSO_TOKENS,
        }
    }
}

const fn c32(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// Official Material 3 state-layer compositor (`0.08` hover, `0.12` focus/press).
pub fn blend_state_layer(container: Color32, state_color: Color32, alpha: f32) -> Color32 {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let r = (container.r() as f32 * inv + state_color.r() as f32 * a).round() as u8;
    let g = (container.g() as f32 * inv + state_color.g() as f32 * a).round() as u8;
    let b = (container.b() as f32 * inv + state_color.b() as f32 * a).round() as u8;
    Color32::from_rgb(r, g, b)
}

/// Resolved `Color32` Material 3 Espresso palette ready for immediate `egui` painting.
#[derive(Debug, Clone, Copy)]
pub struct M3Palette {
    pub is_dark: bool,
    pub surface: Color32,
    pub surface_container_lowest: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,

    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,

    pub secondary_container: Color32,
    pub on_secondary_container: Color32,

    pub tertiary: Color32,
    pub tertiary_container: Color32,
    pub on_tertiary_container: Color32,

    pub error: Color32,
    pub error_container: Color32,
    pub on_error_container: Color32,

    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,

    pub inverse_surface: Color32,
    pub inverse_on_surface: Color32,
}

impl M3Palette {
    pub const fn from_tokens(t: &M3ColorTokens) -> Self {
        let _ = (
            t.secondary,
            t.on_secondary,
            t.on_tertiary,
            t.on_error,
            t.inverse_primary,
        );
        Self {
            is_dark: t.is_dark,
            surface: c32(t.surface),
            surface_container_lowest: c32(t.surface_container_lowest),
            surface_container_low: c32(t.surface_container_low),
            surface_container: c32(t.surface_container),
            surface_container_high: c32(t.surface_container_high),
            surface_container_highest: c32(t.surface_container_highest),

            primary: c32(t.primary),
            on_primary: c32(t.on_primary),
            primary_container: c32(t.primary_container),
            on_primary_container: c32(t.on_primary_container),

            secondary_container: c32(t.secondary_container),
            on_secondary_container: c32(t.on_secondary_container),

            tertiary: c32(t.tertiary),
            tertiary_container: c32(t.tertiary_container),
            on_tertiary_container: c32(t.on_tertiary_container),

            error: c32(t.error),
            error_container: c32(t.error_container),
            on_error_container: c32(t.on_error_container),

            on_surface: c32(t.on_surface),
            on_surface_variant: c32(t.on_surface_variant),
            outline: c32(t.outline),
            outline_variant: c32(t.outline_variant),

            inverse_surface: c32(t.inverse_surface),
            inverse_on_surface: c32(t.inverse_on_surface),
        }
    }

    pub fn resolve(pref: ThemePreference) -> Self {
        let system_prefers_dark = !is_windows_light_theme_enabled();
        let resolved = pref.resolve(system_prefers_dark);
        Self::from_tokens(resolved.tokens())
    }
}

/// WCAG 2.1 relative luminance and contrast ratio calculator.
#[cfg(test)]
pub fn wcag_contrast_ratio(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    fn channel_lum(c: u8) -> f64 {
        let s = (c as f64) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    fn rel_lum(rgb: [u8; 3]) -> f64 {
        0.2126 * channel_lum(rgb[0]) + 0.7152 * channel_lum(rgb[1]) + 0.0722 * channel_lum(rgb[2])
    }
    let l1 = rel_lum(fg);
    let l2 = rel_lum(bg);
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_m3_fonts_are_valid_non_empty_binaries() {
        assert!(ROBOTO_REGULAR_TTF.len() > 50_000);
        assert!(ROBOTO_MEDIUM_TTF.len() > 50_000);
        assert!(MATERIAL_SYMBOLS_ROUNDED_TTF.len() > 50_000);
    }

    #[test]
    fn espresso_dark_and_light_tokens_meet_wcag_aa_contrast() {
        for tok in [&DARK_ESPRESSO_TOKENS, &LIGHT_ESPRESSO_TOKENS] {
            let mode = if tok.is_dark { "Dark" } else { "Light" };
            assert!(
                wcag_contrast_ratio(tok.on_surface, tok.surface) >= 4.5,
                "{mode} on_surface/surface failed WCAG AA"
            );
            assert!(
                wcag_contrast_ratio(tok.on_surface_variant, tok.surface) >= 4.5,
                "{mode} on_surface_variant/surface failed WCAG AA"
            );
            assert!(
                wcag_contrast_ratio(tok.on_primary, tok.primary) >= 4.5,
                "{mode} on_primary/primary failed WCAG AA"
            );
            assert!(
                wcag_contrast_ratio(tok.on_primary_container, tok.primary_container) >= 4.5,
                "{mode} on_primary_container/primary_container failed WCAG AA"
            );
            assert!(
                wcag_contrast_ratio(tok.on_secondary_container, tok.secondary_container) >= 4.5,
                "{mode} on_secondary_container/secondary_container failed WCAG AA"
            );
            assert!(
                wcag_contrast_ratio(tok.on_tertiary_container, tok.tertiary_container) >= 4.5,
                "{mode} on_tertiary_container/tertiary_container failed WCAG AA"
            );
            assert!(
                wcag_contrast_ratio(tok.on_error_container, tok.error_container) >= 4.5,
                "{mode} on_error_container/error_container failed WCAG AA"
            );
            assert!(
                wcag_contrast_ratio(tok.inverse_on_surface, tok.inverse_surface) >= 4.5,
                "{mode} inverse_on_surface/inverse_surface failed WCAG AA"
            );
            assert!(
                wcag_contrast_ratio(tok.outline, tok.surface) >= 3.0,
                "{mode} outline/surface failed WCAG 3:1 UI component threshold"
            );
        }
    }
}
