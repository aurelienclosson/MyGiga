//! Official Google **Material 3 Design Kit** selection, value, feedback, and badge controls.
//!
//! Owns the interactive M3 Switch (`52×32dp`), M3 Chips (`32dp` height, `8dp` small corner radius),
//! M3 Discrete/Continuous Slider (`primary` active track + gap + `secondary-container` inactive
//! track, `20dp` thumb, stop dots, `inverse-surface` value bubble), M3 Linear Progress Indicator
//! (`4dp` track with gap), and official Espresso `"G"` window/tray icon assets.

use crate::config::PerfMode;
use crate::m3_tokens::{m3_label_medium, m3_symbol_font, sym, M3Palette};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

/// Official M3 **Switch** (`52×32dp` full-pill track; `surface-container-highest` + `2dp outline` +
/// `16dp` thumb when off; `primary` track + `24dp` `on-primary` thumb with `check` symbol when on).
pub fn m3_switch(ui: &mut Ui, pal: &M3Palette, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(52.0, 32.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let cr = CornerRadius::same(16);
        let pressed = resp.is_pointer_button_down_on();
        let hovered = resp.hovered();

        if *on {
            ui.painter().rect_filled(rect, cr, pal.primary);
            let thumb_cx = rect.right() - 16.0;
            let thumb_center = egui::pos2(thumb_cx, rect.center().y);
            if hovered || pressed {
                ui.painter().circle_filled(
                    thumb_center,
                    20.0,
                    Color32::from_rgba_unmultiplied(
                        pal.primary.r(),
                        pal.primary.g(),
                        pal.primary.b(),
                        if pressed { 34 } else { 22 },
                    ),
                );
            }
            let thumb_r = if pressed { 14.0 } else { 12.0 };
            ui.painter()
                .circle_filled(thumb_center, thumb_r, pal.on_primary);
            let mut buf = [0u8; 4];
            ui.painter().text(
                thumb_center,
                Align2::CENTER_CENTER,
                sym::CHECK.encode_utf8(&mut buf),
                m3_symbol_font(16.0),
                pal.on_primary_container,
            );
        } else {
            ui.painter().rect(
                rect,
                cr,
                pal.surface_container_highest,
                Stroke::new(2.0_f32, pal.outline),
                StrokeKind::Inside,
            );
            let thumb_cx = rect.left() + 16.0;
            let thumb_center = egui::pos2(thumb_cx, rect.center().y);
            if hovered || pressed {
                ui.painter().circle_filled(
                    thumb_center,
                    20.0,
                    Color32::from_rgba_unmultiplied(
                        pal.on_surface.r(),
                        pal.on_surface.g(),
                        pal.on_surface.b(),
                        if pressed { 30 } else { 20 },
                    ),
                );
            }
            let thumb_r = if pressed { 11.0 } else { 8.0 };
            ui.painter()
                .circle_filled(thumb_center, thumb_r, pal.outline);
        }
    }
    resp
}

#[derive(Debug, Clone, Copy)]
pub enum M3ChipStyle {
    AssistOutlined,
    TonalSecondary,
    TonalPrimary,
    TonalTertiary,
    TonalError,
}

