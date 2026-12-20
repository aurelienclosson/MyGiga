//! **System** Material 3 Design Kit view: 2×2 M3 Elevated Cards (`12dp` radius) covering
//! Keyboard RGB (`LampArray`), Anti-GiMATE permanent unpinning & service toggle, Gaming RAM Boost +
//! UAC-free Windows startup (`52×32dp` M3 Switch), Espresso Theme (`Light · Dark · System`),
//! Language (`English · Français`), and Zero-Trust Minisign Auto-Updater (`cdn.seaow.com`).

use crate::app::MyGigaApp;
use crate::bridge::to_hw_keyboard_config;
use crate::config::{KbEffectChoice, ThemePreference};
use crate::i18n::{hw_error_text, startup_method_label, tr, Language};
use crate::theme::tokens::{m3_body_medium, m3_body_small, m3_title_medium, sym};
use crate::theme::{
    m3_button, m3_chip, m3_divider, m3_elevated_card, m3_icon_button, m3_segmented_button_row,
    m3_slider_i32, m3_switch, M3ButtonStyle, M3ChipStyle,
};
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Stroke, Ui, Vec2};
use mygigacore::perf::{run_gaming_boost, set_gimate_services_disabled, unpin_gimate_permanently};
use std::sync::atomic::Ordering;

const ESPRESSO_RGB_SWATCHES: &[(&str, &str, [u8; 3])] = &[
    ("Espresso Cream", "Crème Espresso", [229, 191, 160]),
    ("Roasted Caramel", "Caramel Torréfié", [212, 146, 86]),
    ("Warm Amber", "Ambre Chaud", [245, 185, 85]),
    ("Golden Olive", "Olive Doré", [203, 199, 149]),
    ("Soft Sage", "Sauge Douce", [167, 212, 166]),
    ("Terracotta", "Terracotta", [224, 122, 95]),
    ("Latte Ivory", "Ivoire Latte", [250, 238, 232]),
];

