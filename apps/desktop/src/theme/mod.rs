//! Official Google **Material 3 Design Kit** containers, navigation, and action buttons in
//! **Espresso** Light & Dark modes.
//!
//! Strictly implements official M3 Design Kit geometry on a `4dp` grid:
//! - Navigation Rail (`80dp` width, `56×32dp` full-pill `secondary-container` indicator, `24dp` symbol)
//! - Top App Bar (`64dp` height, `Title Large`, `40×40dp` M3 Icon Buttons)
//! - M3 Cards (`12dp` medium corner radius, `16dp` padding: Filled, Elevated, Outlined)
//! - M3 Buttons (`40dp` height, `full` pill radius: Filled, Filled Tonal, Outlined, Text)
//! - M3 Single-Select Segmented Button (`40dp` height, `20dp` outer ends, `1dp outline`, `18dp` `check`)
//! - M3 Horizontal Divider (`1dp outline-variant`)
//! - Re-exports M3 Switch, Chips, Slider, Linear Progress, Snackbar, and tray badge from `m3_controls`.

pub mod controls;
pub mod tokens;

pub use controls::*;

use crate::config::ThemePreference;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Margin, Rect, Response, Sense, Stroke, StrokeKind,
    SystemTheme, Ui, Vec2,
};
use tokens::{blend_state_layer, m3_label_large, m3_label_medium, m3_symbol_font, sym, M3Palette};

pub fn apply_m3_palette(ctx: &egui::Context, pal: &M3Palette) {
    let mut style = (*ctx.style()).clone();
    let mut visuals = if pal.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = pal.surface;
    visuals.window_fill = pal.surface;
    visuals.window_stroke = Stroke::new(1.0_f32, pal.outline_variant);
    visuals.extreme_bg_color = pal.surface_container_lowest;
    visuals.faint_bg_color = pal.surface_container;
    visuals.override_text_color = Some(pal.on_surface);

    let cr8 = CornerRadius::same(8);
    visuals.widgets.noninteractive.bg_fill = pal.surface_container;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.outline_variant);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.on_surface);
    visuals.widgets.noninteractive.corner_radius = cr8;

    visuals.widgets.inactive.bg_fill = pal.surface_container_high;
    visuals.widgets.inactive.weak_bg_fill = pal.surface_container_high;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.outline_variant);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.2_f32, pal.on_surface);
    visuals.widgets.inactive.corner_radius = cr8;

    visuals.widgets.hovered.bg_fill =
        blend_state_layer(pal.surface_container_high, pal.on_surface, 0.08);
    visuals.widgets.hovered.weak_bg_fill = visuals.widgets.hovered.bg_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.outline);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, pal.on_surface);
    visuals.widgets.hovered.corner_radius = cr8;

    visuals.widgets.active.bg_fill =
        blend_state_layer(pal.secondary_container, pal.on_secondary_container, 0.12);
    visuals.widgets.active.weak_bg_fill = visuals.widgets.active.bg_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, pal.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.4_f32, pal.on_secondary_container);
    visuals.widgets.active.corner_radius = cr8;

    visuals.selection.bg_fill = pal.secondary_container;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.primary);

    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(12.0, 12.0);
    style.spacing.button_padding = Vec2::new(16.0, 8.0);

    ctx.set_style(style);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if pal.is_dark {
        SystemTheme::Dark
    } else {
        SystemTheme::Light
    }));
}

pub fn theme_pref_symbol(pref: ThemePreference) -> char {
    match pref {
        ThemePreference::Light => sym::LIGHT_MODE,
        ThemePreference::Dark => sym::DARK_MODE,
        ThemePreference::System => sym::CONTRAST,
    }
}

/// Official M3 **Filled Card** (`surface-container-highest`, `12dp` radius, `0dp` border, `16dp` padding).
pub fn m3_filled_card(pal: &M3Palette) -> Frame {
    Frame::NONE
        .fill(pal.surface_container_highest)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
}

/// Official M3 **Elevated Card** (`surface-container-low`, `12dp` radius, `0dp` border, `16dp` padding).
pub fn m3_elevated_card(pal: &M3Palette) -> Frame {
    Frame::NONE
        .fill(pal.surface_container_low)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
}

/// Official M3 **Outlined Card** (`surface`, `12dp` radius, `1dp outline-variant`, `16dp` padding).
pub fn m3_outlined_card(pal: &M3Palette) -> Frame {
    Frame::NONE
        .fill(pal.surface)
        .stroke(Stroke::new(1.0_f32, pal.outline_variant))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
}

/// Official M3 **Horizontal Divider** (`1dp outline-variant`).
pub fn m3_divider(ui: &mut Ui, pal: &M3Palette) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().line_segment(
            [rect.left_center(), rect.right_center()],
            Stroke::new(1.0_f32, pal.outline_variant),
        );
    }
}