/// Official M3 **Chip** (`32dp` height, **`8dp` (`small`) corner radius**, optional `18dp` leading symbol).
pub fn m3_chip(
    ui: &mut Ui,
    pal: &M3Palette,
    style: M3ChipStyle,
    symbol: Option<char>,
    label: &str,
) {
    let (bg, fg, sym_col, stroke) = match style {
        M3ChipStyle::AssistOutlined => (
            pal.surface,
            pal.on_surface,
            pal.primary,
            Stroke::new(1.0_f32, pal.outline),
        ),
        M3ChipStyle::TonalSecondary => (
            pal.secondary_container,
            pal.on_secondary_container,
            pal.on_secondary_container,
            Stroke::NONE,
        ),
        M3ChipStyle::TonalPrimary => (
            pal.primary_container,
            pal.on_primary_container,
            pal.on_primary_container,
            Stroke::NONE,
        ),
        M3ChipStyle::TonalTertiary => (
            pal.tertiary_container,
            pal.on_tertiary_container,
            pal.on_tertiary_container,
            Stroke::NONE,
        ),
        M3ChipStyle::TonalError => (
            pal.error_container,
            pal.on_error_container,
            pal.on_error_container,
            Stroke::NONE,
        ),
    };

    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), m3_label_medium(), fg);
    let horiz = if symbol.is_some() {
        8.0 + 18.0 + 6.0 + 12.0
    } else {
        24.0
    };
    let w = text_galley.size().x + horiz;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter()
            .rect(rect, CornerRadius::same(8), bg, stroke, StrokeKind::Inside);
        if let Some(ch) = symbol {
            let mut buf = [0u8; 4];
            ui.painter().text(
                egui::pos2(rect.left() + 17.0, rect.center().y),
                Align2::CENTER_CENTER,
                ch.encode_utf8(&mut buf),
                m3_symbol_font(18.0),
                sym_col,
            );
            ui.painter().galley(
                egui::pos2(
                    rect.left() + 32.0,
                    rect.center().y - text_galley.size().y * 0.5,
                ),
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
}

pub struct M3SliderOutcome {
    pub changed: bool,
    pub drag_released: bool,
}

/// Official M3 **Slider** (`primary` active track + handle gap + `secondary-container` inactive track,
/// `20dp` `primary` circular thumb with state halo, discrete stop dots, and `inverse-surface` value bubble).
#[allow(clippy::too_many_arguments)]
pub fn m3_slider_i32(
    ui: &mut Ui,
    pal: &M3Palette,
    id_salt: &str,
    value: &mut i32,
    min: i32,
    max: i32,
    step: i32,
    discrete_stops: usize,
    width: f32,
    format_bubble: impl Fn(i32) -> String,
) -> M3SliderOutcome {
    let _ = Id::new(id_salt);
    let mut outcome = M3SliderOutcome {
        changed: false,
        drag_released: false,
    };
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(width.max(96.0), 36.0), Sense::click_and_drag());
    let span = (max - min).max(1) as f32;
    let track_left = rect.left() + 12.0;
    let track_right = rect.right() - 12.0;
    let track_w = (track_right - track_left).max(10.0);

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let ratio = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
            let raw = min as f32 + ratio * span;
            let stepped = if step > 1 {
                (((raw - min as f32) / step as f32).round() as i32) * step + min
            } else {
                raw.round() as i32
            };
            let clamped = stepped.clamp(min, max);
            if clamped != *value {
                *value = clamped;
                outcome.changed = true;
            }
        }
    }
    if resp.drag_stopped() || (resp.clicked() && !resp.dragged()) {
        outcome.drag_released = true;
    }

    if ui.is_rect_visible(rect) {
        let ratio = ((*value - min) as f32 / span).clamp(0.0, 1.0);
        let thumb_x = track_left + ratio * track_w;
        let cy = rect.center().y;
        let gap = 14.0;

        if thumb_x - gap > track_left + 2.0 {
            let active_rect = Rect::from_min_max(
                egui::pos2(track_left, cy - 3.0),
                egui::pos2(thumb_x - gap, cy + 3.0),
            );
            ui.painter()
                .rect_filled(active_rect, CornerRadius::same(3), pal.primary);
        }
        if track_right > thumb_x + gap + 2.0 {
            let inactive_rect = Rect::from_min_max(
                egui::pos2(thumb_x + gap, cy - 3.0),
                egui::pos2(track_right, cy + 3.0),
            );
            ui.painter().rect_filled(
                inactive_rect,
                CornerRadius::same(3),
                pal.secondary_container,
            );
        }

        if discrete_stops >= 2 {
            for s in 0..discrete_stops {
                let st = s as f32 / (discrete_stops - 1) as f32;
                let sx = track_left + st * track_w;
                if (sx - thumb_x).abs() > gap + 2.0 {
                    let dot_col = if sx < thumb_x {
                        pal.on_primary
                    } else {
                        pal.primary
                    };
                    ui.painter().circle_filled(egui::pos2(sx, cy), 2.0, dot_col);
                }
            }
        }

        let thumb_c = egui::pos2(thumb_x, cy);
        if resp.hovered() || resp.dragged() {
            ui.painter().circle_filled(
                thumb_c,
                18.0,
                Color32::from_rgba_unmultiplied(
                    pal.primary.r(),
                    pal.primary.g(),
                    pal.primary.b(),
                    if resp.dragged() { 36 } else { 22 },
                ),
            );
        }
        ui.painter().circle_filled(thumb_c, 10.0, pal.primary);

        if resp.dragged() || resp.hovered() {
            let bubble_txt = format_bubble(*value);
            let galley =
                ui.painter()
                    .layout_no_wrap(bubble_txt, m3_label_medium(), pal.inverse_on_surface);
            let bsize = galley.size() + Vec2::new(16.0, 8.0);
            let bmin = egui::pos2(
                (thumb_x - bsize.x * 0.5).clamp(rect.left(), rect.right() - bsize.x),
                rect.top() - bsize.y + 2.0,
            );
            let brect = Rect::from_min_size(bmin, bsize);
            let layer_painter = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                Id::new("m3_slider_bubble"),
            ));
            layer_painter.rect_filled(brect, CornerRadius::same(12), pal.inverse_surface);
            layer_painter.galley(bmin + Vec2::new(8.0, 4.0), galley, pal.inverse_on_surface);
        }
    }

    outcome
}

