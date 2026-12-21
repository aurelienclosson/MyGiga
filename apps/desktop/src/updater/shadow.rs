//! Protected Shadow Binary lifecycle & silent installer delegation for `MyGiga` (Case B Admin).
//!
//! Implements:
//! - `wait_for_previous_instance()` (`MYGIGA_UPDATE_RESTART=<old_pid>` -> `OpenProcess(SYNCHRONIZE)`
//!   + `WaitForSingleObject(5000)` + `250 ms` grace delay)
//! - `maybe_delegate_to_shadow_bin()` under `%ProgramData%\Seaow\MyGiga[\ PTB|\ Canary]\bin\`
//!   with strict `SYSTEM` + `Administrators` DACL verification, `.old` cleanup, atomic
//!   `package_dir.txt`, exact SHA-256 companion `.dll` synchronization, and mandatory Minisign
//!   `ED` cryptographic re-verification on every launch
//! - Atomic shadow binary activation (`<exe>.new` -> `<exe>.old` -> `<exe>`) and `-setup.exe`
//!   silent installer staging, exiting the running process strictly after `spawn()` succeeds.

use super::acl::{
    apply_admin_protected_file_acl, ensure_admin_protected_dir, verify_admin_only_dacl,
};
use super::companion::{extract_mgpktail_companions, same_directory};
pub use super::companion::{
    sync_companion_dlls_by_sha256, sync_data_dir_by_sha256, write_atomic_bytes,
};
use super::{
    parse_minisign_pubkey, verify_minisign_bytes, ParsedSemVer, ReleaseChannel, UpdateError,
    MYGIGA_UPDATER_PUBKEY_B64,
};
use crate::bundle::{has_mgpktail_trailer, parse_mgpktail_companion};
use std::fs::{self, File};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;
const ASFW_ANY_PID: u32 = 0xFFFF_FFFF;
pub const SHADOW_EXE_NAME: &str = "MyGiga.exe";

/// Resolves `%ProgramData%\Seaow\<MyGiga | MyGiga PTB | MyGiga Canary>`.
pub fn program_data_channel_root(channel: ReleaseChannel) -> PathBuf {
    let base = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("Seaow").join(channel.program_data_dir_name())
}

/// Resolves `%ProgramData%\Seaow\<ChannelDir>\bin`.
pub fn shadow_bin_dir(channel: ReleaseChannel) -> PathBuf {
    program_data_channel_root(channel).join("bin")
}

/// Resolves `%ProgramData%\Seaow\<ChannelDir>\staging` (used for verified `*-setup.exe` updates).
pub fn shadow_staging_dir(channel: ReleaseChannel) -> PathBuf {
    program_data_channel_root(channel).join("staging")
}

/// Resolves the active Minisign public key for `channel`: allows an optional admin-ACL-verified
/// `%ProgramData%\Seaow\<ChannelDir>\updater_pubkey.txt` override (rejecting user-writable files),
/// falling back to compile-time `MYGIGA_UPDATER_PUBKEY_B64`.
pub fn resolve_active_updater_pubkey(channel: ReleaseChannel) -> String {
    let root = program_data_channel_root(channel);
    let override_file = root.join("updater_pubkey.txt");
    if override_file.is_file()
        && verify_admin_only_dacl(&root).is_ok()
        && verify_admin_only_dacl(&override_file).is_ok()
    {
        if let Ok(raw) = fs::read_to_string(&override_file) {
            let trimmed = raw.trim();
            if parse_minisign_pubkey(trimmed).is_some() {
                return trimmed.to_string();
            }
        }
    }
    MYGIGA_UPDATER_PUBKEY_B64.to_string()
}

