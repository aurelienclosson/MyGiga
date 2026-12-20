//! Core state & domain actions (`MyGigaApp`) for **MyGiga v2.0**.
//!
//! Owns application initialization, persistent configuration loading, iGPU renderer & Minisign
//! verification state, hardware profile/curve/overclock/driver/startup actions, and the 0%-idle
//! `eframe::App` update loop (delegating Material 3 Design Kit window chrome to `crate::shell`).

use crate::bridge::{
    apply_synchronized_mode, build_overclock_profile, format_header_device_badge, from_perf_boost,
    to_hw_battery_limit, to_hw_fan_mode, to_hw_keyboard_config, to_hw_manual_curve,
    LiveTelemetrySnapshot, SensorPoller,
};
use crate::config::{
    AppConfig, BatteryLimitChoice, NavTab, PerfMode, SavedOverclock, ThemePreference,
};
use crate::fan_canvas::EditingFanTarget;
use crate::m3_tokens::{install_m3_fonts, M3Palette};
use crate::theme::{apply_m3_palette, load_official_logo_texture, load_window_icon_rgba};
use crate::tray::{TrayAction, TrayController};
use crate::win32::{
    autostart_command_line, hide_main_window_to_tray, read_machine_identity, SingleInstanceGuard,
    AUTOSTART_REG_NAME,
};
use a16_hw::{
    BatteryChargeLimit, BatteryLimitSupport, HardwareCapabilities, HardwareController,
    ManualFanCurveConfig, SmartAutoProfile,
};
use a16_perf::{
    acknowledge_oc_crash_recovery, apply_overclock_profile, audit_gimate, check_driver_updates,
    check_driver_updates_cached, check_oc_boot_safety, download_and_install_driver,
    get_startup_status, reset_overclock_to_stock, scan_system_drivers, set_elevated_startup_task,
    set_max_hz, set_min_hz, set_refresh_rate, DriverCheckReport, DriverInstallProgress,
    DriverInventory, DriverUpdateCandidate, GimateAudit, StartupStatus,
};
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

pub struct MyGigaApp {
    pub active_tab: NavTab,
    pub editing_fan: EditingFanTarget,
    pub config: AppConfig,
    pub(crate) cli_theme_override: Option<ThemePreference>,
    pub palette: M3Palette,
    pub(crate) logo_texture: egui::TextureHandle,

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

    pub status_msg: String,
    pub status_is_warn: bool,

    pub(crate) hidden_in_tray: bool,
    pub(crate) allow_quit: bool,

    pub(crate) tray: Option<TrayController>,
    pub(crate) tray_rx: Option<Receiver<TrayAction>>,
    _instance_guard: Option<SingleInstanceGuard>,
}

