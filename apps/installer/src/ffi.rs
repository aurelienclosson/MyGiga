//! C-ABI FFI surface for `mygigainstaller.dll` consumed by the Flutter Desktop Installer UI.
//!
//! All `extern "C"` entrypoints wrap execution in `std::panic::catch_unwind`, validate pointers,
//! and exchange null-terminated UTF-8 JSON strings freed via [`mygiga_free_string`].

use crate::cli::ThemePreference;
use crate::engine::{
    build_gui_install_options, default_install_dir, execute_install_from_path, execute_uninstall,
    resolve_uninstall_target_dir, InstallOptions, UninstallOptions,
};
use crate::i18n::Language;
use crate::payload::APP_VERSION;
use crate::platform::{
    detect_registered_install_location, is_elevated_admin, pick_folder_dialog,
    windows_uses_light_theme,
};
use crate::prefs::{
    persist_lang_if_config_exists, persist_theme_if_config_exists, read_persisted_language,
    read_persisted_theme_preference,
};
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, CStr, CString};
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize)]
pub struct InstallerConfigSnapshot {
    pub mode: String,
    pub install_dir: String,
    pub uninstall_target_dir: String,
    pub has_existing_install: bool,
    pub is_admin: bool,
    pub windows_light_theme: bool,
    pub theme: String,
    pub lang: String,
    pub screenshot_mode: bool,
    pub payload_path: Option<String>,
    pub completion_flag: Option<String>,
    pub installer_exe: Option<String>,
    pub app_version: String,
    pub shortcuts_default: bool,
    pub launch_default: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallerProgressSnapshot {
    pub phase: String,
    pub percent: f32,
    pub steps: Vec<String>,
    pub error: Option<String>,
    pub done: bool,
    pub success: bool,
    pub install_dir: String,
    pub summary: Option<String>,
}

impl Default for InstallerProgressSnapshot {
    fn default() -> Self {
        Self {
            phase: "idle".to_string(),
            percent: 0.0,
            steps: Vec::new(),
            error: None,
            done: false,
            success: false,
            install_dir: String::new(),
            summary: None,
        }
    }
}

#[derive(Debug, Default)]
struct FfiInstallerState {
    screenshot_mode: bool,
    payload_path: Option<PathBuf>,
    completion_flag: Option<PathBuf>,
    installer_exe: Option<PathBuf>,
    progress: InstallerProgressSnapshot,
}

static STATE: OnceLock<Mutex<FfiInstallerState>> = OnceLock::new();

fn state_lock() -> &'static Mutex<FfiInstallerState> {
    STATE.get_or_init(|| Mutex::new(FfiInstallerState::default()))
}

fn to_c_string_ptr(s: &str) -> *mut c_char {
    let clean = s.replace('\0', "");
    match CString::new(clean) {
        Ok(cs) => cs.into_raw(),
        Err(_) => CString::new("{}").expect("empty json").into_raw(),
    }
}

unsafe fn read_c_str(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    CStr::from_ptr(ptr).to_str().ok().map(str::to_owned)
}

#[derive(Debug, Default)]
struct ParsedUiArgs {
    uninstall: bool,
    screenshot_mode: bool,
    theme_override: Option<ThemePreference>,
    lang_override: Option<Language>,
    override_dir: Option<PathBuf>,
    target_install_dir: Option<PathBuf>,
    payload_path: Option<PathBuf>,
    completion_flag: Option<PathBuf>,
    installer_exe: Option<PathBuf>,
}

