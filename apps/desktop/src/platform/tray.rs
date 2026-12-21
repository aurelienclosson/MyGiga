//! Windows Notification Area (`tray-icon`) controller with official Espresso **"G"**
//! badge icon and bilingual (`EN` / `FR`) quick-switch context menu.
//!
//! `TrayController` is `!Send + !Sync` and binds to the Win32 main UI/message-pump thread.
//! Always construct and access it strictly inside a main-thread `thread_local!`.

use crate::config::PerfMode;
use crate::i18n::{tr, Language};
use crate::platform::win32::{
    post_window_message, show_and_focus_main_window, WM_APP_TRAY_ACTION, WM_APP_TRAY_QUIT,
    WM_APP_WAKE_SHOW,
};
use anyhow::{Context, Result};
use std::sync::mpsc::{self, Receiver, Sender};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Embedded official de-speckled 512×512 RGBA Espresso **"G"** application logo (`assets/logo.png`).
pub const OFFICIAL_LOGO_PNG: &[u8] = include_bytes!("../../assets/logo.png");

/// Decodes the embedded official Espresso **"G"** logo resized to `side × side` RGBA pixels.
pub fn official_logo_rgba(side: u32) -> (Vec<u8>, u32, u32) {
    let decoded = image::load_from_memory_with_format(OFFICIAL_LOGO_PNG, image::ImageFormat::Png)
        .expect("Embedded assets/logo.png must be a valid RGBA PNG")
        .to_rgba8();
    let resized = if decoded.dimensions() == (side, side) {
        decoded
    } else {
        image::imageops::resize(&decoded, side, side, image::imageops::FilterType::Lanczos3)
    };
    (resized.into_raw(), side, side)
}

/// Returns the 32×32 RGBA official Espresso **"G"** icon for the Windows System Tray.
pub fn generate_badge_icon_rgba(_mode: PerfMode) -> (Vec<u8>, u32, u32) {
    official_logo_rgba(32)
}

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
    /// Initializes the Windows system tray icon on the calling Win32 message-pump thread.
    pub fn new(
        initial_mode: PerfMode,
        max_hz_label: u32,
        lang: Language,
        hwnd: isize,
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
                post_window_message(hwnd, WM_APP_WAKE_SHOW);
            }
            _ => {}
        }));

        let tx_menu = tx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let (action, wm_msg) = match event.id.0.as_str() {
                ID_OPEN => {
                    show_and_focus_main_window();
                    (Some(TrayAction::ShowWindow), Some(WM_APP_WAKE_SHOW))
                }
                ID_SILENT => (
                    Some(TrayAction::SetMode(PerfMode::Silent)),
                    Some(WM_APP_TRAY_ACTION),
                ),
                ID_BALANCED => (
                    Some(TrayAction::SetMode(PerfMode::Balanced)),
                    Some(WM_APP_TRAY_ACTION),
                ),
                ID_PERF => (
                    Some(TrayAction::SetMode(PerfMode::Performance)),
                    Some(WM_APP_TRAY_ACTION),
                ),
                ID_TURBO => (
                    Some(TrayAction::SetMode(PerfMode::TurboMax)),
                    Some(WM_APP_TRAY_ACTION),
                ),
                ID_HZ_60 => (Some(TrayAction::SetRefresh60Hz), Some(WM_APP_TRAY_ACTION)),
                ID_HZ_MAX => (Some(TrayAction::SetRefreshMaxHz), Some(WM_APP_TRAY_ACTION)),
                ID_QUIT => (Some(TrayAction::Quit), Some(WM_APP_TRAY_QUIT)),
                _ => (None, None),
            };

            if let Some(act) = action {
                let _ = tx_menu.send(act);
            }
            if let Some(msg) = wm_msg {
                post_window_message(hwnd, msg);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn official_logo_png_and_tray_icons_are_clean_and_speckle_free() {
        let (win_rgba, ww, wh) = official_logo_rgba(64);
        assert_eq!((ww, wh), (64, 64));
        assert_eq!(win_rgba.len(), 64 * 64 * 4);
        assert_eq!(win_rgba[3], 0, "top-left corner must be transparent");

        for mode in PerfMode::ALL {
            let (rgba, w, h) = generate_badge_icon_rgba(mode);
            assert_eq!((w, h), (32, 32));
            assert_eq!(rgba.len(), 32 * 32 * 4);
            assert_eq!(rgba[3], 0);
        }

        // Verify 512x512 embedded logo.png has strictly 1 connected non-zero-alpha component (zero speckles)
        let (full, fw, fh) = official_logo_rgba(512);
        assert_eq!((fw, fh), (512, 512));
        let total = (fw * fh) as usize;
        let mut visited = vec![false; total];
        let mut components = 0usize;
        let mut q = VecDeque::new();
        for y in 0..fh {
            for x in 0..fw {
                let idx = (y * fw + x) as usize;
                if full[idx * 4 + 3] > 0 && !visited[idx] {
                    components += 1;
                    visited[idx] = true;
                    q.push_back((x, y));
                    while let Some((cx, cy)) = q.pop_front() {
                        let x0 = cx.saturating_sub(1);
                        let x1 = (cx + 1).min(fw - 1);
                        let y0 = cy.saturating_sub(1);
                        let y1 = (cy + 1).min(fh - 1);
                        for ny in y0..=y1 {
                            for nx in x0..=x1 {
                                let nidx = (ny * fw + nx) as usize;
                                if !visited[nidx] && full[nidx * 4 + 3] > 0 {
                                    visited[nidx] = true;
                                    q.push_back((nx, ny));
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(
            components, 1,
            "Official logo.png must contain strictly 1 connected foreground component (0 stray speckles)"
        );
    }
}
