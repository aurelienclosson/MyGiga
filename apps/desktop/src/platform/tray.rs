//! Windows Notification Area (`tray-icon`) controller with dynamic Material Design 3 profile
//! badge icon and bilingual (`EN` / `FR`) quick-switch context menu.

use crate::config::PerfMode;
use crate::i18n::{tr, Language};
use crate::platform::win32::show_and_focus_main_window;
use crate::theme::generate_badge_icon_rgba;
use anyhow::{Context, Result};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, Sender};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    SetMode(PerfMode),
    SetRefresh60Hz,
    SetRefreshMaxHz,
    Quit,
}

const ID_OPEN: &str = "open_mygiga";
const ID_SILENT: &str = "mode_silent";
const ID_BALANCED: &str = "mode_balanced";
const ID_PERF: &str = "mode_performance";
const ID_TURBO: &str = "mode_turbo";
const ID_HZ_60: &str = "hz_60";
const ID_HZ_MAX: &str = "hz_max";
const ID_QUIT: &str = "quit_app";

pub struct TrayController {
    tray_icon: TrayIcon,
    last_mode: PerfMode,
    max_hz_label: u32,
    lang: Language,
}

pub fn build_tray_icon(mode: PerfMode) -> Result<Icon> {
    let (rgba, w, h) = generate_badge_icon_rgba(mode);
    Icon::from_rgba(rgba, w, h).context("Failed to create RGBA System Tray icon")
}

fn build_tray_menu(lang: Language, max_hz_label: u32) -> Result<Menu> {
    let menu = Menu::new();
    let item_open = MenuItem::with_id(
        MenuId::new(ID_OPEN),
        tr(lang, "Open MyGiga", "Ouvrir MyGiga"),
        true,
        None,
    );
    let sep1 = PredefinedMenuItem::separator();
    let item_silent = MenuItem::with_id(
        MenuId::new(ID_SILENT),
        PerfMode::Silent.label(lang),
        true,
        None,
    );
    let item_balanced = MenuItem::with_id(
        MenuId::new(ID_BALANCED),
        PerfMode::Balanced.label(lang),
        true,
        None,
    );
    let item_perf = MenuItem::with_id(
        MenuId::new(ID_PERF),
        PerfMode::Performance.label(lang),
        true,
        None,
    );
    let item_turbo = MenuItem::with_id(
        MenuId::new(ID_TURBO),
        PerfMode::TurboMax.label(lang),
        true,
        None,
    );
    let sep2 = PredefinedMenuItem::separator();
    let item_60hz = MenuItem::with_id(
        MenuId::new(ID_HZ_60),
        tr(lang, "Display: 60 Hz", "Écran : 60 Hz"),
        true,
        None,
    );
    let max_text = if max_hz_label > 60 {
        match lang {
            Language::En => format!("Display: {max_hz_label} Hz"),
            Language::Fr => format!("Écran : {max_hz_label} Hz"),
        }
    } else {
        tr(lang, "Display: Max Hz", "Écran : Max Hz").to_string()
    };
    let item_maxhz = MenuItem::with_id(MenuId::new(ID_HZ_MAX), &max_text, true, None);
    let sep3 = PredefinedMenuItem::separator();
    let item_quit = MenuItem::with_id(
        MenuId::new(ID_QUIT),
        tr(lang, "Quit", "Quitter"),
        true,
        None,
    );

    menu.append_items(&[
        &item_open,
        &sep1,
        &item_silent,
        &item_balanced,
        &item_perf,
        &item_turbo,
        &sep2,
        &item_60hz,
        &item_maxhz,
        &sep3,
        &item_quit,
    ])
    .context("Failed to construct System Tray menu")?;

    Ok(menu)
}

impl TrayController {
    pub fn new(
        initial_mode: PerfMode,
        max_hz_label: u32,
        lang: Language,
        egui_ctx: egui::Context,
    ) -> Result<(Self, Receiver<TrayAction>, Sender<TrayAction>)> {
        let (tx, rx) = mpsc::channel::<TrayAction>();

        let menu = build_tray_menu(lang, max_hz_label)?;
        let icon = build_tray_icon(initial_mode)?;
        let tooltip = format!("MyGiga — {}", initial_mode.label(lang));

        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(&tooltip)
            .with_icon(icon)
            .build()
            .context("Win32 TrayIcon creation failed")?;

        let tx_click = tx.clone();
        let ctx_click = egui_ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                show_and_focus_main_window();
                let _ = tx_click.send(TrayAction::ShowWindow);
                ctx_click.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx_click.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx_click.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx_click.request_repaint();
            }
            _ => {}
        }));

        let tx_menu = tx.clone();
        let ctx_menu = egui_ctx;
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = match event.id.0.as_str() {
                ID_OPEN => {
                    show_and_focus_main_window();
                    ctx_menu.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx_menu.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx_menu.send_viewport_cmd(egui::ViewportCommand::Focus);
                    Some(TrayAction::ShowWindow)
                }
                ID_SILENT => Some(TrayAction::SetMode(PerfMode::Silent)),
                ID_BALANCED => Some(TrayAction::SetMode(PerfMode::Balanced)),
                ID_PERF => Some(TrayAction::SetMode(PerfMode::Performance)),
                ID_TURBO => Some(TrayAction::SetMode(PerfMode::TurboMax)),
                ID_HZ_60 => Some(TrayAction::SetRefresh60Hz),
                ID_HZ_MAX => Some(TrayAction::SetRefreshMaxHz),
                ID_QUIT => {
                    show_and_focus_main_window();
                    ctx_menu.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    Some(TrayAction::Quit)
                }
                _ => None,
            };

            if let Some(act) = action {
                let _ = tx_menu.send(act);
                ctx_menu.request_repaint();
            }
        }));

        Ok((
            Self {
                tray_icon,
                last_mode: initial_mode,
                max_hz_label,
                lang,
            },
            rx,
            tx,
        ))
    }

    pub fn set_language(&mut self, lang: Language) {
        if self.lang != lang {
            self.lang = lang;
            if let Ok(menu) = build_tray_menu(lang, self.max_hz_label) {
                self.tray_icon.set_menu(Some(Box::new(menu)));
            }
        }
    }

    pub fn sync_mode(&mut self, mode: PerfMode, temp_cpu: Option<f32>, lang: Language) {
        self.set_language(lang);
        if self.last_mode != mode {
            if let Ok(icon) = build_tray_icon(mode) {
                let _ = self.tray_icon.set_icon(Some(icon));
            }
            self.last_mode = mode;
        }
        let tip = match temp_cpu {
            Some(t) if t > 1.0 => format!("MyGiga — {} (CPU {:.0} °C)", mode.label(lang), t),
            _ => format!("MyGiga — {}", mode.label(lang)),
        };
        let _ = self.tray_icon.set_tooltip(Some(&tip));
    }
}
