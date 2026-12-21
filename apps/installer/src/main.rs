//! Entrypoint for `MyGiga-Setup.exe` (`windows_subsystem = "windows"`).
//!
//! Exports `NvOptimusEnablement = 0` and `AmdPowerXpressRequestHighPerformance = 0` so the setup
//! wizard renders exclusively on the Intel UHD iGPU, executes headless CLI commands 100% in Rust
//! with zero temp extraction, and launches the temp-extracted Flutter Material Design 3 UI in GUI mode.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod embedded_assets;

use crate::embedded_assets::{
    is_installer_ui_real, is_payload_real, EMBEDDED_INSTALLER_UI, EMBEDDED_PAYLOAD,
};
use anyhow::{bail, Context, Result};
use mygigainstaller::bundle::{append_mgpktail, pack_directory, unpack_mgpk_to_dir};
use mygigainstaller::cli::{
    help_text, is_uninstall_exe_name, parse_cli_args_with_exe, InstallerMode, ThemePreference,
};
use mygigainstaller::engine::{
    default_install_dir, execute_install_from_bytes, execute_uninstall,
    resolve_uninstall_target_dir, InstallOptions, UninstallOptions,
};
use mygigainstaller::i18n::Language;
use mygigainstaller::payload::{verify_payload_bytes, APP_VERSION};
use mygigainstaller::platform::{
    attach_parent_console_if_needed, is_elevated_admin, normalize_path_for_compare,
    register_igpu_preference, relaunch_as_admin, schedule_self_delete_on_exit,
    CREATE_NO_WINDOW_FLAG,
};
use mygigainstaller::signing::{
    execute_keygen_minisig, sign_minisig_file_in_memory, verify_minisig_file,
    MYGIGA_MINISIGN_PUBKEY_B64,
};
use std::fs;
use std::io::{self, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

// Global PE exports inspected by NVIDIA Optimus (`nvinitx.dll`) and AMD PowerXpress drivers:
// `0` pins MyGiga-Setup.exe rendering exclusively onto the Intel UHD iGPU so the RTX 5060 stays asleep.
#[used]
#[no_mangle]
pub static NvOptimusEnablement: u32 = 0;

#[used]
#[no_mangle]
pub static AmdPowerXpressRequestHighPerformance: i32 = 0;

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn create() -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("mygiga_setup_ui_{}", std::process::id()));
        if dir.exists() {
            let _ = fs::remove_dir_all(&dir);
        }
        fs::create_dir_all(&dir).with_context(|| {
            format!("Failed to create temporary UI directory {}", dir.display())
        })?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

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
            if !screenshot_mode && !is_elevated_admin() {
                let _ = relaunch_as_admin(&raw_args);
                return ExitCode::SUCCESS;
            }
            if !screenshot_mode {
                let _ = register_igpu_preference(&current_exe);
            }
            if let Err(err) = launch_flutter_ui(
                &current_exe,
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
            if let Err(err) = run_headless_mode(&current_exe, headless) {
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
                fs::create_dir_all(parent)
                    .with_context(|| format!("Unable to create directory {}", parent.display()))?;
            }
        }
        fs::write(p, text.as_bytes())
            .with_context(|| format!("Unable to write file {}", p.display()))?;
    }

    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
    Ok(())
}

fn ensure_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Unable to create directory {}", parent.display()))?;
        }
    }
    Ok(())
}

fn run_headless_mode(current_exe: &Path, mode: InstallerMode) -> Result<()> {
    match mode {
        InstallerMode::Help => {
            emit_text_and_optional_file(help_text(), None)?;
        }
        InstallerMode::Version => {
            emit_text_and_optional_file(&format!("MyGiga-Setup {APP_VERSION}"), None)?;
        }
        InstallerMode::VerifyPayload { out_path } => {
            let report = verify_payload_bytes(is_payload_real(), EMBEDDED_PAYLOAD);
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
                .context("Unable to read Minisign secret key from stdin")?;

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
                payload_path: None,
            };
            let report = execute_install_from_bytes(
                &opts,
                is_payload_real(),
                EMBEDDED_PAYLOAD,
                current_exe,
                |_, _| {},
            )?;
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
                defer_uninstaller_self_delete: false,
            };
            let report = execute_uninstall(&opts, |_, _| {})?;
            let json = serde_json::to_string_pretty(&report)?;
            emit_text_and_optional_file(&json, out_path.as_deref())?;
        }
        InstallerMode::PackMgpk { src_dir, out_mgpk } => {
            let archive = pack_directory(&src_dir)?;
            ensure_parent_dir(&out_mgpk)?;
            fs::write(&out_mgpk, &archive)
                .with_context(|| format!("Unable to write {}", out_mgpk.display()))?;
            emit_text_and_optional_file(
                &format!("Packed {} ({} bytes)", out_mgpk.display(), archive.len()),
                None,
            )?;
        }
        InstallerMode::PackTail {
            base_exe,
            companion_dir,
            out_exe,
        } => {
            let pe_bytes = fs::read(&base_exe)
                .with_context(|| format!("Unable to read {}", base_exe.display()))?;
            let companion = pack_directory(&companion_dir)?;
            let combined = append_mgpktail(&pe_bytes, &companion)?;
            ensure_parent_dir(&out_exe)?;
            fs::write(&out_exe, &combined)
                .with_context(|| format!("Unable to write {}", out_exe.display()))?;
            emit_text_and_optional_file(
                &format!("Packed {} ({} bytes)", out_exe.display(), combined.len()),
                None,
            )?;
        }
        InstallerMode::Gui { .. } => unreachable!(),
    }
    Ok(())
}

