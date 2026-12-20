//! **Drivers** Material 3 Design Kit view: M3 Elevated Card header with M3 Linear Progress
//! Indicator, and official `72dp` **M3 List Items** separated by `1dp outline-variant`
//! **M3 Horizontal Dividers** with `32dp`/`8dp` M3 Chips and `40dp` M3 Filled Tonal Buttons.

use crate::app::MyGigaApp;
use crate::i18n::{driver_category_label, tr, Language};
use crate::platform::win32::open_official_https_url;
use crate::theme::tokens::{
    m3_body_large, m3_body_medium, m3_body_small, m3_symbol_font, m3_title_medium, sym,
};
use crate::theme::{
    m3_button, m3_chip, m3_divider, m3_elevated_card, m3_icon_button, m3_linear_progress,
    m3_outlined_card, M3ButtonStyle, M3ChipStyle,
};
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, RichText, ScrollArea, Sense, Ui, Vec2,
};
use mygigacore::perf::{
    DriverCategory, DriverInstallStage, DriverUpdateStatus, GIGABYTE_A16_SUPPORT_URL,
    INTEL_DRIVERS_URL, NVIDIA_DRIVERS_URL,
};
use std::sync::atomic::Ordering;

fn category_symbol(cat: DriverCategory) -> char {
    match cat {
        DriverCategory::DiscreteGpu => sym::SPEED,
        DriverCategory::IntegratedGpu => sym::MONITOR,
        DriverCategory::Wireless | DriverCategory::Bluetooth | DriverCategory::Ethernet => {
            sym::SYSTEM_UPDATE_ALT
        }
        DriverCategory::Audio => sym::TUNE,
        DriverCategory::Storage | DriverCategory::Chipset => sym::MEMORY,
        DriverCategory::BiosFirmware => sym::SHIELD,
    }
}

