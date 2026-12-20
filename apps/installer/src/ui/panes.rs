//! Official Google **Material Design 3 Design Kit** UI panes for `InstallerApp`
//! (`64dp` Top App Bar, `40dp` Theme Segmented Button bar, `12dp` Outlined Folder Card,
//! `56dp` M3 List Items + `1dp` Dividers + `52×32dp` M3 Switches, and `4dp` Linear Progress Card).

use super::{persist_theme_if_config_exists, InstallerApp, WizardPhase};
use crate::cli::ThemePreference;
use crate::i18n::tr;
use crate::platform::{pick_folder_dialog, windows_uses_light_theme};
use crate::theme::tokens::{rgb, M3ColorTokens};
use crate::theme::{
    apply_m3_theme, m3_body_large, m3_body_medium, m3_button, m3_filled_card,
    m3_horizontal_divider, m3_icon_button, m3_label_medium, m3_linear_progress_indicator,
    m3_outlined_card, m3_switch_list_item, m3_symbol_font, m3_theme_segmented_button,
    m3_title_large, m3_title_small, M3ButtonVariant, ICON_APPS, ICON_BRIGHTNESS_AUTO,
    ICON_CHECK_CIRCLE, ICON_DARK_MODE, ICON_DESKTOP_WINDOWS, ICON_DOWNLOAD, ICON_ERROR,
    ICON_FOLDER_OPEN, ICON_INSTALL_DESKTOP, ICON_LIGHT_MODE, ICON_ROCKET_LAUNCH,
    ICON_SETTINGS_BACKUP_RESTORE,
};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, ScrollArea,
    Stroke, StrokeKind, TextEdit, Vec2,
};
use std::path::PathBuf;

