//! Interactive Official Google **Material Design 3 Design Kit** components (`4dp` grid):
//! - **M3 Standard Icon Button** (`40×40dp` circular hit target, `24dp` Material Symbol)
//! - **M3 Assist Chip** (`32dp` height, `8dp` `small` corner radius)
//! - **M3 Switch** (`52×32dp` full-pill track, `16dp`/`24dp` thumb with `check` glyph)
//! - **M3 List Item** (`56dp` / `68dp` row height, leading `24dp` symbol, trailing `52×32dp` switch)
//! - **M3 Buttons** (`40dp` height, `full` `20dp` pill radius — Filled, FilledError, FilledTonal, Outlined)
//! - **M3 Segmented Button** (`40dp` height, `full` outer pill ends, `1dp outline`, `check` active icon)
//! - **M3 Linear Progress Indicator** (`4dp` rounded track with `4dp` gap and stop dot)
//! - **M3 Status Banner**: `48dp` height, `12dp` corner radius, warm tonal `surface-container-high` / `error-container`

use super::tokens::{
    blend_state_layer, rgb, M3ColorTokens, M3_STATE_HOVER_ALPHA, M3_STATE_PRESS_ALPHA,
};
use super::{
    m3_body_medium, m3_label_large, m3_label_medium, m3_symbol_font, ICON_BRIGHTNESS_AUTO,
    ICON_CHECK, ICON_DARK_MODE, ICON_LIGHT_MODE,
};
use crate::cli::ThemePreference;
use crate::i18n::{tr, Language};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

/// Official **M3 Standard Icon Button**: `40×40dp` circular state-layer target with `24dp` Material Symbol.
pub fn m3_icon_button(ui: &mut Ui, symbol: &str, tooltip: &str, t: &M3ColorTokens) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
    let resp = resp.on_hover_text(tooltip);

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let fg = rgb(t.on_surface_variant);
        if resp.is_pointer_button_down_on() {
            let layer = blend_state_layer(rgb(t.surface), fg, M3_STATE_PRESS_ALPHA);
            p.circle_filled(rect.center(), 20.0, layer);
        } else if resp.hovered() {
            let layer = blend_state_layer(rgb(t.surface), fg, M3_STATE_HOVER_ALPHA);
            p.circle_filled(rect.center(), 20.0, layer);
        }
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            symbol,
            m3_symbol_font(24.0),
            fg,
        );
    }

    resp
}

/// Official **M3 Assist Chip**: `32dp` height, **`8dp` (`small`) corner radius**, `1dp outline-variant`
/// (or tonal container fill), optional `18dp` leading Material Symbol, and `Label Medium` text.
#[allow(dead_code)]
pub fn m3_assist_chip(
    ui: &mut Ui,
    leading_symbol: Option<&str>,
    label: &str,
    tonal: bool,
    t: &M3ColorTokens,
) {
    let (bg, fg, icon_col, border) = if tonal {
        (
            rgb(t.secondary_container),
            rgb(t.on_secondary_container),
            rgb(t.on_secondary_container),
            Color32::TRANSPARENT,
        )
    } else {
        (
            rgb(t.surface),
            rgb(t.on_surface),
            rgb(t.primary),
            rgb(t.outline_variant),
        )
    };

    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), m3_label_medium(), fg);
    let lead_w = if leading_symbol.is_some() {
        8.0 + 18.0 + 8.0
    } else {
        12.0
    };
    let total_w = lead_w + galley.size().x + 12.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 32.0), Sense::hover());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(8), bg);
        if border != Color32::TRANSPARENT {
            p.rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(1.0_f32, border),
                StrokeKind::Inside,
            );
        }

        if let Some(sym) = leading_symbol {
            p.text(
                Pos2::new(rect.left() + 8.0 + 9.0, rect.center().y),
                Align2::CENTER_CENTER,
                sym,
                m3_symbol_font(18.0),
                icon_col,
            );
        }

        p.galley(
            Pos2::new(
                rect.left() + lead_w,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            fg,
        );
    }
}

