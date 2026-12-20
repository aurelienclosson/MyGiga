//! Material 3 Design Kit window chrome & frame orchestration for `MyGigaApp`.
//!
//! Renders the official `80dp` M3 Navigation Rail, `64dp` M3 Top App Bar (with trailing `40×40dp`
//! M3 Icon Buttons for live Light/Dark/System **Espresso** theme switching and Admin UAC),
//! `4dp`-radius M3 Snackbar, central view dispatch, tray event handling, and AC/DC transitions.

use crate::app::MyGigaApp;
use crate::bridge::{
    apply_synchronized_mode, format_header_device_badge, from_hw_battery_limit, from_hw_fan_mode,
    to_hw_fan_mode,
};
use crate::config::{NavTab, ThemePreference};
use crate::i18n::{power_pill_text, tr, Language};
use crate::platform::tray::TrayAction;
use crate::platform::win32::show_and_focus_main_window;
use crate::theme::tokens::{m3_body_small, m3_label_medium, m3_title_large, sym, M3Palette};
use crate::theme::{
    apply_m3_palette, m3_button, m3_chip, m3_icon_button, m3_nav_rail_item, theme_pref_symbol,
    M3ButtonStyle, M3ChipStyle,
};
use crate::ui::{cooling, drivers, home, overclocking, system};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2,
};
use mygigacore::perf::{apply_power_refresh_policy, AutoRefreshPolicy};

impl MyGigaApp {
    pub(crate) fn handle_ac_dc_transition(&mut self, ctx: &egui::Context, on_ac: bool) {
        let lang = self.lang();
        let target_mode = self.config.active_profile(on_ac);
        let (ok, mut msg) = if self.config.manual_curve.enabled {
            (
                true,
                tr(
                    lang,
                    "Power source change detected (manual fan curve preserved)",
                    "Transition alimentation détectée (courbe manuelle maintenue)",
                )
                .to_string(),
            )
        } else {
            apply_synchronized_mode(&self.hw, target_mode, on_ac, lang)
        };

        if self.config.auto_60hz_on_battery {
            let max_hz = self.live.display.as_ref().map(|d| d.max_hz).unwrap_or(165);
            let ac_target = if self.config.prefer_max_hz_on_ac {
                max_hz
            } else {
                60
            };
            let policy = AutoRefreshPolicy {
                enabled: true,
                ac_hz: ac_target,
                dc_hz: 60,
            };
            if let Ok(Some(new_disp)) = apply_power_refresh_policy(&policy, on_ac) {
                msg.push_str(&format!(
                    " • {} {} Hz",
                    tr(lang, "Display", "Écran"),
                    new_disp.current_hz
                ));
                self.live.display = Some(new_disp);
            }
        }

        self.smart_auto.reset(to_hw_fan_mode(target_mode));
        self.sync_window_and_tray_icons(ctx, target_mode);
        self.set_status(msg, !ok);
    }

