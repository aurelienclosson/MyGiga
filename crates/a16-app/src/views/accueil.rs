//! **Accueil** Material 3 Design Kit view: 4 M3 Filled/Elevated telemetry cards (`12dp` radius),
//! official `40dp` M3 Single-Select Segmented Button bar (`Silencieux · Équilibré · Performance · Turbo`),
//! `52×32dp` M3 Switches, and quick display/battery M3 Cards.

use crate::app::MyGigaApp;
use crate::bridge::to_hw_fan_mode;
use crate::config::{BatteryLimitChoice, PerfMode};
use crate::m3_tokens::{
    m3_body_small, m3_headline_small, m3_label_medium, m3_symbol_font, m3_title_medium, sym,
    M3Palette,
};
use crate::theme::{
    m3_chip, m3_elevated_card, m3_filled_card, m3_linear_progress, m3_segmented_button_row,
    m3_switch, M3ChipStyle,
};
use eframe::egui::{self, Align, Layout, RichText, Ui, Vec2};

struct HeroTelemetryCard<'a> {
    symbol: char,
    label: &'a str,
    big_value: &'a str,
    subtitle: &'a str,
    bar_ratio: f32,
}

fn hero_m3_telemetry_card(ui: &mut Ui, pal: &M3Palette, width: f32, card: HeroTelemetryCard<'_>) {
    ui.allocate_ui_with_layout(
        Vec2::new(width, 128.0),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_width(width);
            m3_filled_card(pal).show(ui, |ui| {
                ui.set_width((width - 32.0).max(96.0));
                ui.spacing_mut().item_spacing.y = 6.0;

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let mut buf = [0u8; 4];
                    ui.label(
                        RichText::new(card.symbol.encode_utf8(&mut buf))
                            .font(m3_symbol_font(20.0))
                            .color(pal.primary),
                    );
                    ui.label(
                        RichText::new(card.label)
                            .font(m3_label_medium())
                            .color(pal.on_surface_variant),
                    );
                });

                ui.label(
                    RichText::new(card.big_value)
                        .font(m3_headline_small())
                        .color(pal.on_surface),
                );

                ui.add(
                    egui::Label::new(
                        RichText::new(card.subtitle)
                            .font(m3_body_small())
                            .color(pal.on_surface_variant),
                    )
                    .truncate(),
                );

                m3_linear_progress(ui, pal, card.bar_ratio);
            });
        },
    );
}

