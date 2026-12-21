//! Panic-safe C-ABI FFI surface (`mygigadesktop.dll`) for the Flutter Desktop Windows runner
//! and Dart `dart:ffi` backend (`FfiDesktopBackend`).
//!
//! ## Exported C-ABI Functions
//! - `mygiga_desktop_bootstrap(argc, argv, out_json) -> i32`
//! - `mygiga_desktop_init_runtime(hwnd) -> i32`
//! - `mygiga_desktop_sync_tray_on_main_thread() -> i32`
//! - `mygiga_desktop_tick(window_visible, window_focused) -> *mut c_char`
//! - `mygiga_desktop_get_snapshot() -> *mut c_char`
//! - `mygiga_desktop_dispatch(action_json) -> *mut c_char`
//! - `mygiga_desktop_set_window_visible(visible)`
//! - `mygiga_desktop_shutdown()`
//! - `mygiga_free_string(ptr)`
//!
//! ## Thread Affinity
//! `TrayController` (`tray-icon 0.19`) is `!Send + !Sync` and binds to the Win32 main UI
//! message-pump thread. `mygiga_desktop_init_runtime(hwnd)` and
//! `mygiga_desktop_sync_tray_on_main_thread()` MUST be called from the Win32 main thread.

use crate::actions::DesktopAction;
use crate::app::{MyGigaApp, RuntimeLaunchOptions};
use crate::cli::{parse_cli_args, run_headless_cli, CliMode};
use crate::config::{AppConfig, NavTab, ThemePreference};
use crate::i18n::Language;
use crate::platform::igpu::enforce_igpu_rendering_preference;
use crate::platform::tray::{TrayAction, TrayController};
use crate::platform::win32::{
    attach_parent_console_if_needed, post_window_message, relaunch_as_admin, InstanceAcquire,
    SingleInstanceGuard, WM_APP_WAKE_SHOW,
};
pub use crate::snapshot::{build_snapshot, DesktopSnapshot};
use crate::updater::shadow::{maybe_delegate_to_shadow_bin, wait_for_previous_instance};
use mygigacore::hw::HardwareController;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

struct PendingBootstrap {
    launch_opts: RuntimeLaunchOptions,
    instance_guard: Option<SingleInstanceGuard>,
}

static PENDING_BOOTSTRAP: Mutex<Option<PendingBootstrap>> = Mutex::new(None);
static RUNTIME: Mutex<Option<MyGigaApp>> = Mutex::new(None);

thread_local! {
    static MAIN_THREAD_TRAY: RefCell<Option<TrayController>> = const { RefCell::new(None) };
}

/// JSON output emitted by `mygiga_desktop_bootstrap`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DesktopBootstrapResult {
    pub run_gui: bool,
    pub exit_code: i32,
    pub start_minimized: bool,
    pub initial_tab: NavTab,
    pub theme_override: Option<ThemePreference>,
    pub lang_override: Option<Language>,
    pub error_message: Option<String>,
}

