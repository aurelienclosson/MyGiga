//! Entrypoint for `MyGiga-Setup.exe` (`windows_subsystem = "windows"`).
//! Exports `NvOptimusEnablement = 0` and `AmdPowerXpressRequestHighPerformance = 0` so the setup
//! wizard renders exclusively on the Intel UHD iGPU, and dispatches headless CLI vs M3 Espresso GUI modes.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod engine;
mod i18n;
mod payload;
mod platform;
mod sha256;
mod signing;
mod theme;
mod ui;

use crate::cli::{help_text, parse_cli_args_with_exe, InstallerMode, ThemePreference};
use crate::engine::{
    default_install_dir, execute_install, execute_uninstall, resolve_uninstall_target_dir,
    InstallOptions, UninstallOptions,
};
use crate::i18n::Language;
use crate::payload::{verify_payload_report, APP_VERSION};
use crate::platform::{
    attach_parent_console_if_needed, compute_centered_window, is_elevated_admin,
    register_igpu_preference, relaunch_as_admin,
};
use crate::signing::{
    execute_keygen_minisig, sign_minisig_file_in_memory, verify_minisig_file,
    MYGIGA_MINISIGN_PUBKEY_B64,
};
use crate::theme::generate_window_icon_rgba;
use crate::ui::InstallerApp;
use anyhow::{Context, Result};
use eframe::egui;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// Global PE exports inspected by NVIDIA Optimus (`nvinitx.dll`) and AMD PowerXpress drivers:
// `0` pins MyGiga-Setup.exe rendering exclusively onto the Intel UHD iGPU so the RTX 5060 stays asleep.
#[used]
#[no_mangle]
pub static NvOptimusEnablement: u32 = 0;

#[used]
#[no_mangle]
pub static AmdPowerXpressRequestHighPerformance: i32 = 0;

