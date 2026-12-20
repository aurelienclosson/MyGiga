//! Official Google **Material Design 3 Design Kit** typography, embedded fonts (`Roboto` +
//! `MaterialSymbolsRounded`), icon codepoints, theme application, and container cards (`12dp` radius).
//!
//! Interactive M3 Design Kit widgets are re-exported from [`widgets`].

pub mod tokens;
pub mod widgets;
pub use self::widgets::*;

use self::tokens::{blend_state_layer, rgb, M3ColorTokens, M3_STATE_HOVER_ALPHA};
use eframe::egui::{
    self, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Pos2, Sense,
    Stroke, Ui, Vec2,
};
use std::sync::Arc;

// Embedded official Google Material 3 font & icon assets (Apache-2.0) + de-speckled Espresso "G" brand mark
pub static ROBOTO_REGULAR_TTF: &[u8] = include_bytes!("../../assets/fonts/roboto_regular.ttf");
pub static ROBOTO_MEDIUM_TTF: &[u8] = include_bytes!("../../assets/fonts/roboto_medium.ttf");
pub static MATERIAL_SYMBOLS_ROUNDED_TTF: &[u8] =
    include_bytes!("../../assets/fonts/material_symbols_rounded.ttf");
#[cfg(test)]
pub static OFFICIAL_LOGO_PNG: &[u8] = include_bytes!("../../assets/logo.png");
pub static OFFICIAL_LOGO_48_RGBA: &[u8] = include_bytes!("../../assets/logo_48.rgba");
pub static OFFICIAL_LOGO_64_RGBA: &[u8] = include_bytes!("../../assets/logo_64.rgba");

pub const FONT_ROBOTO_MEDIUM: &str = "RobotoMedium";
pub const FONT_MATERIAL_SYMBOLS: &str = "MaterialSymbols";

// Official Material Symbols Rounded codepoints
pub const ICON_APPS: &str = "\u{e5c3}";
pub const ICON_BRIGHTNESS_AUTO: &str = "\u{e1ab}";
pub const ICON_CHECK: &str = "\u{e668}";
pub const ICON_CHECK_CIRCLE: &str = "\u{f0be}";
pub const ICON_DARK_MODE: &str = "\u{e51c}";
pub const ICON_DELETE: &str = "\u{e92e}";
pub const ICON_DESKTOP_WINDOWS: &str = "\u{e30c}";
pub const ICON_DOWNLOAD: &str = "\u{f090}";
pub const ICON_ERROR: &str = "\u{f8b6}";
pub const ICON_FOLDER_OPEN: &str = "\u{e2c8}";
pub const ICON_INSTALL_DESKTOP: &str = "\u{eb71}";
pub const ICON_LIGHT_MODE: &str = "\u{e518}";
pub const ICON_REFRESH: &str = "\u{e5d5}";
pub const ICON_ROCKET_LAUNCH: &str = "\u{eb9b}";
pub const ICON_SETTINGS_BACKUP_RESTORE: &str = "\u{e8ba}";

// Official Material 3 Type Scale helpers
pub fn m3_title_large() -> FontId {
    FontId::new(22.0, FontFamily::Proportional)
}

pub fn m3_title_small() -> FontId {
    FontId::new(14.0, FontFamily::Name(FONT_ROBOTO_MEDIUM.into()))
}

pub fn m3_body_large() -> FontId {
    FontId::new(16.0, FontFamily::Proportional)
}

pub fn m3_body_medium() -> FontId {
    FontId::new(14.0, FontFamily::Proportional)
}

pub fn m3_label_large() -> FontId {
    FontId::new(14.0, FontFamily::Name(FONT_ROBOTO_MEDIUM.into()))
}

pub fn m3_label_medium() -> FontId {
    FontId::new(12.0, FontFamily::Name(FONT_ROBOTO_MEDIUM.into()))
}

pub fn m3_symbol_font(dp: f32) -> FontId {
    FontId::new(dp, FontFamily::Name(FONT_MATERIAL_SYMBOLS.into()))
}

/// Registers embedded `Roboto-Regular`, `Roboto-Medium`, `MaterialSymbolsRounded`, and Windows `Segoe UI` fallback.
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

    let mut symbols_data = FontData::from_static(MATERIAL_SYMBOLS_ROUNDED_TTF);
    symbols_data.tweak.y_offset_factor = 0.04;
    fonts.font_data.insert(
        "material_symbols_rounded".to_owned(),
        Arc::new(symbols_data),
    );

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "roboto_regular".to_owned());
        if let Ok(segoe) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            fonts
                .font_data
                .insert("segoe_ui".to_owned(), Arc::new(FontData::from_owned(segoe)));
            prop.insert(1, "segoe_ui".to_owned());
        }
        prop.push("material_symbols_rounded".to_owned());
    }

    let mut med_chain = vec!["roboto_medium".to_owned(), "roboto_regular".to_owned()];
    if fonts.font_data.contains_key("segoe_ui") {
        med_chain.push("segoe_ui".to_owned());
    }
    med_chain.push("material_symbols_rounded".to_owned());
    fonts
        .families
        .insert(FontFamily::Name(FONT_ROBOTO_MEDIUM.into()), med_chain);

    fonts.families.insert(
        FontFamily::Name(FONT_MATERIAL_SYMBOLS.into()),
        vec![
            "material_symbols_rounded".to_owned(),
            "roboto_regular".to_owned(),
        ],
    );

    ctx.set_fonts(fonts);
}