fn into_c_string_ptr(s: &str) -> *mut c_char {
    let clean = s.replace('\0', "");
    match CString::new(clean) {
        Ok(cs) => cs.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn snapshot_to_c_json(app: &MyGigaApp) -> *mut c_char {
    let snap = build_snapshot(app);
    match serde_json::to_string(&snap) {
        Ok(json) => into_c_string_ptr(&json),
        Err(_) => std::ptr::null_mut(),
    }
}

unsafe fn extract_cli_args(argc: i32, argv: *const *const c_char) -> Vec<String> {
    if argc <= 1 || argv.is_null() {
        return Vec::new();
    }
    let slice = std::slice::from_raw_parts(argv, argc as usize);
    let mut out = Vec::with_capacity(slice.len().saturating_sub(1));
    for &ptr in slice.iter().skip(1) {
        if !ptr.is_null() {
            if let Ok(s) = CStr::from_ptr(ptr).to_str() {
                out.push(s.to_string());
            }
        }
    }
    out
}

fn run_bootstrap_inner(raw_args: &[String]) -> DesktopBootstrapResult {
    let cli_mode = match parse_cli_args(raw_args) {
        Ok(m) => m,
        Err(err) => {
            attach_parent_console_if_needed();
            eprintln!("Error: {err}");
            return DesktopBootstrapResult {
                run_gui: false,
                exit_code: 2,
                start_minimized: false,
                initial_tab: NavTab::Accueil,
                theme_override: None,
                lang_override: None,
                error_message: Some(err.to_string()),
            };
        }
    };

    match cli_mode {
        CliMode::Gui {
            start_minimized,
            initial_tab,
            theme_override,
            lang_override,
        } => {
            wait_for_previous_instance();
            let _ = enforce_igpu_rendering_preference();

            if !HardwareController::new().is_admin() {
                match relaunch_as_admin(raw_args) {
                    Ok(_) => {
                        return DesktopBootstrapResult {
                            run_gui: false,
                            exit_code: 0,
                            start_minimized,
                            initial_tab,
                            theme_override,
                            lang_override,
                            error_message: None,
                        };
                    }
                    Err(err) => {
                        attach_parent_console_if_needed();
                        eprintln!("Administrator elevation required: {err}");
                        return DesktopBootstrapResult {
                            run_gui: false,
                            exit_code: 1,
                            start_minimized,
                            initial_tab,
                            theme_override,
                            lang_override,
                            error_message: Some(err.to_string()),
                        };
                    }
                }
            }

            let configured_channel = AppConfig::load().update_channel;
            maybe_delegate_to_shadow_bin(raw_args, configured_channel);

            let instance_guard = match SingleInstanceGuard::acquire() {
                InstanceAcquire::Primary(guard) => Some(guard),
                InstanceAcquire::SecondarySignaled => {
                    return DesktopBootstrapResult {
                        run_gui: false,
                        exit_code: 0,
                        start_minimized,
                        initial_tab,
                        theme_override,
                        lang_override,
                        error_message: None,
                    };
                }
            };

            if let Ok(mut pending) = PENDING_BOOTSTRAP.lock() {
                *pending = Some(PendingBootstrap {
                    launch_opts: RuntimeLaunchOptions {
                        hwnd: 0,
                        start_minimized,
                        initial_tab,
                        cli_theme_override: theme_override,
                        cli_lang_override: lang_override,
                    },
                    instance_guard,
                });
            }

            DesktopBootstrapResult {
                run_gui: true,
                exit_code: 0,
                start_minimized,
                initial_tab,
                theme_override,
                lang_override,
                error_message: None,
            }
        }
        headless => {
            if let Err(err) = run_headless_cli(&headless, false) {
                eprintln!("Error: {err:#}");
                return DesktopBootstrapResult {
                    run_gui: false,
                    exit_code: 1,
                    start_minimized: false,
                    initial_tab: NavTab::Accueil,
                    theme_override: None,
                    lang_override: None,
                    error_message: Some(format!("{err:#}")),
                };
            }
            DesktopBootstrapResult {
                run_gui: false,
                exit_code: 0,
                start_minimized: false,
                initial_tab: NavTab::Accueil,
                theme_override: None,
                lang_override: None,
                error_message: None,
            }
        }
    }
}

/// Parses CLI arguments, executes headless CLI modes (`--self-test`, `--unpin-gimate`, `--help`,
/// `--version`) without opening a GUI or mutating `UserGpuPreferences`, or runs GUI pre-flight
/// (elevation, shadow delegation, `SingleInstanceGuard`, `GpuPreference=1;`).
///
/// Standard C `argc`/`argv`: `argv[0]` is the executable path and `argv[1..argc]` are arguments.
/// Writes a UTF-8 JSON [`DesktopBootstrapResult`] into `*out_json` (free via `mygiga_free_string`).
///
/// # Safety
/// `argv` must point to `argc` valid C string pointers (when `argc > 0`), and `out_json` must be
/// a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn mygiga_desktop_bootstrap(
    argc: i32,
    argv: *const *const c_char,
    out_json: *mut *mut c_char,
) -> i32 {
    if out_json.is_null() {
        return -1;
    }
    *out_json = std::ptr::null_mut();

    let res = catch_unwind(AssertUnwindSafe(|| {
        let raw_args = extract_cli_args(argc, argv);
        let outcome = run_bootstrap_inner(&raw_args);
        let json = serde_json::to_string(&outcome).unwrap_or_default();
        *out_json = into_c_string_ptr(&json);
        if (*out_json).is_null() {
            -1
        } else {
            0
        }
    }));
    res.unwrap_or(-1)
}

/// Initializes the desktop runtime (`MyGigaApp`, `SensorPoller`, `UpdaterController`, wake listener)
/// and constructs the Win32 main-thread `thread_local!` `TrayController` bound to `hwnd`.
///
/// MUST be invoked on the Win32 main UI/message-pump thread (e.g. `FlutterWindow::OnCreate`).
#[no_mangle]
pub extern "C" fn mygiga_desktop_init_runtime(hwnd: isize) -> i32 {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let pending = PENDING_BOOTSTRAP.lock().ok().and_then(|mut g| g.take());
        let (mut opts, instance_guard) = match pending {
            Some(p) => (p.launch_opts, p.instance_guard),
            None => (RuntimeLaunchOptions::default(), None),
        };
        opts.hwnd = hwnd;

        let mut app = MyGigaApp::new(opts, instance_guard, None);
        let active_mode = app.config.active_profile(app.live.on_ac);
        let max_hz = app.live.display.as_ref().map(|d| d.max_hz).unwrap_or(165);
        let active_lang = app.lang();

        if let Ok((tray_ctrl, tray_rx, tray_tx)) =
            TrayController::new(active_mode, max_hz, active_lang, hwnd)
        {
            app.tray_rx = Some(tray_rx);
            if let Some(guard) = app.instance_guard() {
                guard.spawn_wakeup_listener(move || {
                    let _ = tray_tx.send(TrayAction::ShowWindow);
                    post_window_message(hwnd, WM_APP_WAKE_SHOW);
                });
            }
            MAIN_THREAD_TRAY.with(|cell| {
                *cell.borrow_mut() = Some(tray_ctrl);
            });
        }

        if let Ok(mut rt) = RUNTIME.lock() {
            *rt = Some(app);
            0
        } else {
            -1
        }
    }));
    res.unwrap_or(-1)
}

