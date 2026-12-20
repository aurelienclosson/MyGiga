//! Intégration Zone de Notification Windows (`tray-icon`) pour **MyGiga v2.0** :
//! Icône dynamique Material Design 3 colorée selon le profil actif + menu contextuel rapide.

use crate::config::PerfMode;
use crate::theme::generate_badge_icon_rgba;
use crate::win32::show_and_focus_main_window;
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
}

pub fn build_tray_icon(mode: PerfMode) -> Result<Icon> {
    let (rgba, w, h) = generate_badge_icon_rgba(mode);
    Icon::from_rgba(rgba, w, h).context("Impossible de générer l'icône RGBA du System Tray")
}

impl TrayController {
    pub fn new(
        initial_mode: PerfMode,
        max_hz_label: u32,
        egui_ctx: egui::Context,
    ) -> Result<(Self, Receiver<TrayAction>, Sender<TrayAction>)> {
        let (tx, rx) = mpsc::channel::<TrayAction>();

        let menu = Menu::new();
        let item_open = MenuItem::with_id(MenuId::new(ID_OPEN), "Ouvrir MyGiga", true, None);
        let sep1 = PredefinedMenuItem::separator();
        let item_silent = MenuItem::with_id(MenuId::new(ID_SILENT), "Silencieux", true, None);
        let item_balanced = MenuItem::with_id(MenuId::new(ID_BALANCED), "Équilibré", true, None);
        let item_perf = MenuItem::with_id(MenuId::new(ID_PERF), "Performance", true, None);
        let item_turbo = MenuItem::with_id(MenuId::new(ID_TURBO), "Turbo", true, None);
        let sep2 = PredefinedMenuItem::separator();
        let item_60hz = MenuItem::with_id(MenuId::new(ID_HZ_60), "Écran : 60 Hz", true, None);
        let max_text = if max_hz_label > 60 {
            format!("Écran : {max_hz_label} Hz")
        } else {
            "Écran : Max Hz".to_string()
        };
        let item_maxhz = MenuItem::with_id(MenuId::new(ID_HZ_MAX), &max_text, true, None);
        let sep3 = PredefinedMenuItem::separator();
        let item_quit = MenuItem::with_id(MenuId::new(ID_QUIT), "Quitter", true, None);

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
        .context("Impossible de construire le menu System Tray")?;

        let icon = build_tray_icon(initial_mode)?;
        let tooltip = format!("MyGiga — {}", initial_mode.label_fr());

        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(&tooltip)
            .with_icon(icon)
            .build()
            .context("Échec création TrayIcon Win32")?;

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
            },
            rx,
            tx,
        ))
    }

    pub fn sync_mode(&mut self, mode: PerfMode, temp_cpu: Option<f32>) {
        if self.last_mode != mode {
            if let Ok(icon) = build_tray_icon(mode) {
                let _ = self.tray_icon.set_icon(Some(icon));
            }
            self.last_mode = mode;
        }
        let tip = match temp_cpu {
            Some(t) if t > 1.0 => format!("MyGiga — {} (CPU {:.0} °C)", mode.label_fr(), t),
            _ => format!("MyGiga — {}", mode.label_fr()),
        };
        let _ = self.tray_icon.set_tooltip(Some(&tip));
    }
}