impl InstallerApp {
    /// Official **M3 Small Top App Bar (`64dp` height)** with the official de-speckled Espresso "G"
    /// brand emblem, `Title Large 22sp` title on the left, and `40×40dp` M3 Theme Icon Button on the right.
    pub(super) fn render_top_app_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        t: &M3ColorTokens,
    ) {
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 64.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add_space(16.0);
                // 40x40dp M3 medium-rounded (`12dp`) brand container ensuring crisp visibility of all 4
                // roasted Espresso "G" layers in both Light and Dark modes.
                let (badge_rect, _) =
                    ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
                if ui.is_rect_visible(badge_rect) {
                    let p = ui.painter();
                    let badge_bg = if t.is_light {
                        rgb(t.surface_container_lowest)
                    } else {
                        rgb(t.inverse_surface)
                    };
                    p.rect_filled(badge_rect, CornerRadius::same(12), badge_bg);
                    p.rect_stroke(
                        badge_rect,
                        CornerRadius::same(12),
                        Stroke::new(1.0_f32, rgb(t.outline_variant)),
                        StrokeKind::Inside,
                    );
                    let img_rect = badge_rect.shrink(4.0);
                    p.image(
                        self.logo_texture.id(),
                        img_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                ui.add_space(12.0);

                let lang = self.lang;
                let title = if self.uninstall_mode {
                    tr(lang, "Uninstall MyGiga", "Désinstallation de MyGiga")
                } else {
                    tr(lang, "Install MyGiga", "Installation de MyGiga")
                };
                ui.label(
                    RichText::new(title)
                        .font(m3_title_large())
                        .color(rgb(t.on_surface)),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0);

                    let (theme_sym, theme_tip) = match self.theme_pref {
                        ThemePreference::Light => (
                            ICON_LIGHT_MODE,
                            tr(lang, "Espresso Theme: Light", "Thème Espresso : Clair"),
                        ),
                        ThemePreference::Dark => (
                            ICON_DARK_MODE,
                            tr(lang, "Espresso Theme: Dark", "Thème Espresso : Sombre"),
                        ),
                        ThemePreference::System => (
                            ICON_BRIGHTNESS_AUTO,
                            tr(lang, "Espresso Theme: System", "Thème Espresso : Système"),
                        ),
                    };
                    if m3_icon_button(ui, theme_sym, theme_tip, t).clicked() {
                        self.cycle_theme(ctx);
                    }

                    if m3_button(ui, lang.code(), None, M3ButtonVariant::Outlined, true, t)
                        .on_hover_text(tr(
                            lang,
                            "Language: English (switch to Français)",
                            "Langue : Français (passer en English)",
                        ))
                        .clicked()
                    {
                        self.toggle_language();
                    }
                });
            },
        );
    }

    /// Official `40dp` M3 Segmented Button row (`Light` · `Dark` · `System`) + subtitle.
    pub(super) fn render_theme_and_subtitle_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        t: &M3ColorTokens,
    ) {
        let lang = self.lang;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new("Gigabyte Gaming A16")
                        .font(m3_title_small())
                        .color(rgb(t.on_surface)),
                );
                let sub = if self.uninstall_mode {
                    tr(
                        lang,
                        "Clean application removal",
                        "Suppression propre de l'application",
                    )
                } else {
                    tr(
                        lang,
                        "Hardware, fan curves & OC suite",
                        "Suite matérielle, ventilateurs & OC",
                    )
                };
                ui.label(
                    RichText::new(sub)
                        .font(m3_label_medium())
                        .color(rgb(t.on_surface_variant)),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if m3_theme_segmented_button(ui, &mut self.theme_pref, lang, t) {
                    let resolved = self.theme_pref.resolve(windows_uses_light_theme());
                    self.applied_theme = resolved;
                    apply_m3_theme(ctx, resolved.tokens());
                    persist_theme_if_config_exists(self.theme_pref, self.screenshot_mode);
                }
            });
        });
    }

    /// Official **M3 Outlined Card (`12dp` radius, `16dp` padding)** for install folder selection.
    pub(super) fn render_folder_card(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        t: &M3ColorTokens,
    ) {
        let lang = self.lang;
        m3_outlined_card(t, 16).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal(|ui| {
                let lbl = if self.uninstall_mode {
                    tr(
                        lang,
                        "Detected installation folder",
                        "Dossier installé détecté",
                    )
                } else {
                    tr(lang, "Installation folder", "Dossier d'installation")
                };
                ui.label(
                    RichText::new(lbl)
                        .font(m3_title_small())
                        .color(rgb(t.on_surface)),
                );
            });

            ui.horizontal(|ui| {
                let browse_btn_w = 136.0;
                let edit_w = (ui.available_width() - browse_btn_w - 8.0).max(200.0);

                ui.add_enabled(
                    editable,
                    TextEdit::singleline(&mut self.dir_input)
                        .desired_width(edit_w)
                        .min_size(Vec2::new(edit_w, 40.0))
                        .vertical_align(Align::Center)
                        .text_color(rgb(t.on_surface))
                        .font(m3_body_medium())
                        .margin(Margin::symmetric(12, 10)),
                );

                if m3_button(
                    ui,
                    tr(lang, "Browse", "Parcourir"),
                    Some(ICON_FOLDER_OPEN),
                    M3ButtonVariant::FilledTonal,
                    editable,
                    t,
                )
                .clicked()
                {
                    let start = PathBuf::from(&self.dir_input);
                    if let Some(chosen) = pick_folder_dialog(&start) {
                        let final_dir = if !self.uninstall_mode
                            && chosen
                                .file_name()
                                .and_then(|n| n.to_str())
                                .map(|n| !n.eq_ignore_ascii_case("MyGiga"))
                                .unwrap_or(true)
                        {
                            chosen.join("MyGiga")
                        } else {
                            chosen
                        };
                        self.dir_input = final_dir.to_string_lossy().into_owned();
                    }
                }
            });
        });
    }

    /// Official **M3 Outlined Card (`12dp` radius)** containing `56dp` **M3 List Items**,
    /// `1dp` **M3 Horizontal Dividers**, and trailing `52×32dp` **M3 Switches**.
    pub(super) fn render_install_options_card(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        t: &M3ColorTokens,
    ) {
        let lang = self.lang;
        m3_outlined_card(t, 0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;

            m3_switch_list_item(
                ui,
                ICON_APPS,
                tr(
                    lang,
                    "Create a Start Menu shortcut",
                    "Créer un raccourci dans le Menu Démarrer",
                ),
                None,
                &mut self.opt_start_menu,
                editable,
                t,
            );
            m3_horizontal_divider(ui, t, 16.0);

            m3_switch_list_item(
                ui,
                ICON_DESKTOP_WINDOWS,
                tr(
                    lang,
                    "Create a Desktop shortcut",
                    "Créer un raccourci sur le Bureau",
                ),
                None,
                &mut self.opt_desktop,
                editable,
                t,
            );
            m3_horizontal_divider(ui, t, 16.0);

            m3_switch_list_item(
                ui,
                ICON_ROCKET_LAUNCH,
                tr(
                    lang,
                    "Launch MyGiga after installation",
                    "Lancer MyGiga à la fin de l'installation",
                ),
                None,
                &mut self.opt_launch_after,
                editable,
                t,
            );
        });
    }

    /// Official **M3 Outlined Card (`12dp` radius)** for Uninstaller options.
    pub(super) fn render_uninstall_options_card(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        t: &M3ColorTokens,
    ) {
        let lang = self.lang;
        m3_outlined_card(t, 0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            m3_switch_list_item(
                ui,
                ICON_SETTINGS_BACKUP_RESTORE,
                tr(
                    lang,
                    "Also delete saved profiles and fan curves",
                    "Supprimer aussi mes profils et courbes enregistrés",
                ),
                Some(tr(
                    lang,
                    "Removes user configuration directory %APPDATA%\\MyGiga",
                    "Efface le dossier utilisateur %APPDATA%\\MyGiga",
                )),
                &mut self.opt_purge_config,
                editable,
                t,
            );
        });

        ui.add_space(4.0);
        m3_filled_card(t, 16).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(tr(
                    lang,
                    "Uninstallation scope",
                    "Périmètre de la désinstallation",
                ))
                .font(m3_title_small())
                .color(rgb(t.on_surface)),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(tr(
                    lang,
                    "MyGiga.exe, Uninstall.exe, Desktop & Start Menu shortcuts, the \\MyGiga \
                     Scheduled Task, and the Windows 11 Installed Apps entry will be removed. \
                     Gigabyte ACPI system drivers (WmiAcpi) remain untouched.",
                    "L'exécutable MyGiga.exe, Uninstall.exe, les raccourcis Bureau / Menu Démarrer, \
                     la tâche planifiée \\MyGiga et l'entrée Applications installées Windows 11 seront \
                     supprimés. Les pilotes système ACPI Gigabyte (WmiAcpi) restent intacts.",
                ))
                .font(m3_body_medium())
                .color(rgb(t.on_surface_variant)),
            );
        });
    }

    /// Official **M3 Outlined Card (`12dp` radius)** with `4dp` **M3 Linear Progress Indicator** & step log.
    pub(super) fn render_progress_card(&self, ui: &mut egui::Ui, t: &M3ColorTokens) {
        let lang = self.lang;
        m3_outlined_card(t, 16).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;

            ui.horizontal(|ui| {
                let (sym, status_label, col) = match &self.phase {
                    WizardPhase::Configure => (
                        ICON_INSTALL_DESKTOP,
                        tr(lang, "Ready", "Prêt"),
                        rgb(t.primary),
                    ),
                    WizardPhase::Running => {
                        let lbl = if self.uninstall_mode {
                            tr(lang, "Uninstalling…", "Désinstallation en cours…")
                        } else {
                            tr(lang, "Installing…", "Installation en cours…")
                        };
                        (ICON_DOWNLOAD, lbl, rgb(t.primary))
                    }
                    WizardPhase::FinishedSuccess(_) => (
                        ICON_CHECK_CIRCLE,
                        tr(
                            lang,
                            "Operation completed successfully",
                            "Opération terminée avec succès",
                        ),
                        rgb(t.primary),
                    ),
                    WizardPhase::FinishedError(_) => (
                        ICON_ERROR,
                        tr(lang, "An error occurred", "Une erreur est survenue"),
                        rgb(t.error),
                    ),
                };
                ui.label(RichText::new(sym).font(m3_symbol_font(24.0)).color(col));
                ui.label(RichText::new(status_label).font(m3_body_large()).color(col));

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{:.0} %", self.displayed_progress * 100.0))
                            .font(m3_title_small())
                            .color(rgb(t.on_surface_variant)),
                    );
                });
            });

            m3_linear_progress_indicator(ui, self.displayed_progress, t);

            Frame::NONE
                .fill(rgb(t.surface_container_low))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .max_height(84.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for line in &self.step_logs {
                                ui.label(
                                    RichText::new(line)
                                        .font(m3_body_medium())
                                        .color(rgb(t.on_surface_variant)),
                                );
                            }
                            if let WizardPhase::FinishedError(err) = &self.phase {
                                ui.label(
                                    RichText::new(err)
                                        .font(m3_body_medium())
                                        .color(rgb(t.error)),
                                );
                            }
                        });
                });
        });
    }
}
