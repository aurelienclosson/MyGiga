//! Headless application state & lifecycle orchestration (`MyGigaApp`) for **MyGiga v2.0**.
//!
//! Keeps `MyGigaApp` strictly `Send + Sync`-compatible inside a global `Mutex` (with `!Send`
//! `TrayController` isolated on the Win32 main thread via `WM_APP_TRAY_SYNC`), owning
//! persistent configuration loading, background sensor polling, AC/DC profile transitions,
//! Smart Auto hysteresis, driver/GiMATE async slots, and the Zero-Trust auto-updater controller.

use crate::bridge::{
    apply_synchronized_mode, build_overclock_profile, format_header_device_badge, from_perf_boost,
    to_hw_battery_limit, to_hw_fan_mode, to_hw_keyboard_config, to_hw_manual_curve,
    LiveTelemetrySnapshot, SensorPoller,
};
use crate::config::{
    AppConfig, EditingFanTarget, NavTab, PerfMode, SavedOverclock, ThemePreference,
};
use crate::i18n::{tr, Language};
use crate::platform::tray::TrayAction;
use crate::platform::win32::{
    hide_main_window_to_tray, is_windows_light_theme_enabled, post_window_message,
    read_machine_identity, show_and_focus_main_window, SingleInstanceGuard, AUTOSTART_REG_NAME,
    WM_APP_TRAY_QUIT, WM_APP_TRAY_SYNC, WM_APP_WAKE_SHOW,
};
use crate::updater::controller::UpdaterController;
use mygigacore::hw::{
    BatteryChargeLimit, BatteryLimitSupport, HardwareCapabilities, HardwareController,
    SmartAutoProfile,
};
use mygigacore::perf::{
    acknowledge_oc_crash_recovery, apply_overclock_profile, apply_power_refresh_policy,
    audit_gimate, check_driver_updates_cached, check_oc_boot_safety, get_startup_status,
    scan_system_drivers, AutoRefreshPolicy, DriverCheckReport, DriverInstallProgress,
    DriverInventory, GimateAudit, StartupStatus,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub(crate) type ProbedCapsSlot =
    Arc<Mutex<Option<(HardwareCapabilities, Option<BatteryChargeLimit>)>>>;

fn shorten_cpu_model(raw: &str) -> String {
    let cleaned = raw
        .replace("13th Gen Intel(R) Core(TM) ", "Core ")
        .replace("14th Gen Intel(R) Core(TM) ", "Core ")
        .replace("Intel(R) Core(TM) ", "Core ")
        .replace("(R)", "")
        .replace("(TM)", "");
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Core headless application state shared safely behind a `Mutex` across FFI calls.
/// Note: `TrayController` is `!Send + !Sync` and is NEVER stored here; it lives on the Win32
/// main message-pump thread and syncs via `WM_APP_TRAY_SYNC`.
pub struct MyGigaApp {
    pub hwnd: isize,
    pub active_tab: NavTab,
    pub editing_fan: EditingFanTarget,
    pub config: AppConfig,
    pub cli_theme_override: Option<ThemePreference>,
    pub cli_lang_override: Option<Language>,
    pub(crate) persist_to_disk: bool,

    pub hw: HardwareController,
    pub caps: HardwareCapabilities,
    pub(crate) caps_slot: ProbedCapsSlot,
    pub(crate) fallback_model_name: String,
    pub cpu_short_name: String,
    pub header_badge: String,
    pub startup_status: StartupStatus,
    pub oc_unclean_recovery: bool,

    pub poller: SensorPoller,
    pub live: LiveTelemetrySnapshot,
    pub(crate) last_known_ac: bool,
    pub smart_auto: SmartAutoProfile,
    pub(crate) boot_epoch: Instant,

    pub driver_inventory: Option<DriverInventory>,
    pub driver_summary_fr: String,
    pub(crate) driver_slot: Arc<Mutex<Option<DriverCheckReport>>>,
    pub driver_check_busy: Arc<AtomicBool>,
    pub driver_install_progress: Arc<Mutex<DriverInstallProgress>>,
    pub(crate) driver_install_done_msg: Arc<Mutex<Option<(String, bool)>>>,

    pub gimate_audit: Option<GimateAudit>,
    pub(crate) gimate_audit_slot: Arc<Mutex<Option<GimateAudit>>>,
    pub gimate_audit_busy: Arc<AtomicBool>,
    pub last_ram_freed_mb: Option<u64>,
    pub updater: UpdaterController,

    pub status_msg: String,
    pub status_is_warn: bool,
    pub action_seq: u64,

    pub hidden_in_tray: bool,
    pub allow_quit: bool,

    pub(crate) tray_rx: Option<Receiver<TrayAction>>,
    pub(crate) last_tray_sync: Option<(PerfMode, Option<i32>, Language)>,
    pub(crate) _instance_guard: Option<SingleInstanceGuard>,
}

/// Launch configuration passed from `mygiga_desktop_bootstrap` into `MyGigaApp::new`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RuntimeLaunchOptions {
    pub hwnd: isize,
    pub start_minimized: bool,
    pub initial_tab: NavTab,
    pub cli_theme_override: Option<ThemePreference>,
    pub cli_lang_override: Option<Language>,
}

impl MyGigaApp {
    pub fn new(
        opts: RuntimeLaunchOptions,
        instance_guard: Option<SingleInstanceGuard>,
        tray_rx: Option<Receiver<TrayAction>>,
    ) -> Self {
        let hwnd = opts.hwnd;
        let start_minimized = opts.start_minimized;
        let initial_tab = opts.initial_tab;
        let cli_theme_override = opts.cli_theme_override;
        let cli_lang_override = opts.cli_lang_override;
        let config_exists = AppConfig::exists_on_disk();
        let mut config = AppConfig::load();
        let active_lang = cli_lang_override.unwrap_or(config.language);

        let machine = read_machine_identity();
        let cpu_short_name = shorten_cpu_model(&machine.cpu_name);
        let hw = HardwareController::new();
        let is_admin = hw.is_admin();

        let oc_boot = check_oc_boot_safety();
        let mut oc_unclean_recovery = false;
        if oc_boot.unclean_shutdown_detected {
            oc_unclean_recovery = true;
            config.overclock = SavedOverclock::default();
            let _ = acknowledge_oc_crash_recovery();
        }

        let caps = HardwareCapabilities {
            is_admin,
            model_name: machine.product_name.clone(),
            system_sku: machine.baseboard_product.clone(),
            bios_version: machine.bios_version.clone(),
            wmi_get_available: true,
            wmi_set_available: is_admin,
            wmi_classes_detected: Vec::new(),
            fan_control_supported: is_admin,
            fan_telemetry_supported: true,
            battery_telemetry_supported: true,
            battery_limit_support: BatteryLimitSupport {
                supported: true,
                bios_locked: false,
                backend: Some("GB_WMIACPI".to_string()),
                status_fr: "Détection ACPI/EC en cours...".to_string(),
            },
            keyboard_hid_supported: true,
            keyboard_devices: Vec::new(),
            notes: Vec::new(),
        };

        let caps_slot: ProbedCapsSlot = Arc::new(Mutex::new(None));
        {
            let hw_probe = hw.clone();
            let slot_bg = Arc::clone(&caps_slot);
            let sync_bat = !config_exists;
            std::thread::Builder::new()
                .name("mygiga-caps-probe".into())
                .spawn(move || {
                    let probed = hw_probe.probe_capabilities();
                    let cur_lim = if sync_bat {
                        hw_probe.get_battery_charge_limit().ok().flatten()
                    } else {
                        None
                    };
                    if let Ok(mut g) = slot_bg.lock() {
                        *g = Some((probed, cur_lim));
                    }
                })
                .ok();
        }

        let poller = SensorPoller::start(hw.clone(), !start_minimized);
        let live = poller.snapshot();
        let on_ac = live.on_ac;

        if !config_exists {
            if let Some(ref pwr) = live.cpu_power {
                config.ac_cpu_boost = from_perf_boost(pwr.ac_boost);
                config.ac_epp = (pwr.ac_epp as u8).min(100);
                config.battery_cpu_boost = from_perf_boost(pwr.dc_boost);
                config.battery_epp = (pwr.dc_epp as u8).min(100);
            }
            config.overclock.cpu_max_freq_mhz = live.cpu_max_freq_ac_mhz;
        } else if config.apply_on_startup {
            let hw_init = hw.clone();
            let cfg_init = config.clone();
            let allow_oc = oc_boot.safe_to_auto_apply && !oc_unclean_recovery;
            std::thread::Builder::new()
                .name("mygiga-startup-apply".into())
                .spawn(move || {
                    if cfg_init.manual_curve.enabled {
                        let _ = hw_init
                            .start_manual_fan_curve(to_hw_manual_curve(&cfg_init.manual_curve));
                    } else {
                        let mode = cfg_init.active_profile(on_ac);
                        let _ = apply_synchronized_mode(&hw_init, mode, on_ac, active_lang);
                    }
                    let _ = hw_init
                        .restore_keyboard_backlight(&to_hw_keyboard_config(&cfg_init.keyboard));
                    let _ = hw_init
                        .set_battery_charge_limit(to_hw_battery_limit(cfg_init.battery_limit));
                    if allow_oc {
                        let (boost, epp) = cfg_init.active_cpu_tuning(on_ac);
                        let oc_prof =
                            build_overclock_profile(&cfg_init.overclock, boost, epp, on_ac);
                        if !oc_prof.is_stock() {
                            let _ = apply_overclock_profile(&oc_prof);
                        }
                    }
                })
                .ok();
        }

        let active_mode = config.active_profile(on_ac);
        let header_badge = format_header_device_badge(&caps, &machine.product_name, &live.gpu.name);

        let driver_inventory = scan_system_drivers().ok();
        let driver_slot: Arc<Mutex<Option<DriverCheckReport>>> = Arc::new(Mutex::new(None));
        let driver_check_busy = Arc::new(AtomicBool::new(false));
        {
            let existing_inv = driver_inventory.clone();
            let slot_bg = Arc::clone(&driver_slot);
            let busy_bg = Arc::clone(&driver_check_busy);
            busy_bg.store(true, Ordering::SeqCst);
            std::thread::Builder::new()
                .name("mygiga-drivers-cached".into())
                .spawn(move || {
                    if let Ok(rep) = check_driver_updates_cached(existing_inv.as_ref()) {
                        if let Ok(mut g) = slot_bg.lock() {
                            *g = Some(rep);
                        }
                    }
                    busy_bg.store(false, Ordering::SeqCst);
                })
                .ok();
        }

        let startup_status = get_startup_status(AUTOSTART_REG_NAME);
        let gimate_audit_slot = Arc::new(Mutex::new(None));
        let gimate_audit_busy = Arc::new(AtomicBool::new(false));
        Self::spawn_gimate_audit_task(
            Arc::clone(&gimate_audit_slot),
            Arc::clone(&gimate_audit_busy),
        );

        let mut smart_auto = SmartAutoProfile::with_defaults();
        smart_auto.reset(to_hw_fan_mode(active_mode));

        let initial_status = if oc_unclean_recovery {
            tr(
                active_lang,
                "Crash guard: factory stock clocks restored after an unexpected shutdown.",
                "Protection anti-crash : fréquences d'usine restaurées après un arrêt imprévu.",
            )
            .to_string()
        } else {
            let src = if on_ac {
                tr(active_lang, "AC", "Secteur")
            } else {
                tr(active_lang, "Battery", "Batterie")
            };
            match active_lang {
                Language::En => {
                    format!("{} profile active ({src})", active_mode.label(active_lang))
                }
                Language::Fr => format!("Profil {} actif ({src})", active_mode.label(active_lang)),
            }
        };

        if start_minimized {
            hide_main_window_to_tray();
        }

        let updater = UpdaterController::new(config.update_channel, !start_minimized);

        Self {
            hwnd,
            active_tab: initial_tab,
            editing_fan: EditingFanTarget::CpuFan1,
            config,
            cli_theme_override,
            cli_lang_override,
            persist_to_disk: true,
            hw,
            caps,
            caps_slot,
            fallback_model_name: machine.product_name,
            cpu_short_name,
            header_badge,
            startup_status,
            oc_unclean_recovery,
            poller,
            live,
            last_known_ac: on_ac,
            smart_auto,
            boot_epoch: Instant::now(),
            driver_inventory,
            driver_summary_fr: tr(
                active_lang,
                "All signed system drivers verified.",
                "Tous les pilotes système signés sont vérifiés.",
            )
            .to_string(),
            driver_slot,
            driver_check_busy,
            driver_install_progress: Arc::new(Mutex::new(DriverInstallProgress::default())),
            driver_install_done_msg: Arc::new(Mutex::new(None)),
            gimate_audit: None,
            gimate_audit_slot,
            gimate_audit_busy,
            last_ram_freed_mb: None,
            updater,
            status_msg: initial_status,
            status_is_warn: oc_unclean_recovery,
            action_seq: 0,
            hidden_in_tray: start_minimized,
            allow_quit: false,
            tray_rx,
            last_tray_sync: None,
            _instance_guard: instance_guard,
        }
    }

    pub(crate) fn instance_guard(&self) -> Option<&SingleInstanceGuard> {
        self._instance_guard.as_ref()
    }

    pub fn effective_theme_pref(&self) -> ThemePreference {
        self.cli_theme_override.unwrap_or(self.config.theme)
    }

    pub fn resolved_dark_theme(&self) -> bool {
        let system_prefers_dark = !is_windows_light_theme_enabled();
        match self.effective_theme_pref() {
            ThemePreference::Dark => true,
            ThemePreference::Light => false,
            ThemePreference::System => system_prefers_dark,
        }
    }

    pub fn lang(&self) -> Language {
        self.cli_lang_override.unwrap_or(self.config.language)
    }

    pub fn set_language(&mut self, lang: Language) {
        self.cli_lang_override = None;
        self.config.language = lang;
        self.persist_config();
        self.notify_tray_sync_if_needed();
        self.set_status(
            match lang {
                Language::En => "Language switched to English.",
                Language::Fr => "Langue basculée en français.",
            },
            false,
        );
    }

    pub fn set_theme_preference(&mut self, pref: ThemePreference) {
        self.cli_theme_override = None;
        self.config.theme = pref;
        self.persist_config();
        let lang = self.lang();
        self.set_status(
            format!(
                "{}: {}.",
                tr(
                    lang,
                    "Material 3 Espresso theme",
                    "Thème Material 3 Espresso"
                ),
                pref.label(lang)
            ),
            false,
        );
    }

    fn spawn_gimate_audit_task(slot: Arc<Mutex<Option<GimateAudit>>>, busy: Arc<AtomicBool>) {
        if busy.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::Builder::new()
            .name("mygiga-gimate-audit".into())
            .spawn(move || {
                let res = audit_gimate();
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(res);
                }
                busy.store(false, Ordering::SeqCst);
            })
            .ok();
    }

    pub fn refresh_gimate_audit_async(&self) {
        Self::spawn_gimate_audit_task(
            Arc::clone(&self.gimate_audit_slot),
            Arc::clone(&self.gimate_audit_busy),
        );
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_warn: bool) {
        self.status_msg = msg.into();
        self.status_is_warn = is_warn;
        self.action_seq = self.action_seq.saturating_add(1);
    }

    pub fn persist_config(&self) {
        if self.persist_to_disk {
            let _ = self.config.save();
        }
    }

    pub fn tray_sync_params(&self) -> (PerfMode, Option<f32>, Language) {
        let mode = self.config.active_profile(self.live.on_ac);
        (mode, self.live.hw.cpu_temp_c, self.lang())
    }

    pub fn notify_tray_sync_if_needed(&mut self) {
        let mode = self.config.active_profile(self.live.on_ac);
        let rounded_temp = self.live.hw.cpu_temp_c.map(|t| t.round() as i32);
        let lang = self.lang();
        let current = (mode, rounded_temp, lang);
        if self.last_tray_sync != Some(current) {
            self.last_tray_sync = Some(current);
            post_window_message(self.hwnd, WM_APP_TRAY_SYNC);
        }
    }

    pub fn force_tray_sync_message(&mut self) {
        let mode = self.config.active_profile(self.live.on_ac);
        let rounded_temp = self.live.hw.cpu_temp_c.map(|t| t.round() as i32);
        self.last_tray_sync = Some((mode, rounded_temp, self.lang()));
        post_window_message(self.hwnd, WM_APP_TRAY_SYNC);
    }

    pub fn set_window_visible(&mut self, visible: bool) {
        self.hidden_in_tray = !visible;
        self.poller.set_visible(visible);
    }

    pub fn tick(&mut self, window_visible: bool, window_focused: bool) {
        self.process_tray_events();

        let effective_visible = window_visible && !self.hidden_in_tray;
        self.updater
            .tick(effective_visible, window_focused, &self.hw, &self.poller);

        let snap = self.updater.overlay_snapshot();
        if !snap.installing {
            if let Some(err) = snap.last_error {
                let msg = err.message(self.lang());
                if self.status_msg != msg {
                    self.set_status(msg, true);
                }
            }
        }

        if !effective_visible {
            self.poller.set_visible(false);
            return;
        }
        self.poller.set_visible(true);
        self.sync_background_state();
    }

    pub fn process_tray_events(&mut self) {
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
                    post_window_message(self.hwnd, WM_APP_WAKE_SHOW);
                }
                TrayAction::SetMode(mode) => {
                    if self.config.manual_curve.enabled {
                        self.config.manual_curve.enabled = false;
                        let _ = self.hw.stop_manual_fan_curve();
                    }
                    self.select_perf_mode(mode);
                }
                TrayAction::SetRefresh60Hz => self.apply_refresh_60hz(),
                TrayAction::SetRefreshMaxHz => self.apply_refresh_max_hz(),
                TrayAction::Quit => {
                    let _ = self.hw.stop_manual_fan_curve();
                    self.allow_quit = true;
                    self.hidden_in_tray = false;
                    post_window_message(self.hwnd, WM_APP_TRAY_QUIT);
                }
            }
        }
    }

    pub(crate) fn handle_ac_dc_transition(&mut self, on_ac: bool) {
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
        self.force_tray_sync_message();
        self.set_status(msg, !ok);
    }

    pub(crate) fn sync_background_state(&mut self) {
        if let Ok(mut guard) = self.caps_slot.lock() {
            if let Some((fresh_caps, opt_lim)) = guard.take() {
                self.caps = fresh_caps;
                if let Some(lim) = opt_lim {
                    self.config.battery_limit = crate::bridge::from_hw_battery_limit(lim);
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
            self.handle_ac_dc_transition(self.live.on_ac);
        }

        let lang = self.lang();
        if self.config.smart_auto_fan && !self.config.manual_curve.enabled {
            let now_ms = self.boot_epoch.elapsed().as_millis() as u64;
            if let Some(next_fan) = self.smart_auto.evaluate_telemetry(&self.live.hw, now_ms) {
                if self.hw.apply_fan_mode(next_fan).is_ok() {
                    let mapped = crate::bridge::from_hw_fan_mode(next_fan);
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

        self.notify_tray_sync_if_needed();
    }

    pub fn shutdown(&mut self) {
        let _ = self.hw.stop_manual_fan_curve();
        self.allow_quit = true;
        self.poller.shutdown();
        self.hw.shutdown_watchers();
    }
}