/// Synchronizes the Win32 main-thread `TrayController` and processes any pending tray menu events.
///
/// MUST be invoked on the Win32 main UI/message-pump thread upon `WM_APP_TRAY_SYNC` /
/// `WM_APP_TRAY_ACTION`. Returns `1` if `Quit` was requested via the tray, `0` otherwise (`-1` on error).
#[no_mangle]
pub extern "C" fn mygiga_desktop_sync_tray_on_main_thread() -> i32 {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let state_info = if let Ok(mut rt) = RUNTIME.lock() {
            if let Some(ref mut app) = *rt {
                app.process_tray_events();
                let (mode, temp, lang) = app.tray_sync_params();
                Some((mode, temp, lang, app.allow_quit))
            } else {
                None
            }
        } else {
            return -1;
        };

        MAIN_THREAD_TRAY.with(|cell| {
            let mut slot = cell.borrow_mut();
            match state_info {
                None => {
                    *slot = None;
                    0
                }
                Some((_, _, _, true)) => {
                    *slot = None;
                    1
                }
                Some((mode, temp, lang, false)) => {
                    if let Some(ref mut tray) = *slot {
                        tray.sync_mode(mode, temp, lang);
                    }
                    0
                }
            }
        })
    }));
    res.unwrap_or(-1)
}

/// Advances background state (`SensorPoller` snapshot, AC/DC switches, Smart Auto,
/// `UpdaterController::tick`) and returns a newly allocated UTF-8 [`DesktopSnapshot`] JSON string.
#[no_mangle]
pub extern "C" fn mygiga_desktop_tick(window_visible: u8, window_focused: u8) -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut rt) = RUNTIME.lock() else {
            return std::ptr::null_mut();
        };
        let Some(ref mut app) = *rt else {
            return std::ptr::null_mut();
        };
        app.tick(window_visible != 0, window_focused != 0);
        snapshot_to_c_json(app)
    }));
    res.unwrap_or(std::ptr::null_mut())
}

/// Returns the current [`DesktopSnapshot`] serialized as a UTF-8 JSON string
/// (must be freed with `mygiga_free_string`).
#[no_mangle]
pub extern "C" fn mygiga_desktop_get_snapshot() -> *mut c_char {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let Ok(rt) = RUNTIME.lock() else {
            return std::ptr::null_mut();
        };
        let Some(ref app) = *rt else {
            return std::ptr::null_mut();
        };
        snapshot_to_c_json(app)
    }));
    res.unwrap_or(std::ptr::null_mut())
}