/// Startup step 1 (runs before Single-Instance mutex and before window creation):
/// If `MYGIGA_UPDATE_RESTART=<old_pid>` is set, removes it from the environment, waits up to
/// `5000 ms` for `<old_pid>` to terminate via `OpenProcess(SYNCHRONIZE)`, and sleeps `250 ms`
/// so all file locks and single-instance handles are cleanly released.
pub fn wait_for_previous_instance() {
    let Ok(raw_pid) = std::env::var("MYGIGA_UPDATE_RESTART") else {
        return;
    };
    std::env::remove_var("MYGIGA_UPDATE_RESTART");

    if let Ok(pid) = raw_pid.trim().parse::<u32>() {
        if pid != 0 && pid != std::process::id() {
            unsafe {
                if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                    if !handle.is_invalid() && !handle.0.is_null() {
                        let _ = WaitForSingleObject(handle, 5_000);
                        let _ = CloseHandle(handle);
                    }
                }
            }
        }
    }
    std::thread::sleep(Duration::from_millis(250));
}

fn is_exe_inside_dir(exe_path: &Path, dir: &Path) -> bool {
    let Some(parent) = exe_path.parent() else {
        return false;
    };
    same_directory(parent, dir)
}

/// Cleans any leftover `*.old` files inside `bin_dir`.
pub fn cleanup_old_binaries(bin_dir: &Path) {
    if let Ok(entries) = fs::read_dir(bin_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_old = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("old"))
                .unwrap_or(false);
            if is_old {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// Purges an untrusted, corrupted, or tampered shadow binary (`<exe>`, `<exe>.sig`, `version.txt`).
pub fn purge_untrusted_shadow_files(bin_dir: &Path, exe_name: &str) {
    let exe_path = bin_dir.join(exe_name);
    let sig_path = bin_dir.join(format!("{exe_name}.sig"));
    let ver_path = bin_dir.join("version.txt");
    let _ = fs::remove_file(exe_path);
    let _ = fs::remove_file(sig_path);
    let _ = fs::remove_file(ver_path);
}

/// Result of evaluating whether the current launcher should delegate execution to a shadow binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShadowDecision {
    /// Continue running the current binary (already in shadow, `MYGIGA_NO_SHADOW=1`, no shadow, or older/equal version).
    ContinueCurrent,
    /// Shadow binary was tampered or corrupt and was purged; continue running the healthy original binary.
    PurgedTamperedShadow(String),
    /// Shadow binary is newer, ACL-verified, and Minisign-verified; ready to spawn.
    Delegate {
        shadow_exe: PathBuf,
        package_dir: PathBuf,
        shadow_version: ParsedSemVer,
    },
}

/// Pure, directory-parameterized shadow evaluation step (enabling deterministic `%TEMP%` unit
/// testing alongside production `%ProgramData%` execution).
pub fn evaluate_shadow_delegation_in_dir(
    current_exe: &Path,
    current_version: ParsedSemVer,
    bin_dir: &Path,
    exe_name: &str,
    pubkey_spec: &str,
    no_shadow_env: bool,
    enforce_admin_acl: bool,
) -> ShadowDecision {
    if !bin_dir.is_dir() {
        return ShadowDecision::ContinueCurrent;
    }

    cleanup_old_binaries(bin_dir);

    if no_shadow_env || is_exe_inside_dir(current_exe, bin_dir) {
        return ShadowDecision::ContinueCurrent;
    }

    if enforce_admin_acl {
        if let Err(err) = verify_admin_only_dacl(bin_dir) {
            return ShadowDecision::PurgedTamperedShadow(err.to_string());
        }
    }

    let Some(cur_dir) = current_exe.parent() else {
        return ShadowDecision::ContinueCurrent;
    };

    let pkg_txt = bin_dir.join("package_dir.txt");
    let _ = write_atomic_bytes(
        &pkg_txt,
        cur_dir.to_string_lossy().as_bytes(),
        enforce_admin_acl,
    );

    let ver_path = bin_dir.join("version.txt");
    let shadow_exe = bin_dir.join(exe_name);
    let shadow_sig = bin_dir.join(format!("{exe_name}.sig"));

    if !ver_path.is_file() || !shadow_exe.is_file() || !shadow_sig.is_file() {
        let _ = sync_companion_dlls_by_sha256(cur_dir, bin_dir, enforce_admin_acl);
        return ShadowDecision::ContinueCurrent;
    }

    let Ok(raw_ver) = fs::read_to_string(&ver_path) else {
        let _ = sync_companion_dlls_by_sha256(cur_dir, bin_dir, enforce_admin_acl);
        return ShadowDecision::ContinueCurrent;
    };
    let Some(shadow_ver) = ParsedSemVer::parse(&raw_ver) else {
        purge_untrusted_shadow_files(bin_dir, exe_name);
        return ShadowDecision::PurgedTamperedShadow("version.txt invalide".to_string());
    };

    if shadow_ver <= current_version {
        let _ = sync_companion_dlls_by_sha256(cur_dir, bin_dir, enforce_admin_acl);
        return ShadowDecision::ContinueCurrent;
    }

    if enforce_admin_acl {
        if let Err(err) = verify_admin_only_dacl(&shadow_exe) {
            purge_untrusted_shadow_files(bin_dir, exe_name);
            return ShadowDecision::PurgedTamperedShadow(err.to_string());
        }
    }

    let bin_bytes = match fs::read(&shadow_exe) {
        Ok(b) => b,
        Err(e) => {
            return ShadowDecision::PurgedTamperedShadow(format!(
                "lecture shadow impossible : {e}"
            ));
        }
    };
    let sig_str = match fs::read_to_string(&shadow_sig) {
        Ok(s) => s,
        Err(_) => {
            purge_untrusted_shadow_files(bin_dir, exe_name);
            return ShadowDecision::PurgedTamperedShadow("lecture .sig impossible".to_string());
        }
    };

    if let Err(err) = verify_minisign_bytes(&bin_bytes, &sig_str, pubkey_spec) {
        purge_untrusted_shadow_files(bin_dir, exe_name);
        return ShadowDecision::PurgedTamperedShadow(err.to_string());
    }

    if !has_mgpktail_trailer(&bin_bytes) {
        let _ = sync_companion_dlls_by_sha256(cur_dir, bin_dir, enforce_admin_acl);
        let cur_data = cur_dir.join("data");
        if cur_data.is_dir() {
            let _ = sync_data_dir_by_sha256(&cur_data, &bin_dir.join("data"), enforce_admin_acl);
        }
    }

    ShadowDecision::Delegate {
        shadow_exe,
        package_dir: cur_dir.to_path_buf(),
        shadow_version: shadow_ver,
    }
}

/// Startup step 2 (runs when elevated, before Single-Instance mutex and before window creation):
/// Evaluates `%ProgramData%\Seaow\<ChannelDir>\bin\MyGiga.exe`, re-verifies its protected DACL
/// and Minisign `ED` signature, spawns the shadow binary with forwarded CLI args,
/// `MYGIGA_NO_SHADOW=1`, and `MYGIGA_PACKAGE_DIR`, and exits (`0`) if delegation succeeded.
pub fn maybe_delegate_to_shadow_bin(raw_args: &[String], configured_channel: ReleaseChannel) {
    let channel = ReleaseChannel::resolve_active(configured_channel);
    let bin_dir = shadow_bin_dir(channel);
    if !bin_dir.is_dir() {
        return;
    }

    let Ok(current_exe) = std::env::current_exe() else {
        return;
    };
    let no_shadow = std::env::var("MYGIGA_NO_SHADOW")
        .map(|v| v.trim() == "1" || v.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let pubkey = resolve_active_updater_pubkey(channel);

    if let ShadowDecision::Delegate {
        shadow_exe,
        package_dir,
        ..
    } = evaluate_shadow_delegation_in_dir(
        &current_exe,
        ParsedSemVer::current_compiled(),
        &bin_dir,
        SHADOW_EXE_NAME,
        &pubkey,
        no_shadow,
        true,
    ) {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY_PID);
        }
        let spawn_res = Command::new(&shadow_exe)
            .args(raw_args)
            .env("MYGIGA_NO_SHADOW", "1")
            .env("MYGIGA_PACKAGE_DIR", &package_dir)
            .creation_flags(CREATE_NO_WINDOW_FLAG)
            .spawn();

        if spawn_res.is_ok() {
            std::process::exit(0);
        }
    }
}