/// Official M3 **Linear Progress Indicator** (`4dp` rounded track with `4dp` gap and end-stop dot).
pub fn m3_linear_progress(ui: &mut Ui, pal: &M3Palette, ratio: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 4.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let clamped = ratio.clamp(0.0, 1.0);
    let active_w = (w * clamped).max(4.0);
    let active_rect = Rect::from_min_max(rect.min, egui::pos2(rect.left() + active_w, rect.max.y));
    ui.painter()
        .rect_filled(active_rect, CornerRadius::same(2), pal.primary);

    let gap_start = rect.left() + active_w + 4.0;
    if gap_start < rect.right() - 2.0 {
        let track_rect = Rect::from_min_max(egui::pos2(gap_start, rect.min.y), rect.max);
        ui.painter()
            .rect_filled(track_rect, CornerRadius::same(2), pal.secondary_container);
        ui.painter().circle_filled(
            egui::pos2(rect.right() - 2.0, rect.center().y),
            2.0,
            pal.primary,
        );
    }
}

/// Embedded official de-speckled 512×512 RGBA Espresso **"G"** application logo (`assets/logo.png`).
pub const OFFICIAL_LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

/// Decodes the embedded official Espresso **"G"** logo resized to `side × side` RGBA pixels.
pub fn official_logo_rgba(side: u32) -> (Vec<u8>, u32, u32) {
    let decoded = image::load_from_memory_with_format(OFFICIAL_LOGO_PNG, image::ImageFormat::Png)
        .expect("Embedded assets/logo.png must be a valid RGBA PNG")
        .to_rgba8();
    let resized = if decoded.dimensions() == (side, side) {
        decoded
    } else {
        image::imageops::resize(&decoded, side, side, image::imageops::FilterType::Lanczos3)
    };
    (resized.into_raw(), side, side)
}

/// Uploads the official 512×512 RGBA Espresso **"G"** logo as a linear-filtered `egui` texture.
pub fn load_official_logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let decoded = image::load_from_memory_with_format(OFFICIAL_LOGO_PNG, image::ImageFormat::Png)
        .expect("Embedded assets/logo.png must be a valid RGBA PNG")
        .to_rgba8();
    let (w, h) = decoded.dimensions();
    let color_img =
        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], decoded.as_raw());
    ctx.load_texture(
        "mygiga_official_logo",
        color_img,
        egui::TextureOptions::LINEAR,
    )
}

/// Returns the 64×64 RGBA official Espresso **"G"** window icon for `ViewportBuilder::with_icon`.
pub fn load_window_icon_rgba() -> (Vec<u8>, u32, u32) {
    official_logo_rgba(64)
}

/// Returns the 32×32 RGBA official Espresso **"G"** icon for system tray & runtime viewport updates.
pub fn generate_badge_icon_rgba(_mode: PerfMode) -> (Vec<u8>, u32, u32) {
    official_logo_rgba(32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn official_logo_png_and_tray_icons_are_clean_and_speckle_free() {
        let (win_rgba, ww, wh) = load_window_icon_rgba();
        assert_eq!((ww, wh), (64, 64));
        assert_eq!(win_rgba.len(), 64 * 64 * 4);
        assert_eq!(win_rgba[3], 0, "top-left corner must be transparent");

        for mode in PerfMode::ALL {
            let (rgba, w, h) = generate_badge_icon_rgba(mode);
            assert_eq!((w, h), (32, 32));
            assert_eq!(rgba.len(), 32 * 32 * 4);
            assert_eq!(rgba[3], 0);
        }

        // Verify 512x512 embedded logo.png has strictly 1 connected non-zero-alpha component (zero speckles)
        let (full, fw, fh) = official_logo_rgba(512);
        assert_eq!((fw, fh), (512, 512));
        let total = (fw * fh) as usize;
        let mut visited = vec![false; total];
        let mut components = 0usize;
        let mut q = VecDeque::new();
        for y in 0..fh {
            for x in 0..fw {
                let idx = (y * fw + x) as usize;
                if full[idx * 4 + 3] > 0 && !visited[idx] {
                    components += 1;
                    visited[idx] = true;
                    q.push_back((x, y));
                    while let Some((cx, cy)) = q.pop_front() {
                        let x0 = cx.saturating_sub(1);
                        let x1 = (cx + 1).min(fw - 1);
                        let y0 = cy.saturating_sub(1);
                        let y1 = (cy + 1).min(fh - 1);
                        for ny in y0..=y1 {
                            for nx in x0..=x1 {
                                let nidx = (ny * fw + nx) as usize;
                                if !visited[nidx] && full[nidx * 4 + 3] > 0 {
                                    visited[nidx] = true;
                                    q.push_back((nx, ny));
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(
            components, 1,
            "Official logo.png must contain strictly 1 connected foreground component (0 stray speckles)"
        );
    }
}
