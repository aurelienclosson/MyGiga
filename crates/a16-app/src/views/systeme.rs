//! **Système** Material 3 Design Kit view: 2×2 M3 Elevated Cards (`12dp` radius) covering
//! Keyboard RGB (`LampArray`), Anti-GiMATE permanent unpinning & service toggle, Gaming RAM Boost +
//! UAC-free Windows startup (`52×32dp` M3 Switch), and Espresso Theme (`Clair · Sombre · Système`)
//! + iGPU (`Intel(R) UHD Graphics`) + Minisign (`481DFBE96ADEDA3F`) trust anchor.

use crate::app::MyGigaApp;
use crate::bridge::to_hw_keyboard_config;
use crate::config::{KbEffectChoice, ThemePreference};
use crate::m3_tokens::{m3_body_medium, m3_body_small, m3_title_medium, sym};
use crate::theme::{
    m3_button, m3_chip, m3_divider, m3_elevated_card, m3_icon_button, m3_segmented_button_row,
    m3_slider_i32, m3_switch, M3ButtonStyle, M3ChipStyle,
};
use a16_perf::{run_gaming_boost, set_gimate_services_disabled, unpin_gimate_permanently};
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Stroke, Ui, Vec2};
use std::sync::atomic::Ordering;

const ESPRESSO_RGB_SWATCHES: &[(&str, [u8; 3])] = &[
    ("Crème Espresso", [229, 191, 160]),
    ("Caramel Torréfié", [212, 146, 86]),
    ("Ambre Chaud", [245, 185, 85]),
    ("Olive Doré", [203, 199, 149]),
    ("Sauge Douce", [167, 212, 166]),
    ("Terracotta", [224, 122, 95]),
    ("Ivoire Latte", [250, 238, 232]),
];