fn parse_args_list(args: &[String]) -> ParsedUiArgs {
    let mut parsed = ParsedUiArgs::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if let Some(inline_theme) = arg.strip_prefix("--theme=") {
            if let Ok(t) = ThemePreference::parse_str(inline_theme) {
                parsed.theme_override = Some(t);
            }
            continue;
        }
        if let Some(inline_lang) = arg.strip_prefix("--lang=") {
            if let Ok(l) = Language::parse_str(inline_lang) {
                parsed.lang_override = Some(l);
            }
            continue;
        }
        match arg.as_str() {
            "--uninstall" | "/uninstall" => parsed.uninstall = true,
            "--screenshot-mode" => parsed.screenshot_mode = true,
            "--theme" => {
                if let Some(v) = iter.next() {
                    if let Ok(t) = ThemePreference::parse_str(v) {
                        parsed.theme_override = Some(t);
                    }
                }
            }
            "--lang" | "--language" => {
                if let Some(v) = iter.next() {
                    if let Ok(l) = Language::parse_str(v) {
                        parsed.lang_override = Some(l);
                    }
                }
            }
            "--dir" | "-d" => {
                if let Some(v) = iter.next() {
                    if !v.trim().is_empty() {
                        parsed.override_dir = Some(PathBuf::from(v));
                    }
                }
            }
            "--target-install-dir" => {
                if let Some(v) = iter.next() {
                    if !v.trim().is_empty() {
                        parsed.target_install_dir = Some(PathBuf::from(v));
                    }
                }
            }
            "--payload-path" => {
                if let Some(v) = iter.next() {
                    if !v.trim().is_empty() {
                        parsed.payload_path = Some(PathBuf::from(v));
                    }
                }
            }
            "--completion-flag" => {
                if let Some(v) = iter.next() {
                    if !v.trim().is_empty() {
                        parsed.completion_flag = Some(PathBuf::from(v));
                    }
                }
            }
            "--installer-exe" => {
                if let Some(v) = iter.next() {
                    if !v.trim().is_empty() {
                        parsed.installer_exe = Some(PathBuf::from(v));
                    }
                }
            }
            _ => {}
        }
    }
    parsed
}

fn decode_args_json(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Ok(arr) = serde_json::from_str::<Vec<String>>(trimmed) {
        return arr;
    }
    #[derive(Deserialize)]
    struct Wrapper {
        #[serde(default)]
        args: Vec<String>,
    }
    if let Ok(w) = serde_json::from_str::<Wrapper>(trimmed) {
        return w.args;
    }
    Vec::new()
}

/// Initializes installer state from CLI args JSON and returns [`InstallerConfigSnapshot`] JSON.
///
/// # Safety
/// `args_json` may be null or a valid null-terminated UTF-8 C string. Caller must free the
/// returned string via [`mygiga_free_string`].
#[no_mangle]
pub unsafe extern "C" fn mygiga_installer_init_state(args_json: *const c_char) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let raw = read_c_str(args_json).unwrap_or_default();
        let args = decode_args_json(&raw);
        let parsed = parse_args_list(&args);

        let is_admin = is_elevated_admin();
        let windows_light_theme = windows_uses_light_theme();
        let theme = parsed
            .theme_override
            .or_else(read_persisted_theme_preference)
            .unwrap_or(ThemePreference::System);
        let lang = parsed
            .lang_override
            .or_else(read_persisted_language)
            .unwrap_or(Language::En);

        let install_dir = parsed
            .override_dir
            .clone()
            .unwrap_or_else(|| default_install_dir(is_admin));
        let uninstall_target_dir = parsed
            .target_install_dir
            .clone()
            .or(parsed.override_dir.clone())
            .unwrap_or_else(|| resolve_uninstall_target_dir(None, is_admin));
        let has_existing_install = uninstall_target_dir.join("MyGiga.exe").is_file()
            || detect_registered_install_location().is_some();

        let defaults = InstallOptions::default_for_privilege(is_admin);

        if let Ok(mut guard) = state_lock().lock() {
            guard.screenshot_mode = parsed.screenshot_mode;
            guard.payload_path = parsed.payload_path.clone();
            guard.completion_flag = parsed.completion_flag.clone();
            guard.installer_exe = parsed.installer_exe.clone();
            guard.progress = InstallerProgressSnapshot::default();
        }

        let snap = InstallerConfigSnapshot {
            mode: if parsed.uninstall {
                "uninstall".to_string()
            } else {
                "install".to_string()
            },
            install_dir: install_dir.to_string_lossy().into_owned(),
            uninstall_target_dir: uninstall_target_dir.to_string_lossy().into_owned(),
            has_existing_install,
            is_admin,
            windows_light_theme,
            theme: theme.as_config_str().to_string(),
            lang: lang.as_config_str().to_string(),
            screenshot_mode: parsed.screenshot_mode,
            payload_path: parsed
                .payload_path
                .map(|p| p.to_string_lossy().into_owned()),
            completion_flag: parsed
                .completion_flag
                .map(|p| p.to_string_lossy().into_owned()),
            installer_exe: parsed
                .installer_exe
                .map(|p| p.to_string_lossy().into_owned()),
            app_version: APP_VERSION.to_string(),
            shortcuts_default: defaults.start_menu_shortcut,
            launch_default: defaults.launch_after_install,
        };

        serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string())
    }));

    match res {
        Ok(json) => to_c_string_ptr(&json),
        Err(_) => to_c_string_ptr("{}"),
    }
}

