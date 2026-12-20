//! Official Material Design 3 `md.sys.color.*` **"Espresso"** Dark & Light token tables,
//! state-layer compositing (`8%` hover, `12%` focus/press), and WCAG 2.1 contrast verification.

use crate::cli::ThemePreference;
use eframe::egui::Color32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedTheme {
    Dark,
    Light,
}

impl ThemePreference {
    pub const fn resolve(self, system_prefers_light: bool) -> ResolvedTheme {
        match self {
            Self::Light => ResolvedTheme::Light,
            Self::Dark => ResolvedTheme::Dark,
            Self::System => {
                if system_prefers_light {
                    ResolvedTheme::Light
                } else {
                    ResolvedTheme::Dark
                }
            }
        }
    }
}

impl ResolvedTheme {
    pub const fn tokens(self) -> &'static M3ColorTokens {
        match self {
            Self::Dark => &DARK_ESPRESSO_TOKENS,
            Self::Light => &LIGHT_ESPRESSO_TOKENS,
        }
    }
}

/// Complete Material 3 `md.sys.color.*` semantic color roles stored as `const` `[u8; 3]` RGB triples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct M3ColorTokens {
    pub is_light: bool,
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
    is_light: false,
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
    is_light: true,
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

#[inline]
pub const fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Official Material Design 3 state-layer alpha values (`8%` hover, `12%` focus/press).
pub const M3_STATE_HOVER_ALPHA: f32 = 0.08;
pub const M3_STATE_PRESS_ALPHA: f32 = 0.12;

/// Composites a foreground `state_color` over an opaque `container` at `alpha` (`0.0..=1.0`).
#[inline]
pub fn blend_state_layer(container: Color32, state_color: Color32, alpha: f32) -> Color32 {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let r = (container.r() as f32 * inv + state_color.r() as f32 * a).round() as u8;
    let g = (container.g() as f32 * inv + state_color.g() as f32 * a).round() as u8;
    let b = (container.b() as f32 * inv + state_color.b() as f32 * a).round() as u8;
    Color32::from_rgb(r, g, b)
}

/// Computes WCAG 2.1 relative luminance (`0.0..=1.0`) for an sRGB triple.
#[cfg(test)]
pub fn relative_luminance(c: [u8; 3]) -> f64 {
    fn channel_linear(v: u8) -> f64 {
        let s = (v as f64) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel_linear(c[0]) + 0.7152 * channel_linear(c[1]) + 0.0722 * channel_linear(c[2])
}

/// Computes WCAG 2.1 contrast ratio (`1.0..=21.0`) between two sRGB triples.
#[cfg(test)]
pub fn contrast_ratio(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_espresso_tokens_satisfy_wcag_aa_contrast() {
        let t = &DARK_ESPRESSO_TOKENS;
        assert!(contrast_ratio(t.on_surface, t.surface) >= 4.5);
        assert!(contrast_ratio(t.on_surface_variant, t.surface) >= 4.5);
        assert!(contrast_ratio(t.on_primary, t.primary) >= 4.5);
        assert!(contrast_ratio(t.on_primary_container, t.primary_container) >= 4.5);
        assert!(contrast_ratio(t.on_secondary_container, t.secondary_container) >= 4.5);
        assert!(contrast_ratio(t.on_error_container, t.error_container) >= 4.5);
        assert!(contrast_ratio(t.inverse_on_surface, t.inverse_surface) >= 4.5);
        assert!(contrast_ratio(t.outline, t.surface) >= 3.0);
        assert!(contrast_ratio(t.primary, t.surface) >= 3.0);
    }

    #[test]
    fn light_espresso_tokens_satisfy_wcag_aa_contrast() {
        let t = &LIGHT_ESPRESSO_TOKENS;
        assert!(contrast_ratio(t.on_surface, t.surface) >= 4.5);
        assert!(contrast_ratio(t.on_surface_variant, t.surface) >= 4.5);
        assert!(contrast_ratio(t.on_primary, t.primary) >= 4.5);
        assert!(contrast_ratio(t.on_primary_container, t.primary_container) >= 4.5);
        assert!(contrast_ratio(t.on_secondary_container, t.secondary_container) >= 4.5);
        assert!(contrast_ratio(t.on_error_container, t.error_container) >= 4.5);
        assert!(contrast_ratio(t.inverse_on_surface, t.inverse_surface) >= 4.5);
        assert!(contrast_ratio(t.outline, t.surface) >= 3.0);
        assert!(contrast_ratio(t.primary, t.surface) >= 3.0);
    }
}