pub fn render_systeme(app: &mut MyGigaApp, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    let gap = 12.0;
    let half_w = ((ui.available_width() - gap) * 0.5).max(280.0);

    // === ROW 1: Keyboard RGB (Left) + Anti-GiMATE (Right) ===
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // Top-Left: Clavier RGB (LampArray A16)
        ui.allocate_ui_with_layout(
            Vec2::new(half_w, 268.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(half_w);
                m3_elevated_card(&pal).show(ui, |ui| {
                    ui.set_width((half_w - 32.0).max(200.0));
                    ui.set_min_height(236.0);
                    ui.spacing_mut().item_spacing.y = 10.0;

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Clavier RGB (LampArray)")
                            .font(m3_title_medium())
                            .color(pal.on_surface),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let txt = format!("{} %", app.config.keyboard.brightness);
                        m3_chip(
                            ui,
                            &pal,
                            M3ChipStyle::TonalSecondary,
                            Some(sym::KEYBOARD),
                            &txt,
                        );
                    });
                });

                let mut apply_kb = false;
                let effects = [
                    KbEffectChoice::Static,
                    KbEffectChoice::Breathing,
                    KbEffectChoice::Wave,
                    KbEffectChoice::Cycling,
                    KbEffectChoice::Off,
                ];
                let sel_eff = effects
                    .iter()
                    .position(|&e| e == app.config.keyboard.effect);
                if let Some(idx) = m3_segmented_button_row(
                    ui,
                    &pal,
                    ui.available_width(),
                    &["Statique", "Respir.", "Vague", "Cycle", "Éteint"],
                    sel_eff,
                ) {
                    app.config.keyboard.effect = effects[idx];
                    apply_kb = true;
                }

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (name, rgb) in ESPRESSO_RGB_SWATCHES {
                        let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                        let sel = app.config.keyboard.r == rgb[0]
                            && app.config.keyboard.g == rgb[1]
                            && app.config.keyboard.b == rgb[2];
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 10.5, col);
                        ui.painter().circle_stroke(
                            r.center(),
                            11.0,
                            Stroke::new(
                                if sel || resp.hovered() {
                                    2.0_f32
                                } else {
                                    1.0_f32
                                },
                                if sel || resp.hovered() {
                                    pal.primary
                                } else {
                                    pal.outline_variant
                                },
                            ),
                        );
                        if resp.on_hover_text(*name).clicked() {
                            app.config.keyboard.r = rgb[0];
                            app.config.keyboard.g = rgb[1];
                            app.config.keyboard.b = rgb[2];
                            if app.config.keyboard.effect == KbEffectChoice::Off {
                                app.config.keyboard.effect = KbEffectChoice::Static;
                            }
                            apply_kb = true;
                        }
                    }

                    let mut srgb = [
                        app.config.keyboard.r,
                        app.config.keyboard.g,
                        app.config.keyboard.b,
                    ];
                    if ui
                        .color_edit_button_srgb(&mut srgb)
                        .on_hover_text("Couleur RVB personnalisée")
                        .changed()
                    {
                        app.config.keyboard.r = srgb[0];
                        app.config.keyboard.g = srgb[1];
                        app.config.keyboard.b = srgb[2];
                        apply_kb = true;
                    }
                });

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Luminosité")
                            .font(m3_body_medium())
                            .color(pal.on_surface),
                    );
                    let mut br_i32 = app.config.keyboard.brightness as i32;
                    let sl = m3_slider_i32(
                        ui,
                        &pal,
                        "kb_brightness_slider",
                        &mut br_i32,
                        0,
                        100,
                        5,
                        5,
                        (ui.available_width() - 8.0).max(120.0),
                        |v| format!("{v} %"),
                    );
                    if sl.changed {
                        app.config.keyboard.brightness = br_i32 as u8;
                    }
                    if sl.drag_released {
                        apply_kb = true;
                    }
                });

                m3_divider(ui, &pal);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Maintenir allumé en inactivité")
                            .font(m3_body_medium())
                            .color(pal.on_surface),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut keep_awake = app.config.keyboard.keep_awake_on_idle;
                        if m3_switch(ui, &pal, &mut keep_awake).changed() {
                            app.config.keyboard.keep_awake_on_idle = keep_awake;
                            apply_kb = true;
                        }
                    });
                });

                if apply_kb {
                    app.persist_config();
                    let hw_cfg = to_hw_keyboard_config(&app.config.keyboard);
                    match app.hw.apply_keyboard_backlight(&hw_cfg) {
                        Ok(()) => app.set_status(
                            format!(
                                "Clavier RGB : {} ({}%) appliqué.",
                                app.config.keyboard.effect.label_fr(),
                                app.config.keyboard.brightness
                            ),
                            false,
                        ),
                        Err(e) => app.set_status(format!("Clavier RGB : {}", e.message_fr()), true),
                    }
                }
            });
        });

        // Top-Right: Services Gigabyte (GiMATE)
        ui.allocate_ui_with_layout(
            Vec2::new(half_w, 268.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(half_w);
                m3_elevated_card(&pal).show(ui, |ui| {
                    ui.set_width((half_w - 32.0).max(200.0));
                    ui.set_min_height(236.0);
                    ui.spacing_mut().item_spacing.y = 14.0;

                    let audit_busy = app.gimate_audit_busy.load(Ordering::Relaxed);
                    let (chip_txt, chip_style) = match &app.gimate_audit {
                        None => ("Vérification...", M3ChipStyle::AssistOutlined),
                        Some(a) if a.running_processes.is_empty() && a.total_ram_mb < 0.5 => {
                            ("Désactivé", M3ChipStyle::TonalSecondary)
                        }
                        Some(_) => ("Actif", M3ChipStyle::TonalError),
                    };

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Services Gigabyte (GiMATE)")
                                .font(m3_title_medium())
                                .color(pal.on_surface),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if !audit_busy
                                && m3_icon_button(ui, &pal, sym::REFRESH, false)
                                    .on_hover_text("Actualiser l'état des services GiMATE")
                                    .clicked()
                            {
                                app.refresh_gimate_audit_async(ctx);
                            }
                            m3_chip(ui, &pal, chip_style, None, chip_txt);
                        });
                    });

                    let summary_line = match &app.gimate_audit {
                        None => "Vérification des services Gigabyte en arrière-plan...".to_string(),
                        Some(a) if a.running_processes.is_empty() && a.total_ram_mb < 0.5 => {
                            "Services GiMATE arrêtés • MyGiga pilote le matériel directement."
                                .to_string()
                        }
                        Some(a) => format!(
                            "Services actifs en arrière-plan ({:.1} Mo RAM • {} processus).",
                            a.total_ram_mb,
                            a.running_processes.len()
                        ),
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(summary_line)
                                .font(m3_body_small())
                                .color(pal.on_surface_variant),
                        )
                        .truncate(),
                    );

                    m3_divider(ui, &pal);

                    ui.horizontal(|ui| {
                        let b_gap = 8.0;
                        ui.spacing_mut().item_spacing.x = b_gap;
                        let restore_w = 122.0;
                        let dis_w = (ui.available_width() - restore_w - b_gap).max(140.0);

                        if m3_button(
                            ui,
                            &pal,
                            M3ButtonStyle::FilledTonal,
                            Some(sym::BLOCK),
                            "Désactiver GiMATE",
                            dis_w,
                            true,
                        )
                        .clicked()
                        {
                            let _ = unpin_gimate_permanently(false);
                            match set_gimate_services_disabled(true) {
                                Ok(rep) => {
                                    app.refresh_gimate_audit_async(ctx);
                                    app.set_status(
                                        format!(
                                            "Services GiMATE désactivés ({} service(s), {} tâche(s)).",
                                            rep.services_changed.len(),
                                            rep.tasks_changed.len()
                                        ),
                                        false,
                                    );
                                }
                                Err(e) => app.set_status(format!("GiMATE : {e}"), true),
                            }
                        }

                        if m3_button(
                            ui,
                            &pal,
                            M3ButtonStyle::Outlined,
                            Some(sym::RESTART_ALT),
                            "Restaurer",
                            restore_w,
                            true,
                        )
                        .clicked()
                        {
                            match set_gimate_services_disabled(false) {
                                Ok(rep) => {
                                    app.refresh_gimate_audit_async(ctx);
                                    app.set_status(
                                        format!(
                                            "Services GiMATE restaurés ({} service(s)).",
                                            rep.services_changed.len()
                                        ),
                                        false,
                                    );
                                }
                                Err(e) => app.set_status(format!("Restauration : {e}"), true),
                            }
                        }
                    });
                });
            },
        );
    });

    // === ROW 2: RAM Boost & Windows Startup (Left) + Espresso Theme, iGPU & Minisign (Right) ===
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // Bottom-Left: Mémoire & Démarrage Windows
        ui.allocate_ui_with_layout(
            Vec2::new(half_w, 204.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(half_w);
                m3_elevated_card(&pal).show(ui, |ui| {
                    ui.set_width((half_w - 32.0).max(200.0));
                    ui.set_min_height(172.0);
                    ui.spacing_mut().item_spacing.y = 10.0;

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Mémoire & Démarrage")
                                .font(m3_title_medium())
                                .color(pal.on_surface),
                        );
                        if let Some(mb) = app.last_ram_freed_mb {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let txt = format!("{mb} Mo libérés");
                                m3_chip(
                                    ui,
                                    &pal,
                                    M3ChipStyle::TonalPrimary,
                                    Some(sym::CHECK),
                                    &txt,
                                );
                            });
                        }
                    });

                    if m3_button(
                        ui,
                        &pal,
                        M3ButtonStyle::FilledTonal,
                        Some(sym::BOLT),
                        "Boost Gaming (Libérer RAM)",
                        ui.available_width(),
                        true,
                    )
                    .clicked()
                    {
                        match run_gaming_boost() {
                            Ok(rep) => {
                                let mb = rep.ram_freed_mb.max(rep.working_sets_trimmed_mb);
                                app.last_ram_freed_mb = Some(mb);
                                app.set_status(
                                    format!(
                                    "Boost Gaming : {mb} Mo RAM libérés ({} processus optimisés).",
                                    rep.trimmed_process_count
                                ),
                                    false,
                                );
                            }
                            Err(e) => app.set_status(format!("Boost RAM : {e}"), true),
                        }
                    }

                    m3_divider(ui, &pal);

                    ui.horizontal(|ui| {
                        let text_w = (ui.available_width() - 68.0).max(120.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(text_w, 38.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(
                                    RichText::new("Démarrer avec Windows")
                                        .font(m3_body_medium())
                                        .color(pal.on_surface),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(app.startup_status.method.label_fr())
                                            .font(m3_body_small())
                                            .color(pal.on_surface_variant),
                                    )
                                    .truncate(),
                                );
                            },
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut enabled = app.startup_status.enabled;
                            if m3_switch(ui, &pal, &mut enabled).changed() {
                                app.toggle_windows_startup(enabled);
                            }
                        });
                    });
                });
            },
        );

        // Bottom-Right: Apparence Material 3 Espresso
        ui.allocate_ui_with_layout(
            Vec2::new(half_w, 204.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(half_w);
                m3_elevated_card(&pal).show(ui, |ui| {
                    ui.set_width((half_w - 32.0).max(200.0));
                    ui.set_min_height(172.0);
                    ui.spacing_mut().item_spacing.y = 12.0;

                    ui.label(
                        RichText::new("Apparence Espresso")
                            .font(m3_title_medium())
                            .color(pal.on_surface),
                    );

                    let themes = [
                        ThemePreference::Light,
                        ThemePreference::Dark,
                        ThemePreference::System,
                    ];
                    let cur_pref = app.effective_theme_pref();
                    let sel_th = themes.iter().position(|&t| t == cur_pref);
                    if let Some(idx) = m3_segmented_button_row(
                        ui,
                        &pal,
                        ui.available_width(),
                        &["Clair", "Sombre", "Système"],
                        sel_th,
                    ) {
                        app.set_theme_preference(ctx, themes[idx]);
                    }

                    m3_divider(ui, &pal);

                    ui.label(
                        RichText::new(
                            "Palette Material Design 3 chaude synchronisable automatiquement avec le thème clair ou sombre de Windows 11.",
                        )
                        .font(m3_body_small())
                        .color(pal.on_surface_variant),
                    );
                });
            },
        );
    });
}