/// Opens the native Win32 `IFileOpenDialog` folder picker and returns `{"path": "..."}` or `{"path": null}`.
///
/// In install mode (`is_uninstall == 0`), auto-appends `\MyGiga` if the chosen leaf folder is not `MyGiga`.
///
/// # Safety
/// `initial_dir` may be null or a valid null-terminated UTF-8 C string. Caller must free the
/// returned string via [`mygiga_free_string`].
#[no_mangle]
pub unsafe extern "C" fn mygiga_installer_browse_folder(
    initial_dir: *const c_char,
    is_uninstall: u8,
) -> *mut c_char {
    #[derive(Serialize)]
    struct BrowseResult {
        path: Option<String>,
    }

    let res = catch_unwind(AssertUnwindSafe(|| {
        let start = read_c_str(initial_dir).unwrap_or_default();
        let chosen = pick_folder_dialog(Path::new(start.trim()));
        let resolved = chosen.map(|dir| {
            if is_uninstall == 0
                && dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| !n.eq_ignore_ascii_case("MyGiga"))
                    .unwrap_or(true)
            {
                dir.join("MyGiga").to_string_lossy().into_owned()
            } else {
                dir.to_string_lossy().into_owned()
            }
        });
        serde_json::to_string(&BrowseResult { path: resolved })
            .unwrap_or_else(|_| r#"{"path":null}"#.to_string())
    }));

    match res {
        Ok(json) => to_c_string_ptr(&json),
        Err(_) => to_c_string_ptr(r#"{"path":null}"#),
    }
}

#[derive(Debug, Deserialize)]
struct ActionRequest {
    mode: String,
    install_dir: String,
    #[serde(default = "default_true")]
    start_menu_shortcut: bool,
    #[serde(default = "default_true")]
    desktop_shortcut: bool,
    #[serde(default = "default_true")]
    launch_after_install: bool,
    #[serde(default)]
    purge_config: bool,
    #[serde(default)]
    lang: Option<String>,
    #[serde(default)]
    payload_path: Option<String>,
    #[serde(default)]
    completion_flag: Option<String>,
    #[serde(default)]
    installer_exe: Option<String>,
}

const fn default_true() -> bool {
    true
}

/// Starts an asynchronous install or uninstall operation on a background thread.
///
/// Returns `0` when started, `-1` on invalid request, or `-2` if an operation is already running.
///
/// # Safety
/// `request_json` must be a valid null-terminated UTF-8 C string.
#[no_mangle]
pub unsafe extern "C" fn mygiga_installer_start_action(request_json: *const c_char) -> i32 {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let Some(raw) = read_c_str(request_json) else {
            return -1;
        };
        let Ok(req) = serde_json::from_str::<ActionRequest>(&raw) else {
            return -1;
        };

        let target_dir = PathBuf::from(req.install_dir.trim());
        if target_dir.as_os_str().is_empty() {
            return -1;
        }
        let is_uninstall = match req.mode.trim().to_ascii_lowercase().as_str() {
            "install" => false,
            "uninstall" => true,
            _ => return -1,
        };

        let lang = req
            .lang
            .as_deref()
            .and_then(|s| Language::parse_str(s).ok())
            .unwrap_or(Language::En);

        let (payload_path, completion_flag, installer_exe) = {
            let Ok(mut guard) = state_lock().lock() else {
                return -1;
            };
            if guard.progress.phase == "running" {
                return -2;
            }
            let p_path = req
                .payload_path
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .or_else(|| guard.payload_path.clone());
            let c_flag = req
                .completion_flag
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .or_else(|| guard.completion_flag.clone());
            let i_exe = req
                .installer_exe
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .or_else(|| guard.installer_exe.clone())
                .unwrap_or_else(|| std::env::current_exe().unwrap_or_default());

            guard.progress = InstallerProgressSnapshot {
                phase: "running".to_string(),
                percent: if is_uninstall { 0.06 } else { 0.04 },
                steps: Vec::new(),
                error: None,
                done: false,
                success: false,
                install_dir: target_dir.to_string_lossy().into_owned(),
                summary: None,
            };
            (p_path, c_flag, i_exe)
        };

        let worker_name = if is_uninstall {
            "mygiga-ffi-uninstall"
        } else {
            "mygiga-ffi-install"
        };

        let spawn_res = std::thread::Builder::new()
            .name(worker_name.into())
            .spawn(move || {
                if is_uninstall {
                    let opts = UninstallOptions {
                        install_dir: target_dir,
                        purge_config: req.purge_config,
                        no_shortcuts: false,
                        no_autostart: false,
                        no_register: false,
                        custom_config_dir: None,
                        defer_uninstaller_self_delete: completion_flag.is_some(),
                    };
                    let outcome = execute_uninstall(&opts, |pct, step| {
                        if let Ok(mut guard) = state_lock().lock() {
                            guard.progress.percent = pct.clamp(0.0, 1.0);
                            guard.progress.steps.push(step.to_string());
                        }
                    });
                    match outcome {
                        Ok(rep) => {
                            if let Some(flag_path) = completion_flag {
                                let _ = fs::write(&flag_path, rep.install_dir.as_bytes());
                            }
                            let summary = match lang {
                                Language::En => format!(
                                    "MyGiga has been cleanly uninstalled from {}",
                                    rep.install_dir
                                ),
                                Language::Fr => format!(
                                    "MyGiga a été désinstallé proprement de {}",
                                    rep.install_dir
                                ),
                            };
                            if let Ok(mut guard) = state_lock().lock() {
                                guard.progress.phase = "success".to_string();
                                guard.progress.percent = 1.0;
                                guard.progress.done = true;
                                guard.progress.success = true;
                                guard.progress.install_dir = rep.install_dir;
                                guard.progress.summary = Some(summary);
                            }
                        }
                        Err(e) => {
                            if let Ok(mut guard) = state_lock().lock() {
                                guard.progress.phase = "error".to_string();
                                guard.progress.done = true;
                                guard.progress.success = false;
                                guard.progress.error = Some(format!("{e:#}"));
                            }
                        }
                    }
                } else {
                    let mut opts = build_gui_install_options(
                        target_dir,
                        req.start_menu_shortcut,
                        req.desktop_shortcut,
                        req.launch_after_install,
                    );
                    opts.payload_path = payload_path.clone();

                    let outcome = match payload_path {
                        Some(ref p) => {
                            execute_install_from_path(&opts, p, &installer_exe, |pct, step| {
                                if let Ok(mut guard) = state_lock().lock() {
                                    guard.progress.percent = pct.clamp(0.0, 1.0);
                                    guard.progress.steps.push(step.to_string());
                                }
                            })
                        }
                        None => Err(anyhow::anyhow!(
                            "Missing --payload-path for out-of-process installer UI"
                        )),
                    };

                    match outcome {
                        Ok(rep) => {
                            let summary = match lang {
                                Language::En => format!(
                                    "MyGiga {} has been installed in {}",
                                    rep.version, rep.install_dir
                                ),
                                Language::Fr => format!(
                                    "MyGiga {} a été installé dans {}",
                                    rep.version, rep.install_dir
                                ),
                            };
                            if let Ok(mut guard) = state_lock().lock() {
                                guard.progress.phase = "success".to_string();
                                guard.progress.percent = 1.0;
                                guard.progress.done = true;
                                guard.progress.success = true;
                                guard.progress.install_dir = rep.install_dir;
                                guard.progress.summary = Some(summary);
                            }
                        }
                        Err(e) => {
                            if let Ok(mut guard) = state_lock().lock() {
                                guard.progress.phase = "error".to_string();
                                guard.progress.done = true;
                                guard.progress.success = false;
                                guard.progress.error = Some(format!("{e:#}"));
                            }
                        }
                    }
                }
            });

        if spawn_res.is_err() {
            if let Ok(mut guard) = state_lock().lock() {
                guard.progress.phase = "error".to_string();
                guard.progress.done = true;
                guard.progress.success = false;
                guard.progress.error = Some("Failed to spawn installer worker thread".to_string());
            }
            return -1;
        }
        0
    }));

    res.unwrap_or(-1)
}

