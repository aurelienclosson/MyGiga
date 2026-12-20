//! **Cooling** Material 3 Design Kit view: M3 Elevated Card header with `52×32dp` M3 Switch &
//! `40dp` M3 Segmented Buttons, interactive 2D Fan Curve Outlined Card, and M3 Slider hysteresis bar.

use crate::app::MyGigaApp;
use crate::bridge::{from_hw_manual_curve, to_hw_manual_curve};
use crate::i18n::{fan_curve_preset_label, tr, Language};
use crate::theme::tokens::{m3_body_medium, m3_title_small, sym};
use crate::theme::{
    m3_button, m3_chip, m3_elevated_card, m3_segmented_button_row, m3_slider_i32, m3_switch,
    M3ButtonStyle, M3ChipStyle,
};
use crate::ui::fan_canvas::{render_fan_curve_canvas, EditingFanTarget};
use eframe::egui::{Align, Layout, RichText, Ui};
use mygigacore::hw::FanCurvePreset;

pub fn render_cooling(app: &mut MyGigaApp, ui: &mut Ui) {
    let pal = app.palette;
    let lang = app.lang();
    let mut hw_curve = to_hw_manual_curve(&app.config.manual_curve);
    let mut should_commit_to_hw = false;

    // 1. Top Control Card (M3 Elevated Card, 12dp radius)
    m3_elevated_card(&pal).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.horizontal(|ui| {
            let mut active = hw_curve.enabled;
            if m3_switch(ui, &pal, &mut active).changed() {
                hw_curve.enabled = active;
                if active {
                    app.config.smart_auto_fan = false;
                }
                should_commit_to_hw = true;
            }
            ui.label(
                RichText::new(tr(
                    lang,
                    "Manual fan curve active",
                    "Courbe manuelle active",
                ))
                .font(m3_title_small())
                .color(pal.on_surface),
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for preset in FanCurvePreset::ALL.into_iter().rev() {
                    if m3_button(
                        ui,
                        &pal,
                        M3ButtonStyle::Text,
                        None,
                        fan_curve_preset_label(lang, preset),
                        68.0,
                        true,
                    )
                    .clicked()
                    {
                        let pts = preset.points();
                        if hw_curve.linked {
                            hw_curve.cpu_curve = pts.clone();
                            hw_curve.gpu_curve = pts;
                        } else if app.editing_fan == EditingFanTarget::GpuFan2 {
                            hw_curve.gpu_curve = pts;
                        } else {
                            hw_curve.cpu_curve = pts;
                        }
                        should_commit_to_hw = true;
                    }
                }
            });
        });

        let target_idx = if hw_curve.linked {
            Some(0)
        } else if app.editing_fan == EditingFanTarget::CpuFan1 {
            Some(1)
        } else {
            Some(2)
        };
        if let Some(sel) = m3_segmented_button_row(
            ui,
            &pal,
            ui.available_width(),
            &[
                tr(lang, "Linked (CPU + GPU)", "Synchronisés (CPU + GPU)"),
                tr(lang, "Fan 1 (CPU)", "Ventilateur 1 (CPU)"),
                tr(lang, "Fan 2 (GPU)", "Ventilateur 2 (GPU)"),
            ],
            target_idx,
        ) {
            match sel {
                0 => {
                    hw_curve.linked = true;
                    hw_curve.gpu_curve = hw_curve.cpu_curve.clone();
                }
                1 => {
                    hw_curve.linked = false;
                    app.editing_fan = EditingFanTarget::CpuFan1;
                }
                _ => {
                    hw_curve.linked = false;
                    app.editing_fan = EditingFanTarget::GpuFan2;
                }
            }
            should_commit_to_hw = true;
        }
    });

    // 2. Interactive 2D Manual Fan Curve Outlined Card
    let live_gpu_c = app
        .live
        .gpu
        .temperature_c
        .map(|t| t as f32)
        .or(app.live.hw.gpu_temp_c);
    let canvas_outcome = render_fan_curve_canvas(
        ui,
        &pal,
        lang,
        &mut hw_curve,
        app.editing_fan,
        app.live.hw.cpu_temp_c,
        live_gpu_c,
        262.0,
    );

    if canvas_outcome.changed {
        app.config.manual_curve = from_hw_manual_curve(&hw_curve);
    }
    if canvas_outcome.committed {
        should_commit_to_hw = true;
    }

    // 3. Bottom Hysteresis M3 Slider & Live EC Telemetry Chips
    m3_elevated_card(&pal).show(ui, |ui| {
        ui.horizontal(|ui| {
            let hyst_lbl = match lang {
                Language::En => format!("Hysteresis: {} °C", hw_curve.hysteresis_c),
                Language::Fr => format!("Hystérésis : {} °C", hw_curve.hysteresis_c),
            };
            ui.label(
                RichText::new(hyst_lbl)
                    .font(m3_body_medium())
                    .color(pal.on_surface),
            );
            let mut hyst_i32 = hw_curve.hysteresis_c as i32;
            let sl = m3_slider_i32(
                ui,
                &pal,
                "fan_hysteresis_slider",
                &mut hyst_i32,
                1,
                8,
                1,
                8,
                170.0,
                |v| format!("{v} °C"),
            );
            if sl.changed {
                hw_curve.hysteresis_c = hyst_i32 as u8;
                app.config.manual_curve = from_hw_manual_curve(&hw_curve);
            }
            if sl.drag_released {
                should_commit_to_hw = true;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                m3_chip(
                    ui,
                    &pal,
                    M3ChipStyle::TonalTertiary,
                    Some(sym::SHIELD),
                    tr(lang, "Auto EC Failsafe", "Failsafe EC auto"),
                );

                let st = &app.live.curve_status;
                if st.active {
                    let duty_txt = format!(
                        "CPU {}% (EC {}) • GPU {}%",
                        st.target_cpu_duty_pct, st.applied_cpu_raw_duty, st.target_gpu_duty_pct
                    );
                    m3_chip(
                        ui,
                        &pal,
                        M3ChipStyle::TonalPrimary,
                        Some(sym::MODE_FAN),
                        &duty_txt,
                    );
                } else {
                    let cpu_preview =
                        hw_curve.evaluate_cpu_duty(app.live.hw.cpu_temp_c.unwrap_or(55.0));
                    let preview_txt = match lang {
                        Language::En => format!("Simulated target: {cpu_preview}%"),
                        Language::Fr => format!("Cible simulée : {cpu_preview} %"),
                    };
                    m3_chip(ui, &pal, M3ChipStyle::AssistOutlined, None, &preview_txt);
                }
            });
        });
    });

    if should_commit_to_hw {
        app.config.manual_curve = from_hw_manual_curve(&hw_curve);
        app.persist_config();
        app.apply_manual_curve_state(hw_curve);
    }
}