/// Resolves the original installed package directory (`MYGIGA_PACKAGE_DIR` -> `bin/package_dir.txt`
/// -> `current_exe().parent()`) for companion `.dll` synchronization during shadow installation.
fn resolve_package_source_dir(bin_dir: &Path) -> Option<PathBuf> {
    if let Some(env_dir) = std::env::var_os("MYGIGA_PACKAGE_DIR") {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    let pkg_txt = bin_dir.join("package_dir.txt");
    if let Ok(raw) = fs::read_to_string(&pkg_txt) {
        let p = PathBuf::from(raw.trim());
        if p.is_dir() {
            return Some(p);
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
}

/// Stages an already-Minisign-verified binary buffer into `bin_dir` atomically:
/// 1. `<exe>.new`
/// 2. `<exe>` -> `<exe>.old` (if existing)
/// 3. `<exe>.new` -> `<exe>`
/// 4. Atomic `<exe>.sig` & `version.txt`
/// 5. SHA-256 companion `.dll` sync
pub fn stage_verified_shadow_binary_in_dir(
    bin_dir: &Path,
    exe_name: &str,
    verified_bytes: &[u8],
    normalized_sig_box: &str,
    version: &str,
    package_source_dir: Option<&Path>,
    enforce_admin_acl: bool,
) -> Result<PathBuf, UpdateError> {
    let exe_path = bin_dir.join(exe_name);
    let new_path = bin_dir.join(format!("{exe_name}.new"));
    let old_path = bin_dir.join(format!("{exe_name}.old"));
    let sig_path = bin_dir.join(format!("{exe_name}.sig"));
    let ver_path = bin_dir.join("version.txt");

    {
        let mut f = File::create(&new_path)
            .map_err(|e| UpdateError::Io(format!("écriture {} : {e}", new_path.display())))?;
        f.write_all(verified_bytes).map_err(|e| {
            UpdateError::Io(format!("écriture binaire {} : {e}", new_path.display()))
        })?;
        f.sync_all()
            .map_err(|e| UpdateError::Io(format!("sync_all {} : {e}", new_path.display())))?;
    }

    if enforce_admin_acl {
        if let Err(e) = apply_admin_protected_file_acl(&new_path) {
            let _ = fs::remove_file(&new_path);
            return Err(e);
        }
    }

    let had_previous = exe_path.is_file();
    if had_previous {
        let _ = fs::remove_file(&old_path);
        fs::rename(&exe_path, &old_path).map_err(|e| {
            let _ = fs::remove_file(&new_path);
            UpdateError::Io(format!(
                "rotation {} -> {} : {e}",
                exe_path.display(),
                old_path.display()
            ))
        })?;
    }

    if let Err(e) = fs::rename(&new_path, &exe_path) {
        let _ = fs::remove_file(&new_path);
        if had_previous && old_path.is_file() {
            let _ = fs::rename(&old_path, &exe_path);
        }
        return Err(UpdateError::Io(format!(
            "activation atomique {} -> {} : {e}",
            new_path.display(),
            exe_path.display()
        )));
    }

    write_atomic_bytes(&sig_path, normalized_sig_box.as_bytes(), enforce_admin_acl)?;
    write_atomic_bytes(
        &ver_path,
        format!("{}\n", version.trim()).as_bytes(),
        enforce_admin_acl,
    )?;

    if let Some(src_dir) = package_source_dir {
        if !same_directory(src_dir, bin_dir) {
            let _ = write_atomic_bytes(
                &bin_dir.join("package_dir.txt"),
                src_dir.to_string_lossy().as_bytes(),
                enforce_admin_acl,
            );
        }
    }

    let tail_entries = parse_mgpktail_companion(verified_bytes)
        .map_err(|e| UpdateError::Io(format!("extraction compagnon MGPKTAIL impossible : {e}")))?;
    if let Some(entries) = tail_entries {
        extract_mgpktail_companions(bin_dir, exe_name, &entries, enforce_admin_acl)?;
    } else if let Some(src_dir) = package_source_dir {
        if !same_directory(src_dir, bin_dir) {
            sync_companion_dlls_by_sha256(src_dir, bin_dir, enforce_admin_acl)?;
            let src_data = src_dir.join("data");
            if src_data.is_dir() {
                sync_data_dir_by_sha256(&src_data, &bin_dir.join("data"), enforce_admin_acl)?;
            }
        }
    }

    Ok(exe_path)
}

/// Activates an already-RAM-verified shadow binary inside `%ProgramData%\Seaow\<ChannelDir>\bin\`,
/// spawns the new process with `MYGIGA_NO_SHADOW=1` and `MYGIGA_UPDATE_RESTART=<current_pid>`,
/// and calls `std::process::exit(0)` **strictly if `spawn` succeeded**.
pub fn activate_verified_shadow_binary_and_restart(
    channel: ReleaseChannel,
    verified_bytes: &[u8],
    normalized_sig_box: &str,
    version: &str,
) -> Result<(), UpdateError> {
    let bin_dir = shadow_bin_dir(channel);
    ensure_admin_protected_dir(&bin_dir)?;

    let pkg_src = resolve_package_source_dir(&bin_dir);
    let target_exe = stage_verified_shadow_binary_in_dir(
        &bin_dir,
        SHADOW_EXE_NAME,
        verified_bytes,
        normalized_sig_box,
        version,
        pkg_src.as_deref(),
        true,
    )?;

    let current_pid = std::process::id().to_string();
    let forwarded_args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| a != "--minimized")
        .collect();

    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY_PID);
    }

    let mut cmd = Command::new(&target_exe);
    cmd.args(&forwarded_args)
        .env("MYGIGA_NO_SHADOW", "1")
        .env("MYGIGA_UPDATE_RESTART", &current_pid)
        .creation_flags(CREATE_NO_WINDOW_FLAG);
    if let Some(ref src) = pkg_src {
        cmd.env("MYGIGA_PACKAGE_DIR", src);
    }

    cmd.spawn().map_err(|e| {
        UpdateError::Io(format!(
            "échec du lancement de la nouvelle version {} : {e}",
            target_exe.display()
        ))
    })?;

    std::process::exit(0);
}