    pub(crate) fn process_tray_events(&mut self, ctx: &egui::Context) {
        let mut actions = Vec::new();
        if let Some(ref rx) = self.tray_rx {
            while let Ok(act) = rx.try_recv() {
                actions.push(act);
            }
        }

        for act in actions {
            match act {
                TrayAction::ShowWindow => {
                    self.hidden_in_tray = false;
                    self.poller.set_visible(true);
                    show_and_focus_main_window();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::SetMode(mode) => {
                    if self.config.manual_curve.enabled {
                        self.config.manual_curve.enabled = false;
                        let _ = self.hw.stop_manual_fan_curve();
                    }
                    self.select_perf_mode(ctx, mode);
                }
                TrayAction::SetRefresh60Hz => self.apply_refresh_60hz(),
                TrayAction::SetRefreshMaxHz => self.apply_refresh_max_hz(),
                TrayAction::Quit => {
                    let _ = self.hw.stop_manual_fan_curve();
                    self.allow_quit = true;
                    self.hidden_in_tray = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    pub(crate) fn sync_background_state(&mut self, ctx: &egui::Context) {
        if self.effective_theme_pref() == ThemePreference::System {
            let resolved = M3Palette::resolve(ThemePreference::System);
            if resolved.is_dark != self.palette.is_dark {
                self.palette = resolved;
                apply_m3_palette(ctx, &self.palette);
            }
        }

        if let Ok(mut guard) = self.caps_slot.lock() {
            if let Some((fresh_caps, opt_lim)) = guard.take() {
                self.caps = fresh_caps;
                if let Some(lim) = opt_lim {
                    self.config.battery_limit = from_hw_battery_limit(lim);
                }
            }
        }
        if let Ok(mut guard) = self.driver_slot.lock() {
            if let Some(rep) = guard.take() {
                self.driver_summary_fr = rep.summary_fr;
                self.driver_inventory = Some(rep.inventory);
            }
        }
        let done_msg = self
            .driver_install_done_msg
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some((msg, warn)) = done_msg {
            self.set_status(msg, warn);
        }
        if let Ok(mut guard) = self.gimate_audit_slot.lock() {
            if let Some(fresh_audit) = guard.take() {
                self.gimate_audit = Some(fresh_audit);
            }
        }

        self.live = self.poller.snapshot();
        self.header_badge =
            format_header_device_badge(&self.caps, &self.fallback_model_name, &self.live.gpu.name);

        if self.live.on_ac != self.last_known_ac {
            self.last_known_ac = self.live.on_ac;
            self.handle_ac_dc_transition(ctx, self.live.on_ac);
        }

        let lang = self.lang();
        if self.config.smart_auto_fan && !self.config.manual_curve.enabled {
            let now_ms = self.boot_epoch.elapsed().as_millis() as u64;
            if let Some(next_fan) = self.smart_auto.evaluate_telemetry(&self.live.hw, now_ms) {
                if self.hw.apply_fan_mode(next_fan).is_ok() {
                    let mapped = from_hw_fan_mode(next_fan);
                    self.set_status(
                        match lang {
                            Language::En => {
                                format!("Smart Auto: cooling adjusted to {}.", mapped.label(lang))
                            }
                            Language::Fr => {
                                format!(
                                    "Smart Auto : ventilation ajustée sur {}.",
                                    mapped.label(lang)
                                )
                            }
                        },
                        false,
                    );
                }
            }
        }

        let active_mode = self.config.active_profile(self.live.on_ac);
        if let Some(ref mut tray) = self.tray {
            tray.sync_mode(active_mode, self.live.hw.cpu_temp_c, lang);
        }
    }

    pub(crate) fn render_nav_rail(&mut self, ctx: &egui::Context) {
        let pal = self.palette;
        let lang = self.lang();
        egui::SidePanel::left("mygiga_m3_nav_rail")
            .resizable(false)
            .show_separator_line(false)
            .exact_width(80.0)
            .frame(
                Frame::NONE
                    .fill(pal.surface_container_low)
                    .inner_margin(Margin::symmetric(4, 16)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                    let badge_bg = if pal.is_dark {
                        Color32::from_rgb(0xF5, 0xE6, 0xDA)
                    } else {
                        pal.surface_container_lowest
                    };
                    ui.painter().rect(
                        logo_rect,
                        CornerRadius::same(12),
                        badge_bg,
                        Stroke::new(1.0_f32, pal.outline_variant),
                        StrokeKind::Inside,
                    );
                    let img_rect = Rect::from_center_size(logo_rect.center(), Vec2::splat(34.0));
                    ui.painter().image(
                        self.logo_texture.id(),
                        img_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("MyGiga")
                            .font(m3_label_medium())
                            .color(pal.on_surface),
                    );
                    ui.add_space(16.0);

                    ui.spacing_mut().item_spacing.y = 12.0;
                    for (tab, sym_ch) in [
                        (NavTab::Accueil, sym::SPACE_DASHBOARD),
                        (NavTab::Ventilation, sym::MODE_FAN),
                        (NavTab::Overclocking, sym::SPEED),
                        (NavTab::Pilotes, sym::SYSTEM_UPDATE_ALT),
                        (NavTab::Systeme, sym::TUNE),
                    ] {
                        if m3_nav_rail_item(
                            ui,
                            &pal,
                            sym_ch,
                            tab.label(lang),
                            self.active_tab == tab,
                        )
                        .clicked()
                        {
                            self.active_tab = tab;
                        }
                    }

                    ui.add_space((ui.available_height() - 28.0).max(4.0));
                    ui.label(
                        RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .font(m3_body_small())
                            .color(pal.on_surface_variant),
                    );
                });
                let rail_rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(rail_rect.right(), rail_rect.top() - 16.0),
                        egui::pos2(rail_rect.right(), rail_rect.bottom() + 16.0),
                    ],
                    Stroke::new(1.0_f32, pal.outline_variant),
                );
            });
    }

    pub(crate) fn render_top_app_bar(&mut self, ctx: &egui::Context) {
        let pal = self.palette;
        let lang = self.lang();
        egui::TopBottomPanel::top("mygiga_m3_top_app_bar")
            .show_separator_line(false)
            .exact_height(64.0)
            .frame(
                Frame::NONE
                    .fill(pal.surface)
                    .inner_margin(Margin::symmetric(20, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new(self.active_tab.page_title(lang))
                                .font(m3_title_large())
                                .color(pal.on_surface),
                        );
                        ui.label(
                            RichText::new(&self.header_badge)
                                .font(m3_body_small())
                                .color(pal.on_surface_variant),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        let cur_pref = self.effective_theme_pref();
                        let next_pref = cur_pref.next();
                        if m3_icon_button(ui, &pal, theme_pref_symbol(cur_pref), true)
                            .on_hover_text(match lang {
                                Language::En => format!(
                                    "Espresso Theme: {} (click for {})",
                                    cur_pref.label(lang),
                                    next_pref.label(lang)
                                ),
                                Language::Fr => format!(
                                    "Thème Espresso : {} (cliquer pour {})",
                                    cur_pref.label(lang),
                                    next_pref.label(lang)
                                ),
                            })
                            .clicked()
                        {
                            self.set_theme_preference(ctx, next_pref);
                        }

                        // Compact EN / FR quick language toggle button
                        let next_lang = lang.toggle();
                        if m3_button(
                            ui,
                            &pal,
                            M3ButtonStyle::Outlined,
                            None,
                            lang.code(),
                            54.0,
                            true,
                        )
                        .on_hover_text(match lang {
                            Language::En => {
                                format!("Language: English (switch to {})", next_lang.native_name())
                            }
                            Language::Fr => {
                                format!("Langue : Français (passer en {})", next_lang.native_name())
                            }
                        })
                        .clicked()
                        {
                            self.set_language(next_lang);
                        }

                        let on_ac = self.live.on_ac;
                        let mut pwr = power_pill_text(lang, &self.live.hw, on_ac);
                        if let Some(pct) = self.live.hw.battery_percent {
                            pwr = format!("{pwr} • {pct}%");
                        }
                        m3_chip(
                            ui,
                            &pal,
                            if on_ac {
                                M3ChipStyle::AssistOutlined
                            } else {
                                M3ChipStyle::TonalTertiary
                            },
                            Some(sym::POWER),
                            &pwr,
                        );

                        if let Some(ref avail) = self.updater.available {
                            let label = match lang {
                                Language::En => format!("Update v{}", avail.version),
                                Language::Fr => format!("Mise à jour v{}", avail.version),
                            };
                            if m3_button(
                                ui,
                                &pal,
                                M3ButtonStyle::FilledTonal,
                                Some(sym::DOWNLOAD),
                                &label,
                                132.0,
                                !self.updater.is_installing(),
                            )
                            .clicked()
                            {
                                self.updater.dialog_open = true;
                            }
                        }
                    });
                });
                let bar_rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(bar_rect.left() - 20.0, bar_rect.bottom() + 9.5),
                        egui::pos2(bar_rect.right() + 20.0, bar_rect.bottom() + 9.5),
                    ],
                    Stroke::new(1.0_f32, pal.outline_variant),
                );
            });
    }

    pub(crate) fn render_central_content(&mut self, ctx: &egui::Context) {
        let pal = self.palette;
        let lang = self.lang();
        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(pal.surface)
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;

                if self.status_is_warn && !self.status_msg.is_empty() {
                    Frame::NONE
                        .fill(pal.error_container)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                m3_chip(
                                    ui,
                                    &pal,
                                    M3ChipStyle::TonalError,
                                    Some(sym::SHIELD),
                                    tr(lang, "Alert", "Alerte"),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&self.status_msg)
                                            .font(m3_body_small())
                                            .color(pal.on_error_container),
                                    )
                                    .truncate(),
                                );
                            });
                        });
                }

                match self.active_tab {
                    NavTab::Accueil => home::render_home(self, ui, ctx),
                    NavTab::Ventilation => cooling::render_cooling(self, ui),
                    NavTab::Overclocking => overclocking::render_overclocking(self, ui),
                    NavTab::Pilotes => drivers::render_drivers(self, ui, ctx),
                    NavTab::Systeme => system::render_system(self, ui, ctx),
                }
            });
    }
}