/// Official **M3 Switch**: `52×32dp` full-pill (`16dp` radius) track.
pub fn paint_m3_switch(
    painter: &egui::Painter,
    track_rect: Rect,
    checked: bool,
    hovered: bool,
    pressed: bool,
    enabled: bool,
    t: &M3ColorTokens,
) {
    let radius = CornerRadius::same(16);
    if checked {
        let mut track_col = rgb(t.primary);
        if !enabled {
            track_col = track_col.gamma_multiply(0.38);
        } else if pressed {
            track_col = blend_state_layer(track_col, rgb(t.on_primary), M3_STATE_PRESS_ALPHA);
        } else if hovered {
            track_col = blend_state_layer(track_col, rgb(t.on_primary), M3_STATE_HOVER_ALPHA);
        }
        painter.rect_filled(track_rect, radius, track_col);

        let thumb_center = Pos2::new(track_rect.right() - 16.0, track_rect.center().y);
        let thumb_r = if pressed && enabled { 13.0 } else { 12.0 };
        let thumb_col = if enabled {
            rgb(t.on_primary)
        } else {
            rgb(t.surface)
        };
        painter.circle_filled(thumb_center, thumb_r, thumb_col);
        painter.text(
            thumb_center,
            Align2::CENTER_CENTER,
            ICON_CHECK,
            m3_symbol_font(16.0),
            rgb(t.on_primary_container),
        );
    } else {
        let mut track_col = rgb(t.surface_container_highest);
        if pressed && enabled {
            track_col = blend_state_layer(track_col, rgb(t.on_surface), M3_STATE_PRESS_ALPHA);
        } else if hovered && enabled {
            track_col = blend_state_layer(track_col, rgb(t.on_surface), M3_STATE_HOVER_ALPHA);
        }
        let border_col = if enabled {
            rgb(t.outline)
        } else {
            rgb(t.on_surface).gamma_multiply(0.12)
        };
        painter.rect_filled(track_rect, radius, track_col);
        painter.rect_stroke(
            track_rect,
            radius,
            Stroke::new(2.0_f32, border_col),
            StrokeKind::Inside,
        );

        let thumb_center = Pos2::new(track_rect.left() + 16.0, track_rect.center().y);
        let thumb_r = if pressed && enabled { 11.0 } else { 8.0 };
        let thumb_col = if hovered && enabled {
            rgb(t.on_surface_variant)
        } else {
            border_col
        };
        painter.circle_filled(thumb_center, thumb_r, thumb_col);
    }
}

/// Official **M3 List Item (`54–68dp` height)** with leading `24dp` Material Symbol and trailing `52×32dp` M3 Switch.
pub fn m3_switch_list_item(
    ui: &mut Ui,
    leading_symbol: &str,
    title: &str,
    supporting_text: Option<&str>,
    checked: &mut bool,
    enabled: bool,
    t: &M3ColorTokens,
) -> Response {
    let item_h = if supporting_text.is_some() {
        68.0
    } else {
        54.0
    };
    let avail_w = ui.available_width();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(avail_w, item_h), sense);

    if resp.clicked() && enabled {
        *checked = !*checked;
        resp.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hovered = resp.hovered() && enabled;
        let pressed = resp.is_pointer_button_down_on() && enabled;

        if pressed {
            p.rect_filled(
                rect,
                CornerRadius::ZERO,
                blend_state_layer(rgb(t.surface), rgb(t.on_surface), M3_STATE_PRESS_ALPHA),
            );
        } else if hovered {
            p.rect_filled(
                rect,
                CornerRadius::ZERO,
                blend_state_layer(rgb(t.surface), rgb(t.on_surface), M3_STATE_HOVER_ALPHA),
            );
        }

        let icon_col = if enabled {
            rgb(t.on_surface_variant)
        } else {
            rgb(t.on_surface).gamma_multiply(0.38)
        };
        p.text(
            Pos2::new(rect.left() + 16.0 + 12.0, rect.center().y),
            Align2::CENTER_CENTER,
            leading_symbol,
            m3_symbol_font(24.0),
            icon_col,
        );

        let text_left = rect.left() + 56.0;
        let title_col = if enabled {
            rgb(t.on_surface)
        } else {
            rgb(t.on_surface).gamma_multiply(0.38)
        };

        if let Some(sub) = supporting_text {
            p.text(
                Pos2::new(text_left, rect.center().y - 9.0),
                Align2::LEFT_CENTER,
                title,
                m3_body_medium(),
                title_col,
            );
            p.text(
                Pos2::new(text_left, rect.center().y + 10.0),
                Align2::LEFT_CENTER,
                sub,
                m3_label_medium(),
                rgb(t.on_surface_variant),
            );
        } else {
            p.text(
                Pos2::new(text_left, rect.center().y),
                Align2::LEFT_CENTER,
                title,
                m3_body_medium(),
                title_col,
            );
        }

        let switch_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 16.0 - 52.0, rect.center().y - 16.0),
            Vec2::new(52.0, 32.0),
        );
        paint_m3_switch(p, switch_rect, *checked, hovered, pressed, enabled, t);
    }

    resp
}