/// Official M3 **Navigation Rail Destination** (`56×32dp` full-pill `secondary-container` indicator,
/// `24dp` Material Symbol + `Label Medium 12sp`).
pub fn m3_nav_rail_item(
    ui: &mut Ui,
    pal: &M3Palette,
    symbol: char,
    label: &str,
    selected: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(72.0, 56.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let pill_rect = Rect::from_center_size(
            egui::pos2(rect.center().x, rect.top() + 16.0),
            Vec2::new(56.0, 32.0),
        );
        let state_alpha = if resp.is_pointer_button_down_on() {
            0.12
        } else if resp.hovered() {
            0.08
        } else {
            0.0
        };

        if selected {
            let bg = blend_state_layer(
                pal.secondary_container,
                pal.on_secondary_container,
                state_alpha,
            );
            ui.painter()
                .rect_filled(pill_rect, CornerRadius::same(16), bg);
        } else if state_alpha > 0.0 {
            let bg = blend_state_layer(pal.surface_container_low, pal.on_surface, state_alpha);
            ui.painter()
                .rect_filled(pill_rect, CornerRadius::same(16), bg);
        }

        let icon_col = if selected {
            pal.on_secondary_container
        } else {
            pal.on_surface_variant
        };
        let label_col = if selected {
            pal.on_surface
        } else {
            pal.on_surface_variant
        };

        let mut sym_buf = [0u8; 4];
        ui.painter().text(
            pill_rect.center(),
            Align2::CENTER_CENTER,
            symbol.encode_utf8(&mut sym_buf),
            m3_symbol_font(22.0),
            icon_col,
        );
        ui.painter().text(
            egui::pos2(rect.center().x, rect.bottom() - 8.0),
            Align2::CENTER_CENTER,
            label,
            m3_label_medium(),
            label_col,
        );
    }
    resp
}

/// Official M3 **Icon Button** (`40×40dp` circular target, `24dp` Material Symbol, Standard or Filled Tonal).
pub fn m3_icon_button(ui: &mut Ui, pal: &M3Palette, symbol: char, tonal: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let state_alpha = if resp.is_pointer_button_down_on() {
            0.12
        } else if resp.hovered() {
            0.08
        } else {
            0.0
        };
        let (base_bg, fg) = if tonal {
            (pal.secondary_container, pal.on_secondary_container)
        } else {
            (pal.surface, pal.on_surface_variant)
        };
        if tonal || state_alpha > 0.0 {
            let fill = blend_state_layer(base_bg, fg, state_alpha);
            ui.painter().rect_filled(rect, CornerRadius::same(20), fill);
        }
        let mut buf = [0u8; 4];
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            symbol.encode_utf8(&mut buf),
            m3_symbol_font(22.0),
            fg,
        );
    }
    resp
}

#[derive(Debug, Clone, Copy)]
pub enum M3ButtonStyle {
    Filled,
    FilledTonal,
    Outlined,
    Text,
}

