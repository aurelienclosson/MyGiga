//! Material Design 3 Espresso `UpdateDialog` modal with version comparison, release notes,
//! snooze (`Postpone`: `1h`, `4h`, `8h`, `24h`, `Ignorer cette version`), and `autoInstallOnDue`.

use crate::app::MyGigaApp;
use crate::i18n::{tr, Language};
use crate::theme::tokens::{
    m3_body_medium, m3_body_small, m3_headline_small, m3_label_medium, m3_title_small, sym,
};
use crate::theme::{m3_button, m3_chip, m3_divider, m3_switch, M3ButtonStyle, M3ChipStyle};
use crate::updater::postpone::PostponeMode;
use crate::updater::{ParsedSemVer, ReleaseChannel};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Id, Layout, Margin, Order, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, Vec2,
};

pub fn render_update_dialog(app: &mut MyGigaApp, ctx: &egui::Context) {
    if app.updater.is_installing() || !app.updater.dialog_open {
        return;
    }
    let Some(avail) = app.updater.available.clone() else {
        return;
    };

    let pal = app.palette;
    let lang = app.lang();
    let screen = ctx.screen_rect();

    // Modal scrim
    egui::Area::new(Id::new("mygiga_update_dialog_scrim"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(150));
        });

    let dialog_w = 500.0_f32.min((screen.width() - 48.0).max(360.0));
    let mut trigger_install = false;
    let mut trigger_postpone = false;

    egui::Area::new(Id::new("mygiga_update_dialog_card"))
        .order(Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(pal.surface_container_high)
                .stroke(Stroke::new(1.0_f32, pal.outline_variant))
                .corner_radius(CornerRadius::same(28))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.set_width(dialog_w);
                    ui.spacing_mut().item_spacing.y = 14.0;

                    // Header + channel badge
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Update available", "Mise à jour disponible"))
                                .font(m3_headline_small())
                                .color(pal.on_surface),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let badge = if app.updater.channel == ReleaseChannel::Release {
                                tr(lang, "Minisign Verified", "Signée Minisign").to_string()
                            } else {
                                match lang {
                                    Language::En => {
                                        format!("{} channel", app.updater.channel.label(lang))
                                    }
                                    Language::Fr => {
                                        format!("Canal {}", app.updater.channel.label(lang))
                                    }
                                }
                            };
                            m3_chip(
                                ui,
                                &pal,
                                M3ChipStyle::TonalPrimary,
                                Some(sym::VERIFIED),
                                &badge,
                            );
                        });
                    });

                    // Version comparison: current -> new
                    let current_ver = ParsedSemVer::current_compiled();
                    Frame::NONE
                        .fill(pal.surface_container_lowest)
                        .stroke(Stroke::new(1.0_f32, pal.outline_variant))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("v{current_ver}"))
                                        .font(m3_body_medium())
                                        .color(pal.on_surface_variant),
                                );
                                ui.label(
                                    RichText::new("→").font(m3_title_small()).color(pal.primary),
                                );
                                ui.label(
                                    RichText::new(format!("v{}", avail.version))
                                        .font(m3_title_small())
                                        .color(pal.primary),
                                );
                                if let Some(ref date) = avail.pub_date {
                                    let short_date =
                                        date.split('T').next().unwrap_or(date.as_str());
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(short_date)
                                                .font(m3_body_small())
                                                .color(pal.on_surface_variant),
                                        );
                                    });
                                }
                            });
                        });

                    // Release notes
                    let notes_text = if avail.notes.trim().is_empty() {
                        tr(
                            lang,
                            "Stability, performance, and security improvements.",
                            "Améliorations de stabilité, performances et sécurité.",
                        )
                    } else {
                        avail.notes.trim()
                    };
                    Frame::NONE
                        .fill(pal.surface_container)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::vertical()
                                .id_salt("mygiga_update_notes_scroll")
                                .max_height(130.0)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(notes_text)
                                            .font(m3_body_medium())
                                            .color(pal.on_surface),
                                    );
                                });
                        });

                    m3_divider(ui, &pal);

                    // Postpone (Snooze) selector pills
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Postpone update (Later)",
                            "Reporter la mise à jour (Plus tard)",
                        ))
                        .font(m3_label_medium())
                        .color(pal.on_surface_variant),
                    );

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for mode in PostponeMode::ALL {
                            let selected = app.updater.selected_postpone == mode;
                            let mode_lbl = mode.label(lang);
                            let galley = ui.painter().layout_no_wrap(
                                mode_lbl.to_string(),
                                m3_label_medium(),
                                pal.on_surface,
                            );
                            let pill_w = galley.size().x + 22.0;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(pill_w, 30.0), Sense::click());
                            if resp.clicked() {
                                app.updater.selected_postpone = mode;
                                if !mode.supports_auto_install_on_due() {
                                    app.updater.auto_install_on_due = false;
                                }
                            }
                            let (bg, fg, stroke) = if selected {
                                (
                                    pal.secondary_container,
                                    pal.on_secondary_container,
                                    Stroke::new(1.0_f32, pal.primary),
                                )
                            } else {
                                (
                                    pal.surface_container_low,
                                    pal.on_surface_variant,
                                    Stroke::new(1.0_f32, pal.outline_variant),
                                )
                            };
                            ui.painter().rect(
                                rect,
                                CornerRadius::same(8),
                                bg,
                                stroke,
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                mode_lbl,
                                m3_label_medium(),
                                fg,
                            );
                        }
                    });

                    // Toggle: autoInstallOnDue
                    let can_auto = app.updater.selected_postpone.supports_auto_install_on_due();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Install automatically when due",
                                "Installer automatiquement à l’échéance",
                            ))
                            .font(m3_body_medium())
                            .color(if can_auto {
                                pal.on_surface
                            } else {
                                pal.on_surface_variant.gamma_multiply(0.55)
                            }),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_enabled_ui(can_auto, |ui| {
                                let mut flag = app.updater.auto_install_on_due && can_auto;
                                if m3_switch(ui, &pal, &mut flag).changed() {
                                    app.updater.auto_install_on_due = flag;
                                }
                            });
                        });
                    });

                    m3_divider(ui, &pal);

                    // Footer action buttons
                    ui.horizontal(|ui| {
                        if m3_button(
                            ui,
                            &pal,
                            M3ButtonStyle::Outlined,
                            None,
                            tr(lang, "Later", "Plus tard"),
                            120.0,
                            true,
                        )
                        .clicked()
                        {
                            trigger_postpone = true;
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if m3_button(
                                ui,
                                &pal,
                                M3ButtonStyle::Filled,
                                Some(sym::DOWNLOAD),
                                tr(lang, "Update now", "Mettre à jour maintenant"),
                                232.0,
                                true,
                            )
                            .clicked()
                            {
                                trigger_install = true;
                            }
                        });
                    });
                });
        });

    if trigger_postpone {
        app.updater.apply_postpone();
    } else if trigger_install {
        app.updater.start_install(ctx, &app.hw, &app.poller);
    }
}