/// Dispatches a tagged [`DesktopAction`] JSON command to [`MyGigaApp`] and returns the updated
/// [`DesktopSnapshot`] UTF-8 JSON string (must be freed with `mygiga_free_string`).
///
/// # Safety
/// `action_json` must point to a valid NUL-terminated UTF-8 C string.
#[no_mangle]
pub unsafe extern "C" fn mygiga_desktop_dispatch(action_json: *const c_char) -> *mut c_char {
    if action_json.is_null() {
        return std::ptr::null_mut();
    }
    let res = catch_unwind(AssertUnwindSafe(|| {
        let Ok(raw_str) = CStr::from_ptr(action_json).to_str() else {
            return std::ptr::null_mut();
        };
        let Ok(mut rt) = RUNTIME.lock() else {
            return std::ptr::null_mut();
        };
        let Some(ref mut app) = *rt else {
            return std::ptr::null_mut();
        };
        match serde_json::from_str::<DesktopAction>(raw_str) {
            Ok(action) => app.dispatch_action(action),
            Err(err) => app.set_status(format!("Invalid action JSON: {err}"), true),
        }
        snapshot_to_c_json(app)
    }));
    res.unwrap_or(std::ptr::null_mut())
}

/// Updates window visibility (`0` = hidden/minimized -> `SensorPoller` sleeps at 0.0% CPU).
#[no_mangle]
pub extern "C" fn mygiga_desktop_set_window_visible(visible: u8) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(mut rt) = RUNTIME.lock() {
            if let Some(ref mut app) = *rt {
                app.set_window_visible(visible != 0);
            }
        }
    }));
}

/// Stops any active manual fan curve (restoring automatic EC thermal governance),
/// shuts down `SensorPoller` and hardware watchers, and releases runtime state.
#[no_mangle]
pub extern "C" fn mygiga_desktop_shutdown() {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(mut rt) = RUNTIME.lock() {
            if let Some(mut app) = rt.take() {
                app.shutdown();
            }
        }
        MAIN_THREAD_TRAY.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }));
}

