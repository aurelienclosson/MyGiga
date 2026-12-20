//! Domain action handlers for [`MyGigaApp`]: performance presets, manual fan curve EC commits,
//! bounded RTX 5060 / CPU overclocking, online WHQL driver checks & installs, Windows elevated
//! autostart, battery charge limits, and internal display refresh-rate switching.

use crate::app::MyGigaApp;
use crate::bridge::{
    apply_synchronized_mode, build_overclock_profile, to_hw_battery_limit, to_hw_fan_mode,
};
use crate::config::{BatteryLimitChoice, PerfMode, SavedOverclock};
use crate::i18n::{hw_error_text, startup_method_label, tr, Language};
use crate::platform::win32::{autostart_command_line, AUTOSTART_REG_NAME};
use eframe::egui;
use mygigacore::hw::ManualFanCurveConfig;
use mygigacore::perf::{
    apply_overclock_profile, check_driver_updates, download_and_install_driver, get_startup_status,
    reset_overclock_to_stock, set_elevated_startup_task, set_max_hz, set_min_hz, set_refresh_rate,
    DriverInstallProgress, DriverUpdateCandidate,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl MyGigaApp {
    pub fn select_perf_mode(&mut self, ctx: &egui::Context, mode: PerfMode) {
        let on_ac = self.live.on_ac;
        let lang = self.lang();
        self.config.set_active_profile(on_ac, mode);
        self.smart_auto.reset(to_hw_fan_mode(mode));
        let (ok, msg) = apply_synchronized_mode(&self.hw, mode, on_ac, lang);
        self.set_status(msg, !ok);
        self.persist_config();
        self.sync_window_and_tray_icons(ctx, mode);
        self.poller.request_immediate_refresh();
    }

    pub fn apply_manual_curve_state(&mut self, hw_curve: ManualFanCurveConfig) {
        let lang = self.lang();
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
                        tr(
                            lang,
                            "Manual fan curve enabled (real-time EC control).",
                            "Courbe de ventilation manuelle activée (contrôle EC temps réel).",
                        )
                    } else {
                        tr(
                            lang,
                            "Manual fan curve stopped: automatic firmware control restored.",
                            "Courbe manuelle arrêtée : régulation automatique du firmware restaurée.",
                        )
                    },
                    false,
                );
                self.poller.request_immediate_refresh();
            }
            Err(e) => {
                self.set_status(
                    format!(
                        "{}: {}",
                        tr(lang, "Manual fan curve", "Courbe manuelle"),
                        hw_error_text(lang, &e)
                    ),
                    true,
                );
            }
        }
    }

    pub fn apply_current_overclock(&mut self) {
        let on_ac = self.live.on_ac;
        let lang = self.lang();
        let (boost, epp) = self.config.active_cpu_tuning(on_ac);
        let profile = build_overclock_profile(&self.config.overclock, boost, epp, on_ac);
        self.persist_config();
        match apply_overclock_profile(&profile) {
            Ok(rep) => {
                self.oc_unclean_recovery = false;
                let has_warn = !rep.warnings.is_empty() && !rep.gpu_applied;
                let msg = match lang {
                    Language::En => {
                        if has_warn {
                            format!("Overclock partially applied: {}", rep.warnings.join(" • "))
                        } else {
                            "Overclocking & CPU tuning profile applied.".to_string()
                        }
                    }
                    Language::Fr => rep.summary_fr,
                };
                self.set_status(msg, has_warn);
                self.poller.request_immediate_refresh();
            }
            Err(e) => {
                self.set_status(format!("Overclocking: {e}"), true);
            }
        }
    }

    pub fn reset_overclock_stock(&mut self) {
        let lang = self.lang();
        self.config.overclock = SavedOverclock::default();
        self.oc_unclean_recovery = false;
        self.persist_config();
        match reset_overclock_to_stock() {
            Ok(rep) => {
                let msg = match lang {
                    Language::En => "Factory stock clocks restored (0 MHz offsets).".to_string(),
                    Language::Fr => rep.summary_fr,
                };
                self.set_status(msg, false);
                self.poller.request_immediate_refresh();
            }
            Err(e) => {
                self.set_status(
                    format!(
                        "{}: {e}",
                        tr(lang, "Stock reset failed", "Réinitialisation stock")
                    ),
                    true,
                );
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
        let lang = self.lang();
        self.set_status(
            tr(
                lang,
                "Checking Windows Update WHQL & vendor driver catalogs online...",
                "Vérification en ligne des pilotes Windows Update WHQL & constructeurs...",
            ),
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
        let lang = self.lang();
        if let Ok(mut p) = self.driver_install_progress.lock() {
            *p = DriverInstallProgress::default();
            p.driver_name = candidate.device_name.clone();
            p.status_fr = match lang {
                Language::En => format!("Preparing {}...", candidate.device_name),
                Language::Fr => format!("Préparation de {}...", candidate.device_name),
            };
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
                    Ok(Err(err)) => (
                        format!(
                            "{}: {err}",
                            tr(lang, "Driver installation", "Installation pilote")
                        ),
                        true,
                    ),
                    Err(_) => (
                        tr(
                            lang,
                            "Internal driver installation thread error.",
                            "Erreur interne du thread d'installation pilote.",
                        )
                        .to_string(),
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
        let lang = self.lang();
        let res = autostart_command_line().and_then(|cmd| {
            set_elevated_startup_task(AUTOSTART_REG_NAME, &cmd, enabled)
                .map_err(|e| anyhow::anyhow!(e.to_string()))
        });
        match res {
            Ok(method) => {
                self.startup_status = get_startup_status(AUTOSTART_REG_NAME);
                self.set_status(
                    if enabled {
                        format!(
                            "{}: {}.",
                            tr(lang, "Windows startup enabled", "Démarrage Windows activé"),
                            startup_method_label(lang, method)
                        )
                    } else {
                        tr(
                            lang,
                            "Windows automatic startup disabled.",
                            "Démarrage automatique avec Windows désactivé.",
                        )
                        .to_string()
                    },
                    false,
                );
            }
            Err(e) => self.set_status(
                format!("{}: {e}", tr(lang, "Windows startup", "Démarrage Windows")),
                true,
            ),
        }
    }

    pub fn apply_battery_limit_choice(&mut self, lim: BatteryLimitChoice) {
        let lang = self.lang();
        self.config.battery_limit = lim;
        self.persist_config();
        match self.hw.set_battery_charge_limit(to_hw_battery_limit(lim)) {
            Ok(()) => self.set_status(
                format!(
                    "{}: {}.",
                    tr(
                        lang,
                        "Battery charge limit set to",
                        "Seuil de charge batterie réglé sur"
                    ),
                    lim.label(lang)
                ),
                false,
            ),
            Err(e) => self.set_status(hw_error_text(lang, &e), true),
        }
    }

    pub fn apply_refresh_60hz(&mut self) {
        let lang = self.lang();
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
                    format!(
                        "{} {} Hz.",
                        tr(
                            lang,
                            "Display refresh rate set to",
                            "Fréquence d'écran passée à"
                        ),
                        info.current_hz
                    ),
                    false,
                );
                self.live.display = Some(info);
            }
            Err(e) => self.set_status(
                format!(
                    "{}: {e}",
                    tr(lang, "Failed to switch to 60 Hz", "Échec passage 60 Hz")
                ),
                true,
            ),
        }
    }

    pub fn apply_refresh_max_hz(&mut self) {
        let lang = self.lang();
        match set_max_hz() {
            Ok(info) => {
                if self.live.on_ac {
                    self.config.prefer_max_hz_on_ac = true;
                    self.persist_config();
                }
                self.set_status(
                    format!(
                        "{}: {} Hz.",
                        tr(
                            lang,
                            "Maximum refresh rate enabled",
                            "Fréquence maximale activée"
                        ),
                        info.current_hz
                    ),
                    false,
                );
                self.live.display = Some(info);
            }
            Err(e) => self.set_status(
                format!(
                    "{}: {e}",
                    tr(lang, "Failed to switch to Max Hz", "Échec passage Max Hz")
                ),
                true,
            ),
        }
    }
}
