//! Interactive 2D **Material 3** Manual Fan Curve Canvas (`30..100 °C` vs `0..100 %`).
//!
//! Plotted strictly with official M3 `md.sys.color.*` Espresso Light & Dark roles (`surface`,
//! `outline-variant` gridlines, `primary` curve stroke & `primary-container` translucent fill,
//! `tertiary` secondary fan curve, `error` thermal safety threshold, and `primary` / `on-primary`
//! circular handles).

use crate::i18n::{tr, Language};
use crate::theme::tokens::{m3_body_small, m3_label_medium, M3Palette};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2,
};
use mygigacore::hw::{percent_to_ec_duty, CurvePoint, ManualFanCurveConfig};

const MIN_X_TEMP: f32 = 30.0;
const MAX_X_TEMP: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditingFanTarget {
    #[default]
    CpuFan1,
    GpuFan2,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CurveCanvasOutcome {
    pub changed: bool,
    pub committed: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_fan_curve_canvas(
    ui: &mut Ui,
    pal: &M3Palette,
    lang: Language,
    cfg: &mut ManualFanCurveConfig,
    editing_target: EditingFanTarget,
    live_cpu_temp: Option<f32>,
    live_gpu_temp: Option<f32>,
    desired_height: f32,
) -> CurveCanvasOutcome {
    let mut outcome = CurveCanvasOutcome::default();
    let avail_w = ui.available_width().max(320.0);
    let (canvas_rect, response) =
        ui.allocate_exact_size(Vec2::new(avail_w, desired_height), Sense::click_and_drag());

    if !ui.is_rect_visible(canvas_rect) {
        return outcome;
    }

    let painter = ui.painter_at(canvas_rect);
    // Official M3 Outlined Card surface (12dp medium corner radius, 1dp outline-variant)
    painter.rect(
        canvas_rect,
        CornerRadius::same(12),
        pal.surface,
        Stroke::new(1.0_f32, pal.outline_variant),
        StrokeKind::Inside,
    );

    let plot = Rect::from_min_max(
        egui::pos2(canvas_rect.left() + 48.0, canvas_rect.top() + 20.0),
        egui::pos2(canvas_rect.right() - 20.0, canvas_rect.bottom() - 28.0),
    );

    let temp_to_x = |t: f32| -> f32 {
        let ratio = ((t - MIN_X_TEMP) / (MAX_X_TEMP - MIN_X_TEMP)).clamp(0.0, 1.0);
        plot.left() + ratio * plot.width()
    };
    let duty_to_y = |d: f32| -> f32 {
        let ratio = (d / 100.0).clamp(0.0, 1.0);
        plot.bottom() - ratio * plot.height()
    };
    let x_to_temp = |x: f32| -> u8 {
        let ratio = ((x - plot.left()) / plot.width().max(1.0)).clamp(0.0, 1.0);
        (MIN_X_TEMP + ratio * (MAX_X_TEMP - MIN_X_TEMP)).round() as u8
    };
    let y_to_duty = |y: f32| -> u8 {
        let ratio = ((plot.bottom() - y) / plot.height().max(1.0)).clamp(0.0, 1.0);
        (ratio * 100.0).round() as u8
    };

    // 1. Mandatory Thermal Safety Zone (>= 85 °C => >= 80 %, >= 90 °C => 100 %) using M3 error role
    let x_85 = temp_to_x(85.0);
    let x_90 = temp_to_x(90.0);
    let safety_rect = Rect::from_min_max(egui::pos2(x_85, plot.top()), plot.max);
    painter.rect_filled(
        safety_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(
            pal.error_container.r(),
            pal.error_container.g(),
            pal.error_container.b(),
            if pal.is_dark { 44 } else { 90 },
        ),
    );
    painter.line_segment(
        [
            egui::pos2(x_85, plot.top()),
            egui::pos2(x_85, plot.bottom()),
        ],
        Stroke::new(1.0_f32, pal.error.gamma_multiply(0.55)),
    );
    let y_80 = duty_to_y(80.0);
    let y_100 = duty_to_y(100.0);
    painter.add(Shape::line(
        vec![
            egui::pos2(x_85, y_80),
            egui::pos2(x_90, y_80),
            egui::pos2(x_90, y_100),
            egui::pos2(plot.right(), y_100),
        ],
        Stroke::new(1.2_f32, pal.error.gamma_multiply(0.75)),
    ));
    painter.text(
        egui::pos2(plot.right() - 6.0, plot.top() + 4.0),
        Align2::RIGHT_TOP,
        tr(lang, "EC Floor ≥ 85 °C", "Seuil EC ≥ 85 °C"),
        m3_label_medium(),
        pal.error,
    );

    // 2. M3 outline-variant gridlines + Body Small axis labels
    let grid_stroke = Stroke::new(1.0_f32, pal.outline_variant);
    for pct in [0u8, 25, 50, 75, 100] {
        let y = duty_to_y(pct as f32);
        painter.line_segment(
            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            grid_stroke,
        );
        painter.text(
            egui::pos2(plot.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            format!("{pct}%"),
            m3_body_small(),
            pal.on_surface_variant,
        );
    }

    for temp in [30u8, 40, 50, 60, 70, 80, 90, 100] {
        let x = temp_to_x(temp as f32);
        painter.line_segment(
            [egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())],
            grid_stroke,
        );
        painter.text(
            egui::pos2(x, plot.bottom() + 8.0),
            Align2::CENTER_TOP,
            format!("{temp}°C"),
            m3_body_small(),
            pal.on_surface_variant,
        );
    }

    // 3. Drag-and-drop control point editing
    let edit_gpu = !cfg.linked && editing_target == EditingFanTarget::GpuFan2;
    let drag_state_id = Id::new("mygiga_fan_curve_drag_idx");
    let mut active_drag_idx: Option<usize> =
        ui.ctx().data_mut(|d| d.get_temp::<usize>(drag_state_id));

    let pointer_pos = response
        .interact_pointer_pos()
        .or_else(|| ui.ctx().pointer_hover_pos());

    {
        let pts: &mut Vec<CurvePoint> = if edit_gpu {
            &mut cfg.gpu_curve
        } else {
            &mut cfg.cpu_curve
        };

        if response.drag_started() {
            if let Some(pos) = pointer_pos {
                let mut best: Option<(usize, f32)> = None;
                for (i, p) in pts.iter().enumerate() {
                    let px = egui::pos2(temp_to_x(p.temp_c as f32), duty_to_y(p.duty_pct as f32));
                    let dist = px.distance(pos);
                    if dist <= 22.0 && best.is_none_or(|(_, d)| dist < d) {
                        best = Some((i, dist));
                    }
                }
                active_drag_idx = best.map(|(i, _)| i);
                ui.ctx().data_mut(|d| {
                    if let Some(i) = active_drag_idx {
                        d.insert_temp(drag_state_id, i);
                    } else {
                        d.remove::<usize>(drag_state_id);
                    }
                });
            }
        }

        if response.dragged() {
            if let (Some(idx), Some(pos)) = (active_drag_idx, pointer_pos) {
                if idx < pts.len() {
                    let min_t = if idx == 0 {
                        30u8
                    } else {
                        pts[idx - 1].temp_c.saturating_add(2)
                    };
                    let max_t = if idx + 1 < pts.len() {
                        pts[idx + 1].temp_c.saturating_sub(2)
                    } else {
                        100u8
                    };
                    let new_t = x_to_temp(pos.x).clamp(min_t, max_t.max(min_t));

                    let min_d_neighbor = if idx == 0 { 0u8 } else { pts[idx - 1].duty_pct };
                    let max_d_neighbor = if idx + 1 < pts.len() {
                        pts[idx + 1].duty_pct
                    } else {
                        100u8
                    };
                    let safety_floor = if new_t >= 90 {
                        100u8
                    } else if new_t >= 85 {
                        80u8
                    } else {
                        0u8
                    };
                    let low_d = min_d_neighbor.max(safety_floor);
                    let high_d = max_d_neighbor.max(low_d);
                    let new_d = y_to_duty(pos.y).clamp(low_d, high_d);

                    if pts[idx].temp_c != new_t || pts[idx].duty_pct != new_d {
                        pts[idx].temp_c = new_t;
                        pts[idx].duty_pct = new_d;
                        outcome.changed = true;
                    }
                }
            }
        }

        if response.drag_stopped() {
            if active_drag_idx.is_some() {
                outcome.committed = true;
            }
            active_drag_idx = None;
            ui.ctx().data_mut(|d| d.remove::<usize>(drag_state_id));
        }
    }

    if cfg.linked && outcome.changed {
        cfg.gpu_curve = cfg.cpu_curve.clone();
    }

    // 4. Secondary fan curve in background when unlinked (M3 tertiary role)
    if !cfg.linked {
        let bg_points: Vec<Pos2> = (30..=100)
            .map(|t| {
                let tf = t as f32;
                let d = if edit_gpu {
                    cfg.evaluate_cpu_duty(tf)
                } else {
                    cfg.evaluate_gpu_duty(tf)
                };
                egui::pos2(temp_to_x(tf), duty_to_y(d as f32))
            })
            .collect();
        let sec_col = if edit_gpu {
            pal.primary.gamma_multiply(0.45)
        } else {
            pal.tertiary.gamma_multiply(0.65)
        };
        painter.add(Shape::line(bg_points, Stroke::new(1.8_f32, sec_col)));
    }

    // 5. Smooth M3 primary-container translucent fill + 2.5dp primary curve stroke
    let main_color = if edit_gpu { pal.tertiary } else { pal.primary };
    let container_base = if edit_gpu {
        pal.tertiary_container
    } else {
        pal.primary_container
    };
    let top_alpha = if pal.is_dark { 85 } else { 115 };
    let bot_alpha = if pal.is_dark { 10 } else { 16 };
    let fill_top_col = Color32::from_rgba_unmultiplied(
        container_base.r(),
        container_base.g(),
        container_base.b(),
        top_alpha,
    );
    let fill_bot_col = Color32::from_rgba_unmultiplied(
        container_base.r(),
        container_base.g(),
        container_base.b(),
        bot_alpha,
    );

    let sampled: Vec<Pos2> = (30..=100)
        .map(|t| {
            let tf = t as f32;
            let d = if edit_gpu {
                cfg.evaluate_gpu_duty(tf)
            } else {
                cfg.evaluate_cpu_duty(tf)
            };
            egui::pos2(temp_to_x(tf), duty_to_y(d as f32))
        })
        .collect();

    if sampled.len() >= 2 {
        let mut mesh = Mesh::default();
        for (i, &pt) in sampled.iter().enumerate() {
            let top_idx = mesh.vertices.len() as u32;
            mesh.colored_vertex(pt, fill_top_col);
            mesh.colored_vertex(egui::pos2(pt.x, plot.bottom()), fill_bot_col);
            if i > 0 {
                let prev_top = top_idx - 2;
                let prev_bot = top_idx - 1;
                let cur_top = top_idx;
                let cur_bot = top_idx + 1;
                mesh.add_triangle(prev_top, prev_bot, cur_top);
                mesh.add_triangle(cur_top, prev_bot, cur_bot);
            }
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(sampled, Stroke::new(2.5_f32, main_color)));
    }

    // 6. Live temperature crosshair lines (drawn beneath handles so grid stays subtle)
    let live_temp_opt = if edit_gpu {
        live_gpu_temp.or(live_cpu_temp)
    } else {
        live_cpu_temp
    };
    let live_operating_point = live_temp_opt.filter(|&t| t > 1.0).map(|live_t| {
        let clamped_t = live_t.clamp(MIN_X_TEMP, MAX_X_TEMP);
        let live_duty = if edit_gpu {
            cfg.evaluate_gpu_duty(live_t)
        } else {
            cfg.evaluate_cpu_duty(live_t)
        };
        let lx = temp_to_x(clamped_t);
        let ly = duty_to_y(live_duty as f32);
        let cross_col = pal.tertiary.gamma_multiply(0.50);
        painter.line_segment(
            [egui::pos2(lx, plot.top()), egui::pos2(lx, plot.bottom())],
            Stroke::new(1.0_f32, cross_col),
        );
        painter.line_segment(
            [egui::pos2(plot.left(), ly), egui::pos2(plot.right(), ly)],
            Stroke::new(1.0_f32, cross_col),
        );
        (live_t, live_duty, egui::pos2(lx, ly))
    });

    // 7. Official M3 circular primary control handles with on-primary centers
    let active_pts = if edit_gpu {
        &cfg.gpu_curve
    } else {
        &cfg.cpu_curve
    };
    let mut hovered_tooltip: Option<(Pos2, String)> = None;
    let mut handle_positions: Vec<Pos2> = Vec::with_capacity(active_pts.len());

    for (i, p) in active_pts.iter().enumerate() {
        let pos = egui::pos2(temp_to_x(p.temp_c as f32), duty_to_y(p.duty_pct as f32));
        handle_positions.push(pos);
        let is_dragged = active_drag_idx == Some(i);
        let is_hovered = pointer_pos.is_some_and(|mp| mp.distance(pos) <= 14.0);

        if is_dragged || is_hovered {
            painter.circle_filled(
                pos,
                14.0,
                Color32::from_rgba_unmultiplied(main_color.r(), main_color.g(), main_color.b(), 36),
            );
            painter.circle_filled(pos, 8.0, main_color);
            painter.circle_filled(pos, 3.5, pal.on_primary);
            let raw_ec = percent_to_ec_duty(p.duty_pct);
            hovered_tooltip = Some((
                pos,
                format!("{} °C → {} % (EC {}/229)", p.temp_c, p.duty_pct, raw_ec),
            ));
        } else {
            painter.circle_filled(pos, 6.5, main_color);
            painter.circle_filled(pos, 3.0, pal.on_primary);
        }
    }

    // 8. Live operating dot + collision-free M3 Pill Badge (drawn above handles & polyline)
    if let Some((live_t, live_duty, live_pos)) = live_operating_point {
        painter.circle_filled(
            live_pos,
            9.0,
            Color32::from_rgba_unmultiplied(
                pal.tertiary.r(),
                pal.tertiary.g(),
                pal.tertiary.b(),
                58,
            ),
        );
        painter.circle_filled(live_pos, 4.5, pal.tertiary);

        if hovered_tooltip.is_none() {
            let badge_txt = match lang {
                Language::En => format!("Now: {live_t:.0} °C → {live_duty}%"),
                Language::Fr => format!("Actuel : {live_t:.0} °C → {live_duty}%"),
            };
            let galley = painter.layout_no_wrap(badge_txt, m3_label_medium(), pal.on_surface);
            let pill_size = galley.size() + Vec2::new(14.0, 6.0);

            // Evaluate 4 candidate quadrants (preferring above-left above the rising fan slope)
            let candidates = [
                egui::pos2(
                    live_pos.x - pill_size.x - 10.0,
                    live_pos.y - pill_size.y - 12.0,
                ),
                egui::pos2(live_pos.x + 10.0, live_pos.y - pill_size.y - 12.0),
                egui::pos2(live_pos.x + 10.0, live_pos.y + 12.0),
                egui::pos2(live_pos.x - pill_size.x - 10.0, live_pos.y + 12.0),
            ];
            let legend_guard =
                Rect::from_min_size(egui::pos2(plot.left(), plot.top()), Vec2::new(340.0, 22.0));
            let safety_guard = Rect::from_min_size(
                egui::pos2(plot.right() - 108.0, plot.top()),
                Vec2::new(108.0, 22.0),
            );

            let mut best_rect = Rect::from_min_size(candidates[0], pill_size);
            let mut best_score = f32::NEG_INFINITY;
            for (rank, cand_min) in candidates.iter().enumerate() {
                let clamped_min = egui::pos2(
                    cand_min.x.clamp(
                        plot.left() + 6.0,
                        (plot.right() - pill_size.x - 6.0).max(plot.left() + 6.0),
                    ),
                    cand_min.y.clamp(
                        plot.top() + 24.0,
                        (plot.bottom() - pill_size.y - 6.0).max(plot.top() + 24.0),
                    ),
                );
                let rect = Rect::from_min_size(clamped_min, pill_size);
                let expanded = rect.expand(5.0);
                let min_handle_dist = handle_positions
                    .iter()
                    .chain(std::iter::once(&live_pos))
                    .map(|&hp| expanded.distance_to_pos(hp))
                    .fold(f32::INFINITY, f32::min);
                let guard_penalty =
                    if rect.intersects(legend_guard) || rect.intersects(safety_guard) {
                        40.0
                    } else {
                        0.0
                    };
                // Slight tie-breaker preference for above-left (rank 0)
                let score = min_handle_dist - guard_penalty - (rank as f32 * 0.5);
                if score > best_score {
                    best_score = score;
                    best_rect = rect;
                }
            }

            painter.rect(
                best_rect,
                CornerRadius::same(6),
                pal.surface_container_highest,
                Stroke::new(1.0_f32, pal.outline_variant),
                StrokeKind::Inside,
            );
            painter.galley(best_rect.min + Vec2::new(7.0, 3.0), galley, pal.on_surface);
        }
    }

    if let Some((pt_pos, tip)) = hovered_tooltip {
        let galley = painter.layout_no_wrap(tip, m3_label_medium(), pal.inverse_on_surface);
        let box_size = galley.size() + Vec2::new(16.0, 8.0);
        let mut tip_min = egui::pos2(pt_pos.x - box_size.x * 0.5, pt_pos.y - box_size.y - 12.0);
        tip_min.x = tip_min.x.clamp(
            canvas_rect.left() + 8.0,
            canvas_rect.right() - box_size.x - 8.0,
        );
        if tip_min.y < canvas_rect.top() + 4.0 {
            tip_min.y = pt_pos.y + 12.0;
        }
        let tip_rect = Rect::from_min_size(tip_min, box_size);
        painter.rect_filled(tip_rect, CornerRadius::same(8), pal.inverse_surface);
        painter.galley(
            tip_min + Vec2::new(8.0, 4.0),
            galley,
            pal.inverse_on_surface,
        );
    } else {
        let legend = if cfg.linked {
            tr(
                lang,
                "Fans 1 & 2 linked • Drag points (30–100 °C)",
                "Ventilateurs 1 & 2 synchronisés • Glissez les points (30–100 °C)",
            )
        } else if edit_gpu {
            tr(
                lang,
                "Editing: Fan 2 (GPU) • Primary curve = Fan 1 (CPU)",
                "Édition : Ventilateur 2 (GPU) • Courbe primaire = Ventilateur 1 (CPU)",
            )
        } else {
            tr(
                lang,
                "Editing: Fan 1 (CPU) • Tertiary curve = Fan 2 (GPU)",
                "Édition : Ventilateur 1 (CPU) • Courbe tertiaire = Ventilateur 2 (GPU)",
            )
        };
        painter.text(
            egui::pos2(plot.left() + 8.0, plot.top() + 4.0),
            Align2::LEFT_TOP,
            legend,
            m3_body_small(),
            pal.on_surface_variant,
        );
    }

    outcome
}