pub fn render_system(app: &mut MyGigaApp, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    let lang = app.lang();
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
                        RichText::new(tr(lang, "RGB Keyboard (LampArray)", "Clavier RGB (LampArray)"))
                            .font(m3_title_medium())
                            .color(pal.on_surface),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let txt = format!("{}%", app.config.keyboard.brightness);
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
                let eff_labels = [
                    tr(lang, "Static", "Statique"),
                    tr(lang, "Breath.", "Respir."),
                    tr(lang, "Wave", "Vague"),
                    tr(lang, "Cycle", "Cycle"),
                    tr(lang, "Off", "Éteint"),
                ];
                if let Some(idx) = m3_segmented_button_row(
                    ui,
                    &pal,
                    ui.available_width(),
                    &eff_labels,
                    sel_eff,
                ) {
                    app.config.keyboard.effect = effects[idx];
                    apply_kb = true;
                }

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (name_en, name_fr, rgb) in ESPRESSO_RGB_SWATCHES {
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
                        if resp.on_hover_text(tr(lang, name_en, name_fr)).clicked() {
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
                        .on_hover_text(tr(lang, "Custom RGB color", "Couleur RVB personnalisée"))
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
                        RichText::new(tr(lang, "Brightness", "Luminosité"))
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
                        |v| format!("{v}%"),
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
                        RichText::new(tr(
                            lang,
                            "Keep backlit while idle",
                            "Maintenir allumé en inactivité",
                        ))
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
                            match lang {
                                Language::En => format!(
                                    "RGB Keyboard: {} ({}%) applied.",
                                    app.config.keyboard.effect.label(lang),
                                    app.config.keyboard.brightness
                                ),
                                Language::Fr => format!(
                                    "Clavier RGB : {} ({}%) appliqué.",
                                    app.config.keyboard.effect.label(lang),
                                    app.config.keyboard.brightness
                                ),
                            },
                            false,
                        ),
                        Err(e) => app.set_status(
                            format!(
                                "{}: {}",
                                tr(lang, "RGB Keyboard", "Clavier RGB"),
                                hw_error_text(lang, &e)
                            ),
                            true,
                        ),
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
                        None => (
                            tr(lang, "Checking...", "Vérification..."),
                            M3ChipStyle::AssistOutlined,
                        ),
                        Some(a) if a.running_processes.is_empty() && a.total_ram_mb < 0.5 => (
                            tr(lang, "Disabled", "Désactivé"),
                            M3ChipStyle::TonalSecondary,
                        ),
                        Some(_) => (tr(lang, "Active", "Actif"), M3ChipStyle::TonalError),
                    };

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Gigabyte Services (GiMATE)",
                                "Services Gigabyte (GiMATE)",
                            ))
                            .font(m3_title_medium())
                            .color(pal.on_surface),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if !audit_busy
                                && m3_icon_button(ui, &pal, sym::REFRESH, false)
                                    .on_hover_text(tr(
                                        lang,
                                        "Refresh GiMATE service status",
                                        "Actualiser l'état des services GiMATE",
                                    ))
                                    .clicked()
                            {
                                app.refresh_gimate_audit_async(ctx);
                            }
                            m3_chip(ui, &pal, chip_style, None, chip_txt);
                        });
                    });

                    let summary_line = match &app.gimate_audit {
                        None => tr(
                            lang,
                            "Auditing Gigabyte background services...",
                            "Vérification des services Gigabyte en arrière-plan...",
                        )
                        .to_string(),
                        Some(a) if a.running_processes.is_empty() && a.total_ram_mb < 0.5 => tr(
                            lang,
                            "GiMATE services stopped • MyGiga drives hardware directly.",
                            "Services GiMATE arrêtés • MyGiga pilote le matériel directement.",
                        )
                        .to_string(),
                        Some(a) => match lang {
                            Language::En => format!(
                                "Active background services ({:.1} MB RAM • {} process(es)).",
                                a.total_ram_mb,
                                a.running_processes.len()
                            ),
                            Language::Fr => format!(
                                "Services actifs en arrière-plan ({:.1} Mo RAM • {} processus).",
                                a.total_ram_mb,
                                a.running_processes.len()
                            ),
                        },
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
                            tr(lang, "Disable GiMATE", "Désactiver GiMATE"),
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
                                        match lang {
                                            Language::En => format!(
                                                "GiMATE services disabled ({} service(s), {} task(s)).",
                                                rep.services_changed.len(),
                                                rep.tasks_changed.len()
                                            ),
                                            Language::Fr => format!(
                                                "Services GiMATE désactivés ({} service(s), {} tâche(s)).",
                                                rep.services_changed.len(),
                                                rep.tasks_changed.len()
                                            ),
                                        },
                                        false,
                                    );
                                }
                                Err(e) => app.set_status(format!("GiMATE: {e}"), true),
                            }
                        }

                        if m3_button(
                            ui,
                            &pal,
                            M3ButtonStyle::Outlined,
                            Some(sym::RESTART_ALT),
                            tr(lang, "Restore", "Restaurer"),
                            restore_w,
                            true,
                        )
                        .clicked()
                        {
                            match set_gimate_services_disabled(false) {
                                Ok(rep) => {
                                    app.refresh_gimate_audit_async(ctx);
                                    app.set_status(
                                        match lang {
                                            Language::En => format!(
                                                "GiMATE services restored ({} service(s)).",
                                                rep.services_changed.len()
                                            ),
                                            Language::Fr => format!(
                                                "Services GiMATE restaurés ({} service(s)).",
                                                rep.services_changed.len()
                                            ),
                                        },
                                        false,
                                    );
                                }
                                Err(e) => app.set_status(
                                    format!("{}: {e}", tr(lang, "Restore", "Restauration")),
                                    true,
                                ),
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
                            RichText::new(tr(lang, "Memory & Startup", "Mémoire & Démarrage"))
                                .font(m3_title_medium())
                                .color(pal.on_surface),
                        );
                        if let Some(mb) = app.last_ram_freed_mb {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let txt = match lang {
                                    Language::En => format!("{mb} MB freed"),
                                    Language::Fr => format!("{mb} Mo libérés"),
                                };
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
                        tr(
                            lang,
                            "Gaming Boost (Free RAM)",
                            "Boost Gaming (Libérer RAM)",
                        ),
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
                                    match lang {
                                        Language::En => format!(
                                            "Gaming Boost: {mb} MB RAM freed ({} processes trimmed).",
                                            rep.trimmed_process_count
                                        ),
                                        Language::Fr => format!(
                                            "Boost Gaming : {mb} Mo RAM libérés ({} processus optimisés).",
                                            rep.trimmed_process_count
                                        ),
                                    },
                                    false,
                                );
                            }
                            Err(e) => app.set_status(format!("RAM Boost: {e}"), true),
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
                                    RichText::new(tr(
                                        lang,
                                        "Start with Windows",
                                        "Démarrer avec Windows",
                                    ))
                                    .font(m3_body_medium())
                                    .color(pal.on_surface),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(startup_method_label(
                                            lang,
                                            app.startup_status.method,
                                        ))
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

        // Bottom-Right: Appearance, Language & Updates
        ui.allocate_ui_with_layout(
            Vec2::new(half_w, 204.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(half_w);
                m3_elevated_card(&pal).show(ui, |ui| {
                    ui.set_width((half_w - 32.0).max(200.0));
                    ui.set_min_height(172.0);
                    ui.spacing_mut().item_spacing.y = 8.0;

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Appearance & Updates",
                                "Apparence & Mises à jour",
                            ))
                            .font(m3_title_medium())
                            .color(pal.on_surface),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let status_txt = app.updater.status.summary(lang);
                            let chip_style = match &app.updater.status {
                                crate::updater::controller::CheckStatusBadge::Available(_) => {
                                    M3ChipStyle::TonalPrimary
                                }
                                crate::updater::controller::CheckStatusBadge::Error(_) => {
                                    M3ChipStyle::TonalError
                                }
                                crate::updater::controller::CheckStatusBadge::UpToDate => {
                                    M3ChipStyle::TonalSecondary
                                }
                                _ => M3ChipStyle::AssistOutlined,
                            };
                            m3_chip(ui, &pal, chip_style, None, &status_txt);
                        });
                    });

                    let themes = [
                        ThemePreference::Light,
                        ThemePreference::Dark,
                        ThemePreference::System,
                    ];
                    let cur_pref = app.effective_theme_pref();
                    let sel_th = themes.iter().position(|&t| t == cur_pref);
                    let theme_labels = [
                        ThemePreference::Light.label(lang),
                        ThemePreference::Dark.label(lang),
                        ThemePreference::System.label(lang),
                    ];
                    if let Some(idx) = m3_segmented_button_row(
                        ui,
                        &pal,
                        ui.available_width(),
                        &theme_labels,
                        sel_th,
                    ) {
                        app.set_theme_preference(ctx, themes[idx]);
                    }

                    // Language selector (English priority default | Français)
                    let sel_lang = Language::ALL.iter().position(|&l| l == lang);
                    if let Some(idx) = m3_segmented_button_row(
                        ui,
                        &pal,
                        ui.available_width(),
                        &["English", "Français"],
                        sel_lang,
                    ) {
                        app.set_language(Language::ALL[idx]);
                    }

                    let checking = app.updater.is_checking();
                    let installing = app.updater.is_installing();
                    ui.horizontal(|ui| {
                        let gap_btn = 8.0;
                        ui.spacing_mut().item_spacing.x = gap_btn;
                        if let Some(avail) = app.updater.available.clone() {
                            let half_btn = ((ui.available_width() - gap_btn) * 0.5).max(110.0);
                            if m3_button(
                                ui,
                                &pal,
                                M3ButtonStyle::Outlined,
                                Some(sym::REFRESH),
                                if checking {
                                    tr(lang, "Checking…", "Vérification…")
                                } else {
                                    tr(lang, "Check again", "Revérifier")
                                },
                                half_btn,
                                !checking && !installing,
                            )
                            .clicked()
                            {
                                app.updater.check_now_manual(ctx);
                            }
                            let install_lbl = match lang {
                                Language::En => format!("Install v{}", avail.version),
                                Language::Fr => format!("Installer v{}", avail.version),
                            };
                            if m3_button(
                                ui,
                                &pal,
                                M3ButtonStyle::Filled,
                                Some(sym::DOWNLOAD),
                                &install_lbl,
                                half_btn,
                                !installing,
                            )
                            .clicked()
                            {
                                app.updater.dialog_open = true;
                            }
                        } else if m3_button(
                            ui,
                            &pal,
                            M3ButtonStyle::FilledTonal,
                            Some(sym::REFRESH),
                            if checking {
                                tr(lang, "Checking…", "Vérification…")
                            } else {
                                tr(lang, "Check for updates", "Vérifier les mises à jour")
                            },
                            ui.available_width(),
                            !checking && !installing,
                        )
                        .clicked()
                        {
                            app.updater.check_now_manual(ctx);
                        }
                    });
                });
            },
        );
    });
}