/// Writes an already-RAM-verified `*-setup.exe` installer into the admin-ACL-hardened
/// `%ProgramData%\Seaow\<ChannelDir>\staging\` directory, launches `--silent` unattended upgrade
/// (which atomically updates `Program Files\MyGiga\MyGiga.exe` and restarts `MyGiga.exe`), and
/// calls `std::process::exit(0)` **strictly if `spawn` succeeded**.
pub fn launch_verified_silent_setup_and_exit(
    channel: ReleaseChannel,
    verified_bytes: &[u8],
    version: &str,
) -> Result<(), UpdateError> {
    let staging_dir = shadow_staging_dir(channel);
    ensure_admin_protected_dir(&staging_dir)?;

    let safe_ver: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    let setup_path = staging_dir.join(format!("MyGiga_{safe_ver}_x64-setup.exe"));
    write_atomic_bytes(&setup_path, verified_bytes, true)?;

    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY_PID);
    }

    Command::new(&setup_path)
        .arg("--silent")
        .creation_flags(CREATE_NO_WINDOW_FLAG)
        .spawn()
        .map_err(|e| {
            UpdateError::Io(format!(
                "échec du lancement silencieux de l'installeur {} : {e}",
                setup_path.display()
            ))
        })?;

    std::process::exit(0);
}