/// Polls the current [`InstallerProgressSnapshot`] JSON for the active or completed action.
///
/// Caller must free the returned string via [`mygiga_free_string`].
#[no_mangle]
pub extern "C" fn mygiga_installer_poll_progress() -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let snap = state_lock()
            .lock()
            .map(|g| g.progress.clone())
            .unwrap_or_default();
        serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string())
    }));

    match res {
        Ok(json) => to_c_string_ptr(&json),
        Err(_) => to_c_string_ptr("{}"),
    }
}

#[derive(Debug, Deserialize)]
struct PersistPrefsRequest {
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    lang: Option<String>,
    #[serde(default)]
    screenshot_mode: Option<bool>,
}

/// Persists theme and/or language into `%APPDATA%\MyGiga\config.json` ONLY if it already exists
/// and `screenshot_mode` is `false`.
///
/// # Safety
/// `theme_json` must be null or a valid null-terminated UTF-8 C string.
#[no_mangle]
pub unsafe extern "C" fn mygiga_installer_persist_prefs(theme_json: *const c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(raw) = read_c_str(theme_json) else {
            return;
        };
        let Ok(req) = serde_json::from_str::<PersistPrefsRequest>(&raw) else {
            return;
        };
        let state_screenshot = state_lock()
            .lock()
            .map(|g| g.screenshot_mode)
            .unwrap_or(false);
        let screenshot = req.screenshot_mode.unwrap_or(state_screenshot);
        if let Some(t_raw) = req.theme.as_deref() {
            if let Ok(pref) = ThemePreference::parse_str(t_raw) {
                persist_theme_if_config_exists(pref, screenshot);
            }
        }
        if let Some(l_raw) = req.lang.as_deref() {
            if let Ok(lang) = Language::parse_str(l_raw) {
                persist_lang_if_config_exists(lang, screenshot);
            }
        }
    }));
}