pub fn render_drivers(app: &mut MyGigaApp, ui: &mut Ui, ctx: &egui::Context) {
    let pal = app.palette;
    let lang = app.lang();
    let checking = app.driver_check_busy.load(Ordering::Relaxed);
    let install_prog = app
        .driver_install_progress
        .lock()
        .ok()
        .map(|p| p.clone())
        .unwrap_or_default();
    let installing =
        !matches!(install_prog.stage, DriverInstallStage::Idle) && !install_prog.finished;

    // 1. Top M3 Elevated Card
    m3_elevated_card(&pal).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.horizontal(|ui| {
            let (count, bios_txt, avail_updates) = match &app.driver_inventory {
                Some(inv) => {
                    let upd = inv
                        .drivers
                        .iter()
                        .filter(|d| d.status.is_update_available())
                        .count();
                    (inv.drivers.len(), inv.bios_version.clone(), upd)
                }
                None => (0, app.caps.bios_version.clone(), 0),
            };

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let heading = match lang {
                    Language::En => format!("{count} signed drivers detected • BIOS {bios_txt}"),
                    Language::Fr => format!("{count} pilotes signés détectés • BIOS {bios_txt}"),
                };
                ui.label(
                    RichText::new(heading)
                        .font(m3_title_medium())
                        .color(pal.on_surface),
                );
                let sub = if checking {
                    tr(
                        lang,
                        "Checking Windows Update WHQL & vendor catalogs...",
                        "Recherche Windows Update WHQL & catalogues constructeurs en cours...",
                    )
                    .to_string()
                } else if avail_updates > 0 {
                    match lang {
                        Language::En => format!("{avail_updates} update(s) ready to install."),
                        Language::Fr => {
                            format!("{avail_updates} mise(s) à jour disponible(s) prête(s) à installer.")
                        }
                    }
                } else {
                    match lang {
                        Language::En => "All signed system drivers verified.".to_string(),
                        Language::Fr => app.driver_summary_fr.clone(),
                    }
                };
                ui.label(
                    RichText::new(sub)
                        .font(m3_body_small())
                        .color(pal.on_surface_variant),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if m3_button(
                    ui,
                    &pal,
                    M3ButtonStyle::Filled,
                    Some(sym::REFRESH),
                    if checking {
                        tr(lang, "Checking...", "Vérification...")
                    } else {
                        tr(lang, "Check for updates", "Vérifier les mises à jour")
                    },
                    216.0,
                    !checking && !installing,
                )
                .clicked()
                {
                    app.trigger_online_driver_check(ctx);
                }
            });
        });

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (lbl, url) in [
                (
                    tr(lang, "Gigabyte A16 Support", "Support Gigabyte A16"),
                    GIGABYTE_A16_SUPPORT_URL,
                ),
                (
                    tr(lang, "NVIDIA RTX Drivers", "Pilotes NVIDIA RTX"),
                    NVIDIA_DRIVERS_URL,
                ),
                (
                    tr(lang, "Intel Download Center", "Centre Intel"),
                    INTEL_DRIVERS_URL,
                ),
            ] {
                if m3_button(
                    ui,
                    &pal,
                    M3ButtonStyle::Outlined,
                    Some(sym::OPEN_IN_NEW),
                    lbl,
                    168.0,
                    true,
                )
                .clicked()
                {
                    if let Err(e) = open_official_https_url(url) {
                        app.set_status(
                            format!("{}: {e}", tr(lang, "Browser launch", "Ouverture navigateur")),
                            true,
                        );
                    }
                }
            }
        });

        if checking || !matches!(install_prog.stage, DriverInstallStage::Idle) {
            let pct = if checking {
                0.35_f32
            } else {
                (install_prog.percent as f32 / 100.0).clamp(0.04, 1.0)
            };
            m3_linear_progress(ui, &pal, pct);
            if !matches!(install_prog.stage, DriverInstallStage::Idle) {
                ui.label(
                    RichText::new(&install_prog.status_fr)
                        .font(m3_body_small())
                        .color(pal.on_surface_variant),
                );
            }
        }
    });

    // 2. Official M3 Outlined Card containing 72dp M3 List Items + 1dp M3 Horizontal Dividers
    let mut candidate_to_install = None;
    let mut url_to_open: Option<String> = None;

    m3_outlined_card(&pal).show(ui, |ui| {
        let list_h = ui.available_height().max(220.0);
        ScrollArea::vertical()
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let Some(ref inv) = app.driver_inventory else {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Scanning signed system drivers...",
                            "Inventaire des pilotes signés en cours...",
                        ))
                        .font(m3_body_medium())
                        .color(pal.on_surface_variant),
                    );
                    return;
                };

                let total = inv.drivers.len();
                for (idx, drv) in inv.drivers.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;

                        // Leading 40×40dp M3 Tonal Avatar Container (12dp radius + 22dp Material Symbol)
                        let (av_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                        ui.painter().rect_filled(
                            av_rect,
                            CornerRadius::same(12),
                            pal.secondary_container,
                        );
                        let mut buf = [0u8; 4];
                        ui.painter().text(
                            av_rect.center(),
                            Align2::CENTER_CENTER,
                            category_symbol(drv.category).encode_utf8(&mut buf),
                            m3_symbol_font(22.0),
                            pal.on_secondary_container,
                        );

                        // Body Large headline + Body Medium supporting text
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let reserve_right = if drv.status.is_update_available() {
                                370.0
                            } else {
                                155.0
                            };
                            ui.set_max_width((ui.available_width() - reserve_right).max(170.0));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&drv.device_name)
                                        .font(m3_body_large())
                                        .color(pal.on_surface),
                                )
                                .truncate(),
                            );
                            let meta = format!(
                                "{} • v{} • {}",
                                driver_category_label(lang, drv.category),
                                drv.version,
                                drv.driver_date
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(meta)
                                        .font(m3_body_small())
                                        .color(pal.on_surface_variant),
                                )
                                .truncate(),
                            );
                        });

                        // Trailing 32dp M3 Chip + 40dp M3 Filled Tonal Button / Icon Button
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            match (&drv.status, &drv.update_candidate) {
                                (DriverUpdateStatus::UpdateAvailable { .. }, Some(cand)) => {
                                    if m3_button(
                                        ui,
                                        &pal,
                                        M3ButtonStyle::FilledTonal,
                                        Some(sym::DOWNLOAD),
                                        tr(lang, "Download & Install", "Télécharger & Installer"),
                                        196.0,
                                        !installing,
                                    )
                                    .clicked()
                                    {
                                        candidate_to_install = Some(cand.clone());
                                    }
                                    m3_chip(
                                        ui,
                                        &pal,
                                        M3ChipStyle::TonalPrimary,
                                        None,
                                        tr(lang, "Update available", "Mise à jour disponible"),
                                    );
                                }
                                _ => {
                                    if !drv.official_support_url.is_empty()
                                        && m3_icon_button(ui, &pal, sym::OPEN_IN_NEW, false)
                                            .on_hover_text(tr(
                                                lang,
                                                "Open official vendor page",
                                                "Ouvrir la page constructeur officielle",
                                            ))
                                            .clicked()
                                    {
                                        url_to_open = Some(drv.official_support_url.clone());
                                    }
                                    m3_chip(
                                        ui,
                                        &pal,
                                        M3ChipStyle::TonalSecondary,
                                        Some(sym::CHECK),
                                        tr(lang, "Up to date", "À jour"),
                                    );
                                }
                            }
                        });
                    });

                    if idx + 1 < total {
                        m3_divider(ui, &pal);
                    }
                }
            });
    });

    if let Some(cand) = candidate_to_install {
        app.start_driver_install(cand, ctx);
    }
    if let Some(u) = url_to_open {
        if let Err(e) = open_official_https_url(&u) {
            app.set_status(
                format!(
                    "{}: {e}",
                    tr(lang, "Browser launch", "Ouverture navigateur")
                ),
                true,
            );
        }
    }
}
