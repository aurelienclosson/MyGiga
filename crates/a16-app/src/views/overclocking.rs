//! **Overclocking** Material 3 Design Kit view: M3 Elevated Cards with official M3 Sliders,
//! `40dp` M3 Segmented Button bar, `32dp`/`8dp` M3 Chips, and `40dp` M3 Filled / Outlined Buttons.

use crate::app::MyGigaApp;
use crate::config::CpuBoostChoice;
use crate::m3_tokens::{m3_body_medium, m3_body_small, m3_title_medium, sym};
use crate::theme::{
    m3_button, m3_chip, m3_elevated_card, m3_segmented_button_row, m3_slider_i32, M3ButtonStyle,
    M3ChipStyle,
};
use a16_perf::{
    GPU_CORE_OFFSET_MAX_MHZ, GPU_CORE_OFFSET_MIN_MHZ, GPU_MEM_OFFSET_MAX_MHZ,
    GPU_MEM_OFFSET_MIN_MHZ,
};
use eframe::egui::{Align, Layout, RichText, Ui, Vec2};

pub fn render_overclocking(app: &mut MyGigaApp, ui: &mut Ui) {
    let pal = app.palette;
    let on_ac = app.live.on_ac;

    // 1. NVIDIA GeForce RTX 5060 Overclocking Card
    m3_elevated_card(&pal).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("GPU NVIDIA GeForce RTX 5060")
                    .font(m3_title_medium())
                    .color(pal.on_surface),
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if app.live.gpu.is_sleeping {
                    m3_chip(
                        ui,
                        &pal,
                        M3ChipStyle::TonalTertiary,
                        Some(sym::POWER),
                        "Veille Eco D3cold (0 W)",
                    );
                } else {
                    let clk_txt = match (app.live.gpu.core_clock_mhz, app.live.gpu.mem_clock_mhz) {
                        (Some(c), Some(m)) => format!("Core {c} MHz • VRAM {m} MHz"),
                        (Some(c), None) => format!("Core {c} MHz"),
                        _ => "NVML P0 Prêt".to_string(),
                    };
                    m3_chip(
                        ui,
                        &pal,
                        M3ChipStyle::TonalSecondary,
                        Some(sym::SPEED),
                        &clk_txt,
                    );

                    if let Some(w) = app.live.gpu.power_draw_watts {
                        let tgp = format!("TGP {w:.0} / 85 W");
                        m3_chip(ui, &pal, M3ChipStyle::AssistOutlined, None, &tgp);
                    }
                }
            });
        });

        // Core Offset M3 Slider (-200 .. +250 MHz)
        ui.horizontal(|ui| {
            ui.allocate_ui(Vec2::new(168.0, 32.0), |ui| {
                ui.label(
                    RichText::new("Offset Core GPU")
                        .font(m3_body_medium())
                        .color(pal.on_surface),
                );
            });

            let mut core_off = app.config.overclock.gpu_core_offset_mhz;
            let slider_w = (ui.available_width() - 110.0).max(180.0);
            if m3_slider_i32(
                ui,
                &pal,
                "gpu_core_offset",
                &mut core_off,
                GPU_CORE_OFFSET_MIN_MHZ,
                GPU_CORE_OFFSET_MAX_MHZ,
                5,
                10,
                slider_w,
                |v| format!("{v:+} MHz"),
            )
            .changed
            {
                app.config.overclock.gpu_core_offset_mhz = core_off;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let val_txt = format!("{core_off:+} MHz");
                m3_chip(
                    ui,
                    &pal,
                    if core_off == 0 {
                        M3ChipStyle::AssistOutlined
                    } else {
                        M3ChipStyle::TonalPrimary
                    },
                    None,
                    &val_txt,
                );
            });
        });

        // VRAM Offset M3 Slider (-500 .. +1000 MHz)
        ui.horizontal(|ui| {
            ui.allocate_ui(Vec2::new(168.0, 32.0), |ui| {
                ui.label(
                    RichText::new("Offset Mémoire VRAM")
                        .font(m3_body_medium())
                        .color(pal.on_surface),
                );
            });

            let mut mem_off = app.config.overclock.gpu_mem_offset_mhz;
            let slider_w = (ui.available_width() - 110.0).max(180.0);
            if m3_slider_i32(
                ui,
                &pal,
                "gpu_mem_offset",
                &mut mem_off,
                GPU_MEM_OFFSET_MIN_MHZ,
                GPU_MEM_OFFSET_MAX_MHZ,
                25,
                7,
                slider_w,
                |v| format!("{v:+} MHz"),
            )
            .changed
            {
                app.config.overclock.gpu_mem_offset_mhz = mem_off;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let val_txt = format!("{mem_off:+} MHz");
                m3_chip(
                    ui,
                    &pal,
                    if mem_off == 0 {
                        M3ChipStyle::AssistOutlined
                    } else {
                        M3ChipStyle::TonalPrimary
                    },
                    None,
                    &val_txt,
                );
            });
        });
    });

    // 2. Hybrid Intel Core CPU Tuning Card
    let (cur_boost, cur_epp) = app.config.active_cpu_tuning(on_ac);
    m3_elevated_card(&pal).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Processeur Intel Core (Boost, Plafond MHz & EPP)")
                    .font(m3_title_medium())
                    .color(pal.on_surface),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let src = if on_ac { "Secteur" } else { "Batterie" };
                let chip = format!("{src} • EPP {cur_epp}%");
                m3_chip(ui, &pal, M3ChipStyle::AssistOutlined, None, &chip);
            });
        });

        let sel_boost = CpuBoostChoice::ALL.iter().position(|&c| c == cur_boost);
        let boost_labels = CpuBoostChoice::ALL.map(CpuBoostChoice::label_fr);
        if let Some(idx) =
            m3_segmented_button_row(ui, &pal, ui.available_width(), &boost_labels, sel_boost)
        {
            app.config
                .set_active_cpu_boost(on_ac, CpuBoostChoice::ALL[idx]);
        }

        // CPU Max Frequency Cap M3 Slider
        ui.horizontal(|ui| {
            ui.allocate_ui(Vec2::new(168.0, 32.0), |ui| {
                ui.label(
                    RichText::new("Plafond Fréquence CPU")
                        .font(m3_body_medium())
                        .color(pal.on_surface),
                );
            });

            let mut slider_mhz: i32 = if app.config.overclock.cpu_max_freq_mhz < 2000 {
                4850
            } else {
                app.config.overclock.cpu_max_freq_mhz.clamp(2000, 4800) as i32
            };
            let slider_w = (ui.available_width() - 110.0).max(180.0);
            if m3_slider_i32(
                ui,
                &pal,
                "cpu_max_freq_cap",
                &mut slider_mhz,
                2000,
                4850,
                50,
                8,
                slider_w,
                |v| {
                    if v > 4800 {
                        "Illimité".to_string()
                    } else {
                        format!("{v} MHz")
                    }
                },
            )
            .changed
            {
                app.config.overclock.cpu_max_freq_mhz = if slider_mhz > 4800 {
                    0
                } else {
                    slider_mhz as u32
                };
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let cap_txt = if slider_mhz > 4800 {
                    "Illimité".to_string()
                } else {
                    format!("{slider_mhz} MHz")
                };
                m3_chip(ui, &pal, M3ChipStyle::AssistOutlined, None, &cap_txt);
            });
        });

        // EPP M3 Slider (0% .. 100%)
        ui.horizontal(|ui| {
            ui.allocate_ui(Vec2::new(168.0, 32.0), |ui| {
                ui.label(
                    RichText::new("Préférence EPP (0–100%)")
                        .font(m3_body_medium())
                        .color(pal.on_surface),
                );
            });

            let mut epp_i32 = cur_epp as i32;
            let slider_w = (ui.available_width() - 110.0).max(180.0);
            if m3_slider_i32(
                ui,
                &pal,
                "cpu_epp_slider",
                &mut epp_i32,
                0,
                100,
                5,
                6,
                slider_w,
                |v| format!("{v} %"),
            )
            .changed
            {
                app.config.set_active_epp(on_ac, epp_i32 as u8);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let epp_txt = format!("{epp_i32} %");
                m3_chip(ui, &pal, M3ChipStyle::AssistOutlined, None, &epp_txt);
            });
        });
    });

    // 3. Bottom Crash-Guard & M3 Filled / Outlined Action Buttons
    m3_elevated_card(&pal).show(ui, |ui| {
        ui.horizontal(|ui| {
            if app.oc_unclean_recovery {
                m3_chip(
                    ui,
                    &pal,
                    M3ChipStyle::TonalError,
                    Some(sym::SHIELD),
                    "Arrêt imprévu détecté : valeurs stock restaurées",
                );
            } else {
                ui.label(
                    RichText::new("Sentinelle anti-crash active (oc_guard.lock)")
                        .font(m3_body_small())
                        .color(pal.on_surface_variant),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if m3_button(
                    ui,
                    &pal,
                    M3ButtonStyle::Filled,
                    Some(sym::CHECK),
                    "Appliquer",
                    124.0,
                    true,
                )
                .clicked()
                {
                    app.apply_current_overclock();
                }

                if m3_button(
                    ui,
                    &pal,
                    M3ButtonStyle::Outlined,
                    Some(sym::RESTART_ALT),
                    "Valeurs d'usine (Stock)",
                    196.0,
                    true,
                )
                .clicked()
                {
                    app.reset_overclock_stock();
                }
            });
        });
    });
}