/// Frees a UTF-8 C string allocated by `mygiga_desktop_*` exports.
///
/// # Safety
/// `ptr` must be null or a pointer previously returned by `mygiga_desktop_*`.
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
    use crate::actions::ManualCurveTarget;
    use crate::config::{
        BatteryLimitChoice, CpuBoostChoice, EditingFanTarget, FanCurvePresetChoice, KbEffectChoice,
    };
    use crate::updater::controller::CheckStatusBadge;
    use crate::updater::postpone::PostponeMode;
    use crate::updater::UpdateError;

    #[test]
    fn snapshot_and_action_json_roundtrip_without_hardware_mutation() {
        let mut app = MyGigaApp::new_test_instance();

        app.updater.status = CheckStatusBadge::Error(UpdateError::HttpStatus {
            code: 404,
            message: "GET /updates/mygiga/release/latest.json?ts=1797807168066".to_string(),
        });

        let snap = build_snapshot(&app);
        assert_eq!(snap.language, Language::En);
        assert_eq!(snap.updater.status_kind, "error");
        assert_eq!(snap.updater.status_summary, "No release (404)");
        assert_eq!(snap.updater.http_status, Some(404));
        assert_eq!(snap.updater.error_kind.as_deref(), Some("http_status"));
        assert!(snap
            .updater
            .error_detail
            .as_deref()
            .unwrap()
            .contains("/updates/mygiga/release/latest.json"));

        let json = serde_json::to_string(&snap).unwrap();
        let decoded: DesktopSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.version, snap.version);
        assert_eq!(decoded.updater.http_status, Some(404));

        let actions = [
            DesktopAction::SetTab {
                tab: NavTab::Systeme,
            },
            DesktopAction::SetLanguage {
                language: Language::Fr,
            },
            DesktopAction::SetTheme {
                theme: ThemePreference::Dark,
            },
            DesktopAction::SetManualCurveTarget {
                target: ManualCurveTarget::GpuFan2,
            },
            DesktopAction::SetGpuCoreOffset { mhz: 999 },
            DesktopAction::SetGpuMemOffset { mhz: -999 },
            DesktopAction::SetCpuBoost {
                boost: CpuBoostChoice::EfficientGaming,
            },
            DesktopAction::SetCpuMaxFreq { mhz: 5000 },
            DesktopAction::SetCpuEpp { epp: 120 },
            DesktopAction::SetKeyboardConfig {
                r: 229,
                g: 191,
                b: 160,
                brightness: 90,
                effect: KbEffectChoice::Breathing,
                keep_awake_on_idle: true,
                commit: false,
            },
            DesktopAction::UpdaterSetPostponeMode {
                mode: PostponeMode::Never,
            },
            DesktopAction::UpdaterSetAutoInstall { enabled: true },
        ];
        for act in actions {
            let act_json = serde_json::to_string(&act).unwrap();
            let reparsed: DesktopAction = serde_json::from_str(&act_json).unwrap();
            app.dispatch_action(reparsed);
        }

        let after = build_snapshot(&app);
        assert_eq!(after.active_tab, NavTab::Systeme);
        assert_eq!(after.language, Language::Fr);
        assert_eq!(after.theme_preference, ThemePreference::Dark);
        assert_eq!(after.editing_fan, EditingFanTarget::GpuFan2);
        assert_eq!(after.config.overclock.gpu_core_offset_mhz, 250);
        assert_eq!(after.config.overclock.gpu_mem_offset_mhz, -500);
        assert_eq!(after.config.overclock.cpu_max_freq_mhz, 0);
        assert_eq!(after.active_epp, 100);
        assert_eq!(after.config.keyboard.effect, KbEffectChoice::Breathing);
        assert!(after.config.keyboard.keep_awake_on_idle);
        assert!(!after.updater.auto_install_on_due);
        assert_eq!(after.updater.status_summary, "Indisponible (404)");

        let curve_act = DesktopAction::UpdateFanCurvePoints {
            linked_fans: true,
            cpu_points: vec![[35, 10], [60, 30], [86, 40], [92, 50]],
            gpu_points: FanCurvePresetChoice::Gaming.points(),
            hysteresis_c: 12,
            commit: false,
        };
        app.dispatch_action(curve_act);
        assert_eq!(app.config.manual_curve.hysteresis_c, 8);
        assert!(app.config.manual_curve.cpu_points[2][1] >= 80);
        assert_eq!(app.config.manual_curve.cpu_points[3][1], 100);
        let _ = BatteryLimitChoice::Balanced80;
    }

    #[test]
    fn c_abi_ffi_bootstrap_help_and_null_guards_do_not_mutate_host() {
        unsafe {
            assert_eq!(
                mygiga_desktop_bootstrap(0, std::ptr::null(), std::ptr::null_mut()),
                -1
            );
            assert!(mygiga_desktop_dispatch(std::ptr::null()).is_null());
            mygiga_free_string(std::ptr::null_mut());
        }

        let prog = CString::new("MyGiga.exe").unwrap();
        let flag = CString::new("--version").unwrap();
        let argv = [prog.as_ptr(), flag.as_ptr()];
        let mut out_ptr: *mut c_char = std::ptr::null_mut();

        let rc = unsafe { mygiga_desktop_bootstrap(2, argv.as_ptr(), &mut out_ptr) };
        assert_eq!(rc, 0);
        assert!(!out_ptr.is_null());

        let json = unsafe { CStr::from_ptr(out_ptr).to_str().unwrap().to_string() };
        unsafe { mygiga_free_string(out_ptr) };

        let parsed: DesktopBootstrapResult = serde_json::from_str(&json).unwrap();
        assert!(!parsed.run_gui);
        assert_eq!(parsed.exit_code, 0);
    }

    #[test]
    fn c_abi_ffi_dispatch_and_snapshot_roundtrip_via_runtime_mutex() {
        let mut test_app = MyGigaApp::new_test_instance();
        test_app.active_tab = NavTab::Accueil;
        {
            let mut rt = RUNTIME.lock().unwrap();
            *rt = Some(test_app);
        }

        let snap_ptr = mygiga_desktop_get_snapshot();
        assert!(!snap_ptr.is_null());
        let snap_json = unsafe { CStr::from_ptr(snap_ptr).to_str().unwrap().to_string() };
        unsafe { mygiga_free_string(snap_ptr) };
        let snap: DesktopSnapshot = serde_json::from_str(&snap_json).unwrap();
        assert_eq!(snap.active_tab, NavTab::Accueil);

        let action = CString::new(r#"{"type":"set_tab","tab":"pilotes"}"#).unwrap();
        let updated_ptr = unsafe { mygiga_desktop_dispatch(action.as_ptr()) };
        assert!(!updated_ptr.is_null());
        let updated_json = unsafe { CStr::from_ptr(updated_ptr).to_str().unwrap().to_string() };
        unsafe { mygiga_free_string(updated_ptr) };
        let updated: DesktopSnapshot = serde_json::from_str(&updated_json).unwrap();
        assert_eq!(updated.active_tab, NavTab::Pilotes);

        mygiga_desktop_set_window_visible(0);
        let tick_ptr = mygiga_desktop_tick(0, 0);
        assert!(!tick_ptr.is_null());
        unsafe { mygiga_free_string(tick_ptr) };

        mygiga_desktop_shutdown();
        assert!(mygiga_desktop_get_snapshot().is_null());
    }
}