fn main() -> ExitCode {
    let _keep_igpu_exports = unsafe {
        core::ptr::read_volatile(&NvOptimusEnablement)
            .wrapping_add(core::ptr::read_volatile(&AmdPowerXpressRequestHighPerformance) as u32)
    };

    let current_exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("MyGiga-Setup.exe"));
    let raw_args: Vec<String> = std::env::args().skip(1).collect();

    let mode = match parse_cli_args_with_exe(&current_exe, &raw_args) {
        Ok(m) => m,
        Err(err) => {
            attach_parent_console_if_needed();
            eprintln!("Error: {err}");
            return ExitCode::from(2);
        }
    };

    match mode {
        InstallerMode::Gui {
            uninstall,
            screenshot_mode,
            theme_override,
            lang_override,
            override_dir,
        } => {
            // Belt-and-suspenders runtime UAC guard alongside the PE requireAdministrator manifest:
            // MyGiga-Setup.exe never opens its GUI un-elevated.
            if !is_elevated_admin() {
                let _ = relaunch_as_admin(&raw_args);
                return ExitCode::SUCCESS;
            }
            if !screenshot_mode {
                let _ = register_igpu_preference(&current_exe);
            }
            if let Err(err) = launch_gui(
                uninstall,
                screenshot_mode,
                theme_override,
                lang_override,
                override_dir,
            ) {
                attach_parent_console_if_needed();
                eprintln!("Fatal MyGiga-Setup UI error: {err:#}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        headless => {
            attach_parent_console_if_needed();
            if let Err(err) = run_headless_mode(headless) {
                eprintln!("Error: {err:#}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
    }
}

fn emit_text_and_optional_file(text: &str, out_path: Option<&Path>) -> Result<()> {
    if let Some(p) = out_path {
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).with_context(|| {
                    format!("Impossible de créer le dossier {}", parent.display())
                })?;
            }
        }
        fs::write(p, text.as_bytes())
            .with_context(|| format!("Impossible d'écrire le fichier {}", p.display()))?;
    }

    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
    Ok(())
}

fn run_headless_mode(mode: InstallerMode) -> Result<()> {
    match mode {
        InstallerMode::Help => {
            emit_text_and_optional_file(help_text(), None)?;
        }
        InstallerMode::Version => {
            emit_text_and_optional_file(&format!("MyGiga-Setup {APP_VERSION}"), None)?;
        }
        InstallerMode::VerifyPayload { out_path } => {
            let report = verify_payload_report();
            let json = serde_json::to_string_pretty(&report)?;
            emit_text_and_optional_file(&json, out_path.as_deref())?;
        }
        InstallerMode::VerifyMinisig {
            file,
            pubkey,
            sig_file,
            out_path,
        } => {
            let effective_pubkey = pubkey.as_deref().unwrap_or(MYGIGA_MINISIGN_PUBKEY_B64);
            let report = verify_minisig_file(&file, sig_file.as_deref(), effective_pubkey)?;
            let json = serde_json::to_string_pretty(&report)?;
            emit_text_and_optional_file(&json, out_path.as_deref())?;
        }
        InstallerMode::KeygenMinisig {
            pubkey_out,
            seckey_out,
            passphrase_env,
            out_path,
        } => {
            let pass_val = match &passphrase_env {
                Some(var_name) => std::env::var(var_name).ok(),
                None => None,
            };
            let report = execute_keygen_minisig(
                pubkey_out.as_deref(),
                seckey_out.as_deref(),
                pass_val.as_deref(),
            )?;
            drop(pass_val);
            let json = serde_json::to_string_pretty(&report)?;
            emit_text_and_optional_file(&json, out_path.as_deref())?;
        }
        InstallerMode::SignMinisig {
            file,
            seckey_stdin: _,
            passphrase_env,
            trusted_comment,
            untrusted_comment,
            sig_out,
            pubkey_out,
            out_path,
        } => {
            let mut secret_buf = String::new();
            io::stdin()
                .read_to_string(&mut secret_buf)
                .context("Impossible de lire la clé secrète Minisign depuis stdin")?;

            let pass_val = match &passphrase_env {
                Some(var_name) => std::env::var(var_name).ok(),
                None => None,
            };

            let result = sign_minisig_file_in_memory(
                &file,
                &secret_buf,
                pass_val.as_deref(),
                trusted_comment.as_deref(),
                untrusted_comment.as_deref(),
                sig_out.as_deref(),
                pubkey_out.as_deref(),
            );

            // Volatile zeroization of sensitive secret key buffer in RAM
            unsafe {
                for b in secret_buf.as_bytes_mut() {
                    core::ptr::write_volatile(b, 0);
                }
            }
            drop(pass_val);

            let report = result?;
            let json = serde_json::to_string_pretty(&report)?;
            emit_text_and_optional_file(&json, out_path.as_deref())?;
        }
        InstallerMode::SilentInstall {
            dir,
            no_shortcuts,
            no_autostart,
            no_register,
            no_launch,
            unpin_gimate,
            out_path,
        } => {
            let is_admin = is_elevated_admin();
            let target_dir = dir.unwrap_or_else(|| default_install_dir(is_admin));
            let opts = InstallOptions {
                install_dir: target_dir,
                start_menu_shortcut: !no_shortcuts,
                desktop_shortcut: !no_shortcuts,
                autostart_windows: !no_autostart,
                force_igpu: !no_register,
                register_uninstall: !no_register,
                unpin_gimate,
                launch_after_install: !no_launch,
            };
            let report = execute_install(&opts, |_, _| {})?;
            let json = serde_json::to_string_pretty(&report)?;
            emit_text_and_optional_file(&json, out_path.as_deref())?;
        }
        InstallerMode::SilentUninstall {
            dir,
            purge_config,
            no_shortcuts,
            no_autostart,
            no_register,
            out_path,
        } => {
            let is_admin = is_elevated_admin();
            let target_dir = resolve_uninstall_target_dir(dir, is_admin);
            let opts = UninstallOptions {
                install_dir: target_dir,
                purge_config,
                no_shortcuts,
                no_autostart,
                no_register,
                custom_config_dir: None,
            };
            let report = execute_uninstall(&opts, |_, _| {})?;
            let json = serde_json::to_string_pretty(&report)?;
            emit_text_and_optional_file(&json, out_path.as_deref())?;
        }
        InstallerMode::Gui { .. } => unreachable!(),
    }
    Ok(())
}

fn launch_gui(
    uninstall_mode: bool,
    screenshot_mode: bool,
    theme_override: Option<ThemePreference>,
    lang_override: Option<Language>,
    override_dir: Option<PathBuf>,
) -> Result<()> {
    let title = if uninstall_mode {
        "MyGiga Uninstaller"
    } else {
        "MyGiga Setup"
    };

    let (win_pos, win_size) = compute_centered_window(560.0, 496.0);
    let (icon_rgba, icon_w, icon_h) = generate_window_icon_rgba();

    let viewport = egui::ViewportBuilder::default()
        .with_title(title)
        .with_app_id("MyGigaSetup")
        .with_inner_size(win_size)
        .with_min_inner_size(egui::vec2(536.0, 480.0))
        .with_position(win_pos)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_icon(egui::IconData {
            rgba: icon_rgba,
            width: icon_w,
            height: icon_h,
        });

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        title,
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(InstallerApp::new(
                cc,
                uninstall_mode,
                screenshot_mode,
                theme_override,
                lang_override,
                override_dir,
            )))
        }),
    )
    .map_err(|e| anyhow::anyhow!("eframe::run_native failed: {e}"))
}