pub fn render_accueil(app: &mut MyGigaApp, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    let on_ac = app.live.on_ac;
    let active_mode = app.config.active_profile(on_ac);
    let total_w = ui.available_width();

    // 1. Hero telemetry 4-column grid (M3 Filled Cards, 12dp radius, 12dp gap)
    let gap = 12.0;
    let col_w = ((total_w - gap * 3.0) / 4.0).max(145.0);

    let cpu_c = app.live.hw.cpu_temp_c.unwrap_or(0.0);
    let cpu_val = match app.live.hw.cpu_temp_c {
        Some(t) => format!("{t:.0} °C"),
        None => "-- °C".to_string(),
    };
    let cpu_sub = if app.cpu_short_name.is_empty() {
        "Intel Core".to_string()
    } else {
        app.cpu_short_name.clone()
    };

    let gpu_c_opt = app
        .live
        .gpu
        .temperature_c
        .map(|t| t as f32)
        .or(app.live.hw.gpu_temp_c);
    let gpu_c = gpu_c_opt.unwrap_or(0.0);
    let (gpu_val, gpu_sub, gpu_ratio) = if app.live.gpu.is_sleeping {
        (
            "Veille Eco".to_string(),
            "RTX 5060 • 0 W (D3cold)".to_string(),
            0.06,
        )
    } else {
        let val = match gpu_c_opt {
            Some(t) => format!("{t:.0} °C"),
            None => "-- °C".to_string(),
        };
        let sub = match app.live.gpu.power_draw_watts {
            Some(w) => format!("RTX 5060 • {w:.0} W"),
            None => "RTX 5060 active".to_string(),
        };
        (val, sub, (gpu_c / 95.0).clamp(0.0, 1.0))
    };

    let fan1 = app.live.hw.fan1_rpm.unwrap_or(0);
    let fan2 = app.live.hw.fan2_rpm.unwrap_or(0);
    let fan_val = if app.live.hw.fan1_rpm.is_none() && app.live.hw.fan2_rpm.is_none() {
        "-- RPM".to_string()
    } else if fan1 == 0 && fan2 == 0 {
        "0 RPM".to_string()
    } else {
        format!("{fan1} RPM")
    };
    let fan_sub = if app.live.curve_status.active {
        format!(
            "Courbe manuelle • {}%",
            app.live.curve_status.target_cpu_duty_pct
        )
    } else if fan1 == 0 && fan2 == 0 && app.live.hw.fan1_rpm.is_some() {
        "Silence passif 0 dB".to_string()
    } else {
        format!("Ventilo 2 GPU : {fan2} RPM")
    };
    let fan_ratio = (fan1.max(fan2) as f32 / 5600.0).clamp(0.0, 1.0);

    let pwr_val = match app.live.hw.battery_percent {
        Some(pct) => format!("{pct} %"),
        None => if on_ac { "Secteur" } else { "Batterie" }.to_string(),
    };
    let pwr_pill = app.live.hw.power_pill_fr();
    let pwr_sub = if pwr_pill == "N/A" {
        if on_ac {
            "Secteur (AC)"
        } else {
            "Sur batterie"
        }
    } else {
        &pwr_pill
    };
    let pwr_ratio = app
        .live
        .hw
        .battery_percent
        .map(|p| p as f32 / 100.0)
        .unwrap_or(1.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        hero_m3_telemetry_card(
            ui,
            &pal,
            col_w,
            HeroTelemetryCard {
                symbol: sym::THERMOSTAT,
                label: "Processeur",
                big_value: &cpu_val,
                subtitle: &cpu_sub,
                bar_ratio: cpu_c / 100.0,
            },
        );
        hero_m3_telemetry_card(
            ui,
            &pal,
            col_w,
            HeroTelemetryCard {
                symbol: sym::DEVELOPER_BOARD,
                label: "Graphiques",
                big_value: &gpu_val,
                subtitle: &gpu_sub,
                bar_ratio: gpu_ratio,
            },
        );
        hero_m3_telemetry_card(
            ui,
            &pal,
            col_w,
            HeroTelemetryCard {
                symbol: sym::MODE_FAN,
                label: "Ventilation",
                big_value: &fan_val,
                subtitle: &fan_sub,
                bar_ratio: fan_ratio,
            },
        );
        hero_m3_telemetry_card(
            ui,
            &pal,
            col_w,
            HeroTelemetryCard {
                symbol: sym::BATTERY_CHARGING_FULL,
                label: "Énergie",
                big_value: &pwr_val,
                subtitle: pwr_sub,
                bar_ratio: pwr_ratio,
            },
        );
    });

    // 2. Official M3 Elevated Card with 40dp Single-Select Segmented Button bar
    m3_elevated_card(&pal).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Mode de performance")
                    .font(m3_title_medium())
                    .color(pal.on_surface),
            );
            m3_chip(
                ui,
                &pal,
                if on_ac {
                    M3ChipStyle::TonalPrimary
                } else {
                    M3ChipStyle::TonalTertiary
                },
                Some(sym::POWER),
                if on_ac {
                    "Profil Secteur"
                } else {
                    "Profil Batterie"
                },
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut smart = app.config.smart_auto_fan;
                if m3_switch(ui, &pal, &mut smart).changed() {
                    app.config.smart_auto_fan = smart;
                    if smart && app.config.manual_curve.enabled {
                        app.config.manual_curve.enabled = false;
                        let _ = app.hw.stop_manual_fan_curve();
                    }
                    app.smart_auto.reset(to_hw_fan_mode(active_mode));
                    app.persist_config();
                    app.set_status(
                        if smart {
                            "Régulation Smart Auto à hystérésis activée."
                        } else {
                            "Régulation Smart Auto désactivée."
                        },
                        false,
                    );
                }
                ui.label(
                    RichText::new("Smart Auto")
                        .font(m3_label_medium())
                        .color(pal.on_surface_variant),
                );
            });
        });

        let selected_idx = if app.config.manual_curve.enabled {
            None
        } else {
            PerfMode::ALL.iter().position(|&m| m == active_mode)
        };
        let labels = ["Silencieux", "Équilibré", "Performance", "Turbo"];
        if let Some(idx) =
            m3_segmented_button_row(ui, &pal, ui.available_width(), &labels, selected_idx)
        {
            if app.config.manual_curve.enabled {
                app.config.manual_curve.enabled = false;
                let _ = app.hw.stop_manual_fan_curve();
            }
            app.select_perf_mode(ctx, PerfMode::ALL[idx]);
        }

        let desc = if app.config.manual_curve.enabled {
            "Courbe de ventilation manuelle personnalisée active (voir l'onglet Ventilation)."
        } else {
            active_mode.short_desc_fr()
        };
        ui.label(
            RichText::new(desc)
                .font(m3_body_small())
                .color(pal.on_surface_variant),
        );
    });

    // 3. Bottom Two M3 Elevated Cards: Display Refresh Rate & Battery Health Limit
    let half_w = ((total_w - gap) * 0.5).max(260.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // Left: Écran interne
        ui.allocate_ui_with_layout(
            Vec2::new(half_w, 168.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(half_w);
                m3_elevated_card(&pal).show(ui, |ui| {
                    ui.set_width((half_w - 32.0).max(180.0));
                    ui.spacing_mut().item_spacing.y = 10.0;

                    let (cur_hz, max_hz, res_txt) = match &app.live.display {
                        Some(d) => (
                            d.current_hz,
                            d.max_hz.max(60),
                            format!("{}×{} • {} Hz", d.width, d.height, d.current_hz),
                        ),
                        None => (60, 165, "Dalle interne".to_string()),
                    };

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Écran interne")
                                .font(m3_title_medium())
                                .color(pal.on_surface),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            m3_chip(
                                ui,
                                &pal,
                                M3ChipStyle::AssistOutlined,
                                Some(sym::MONITOR),
                                &res_txt,
                            );
                        });
                    });

                    let max_lbl = format!("{max_hz} Hz");
                    let sel_hz = if cur_hz <= 62 { Some(0) } else { Some(1) };
                    if let Some(clicked) = m3_segmented_button_row(
                        ui,
                        &pal,
                        ui.available_width(),
                        &["60 Hz", &max_lbl],
                        sel_hz,
                    ) {
                        if clicked == 0 {
                            app.apply_refresh_60hz();
                        } else {
                            app.apply_refresh_max_hz();
                        }
                    }

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("60 Hz auto sur batterie")
                                .font(m3_body_small())
                                .color(pal.on_surface_variant),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut auto_60 = app.config.auto_60hz_on_battery;
                            if m3_switch(ui, &pal, &mut auto_60).changed() {
                                app.config.auto_60hz_on_battery = auto_60;
                                app.persist_config();
                                if auto_60 && !on_ac {
                                    app.apply_refresh_60hz();
                                }
                            }
                        });
                    });
                });
            },
        );

        // Right: Santé de la batterie
        ui.allocate_ui_with_layout(
            Vec2::new(half_w, 168.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(half_w);
                m3_elevated_card(&pal).show(ui, |ui| {
                    ui.set_width((half_w - 32.0).max(180.0));
                    ui.spacing_mut().item_spacing.y = 10.0;

                    let sup = &app.caps.battery_limit_support;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Santé batterie")
                                .font(m3_title_medium())
                                .color(pal.on_surface),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            m3_chip(
                                ui,
                                &pal,
                                if sup.supported {
                                    M3ChipStyle::TonalSecondary
                                } else {
                                    M3ChipStyle::AssistOutlined
                                },
                                Some(sym::VERIFIED),
                                if sup.supported {
                                    "ACPI/EC Actif"
                                } else {
                                    "Firmware"
                                },
                            );
                        });
                    });

                    let choices = [
                        BatteryLimitChoice::Desktop60,
                        BatteryLimitChoice::Balanced80,
                        BatteryLimitChoice::Travel100,
                    ];
                    let sel_lim = choices.iter().position(|&c| c == app.config.battery_limit);
                    if let Some(idx) = m3_segmented_button_row(
                        ui,
                        &pal,
                        ui.available_width(),
                        &["60 %", "80 %", "100 %"],
                        sel_lim,
                    ) {
                        app.apply_battery_limit_choice(choices[idx]);
                    }

                    ui.add(
                        egui::Label::new(
                            RichText::new(&app.caps.battery_limit_support.status_fr)
                                .font(m3_body_small())
                                .color(pal.on_surface_variant),
                        )
                        .truncate(),
                    );
                });
            },
        );
    });
}
