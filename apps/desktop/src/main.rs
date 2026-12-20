//! Single-process native Rust **Material 3 Design Kit** desktop application (`MyGiga.exe`)
//! for the Gigabyte Gaming A16 laptop on Windows 11.
//!
//! Enforces integrated GPU (`Intel(R) UHD Graphics`) DirectX 12 `LowPower` rendering affinity
//! before initializing `eframe`, keeping the discrete NVIDIA GeForce RTX 5060 in `D3cold` sleep.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(linker_messages)]

mod actions;
mod app;
mod bridge;
mod cli;
mod config;
mod i18n;
mod platform;
mod theme;
mod ui;
mod updater;

use crate::app::MyGigaApp;
use crate::cli::{parse_cli_args, run_headless_cli, CliMode};
use crate::config::{NavTab, ThemePreference};
use crate::i18n::Language;
use crate::platform::igpu::{build_igpu_wgpu_configuration, enforce_igpu_rendering_preference};
use crate::platform::win32::{
    attach_parent_console_if_needed, compute_centered_m3_window, relaunch_as_admin,
    InstanceAcquire, SingleInstanceGuard, WINDOW_TITLE,
};
use crate::theme::load_window_icon_rgba;
use eframe::egui;
use std::process::ExitCode;

/// Exported PE symbol instructing NVIDIA Optimus drivers to prefer the integrated GPU (`0`).
#[used]
#[no_mangle]
pub static NvOptimusEnablement: u32 = 0;

/// Exported PE symbol instructing AMD PowerXpress drivers to prefer the integrated GPU (`0`).
#[used]
#[no_mangle]
pub static AmdPowerXpressRequestHighPerformance: i32 = 0;

fn main() -> ExitCode {
    updater::shadow::wait_for_previous_instance();
    let igpu_pref_ok = enforce_igpu_rendering_preference();

    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let cli_mode = match parse_cli_args(&raw_args) {
        Ok(m) => m,
        Err(err) => {
            attach_parent_console_if_needed();
            eprintln!("Error: {err}");
            return ExitCode::from(2);
        }
    };

    match cli_mode {
        CliMode::Gui {
            start_minimized,
            initial_tab,
            theme_override,
            lang_override,
        } => {
            if !mygigacore::hw::HardwareController::new().is_admin() {
                match relaunch_as_admin(&raw_args) {
                    Ok(_) => return ExitCode::SUCCESS,
                    Err(err) => {
                        attach_parent_console_if_needed();
                        eprintln!("Administrator elevation required: {err}");
                        return ExitCode::from(1);
                    }
                }
            }

            let configured_channel = crate::config::AppConfig::load().update_channel;
            updater::shadow::maybe_delegate_to_shadow_bin(&raw_args, configured_channel);

            let instance_guard = match SingleInstanceGuard::acquire() {
                InstanceAcquire::Primary(guard) => Some(guard),
                InstanceAcquire::SecondarySignaled => return ExitCode::SUCCESS,
            };

            if let Err(err) = launch_gui(
                start_minimized,
                initial_tab,
                theme_override,
                lang_override,
                instance_guard,
            ) {
                attach_parent_console_if_needed();
                eprintln!("Fatal MyGiga UI error: {err}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        headless => {
            if let Err(err) = run_headless_cli(&headless, igpu_pref_ok) {
                eprintln!("Error: {err:#}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
    }
}

fn launch_gui(
    start_minimized: bool,
    initial_tab: NavTab,
    theme_override: Option<ThemePreference>,
    lang_override: Option<Language>,
    instance_guard: Option<SingleInstanceGuard>,
) -> anyhow::Result<()> {
    let (icon_rgba, icon_w, icon_h) = load_window_icon_rgba();

    let (win_pos, win_size) = compute_centered_m3_window(920.0, 650.0);

    let viewport = egui::ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_app_id("MyGiga")
        .with_inner_size(win_size)
        .with_min_inner_size(egui::vec2(820.0, 600.0))
        .with_position(win_pos)
        .with_visible(!start_minimized)
        .with_icon(egui::IconData {
            rgba: icon_rgba,
            width: icon_w,
            height: icon_h,
        });

    let native_options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: build_igpu_wgpu_configuration(),
        ..Default::default()
    };

    eframe::run_native(
        WINDOW_TITLE,
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(MyGigaApp::new(
                cc,
                start_minimized,
                initial_tab,
                theme_override,
                lang_override,
                instance_guard,
            )))
        }),
    )
    .map_err(|e| anyhow::anyhow!("eframe::run_native failed: {e}"))
}