/// Frees a UTF-8 string previously returned by `mygiga_installer_*` functions.
///
/// # Safety
/// `ptr` must be null or a pointer returned by one of the `mygiga_installer_*` functions and not yet freed.
#[no_mangle]
pub unsafe extern "C" fn mygiga_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            drop(CString::from_raw(ptr));
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_init_state_and_poll_progress_handle_null_and_args_safely() {
        unsafe {
            // Null args_json should cleanly produce valid JSON
            let ptr = mygiga_installer_init_state(std::ptr::null());
            assert!(!ptr.is_null());
            let json = CStr::from_ptr(ptr).to_str().unwrap().to_string();
            mygiga_free_string(ptr);

            let val: serde_json::Value = serde_json::from_str(&json).unwrap();
            assert_eq!(val["app_version"], APP_VERSION);
            assert_eq!(val["mode"], "install");

            // Explicit args JSON array
            let args = CString::new(
                r#"["--uninstall","--screenshot-mode","--theme","dark","--lang","fr","--dir","C:\\Temp\\MyGiga"]"#,
            )
            .unwrap();
            let ptr2 = mygiga_installer_init_state(args.as_ptr());
            let json2 = CStr::from_ptr(ptr2).to_str().unwrap().to_string();
            mygiga_free_string(ptr2);

            let val2: serde_json::Value = serde_json::from_str(&json2).unwrap();
            assert_eq!(val2["mode"], "uninstall");
            assert_eq!(val2["screenshot_mode"], true);
            assert_eq!(val2["theme"], "dark");
            assert_eq!(val2["lang"], "fr");
            assert_eq!(val2["uninstall_target_dir"], r"C:\Temp\MyGiga");

            // Poll progress should return idle JSON
            let prog_ptr = mygiga_installer_poll_progress();
            let prog_json = CStr::from_ptr(prog_ptr).to_str().unwrap().to_string();
            mygiga_free_string(prog_ptr);
            let prog_val: serde_json::Value = serde_json::from_str(&prog_json).unwrap();
            assert_eq!(prog_val["phase"], "idle");
            assert_eq!(prog_val["done"], false);

            // Invalid start_action inputs return -1 cleanly
            assert_eq!(mygiga_installer_start_action(std::ptr::null()), -1);
            let bad = CString::new("not json").unwrap();
            assert_eq!(mygiga_installer_start_action(bad.as_ptr()), -1);

            // Null free is a no-op
            mygiga_free_string(std::ptr::null_mut());
        }
    }
}