fn launch_flutter_ui(
    current_exe: &Path,
    uninstall_mode: bool,
    screenshot_mode: bool,
    theme_override: Option<ThemePreference>,
    lang_override: Option<Language>,
    override_dir: Option<PathBuf>,
) -> Result<()> {
    if !is_installer_ui_real() {
        bail!(
            "Embedded Flutter installer UI bundle is missing (MYGIGA_INSTALLER_UI_REAL=0). \
             Build MyGiga_installer_ui.mgpk first or launch mygiga_setup_ui.exe directly."
        );
    }

    let temp_guard = TempDirGuard::create()?;
    let temp_dir = temp_guard.path();
    unpack_mgpk_to_dir(EMBEDDED_INSTALLER_UI, temp_dir)?;

    let ui_exe = temp_dir.join("mygiga_setup_ui.exe");
    if !ui_exe.is_file() {
        bail!(
            "Corrupted MyGiga_installer_ui.mgpk: missing mygiga_setup_ui.exe in {}",
            temp_dir.display()
        );
    }

    let mut cmd = Command::new(&ui_exe);
    cmd.creation_flags(CREATE_NO_WINDOW_FLAG)
        .current_dir(temp_dir)
        .env("SHIM_MCCOMPAT", "0x800000000")
        .arg("--installer-exe")
        .arg(current_exe);

    let completion_flag_path = temp_dir.join("uninstall_done.flag");
    let resolved_uninstall_dir = if uninstall_mode {
        let target = resolve_uninstall_target_dir(override_dir.clone(), is_elevated_admin());
        cmd.arg("--uninstall");
        cmd.arg("--completion-flag").arg(&completion_flag_path);
        cmd.arg("--target-install-dir").arg(&target);
        Some(target)
    } else {
        let staged_payload_path = temp_dir.join("MyGiga_payload.mgpk");
        fs::write(&staged_payload_path, EMBEDDED_PAYLOAD).with_context(|| {
            format!(
                "Failed to write staged payload {}",
                staged_payload_path.display()
            )
        })?;
        cmd.arg("--payload-path").arg(&staged_payload_path);
        None
    };

    if screenshot_mode {
        cmd.arg("--screenshot-mode");
    }
    if let Some(theme) = theme_override {
        cmd.arg("--theme").arg(theme.as_config_str());
    }
    if let Some(lang) = lang_override {
        cmd.arg("--lang").arg(lang.as_config_str());
    }
    if let Some(dir) = override_dir {
        cmd.arg("--dir").arg(dir);
    }

    let status = cmd
        .status()
        .with_context(|| format!("Failed to launch {}", ui_exe.display()))?;

    if uninstall_mode && completion_flag_path.is_file() {
        let flagged_dir = fs::read_to_string(&completion_flag_path)
            .ok()
            .map(|s| PathBuf::from(s.trim().to_string()))
            .filter(|p| !p.as_os_str().is_empty())
            .or(resolved_uninstall_dir);

        if let Some(install_dir) = flagged_dir {
            let expected_uninstaller = install_dir.join("Uninstall.exe");
            let running_from_installed_uninstaller = is_uninstall_exe_name(current_exe)
                || normalize_path_for_compare(current_exe)
                    == normalize_path_for_compare(&expected_uninstaller);
            if running_from_installed_uninstaller {
                schedule_self_delete_on_exit(current_exe, &install_dir);
            }
        }
    }

    if !status.success() {
        bail!("mygiga_setup_ui.exe exited with status {status}");
    }

    Ok(())
}
