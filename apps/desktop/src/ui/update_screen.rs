//! Fullscreen minimalist `UpdateScreen` installation overlay (`#050507` background, draggable top
//! strip, subtle Espresso emblem + orbital spinner, fluid `0–100%` progress bar, and EN/FR stage).

use crate::app::MyGigaApp;
use crate::i18n::{tr, Language};
use crate::theme::tokens::{m3_body_medium, m3_body_small, m3_title_medium};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use std::f32::consts::TAU;
use std::time::Duration;

const OVERLAY_BG: Color32 = Color32::from_rgb(0x05, 0x05, 0x07);
const TRACK_BG: Color32 = Color32::from_rgb(0x1E, 0x1A, 0x18);
const ESPRESSO_ACCENT: Color32 = Color32::from_rgb(0xE5, 0xBF, 0xA0);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF2, 0xE7, 0xDF);
const TEXT_MUTED: Color32 = Color32::from_rgb(0xA8, 0x99, 0x90);

pub fn render_update_screen(app: &mut MyGigaApp, ctx: &egui::Context) {
    let lang = app.lang();
    let snap = app.updater.overlay_snapshot();
    if !snap.installing {
        if let Some(err) = snap.last_error {
            let msg = err.message(lang);
            if app.status_msg != msg {
                app.set_status(msg, true);
            }
        }
        return;
    }

    let screen = ctx.screen_rect();
    let logo_id = app.logo_texture.id();

    egui::Area::new(Id::new("mygiga_fullscreen_update_screen"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (full_rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            let painter = ui.painter();

            // Solid `#050507` fullscreen backdrop blocking underlying UI
            painter.rect_filled(full_rect, CornerRadius::ZERO, OVERLAY_BG);

            // Draggable top title area (`36dp`) for window movement during update
            let drag_rect = Rect::from_min_size(full_rect.min, Vec2::new(full_rect.width(), 36.0));
            let drag_resp = ui.interact(
                drag_rect,
                Id::new("mygiga_update_screen_title_drag"),
                Sense::click_and_drag(),
            );
            if drag_resp.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            let center = full_rect.center();

            // Subtle animated orbital spinner around official MyGiga emblem
            let t = ctx.input(|i| i.time) as f32;
            let emblem_center = Pos2::new(center.x, center.y - 54.0);
            let badge_rect = Rect::from_center_size(emblem_center, Vec2::splat(56.0));
            painter.rect(
                badge_rect,
                CornerRadius::same(16),
                Color32::from_rgb(0x14, 0x11, 0x10),
                Stroke::new(1.0_f32, Color32::from_rgb(0x32, 0x29, 0x24)),
                StrokeKind::Inside,
            );
            let img_rect = Rect::from_center_size(emblem_center, Vec2::splat(38.0));
            painter.image(
                logo_id,
                img_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );

            // Orbital spinner arc (24 segments covering 110 degrees)
            let orbit_r = 40.0_f32;
            let base_angle = t * 2.6_f32;
            let arc_span = TAU * 0.30_f32;
            let steps = 20usize;
            let mut pts = Vec::with_capacity(steps + 1);
            for idx in 0..=steps {
                let frac = idx as f32 / steps as f32;
                let ang = base_angle + frac * arc_span;
                pts.push(Pos2::new(
                    emblem_center.x + orbit_r * ang.cos(),
                    emblem_center.y + orbit_r * ang.sin(),
                ));
            }
            painter.circle_stroke(
                emblem_center,
                orbit_r,
                Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(229, 191, 160, 26)),
            );
            painter.add(egui::Shape::line(
                pts,
                Stroke::new(2.2_f32, ESPRESSO_ACCENT),
            ));

            // Title & target version
            let title = if snap.target_version.is_empty() {
                tr(lang, "Updating MyGiga", "Mise à jour de MyGiga").to_string()
            } else {
                match lang {
                    Language::En => format!("Updating to MyGiga v{}", snap.target_version),
                    Language::Fr => format!("Mise à jour vers MyGiga v{}", snap.target_version),
                }
            };
            painter.text(
                Pos2::new(center.x, center.y + 12.0),
                Align2::CENTER_CENTER,
                title,
                m3_title_medium(),
                TEXT_PRIMARY,
            );

            // Smooth animated 0..=100% progress bar
            let target_ratio = (snap.percent as f32 / 100.0).clamp(0.0, 1.0);
            let smooth_ratio = ctx.animate_value_with_time(
                Id::new("mygiga_update_smooth_pct"),
                target_ratio,
                0.16,
            );

            let bar_w = 320.0_f32.min((full_rect.width() - 80.0).max(180.0));
            let bar_rect =
                Rect::from_center_size(Pos2::new(center.x, center.y + 44.0), Vec2::new(bar_w, 6.0));
            painter.rect_filled(bar_rect, CornerRadius::same(3), TRACK_BG);

            let fill_w = (bar_w * smooth_ratio).max(6.0);
            let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
            painter.rect_filled(fill_rect, CornerRadius::same(3), ESPRESSO_ACCENT);

            // Stage label (`Preparing…` / `Downloading… X%` / `Installing and restarting…`)
            let stage_label = snap.stage.label(lang, snap.percent);
            painter.text(
                Pos2::new(center.x, center.y + 68.0),
                Align2::CENTER_CENTER,
                stage_label,
                m3_body_medium(),
                TEXT_MUTED,
            );

            if snap.total_bytes > 0 {
                let mb_got = snap.got_bytes as f64 / (1024.0 * 1024.0);
                let mb_tot = snap.total_bytes as f64 / (1024.0 * 1024.0);
                let unit = tr(lang, "MB", "Mo");
                painter.text(
                    Pos2::new(center.x, center.y + 90.0),
                    Align2::CENTER_CENTER,
                    format!("{mb_got:.1} {unit} / {mb_tot:.1} {unit}"),
                    m3_body_small(),
                    Color32::from_rgb(0x78, 0x6C, 0x65),
                );
            }
        });

    ctx.request_repaint_after(Duration::from_millis(16));
}