pub enum M3ButtonVariant {
    Filled,
    FilledError,
    FilledTonal,
    Outlined,
}

/// Official **M3 Button**: **`40dp` height**, `full` pill radius (`20dp`), `24dp` horizontal padding.
pub fn m3_button(
    ui: &mut Ui,
    label: &str,
    leading_symbol: Option<&str>,
    variant: M3ButtonVariant,
    enabled: bool,
    t: &M3ColorTokens,
) -> Response {
    let (base_bg, base_fg, border_col) = match variant {
        M3ButtonVariant::Filled => (rgb(t.primary), rgb(t.on_primary), Color32::TRANSPARENT),
        M3ButtonVariant::FilledError => (rgb(t.error), rgb(t.on_error), Color32::TRANSPARENT),
        M3ButtonVariant::FilledTonal => (
            rgb(t.secondary_container),
            rgb(t.on_secondary_container),
            Color32::TRANSPARENT,
        ),
        M3ButtonVariant::Outlined => (rgb(t.surface), rgb(t.primary), rgb(t.outline)),
    };

    let fg = if enabled {
        base_fg
    } else {
        rgb(t.on_surface).gamma_multiply(0.38)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), m3_label_large(), fg);

    let (lead_pad, icon_block) = if leading_symbol.is_some() {
        (16.0, 18.0 + 8.0)
    } else {
        (24.0, 0.0)
    };
    let total_w = lead_pad + icon_block + galley.size().x + 24.0;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, 40.0), sense);

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if !enabled {
            if matches!(variant, M3ButtonVariant::Outlined) {
                rgb(t.surface)
            } else {
                rgb(t.on_surface).gamma_multiply(0.12)
            }
        } else if resp.is_pointer_button_down_on() {
            blend_state_layer(base_bg, base_fg, M3_STATE_PRESS_ALPHA)
        } else if resp.hovered() {
            blend_state_layer(base_bg, base_fg, M3_STATE_HOVER_ALPHA)
        } else {
            base_bg
        };

        p.rect_filled(rect, CornerRadius::same(20), bg);
        if border_col != Color32::TRANSPARENT {
            let bcol = if enabled {
                border_col
            } else {
                rgb(t.on_surface).gamma_multiply(0.12)
            };
            p.rect_stroke(
                rect,
                CornerRadius::same(20),
                Stroke::new(1.0_f32, bcol),
                StrokeKind::Inside,
            );
        }

        if let Some(sym) = leading_symbol {
            p.text(
                Pos2::new(rect.left() + 16.0 + 9.0, rect.center().y),
                Align2::CENTER_CENTER,
                sym,
                m3_symbol_font(18.0),
                fg,
            );
        }

        p.galley(
            Pos2::new(
                rect.left() + lead_pad + icon_block,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            fg,
        );
    }

    resp
}