impl MyGigaApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        start_minimized: bool,
        initial_tab: NavTab,
        cli_theme_override: Option<ThemePreference>,
        instance_guard: Option<SingleInstanceGuard>,
    ) -> Self {
        install_m3_fonts(&cc.egui_ctx);

        let config_exists = AppConfig::exists_on_disk();
        let mut config = AppConfig::load();
        let effective_pref = cli_theme_override.unwrap_or(config.theme);
        let palette = M3Palette::resolve(effective_pref);
        apply_m3_palette(&cc.egui_ctx, &palette);
        let logo_texture = load_official_logo_texture(&cc.egui_ctx);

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
            let ctx_bg = cc.egui_ctx.clone();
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
                    ctx_bg.request_repaint();
                })
                .ok();
        }

        let poller = SensorPoller::start(hw.clone(), !start_minimized, cc.egui_ctx.clone());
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
                        let _ = apply_synchronized_mode(&hw_init, mode, on_ac);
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
        let max_hz = live.display.as_ref().map(|d| d.max_hz).unwrap_or(165);

        let (tray, tray_rx) = match TrayController::new(active_mode, max_hz, cc.egui_ctx.clone()) {
            Ok((ctrl, rx, tx)) => {
                if let Some(ref guard) = instance_guard {
                    let ctx_wake = cc.egui_ctx.clone();
                    guard.spawn_wakeup_listener(move || {
                        let _ = tx.send(TrayAction::ShowWindow);
                        ctx_wake.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx_wake.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx_wake.send_viewport_cmd(egui::ViewportCommand::Focus);
                        ctx_wake.request_repaint();
                    });
                }
                (Some(ctrl), Some(rx))
            }
            Err(_) => (None, None),
        };

        let header_badge = format_header_device_badge(&caps, &machine.product_name, &live.gpu.name);

        let driver_inventory = scan_system_drivers().ok();
        let driver_slot: Arc<Mutex<Option<DriverCheckReport>>> = Arc::new(Mutex::new(None));
        let driver_check_busy = Arc::new(AtomicBool::new(false));
        {
            let existing_inv = driver_inventory.clone();
            let slot_bg = Arc::clone(&driver_slot);
            let busy_bg = Arc::clone(&driver_check_busy);
            let ctx_bg = cc.egui_ctx.clone();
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
                    ctx_bg.request_repaint();
                })
                .ok();
        }

        let startup_status = get_startup_status(AUTOSTART_REG_NAME);
        let gimate_audit_slot = Arc::new(Mutex::new(None));
        let gimate_audit_busy = Arc::new(AtomicBool::new(false));
        Self::spawn_gimate_audit_task(
            Arc::clone(&gimate_audit_slot),
            Arc::clone(&gimate_audit_busy),
            cc.egui_ctx.clone(),
        );

        let mut smart_auto = SmartAutoProfile::with_defaults();
        smart_auto.reset(to_hw_fan_mode(active_mode));

        let initial_status = if oc_unclean_recovery {
            "Protection anti-crash : fréquences d'usine restaurées après un arrêt imprévu."
                .to_string()
        } else {
            format!(
                "Profil {} actif ({})",
                active_mode.label_fr(),
                if on_ac { "Secteur" } else { "Batterie" }
            )
        };

        if start_minimized {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(false));
            hide_main_window_to_tray();
        }

        Self {
            active_tab: initial_tab,
            editing_fan: EditingFanTarget::CpuFan1,
            config,
            cli_theme_override,
            palette,
            logo_texture,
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
            driver_summary_fr: "Tous les pilotes système signés sont vérifiés.".to_string(),
            driver_slot,
            driver_check_busy,
            driver_install_progress: Arc::new(Mutex::new(DriverInstallProgress::default())),
            driver_install_done_msg: Arc::new(Mutex::new(None)),
            gimate_audit: None,
            gimate_audit_slot,
            gimate_audit_busy,
            last_ram_freed_mb: None,
            status_msg: initial_status,
            status_is_warn: oc_unclean_recovery,
            hidden_in_tray: start_minimized,
            allow_quit: false,
            tray,
            tray_rx,
            _instance_guard: instance_guard,
        }
    }

    pub fn effective_theme_pref(&self) -> ThemePreference {
        self.cli_theme_override.unwrap_or(self.config.theme)
    }

    pub fn set_theme_preference(&mut self, ctx: &egui::Context, pref: ThemePreference) {
        self.cli_theme_override = None;
        self.config.theme = pref;
        self.palette = M3Palette::resolve(pref);
        apply_m3_palette(ctx, &self.palette);
        self.persist_config();
        self.set_status(
            format!("Thème Material 3 Espresso : {}.", pref.label_fr()),
            false,
        );
    }

    fn spawn_gimate_audit_task(
        slot: Arc<Mutex<Option<GimateAudit>>>,
        busy: Arc<AtomicBool>,
        ctx: egui::Context,
    ) {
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
                ctx.request_repaint();
            })
            .ok();
    }

    pub fn refresh_gimate_audit_async(&self, ctx: &egui::Context) {
        Self::spawn_gimate_audit_task(
            Arc::clone(&self.gimate_audit_slot),
            Arc::clone(&self.gimate_audit_busy),
            ctx.clone(),
        );
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_warn: bool) {
        self.status_msg = msg.into();
        self.status_is_warn = is_warn;
    }

    pub fn persist_config(&self) {
        let _ = self.config.save();
    }

    pub fn sync_window_and_tray_icons(&mut self, ctx: &egui::Context, mode: PerfMode) {
        let (rgba, w, h) = load_window_icon_rgba();
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(
            egui::IconData {
                rgba,
                width: w,
                height: h,
            },
        ))));
        if let Some(ref mut tray) = self.tray {
            tray.sync_mode(mode, self.live.hw.cpu_temp_c);
        }
    }

    pub fn select_perf_mode(&mut self, ctx: &egui::Context, mode: PerfMode) {
        let on_ac = self.live.on_ac;
        self.config.set_active_profile(on_ac, mode);
        self.smart_auto.reset(to_hw_fan_mode(mode));
        let (ok, msg) = apply_synchronized_mode(&self.hw, mode, on_ac);
        self.set_status(msg, !ok);
        self.persist_config();
        self.sync_window_and_tray_icons(ctx, mode);
        self.poller.request_immediate_refresh();
    }

    pub fn apply_manual_curve_state(&mut self, hw_curve: ManualFanCurveConfig) {
        let res = if hw_curve.enabled {
            if self.hw.is_manual_fan_curve_active() {
                self.hw.update_manual_fan_curve(hw_curve).map(|_| ())
            } else {
                self.hw.start_manual_fan_curve(hw_curve).map(|_| ())
            }
        } else {
            self.hw.stop_manual_fan_curve()
        };

        match res {
            Ok(()) => {
                self.set_status(
                    if self.config.manual_curve.enabled {
                        "Courbe de ventilation manuelle activée (contrôle EC temps réel)."
                    } else {
                        "Courbe manuelle arrêtée : régulation automatique du firmware restaurée."
                    },
                    false,
                );
                self.poller.request_immediate_refresh();
            }
            Err(e) => {
                self.set_status(format!("Courbe manuelle : {}", e.message_fr()), true);
            }
        }
    }

    pub fn apply_current_overclock(&mut self) {
        let on_ac = self.live.on_ac;
        let (boost, epp) = self.config.active_cpu_tuning(on_ac);
        let profile = build_overclock_profile(&self.config.overclock, boost, epp, on_ac);
        self.persist_config();
        match apply_overclock_profile(&profile) {
            Ok(rep) => {
                self.oc_unclean_recovery = false;
                let has_warn = !rep.warnings.is_empty() && !rep.gpu_applied;
                self.set_status(rep.summary_fr, has_warn);
                self.poller.request_immediate_refresh();
            }
            Err(e) => {
                self.set_status(format!("Overclocking : {e}"), true);
            }
        }
    }

    pub fn reset_overclock_stock(&mut self) {
        self.config.overclock = SavedOverclock::default();
        self.oc_unclean_recovery = false;
        self.persist_config();
        match reset_overclock_to_stock() {
            Ok(rep) => {
                self.set_status(rep.summary_fr, false);
                self.poller.request_immediate_refresh();
            }
            Err(e) => {
                self.set_status(format!("Réinitialisation stock : {e}"), true);
            }
        }
    }

    pub fn trigger_online_driver_check(&mut self, ctx: &egui::Context) {
        if self.driver_check_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let existing = self.driver_inventory.clone();
        let slot = Arc::clone(&self.driver_slot);
        let busy = Arc::clone(&self.driver_check_busy);
        let ctx_bg = ctx.clone();
        self.set_status(
            "Vérification en ligne des pilotes Windows Update WHQL & constructeurs...",
            false,
        );

        std::thread::Builder::new()
            .name("mygiga-drivers-online".into())
            .spawn(move || {
                if let Ok(rep) = check_driver_updates(existing.as_ref()) {
                    if let Ok(mut g) = slot.lock() {
                        *g = Some(rep);
                    }
                }
                busy.store(false, Ordering::SeqCst);
                ctx_bg.request_repaint();
            })
            .ok();
    }

    pub fn start_driver_install(&mut self, candidate: DriverUpdateCandidate, ctx: &egui::Context) {
        if let Ok(mut p) = self.driver_install_progress.lock() {
            *p = DriverInstallProgress::default();
            p.driver_name = candidate.device_name.clone();
            p.status_fr = format!("Préparation de {}...", candidate.device_name);
        }
        let prog_arc = Arc::clone(&self.driver_install_progress);
        let done_slot = Arc::clone(&self.driver_install_done_msg);
        let ctx_bg = ctx.clone();

        std::thread::Builder::new()
            .name("mygiga-driver-installer".into())
            .spawn(move || {
                let handle = download_and_install_driver(candidate, prog_arc);
                let outcome = match handle.join() {
                    Ok(Ok(res)) => (res.message_fr, !res.success),
                    Ok(Err(err)) => (format!("Installation pilote : {err}"), true),
                    Err(_) => (
                        "Erreur interne du thread d'installation pilote.".to_string(),
                        true,
                    ),
                };
                if let Ok(mut g) = done_slot.lock() {
                    *g = Some(outcome);
                }
                ctx_bg.request_repaint();
            })
            .ok();
    }

    pub fn toggle_windows_startup(&mut self, enabled: bool) {
        let res = autostart_command_line().and_then(|cmd| {
            set_elevated_startup_task(AUTOSTART_REG_NAME, &cmd, enabled)
                .map_err(|e| anyhow::anyhow!(e.to_string()))
        });
        match res {
            Ok(method) => {
                self.startup_status = get_startup_status(AUTOSTART_REG_NAME);
                self.set_status(
                    if enabled {
                        format!("Démarrage Windows activé : {}.", method.label_fr())
                    } else {
                        "Démarrage automatique avec Windows désactivé.".to_string()
                    },
                    false,
                );
            }
            Err(e) => self.set_status(format!("Démarrage Windows : {e}"), true),
        }
    }

    pub fn apply_battery_limit_choice(&mut self, lim: BatteryLimitChoice) {
        self.config.battery_limit = lim;
        self.persist_config();
        match self.hw.set_battery_charge_limit(to_hw_battery_limit(lim)) {
            Ok(()) => self.set_status(
                format!("Seuil de charge batterie réglé sur {}.", lim.label_fr()),
                false,
            ),
            Err(e) => self.set_status(e.message_fr(), true),
        }
    }

    pub fn apply_refresh_60hz(&mut self) {
        let res = if let Some(ref d) = self.live.display {
            if d.supported_hz.contains(&60) {
                set_refresh_rate(60)
            } else {
                set_min_hz()
            }
        } else {
            set_refresh_rate(60).or_else(|_| set_min_hz())
        };

        match res {
            Ok(info) => {
                if self.live.on_ac {
                    self.config.prefer_max_hz_on_ac = false;
                    self.persist_config();
                }
                self.set_status(
                    format!("Fréquence d'écran passée à {} Hz.", info.current_hz),
                    false,
                );
                self.live.display = Some(info);
            }
            Err(e) => self.set_status(format!("Échec passage 60 Hz : {e}"), true),
        }
    }

    pub fn apply_refresh_max_hz(&mut self) {
        match set_max_hz() {
            Ok(info) => {
                if self.live.on_ac {
                    self.config.prefer_max_hz_on_ac = true;
                    self.persist_config();
                }
                self.set_status(
                    format!("Fréquence maximale activée : {} Hz.", info.current_hz),
                    false,
                );
                self.live.display = Some(info);
            }
            Err(e) => self.set_status(format!("Échec passage Max Hz : {e}"), true),
        }
    }
}

impl eframe::App for MyGigaApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::from(self.palette.surface).to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_tray_events(ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hidden_in_tray = true;
            self.poller.set_visible(false);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            hide_main_window_to_tray();
            return;
        }

        let is_minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        if self.hidden_in_tray || is_minimized {
            self.poller.set_visible(false);
            return;
        }
        self.poller.set_visible(true);

        self.sync_background_state(ctx);
        self.render_nav_rail(ctx);
        self.render_top_app_bar(ctx);
        self.render_central_content(ctx);

        ctx.request_repaint_after(Duration::from_secs(2));
    }
}