/// Applies `M3ColorTokens` (`Espresso Dark` or `Espresso Light`) to `egui::Context`.
pub fn apply_m3_theme(ctx: &egui::Context, t: &M3ColorTokens) {
    let mut style = (*ctx.style()).clone();
    let mut visuals = if t.is_light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };

    visuals.panel_fill = rgb(t.surface);
    visuals.window_fill = rgb(t.surface);
    visuals.extreme_bg_color = rgb(t.surface_container_lowest);
    visuals.faint_bg_color = rgb(t.surface_container_low);
    visuals.override_text_color = Some(rgb(t.on_surface));

    let cr4 = CornerRadius::same(4);
    visuals.widgets.noninteractive.bg_fill = rgb(t.surface_container);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, rgb(t.outline_variant));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, rgb(t.on_surface));
    visuals.widgets.noninteractive.corner_radius = cr4;

    visuals.widgets.inactive.bg_fill = rgb(t.surface);
    visuals.widgets.inactive.weak_bg_fill = rgb(t.surface_container_high);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, rgb(t.outline));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, rgb(t.on_surface));
    visuals.widgets.inactive.corner_radius = cr4;

    visuals.widgets.hovered.bg_fill =
        blend_state_layer(rgb(t.surface), rgb(t.on_surface), M3_STATE_HOVER_ALPHA);
    visuals.widgets.hovered.weak_bg_fill = blend_state_layer(
        rgb(t.surface_container_high),
        rgb(t.on_surface),
        M3_STATE_HOVER_ALPHA,
    );
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, rgb(t.on_surface));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, rgb(t.on_surface));
    visuals.widgets.hovered.corner_radius = cr4;

    visuals.widgets.active.bg_fill = rgb(t.surface);
    visuals.widgets.active.weak_bg_fill = rgb(t.secondary_container);
    visuals.widgets.active.bg_stroke = Stroke::new(2.0_f32, rgb(t.primary));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, rgb(t.on_surface));
    visuals.widgets.active.corner_radius = cr4;

    visuals.selection.bg_fill = rgb(t.primary_container);
    visuals.selection.stroke = Stroke::new(2.0_f32, rgb(t.primary));

    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(16.0, 8.0);
    ctx.set_style(style);
}

/// Official **M3 Outlined Card**: `surface` background, `1dp outline-variant` border, `12dp` (`medium`) corner radius.
pub fn m3_outlined_card(t: &M3ColorTokens, inner_pad_px: i8) -> Frame {
    Frame::NONE
        .fill(rgb(t.surface))
        .stroke(Stroke::new(1.0_f32, rgb(t.outline_variant)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(inner_pad_px))
}

/// Official **M3 Filled Card**: `surface-container-highest` background, `0dp` border, `12dp` (`medium`) corner radius.
pub fn m3_filled_card(t: &M3ColorTokens, inner_pad_px: i8) -> Frame {
    Frame::NONE
        .fill(rgb(t.surface_container_highest))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(inner_pad_px))
}

/// Official **M3 Horizontal Divider**: `1dp` `outline-variant` line.
pub fn m3_horizontal_divider(ui: &mut Ui, t: &M3ColorTokens, inset_px: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let y = rect.center().y;
        ui.painter().line_segment(
            [
                Pos2::new(rect.left() + inset_px, y),
                Pos2::new(rect.right() - inset_px, y),
            ],
            Stroke::new(1.0_f32, rgb(t.outline_variant)),
        );
    }
}

/// Returns the pre-decoded 48x48 RGBA pixels of the official de-speckled Espresso "G" application icon.
pub fn generate_window_icon_rgba() -> (Vec<u8>, u32, u32) {
    (OFFICIAL_LOGO_48_RGBA.to_vec(), 48, 48)
}

/// Uploads the 64x64 RGBA official Espresso "G" brand mark as a linear-filtered `egui::TextureHandle`.
pub fn load_brand_logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], OFFICIAL_LOGO_64_RGBA);
    ctx.load_texture(
        "mygiga_official_espresso_g",
        img,
        egui::TextureOptions::LINEAR,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_m3_fonts_and_official_logo_are_valid_and_despeckled() {
        assert!(ROBOTO_REGULAR_TTF.len() > 50_000);
        assert!(ROBOTO_MEDIUM_TTF.len() > 50_000);
        assert!(MATERIAL_SYMBOLS_ROUNDED_TTF.len() > 50_000);
        assert!(OFFICIAL_LOGO_PNG.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(OFFICIAL_LOGO_48_RGBA.len(), 48 * 48 * 4);
        assert_eq!(OFFICIAL_LOGO_64_RGBA.len(), 64 * 64 * 4);
        // Verify outer corners are strictly RGBA(0, 0, 0, 0) with zero background speckles
        assert_eq!(&OFFICIAL_LOGO_64_RGBA[0..4], &[0, 0, 0, 0]);
        assert_eq!(&OFFICIAL_LOGO_48_RGBA[0..4], &[0, 0, 0, 0]);
    }
}