/// Official **M3 Segmented Button (`40dp` height)** for `Light · Dark · System` (`EN` / `FR`).
pub fn m3_theme_segmented_button(
    ui: &mut Ui,
    pref: &mut ThemePreference,
    lang: Language,
    t: &M3ColorTokens,
) -> bool {
    let segments: [(ThemePreference, &str, &str); 3] = [
        (
            ThemePreference::Light,
            tr(lang, "Light", "Clair"),
            ICON_LIGHT_MODE,
        ),
        (
            ThemePreference::Dark,
            tr(lang, "Dark", "Sombre"),
            ICON_DARK_MODE,
        ),
        (
            ThemePreference::System,
            tr(lang, "System", "Système"),
            ICON_BRIGHTNESS_AUTO,
        ),
    ];
    let seg_w = 88.0;
    let total_w = seg_w * 3.0;
    let h = 40.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, h), Sense::hover());

    let mut changed = false;
    for (idx, (mode, label, fallback_icon)) in segments.iter().enumerate() {
        let x = outer.left() + (idx as f32) * seg_w;
        let seg_rect = Rect::from_min_size(Pos2::new(x, outer.top()), Vec2::new(seg_w, h));
        let id = ui.make_persistent_id(("m3_seg_btn", *label));
        let resp = ui.interact(seg_rect, id, Sense::click());
        if resp.clicked() && *pref != *mode {
            *pref = *mode;
            changed = true;
        }

        if ui.is_rect_visible(seg_rect) {
            let p = ui.painter();
            let active = *pref == *mode;
            let cr = match idx {
                0 => CornerRadius {
                    nw: 20,
                    sw: 20,
                    ne: 0,
                    se: 0,
                },
                2 => CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 20,
                    se: 20,
                },
                _ => CornerRadius::ZERO,
            };

            let base_bg = if active {
                rgb(t.secondary_container)
            } else {
                rgb(t.surface)
            };
            let fg = if active {
                rgb(t.on_secondary_container)
            } else {
                rgb(t.on_surface)
            };
            let bg = if resp.is_pointer_button_down_on() {
                blend_state_layer(base_bg, fg, M3_STATE_PRESS_ALPHA)
            } else if resp.hovered() {
                blend_state_layer(base_bg, fg, M3_STATE_HOVER_ALPHA)
            } else {
                base_bg
            };

            p.rect_filled(seg_rect, cr, bg);
            p.rect_stroke(
                seg_rect,
                cr,
                Stroke::new(1.0_f32, rgb(t.outline)),
                StrokeKind::Inside,
            );

            let icon_glyph = if active { ICON_CHECK } else { *fallback_icon };
            let galley = p.layout_no_wrap((*label).to_string(), m3_label_medium(), fg);
            let content_w = 18.0 + 6.0 + galley.size().x;
            let start_x = seg_rect.center().x - content_w * 0.5;

            p.text(
                Pos2::new(start_x + 9.0, seg_rect.center().y),
                Align2::CENTER_CENTER,
                icon_glyph,
                m3_symbol_font(18.0),
                fg,
            );
            p.galley(
                Pos2::new(start_x + 24.0, seg_rect.center().y - galley.size().y * 0.5),
                galley,
                fg,
            );
        }
    }

    changed
}

/// Official **M3 Linear Progress Indicator**: `4dp` rounded track (`primary` + `4dp` gap + `secondary-container` + stop dot).
pub fn m3_linear_progress_indicator(ui: &mut Ui, progress: f32, t: &M3ColorTokens) {
    let clamped = progress.clamp(0.0, 1.0);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 4.0), Sense::hover());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let active_w = if clamped <= 0.001 {
            0.0
        } else {
            (rect.width() * clamped).max(4.0).min(rect.width())
        };

        if active_w > 0.0 {
            let active_rect = Rect::from_min_size(rect.min, Vec2::new(active_w, 4.0));
            p.rect_filled(active_rect, CornerRadius::same(2), rgb(t.primary));
        }

        let track_left = if active_w > 0.0 {
            rect.left() + active_w + 4.0
        } else {
            rect.left()
        };
        if track_left < rect.right() - 2.0 {
            let track_rect = Rect::from_min_max(
                Pos2::new(track_left, rect.top()),
                Pos2::new(rect.right(), rect.bottom()),
            );
            p.rect_filled(
                track_rect,
                CornerRadius::same(2),
                rgb(t.secondary_container),
            );
            p.circle_filled(
                Pos2::new(rect.right() - 2.0, rect.center().y),
                2.0,
                rgb(t.primary),
            );
        }
    }
}

/// Warm tonal **M3 Status Banner**: `48dp` height, `12dp` corner radius, `surface-container-high`
/// (or `error-container` on error) — never renders a bright white `inverse-surface` bar in Dark mode.
pub fn m3_snackbar(ui: &mut Ui, message: &str, is_error: bool, t: &M3ColorTokens) {
    let (bg, fg, border) = if is_error {
        (
            rgb(t.error_container),
            rgb(t.on_error_container),
            rgb(t.error),
        )
    } else {
        (
            rgb(t.surface_container_high),
            rgb(t.on_surface),
            rgb(t.outline_variant),
        )
    };

    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 48.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(12), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
        p.text(
            Pos2::new(rect.left() + 16.0, rect.center().y),
            Align2::LEFT_CENTER,
            message,
            m3_body_medium(),
            fg,
        );
    }
}