/// Official M3 **Button** (`40dp` height, `20dp` full pill radius, `Label Large 14sp Medium`, optional `18dp` leading symbol).
pub fn m3_button(
    ui: &mut Ui,
    pal: &M3Palette,
    style: M3ButtonStyle,
    symbol: Option<char>,
    label: &str,
    min_width: f32,
    enabled: bool,
) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), m3_label_large(), pal.on_surface);
    let pad_horiz = match (style, symbol.is_some()) {
        (M3ButtonStyle::Text, false) => 24.0,
        (M3ButtonStyle::Text, true) => 28.0,
        (_, true) => 16.0 + 8.0 + 24.0,
        (_, false) => 48.0,
    };
    let icon_w = if symbol.is_some() { 18.0 } else { 0.0 };
    let calc_w = (galley.size().x + icon_w + pad_horiz).max(min_width);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(calc_w, 40.0), sense);

    if ui.is_rect_visible(rect) {
        let state_alpha = if !enabled {
            0.0
        } else if resp.is_pointer_button_down_on() {
            0.12
        } else if resp.hovered() {
            0.08
        } else {
            0.0
        };

        let cr = CornerRadius::same(20);
        let (fill, fg, stroke) = match style {
            M3ButtonStyle::Filled => {
                if enabled {
                    (
                        blend_state_layer(pal.primary, pal.on_primary, state_alpha),
                        pal.on_primary,
                        Stroke::NONE,
                    )
                } else {
                    (
                        blend_state_layer(pal.surface, pal.on_surface, 0.12),
                        pal.on_surface.gamma_multiply(0.38),
                        Stroke::NONE,
                    )
                }
            }
            M3ButtonStyle::FilledTonal => {
                if enabled {
                    (
                        blend_state_layer(
                            pal.secondary_container,
                            pal.on_secondary_container,
                            state_alpha,
                        ),
                        pal.on_secondary_container,
                        Stroke::NONE,
                    )
                } else {
                    (
                        blend_state_layer(pal.surface, pal.on_surface, 0.12),
                        pal.on_surface.gamma_multiply(0.38),
                        Stroke::NONE,
                    )
                }
            }
            M3ButtonStyle::Outlined => {
                let fg_col = if enabled {
                    pal.primary
                } else {
                    pal.on_surface.gamma_multiply(0.38)
                };
                let border_col = if enabled {
                    pal.outline
                } else {
                    pal.on_surface.gamma_multiply(0.12)
                };
                (
                    blend_state_layer(pal.surface, pal.primary, state_alpha),
                    fg_col,
                    Stroke::new(1.0_f32, border_col),
                )
            }
            M3ButtonStyle::Text => {
                let fg_col = if enabled {
                    pal.primary
                } else {
                    pal.on_surface.gamma_multiply(0.38)
                };
                (
                    if state_alpha > 0.0 {
                        blend_state_layer(pal.surface, pal.primary, state_alpha)
                    } else {
                        Color32::TRANSPARENT
                    },
                    fg_col,
                    Stroke::NONE,
                )
            }
        };

        ui.painter()
            .rect(rect, cr, fill, stroke, StrokeKind::Inside);

        let text_galley = ui
            .painter()
            .layout_no_wrap(label.to_string(), m3_label_large(), fg);
        if let Some(sym_ch) = symbol {
            let content_w = 18.0 + 8.0 + text_galley.size().x;
            let sx = rect.center().x - content_w * 0.5;
            let mut buf = [0u8; 4];
            ui.painter().text(
                egui::pos2(sx + 9.0, rect.center().y),
                Align2::CENTER_CENTER,
                sym_ch.encode_utf8(&mut buf),
                m3_symbol_font(18.0),
                fg,
            );
            ui.painter().galley(
                egui::pos2(sx + 26.0, rect.center().y - text_galley.size().y * 0.5),
                text_galley,
                fg,
            );
        } else {
            ui.painter().galley(
                egui::pos2(
                    rect.center().x - text_galley.size().x * 0.5,
                    rect.center().y - text_galley.size().y * 0.5,
                ),
                text_galley,
                fg,
            );
        }
    }
    resp
}

/// Official M3 **Single-Select Segmented Button** (`40dp` height, `full` outer pill ends,
/// connected `1dp outline` border, `secondary-container` active segment with `18dp` `check` symbol).
pub fn m3_segmented_button_row(
    ui: &mut Ui,
    pal: &M3Palette,
    total_width: f32,
    labels: &[&str],
    selected_index: Option<usize>,
) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    let count = labels.len();
    let seg_w = (total_width / count as f32).max(52.0);
    let mut clicked_idx = None;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, &lbl) in labels.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(seg_w, 40.0), Sense::click());
            if resp.clicked() {
                clicked_idx = Some(i);
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }

            let cr = if count == 1 {
                CornerRadius::same(20)
            } else if i == 0 {
                CornerRadius {
                    nw: 20,
                    sw: 20,
                    ne: 0,
                    se: 0,
                }
            } else if i + 1 == count {
                CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 20,
                    se: 20,
                }
            } else {
                CornerRadius::ZERO
            };

            let is_sel = selected_index == Some(i);
            let state_alpha = if resp.is_pointer_button_down_on() {
                0.12
            } else if resp.hovered() {
                0.08
            } else {
                0.0
            };

            let (fill, fg) = if is_sel {
                (
                    blend_state_layer(
                        pal.secondary_container,
                        pal.on_secondary_container,
                        state_alpha,
                    ),
                    pal.on_secondary_container,
                )
            } else {
                (
                    blend_state_layer(pal.surface, pal.on_surface, state_alpha),
                    pal.on_surface,
                )
            };

            ui.painter().rect(
                rect,
                cr,
                fill,
                Stroke::new(1.0_f32, pal.outline),
                StrokeKind::Inside,
            );

            let galley = ui
                .painter()
                .layout_no_wrap(lbl.to_string(), m3_label_large(), fg);
            let show_check = is_sel && (galley.size().x + 28.0 <= seg_w);
            if show_check {
                let cw = 18.0 + 6.0 + galley.size().x;
                let sx = rect.center().x - cw * 0.5;
                let mut buf = [0u8; 4];
                ui.painter().text(
                    egui::pos2(sx + 9.0, rect.center().y),
                    Align2::CENTER_CENTER,
                    sym::CHECK.encode_utf8(&mut buf),
                    m3_symbol_font(18.0),
                    fg,
                );
                ui.painter().galley(
                    egui::pos2(sx + 24.0, rect.center().y - galley.size().y * 0.5),
                    galley,
                    fg,
                );
            } else {
                ui.painter().galley(
                    egui::pos2(
                        rect.center().x - galley.size().x * 0.5,
                        rect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    fg,
                );
            }
        }
    });

    clicked_idx
}
