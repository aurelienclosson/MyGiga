//! Reactive Zero-Trust Auto-Updater UI controller & non-intrusive smart polling scheduler.
//!
//! Implements Seaow UX parity:
//! - Silent automatic check `3 s` after launch
//! - Periodic check every `5 minutes` strictly while the main window is visible
//! - Check on foreground focus return (`focus`), visibility restore from tray/minimize, or network
//!   reconnection, gated by a `60 s` minimum throttle between automatic checks
//! - Manual `"Vérifier les mises à jour"` action displaying live French status
//! - Automatic `autoInstallOnDue` execution when a snooze deadline expires while running

use super::client::{update_check, update_install, InstallStage, UpdateInstallEvent};
use super::postpone::{current_unix_ms, PostponeDisposition, PostponeMode, PostponeRecord};
use super::{AvailableUpdate, ParsedSemVer, ReleaseChannel, UpdateError};
use crate::bridge::SensorPoller;
use crate::i18n::Language;
use eframe::egui;
use mygigacore::hw::HardwareController;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const STARTUP_CHECK_DELAY: Duration = Duration::from_secs(3);
const PERIODIC_VISIBLE_INTERVAL: Duration = Duration::from_secs(5 * 60);
const AUTO_CHECK_MIN_THROTTLE: Duration = Duration::from_secs(60);
const NETWORK_PROBE_INTERVAL: Duration = Duration::from_secs(4);

#[link(name = "wininet")]
extern "system" {
    fn InternetGetConnectedState(lpdw_flags: *mut u32, dw_reserved: u32) -> i32;
}

fn is_system_network_online() -> bool {
    let mut flags = 0u32;
    unsafe { InternetGetConnectedState(&mut flags, 0) != 0 }
}

#[derive(Debug, Clone)]
pub enum CheckStatusBadge {
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Error(UpdateError),
}

impl CheckStatusBadge {
    pub fn summary(&self, lang: Language) -> String {
        let cur = ParsedSemVer::current_compiled();
        match (lang, self) {
            (Language::En, Self::Idle) => format!("Verified channel • v{cur}"),
            (Language::En, Self::Checking) => "Checking…".to_string(),
            (Language::En, Self::UpToDate) => format!("Up to date (v{cur})"),
            (Language::En, Self::Available(v)) => format!("Update v{v} available"),
            (Language::Fr, Self::Idle) => format!("Canal vérifié • v{cur}"),
            (Language::Fr, Self::Checking) => "Vérification…".to_string(),
            (Language::Fr, Self::UpToDate) => format!("À jour (v{cur})"),
            (Language::Fr, Self::Available(v)) => format!("Mise à jour v{v} disponible"),
            (_, Self::Error(err)) => err.message(lang),
        }
    }
}

#[derive(Debug, Clone)]
pub struct InstallOverlayState {
    pub installing: bool,
    pub stage: InstallStage,
    pub got_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub target_version: String,
    pub last_error: Option<UpdateError>,
}

impl Default for InstallOverlayState {
    fn default() -> Self {
        Self {
            installing: false,
            stage: InstallStage::Preparing,
            got_bytes: 0,
            total_bytes: 0,
            percent: 0,
            target_version: String::new(),
            last_error: None,
        }
    }
}

struct CheckCompletion {
    manual: bool,
    result: Result<Option<AvailableUpdate>, UpdateError>,
}

pub struct UpdaterController {
    pub channel: ReleaseChannel,
    pub status: CheckStatusBadge,
    pub available: Option<AvailableUpdate>,
    pub dialog_open: bool,
    pub selected_postpone: PostponeMode,
    pub auto_install_on_due: bool,
    pub postpone_record: Option<PostponeRecord>,

    boot_instant: Instant,
    initial_check_fired: bool,
    last_auto_check_at: Option<Instant>,
    last_net_probe_at: Instant,
    was_online: bool,
    was_visible: bool,
    was_focused: bool,

    check_busy: Arc<AtomicBool>,
    check_slot: Arc<Mutex<Option<CheckCompletion>>>,
    install_state: Arc<Mutex<InstallOverlayState>>,
}

impl UpdaterController {
    pub fn new(configured_channel: ReleaseChannel, initially_visible: bool) -> Self {
        let channel = ReleaseChannel::resolve_active(configured_channel);
        let postpone_record = PostponeRecord::load_default();
        let (selected_postpone, auto_install_on_due) = match &postpone_record {
            Some(rec) => (rec.mode, rec.auto_install_on_due),
            None => (PostponeMode::Hours1, false),
        };

        Self {
            channel,
            status: CheckStatusBadge::Idle,
            available: None,
            dialog_open: false,
            selected_postpone,
            auto_install_on_due,
            postpone_record,
            boot_instant: Instant::now(),
            initial_check_fired: false,
            last_auto_check_at: None,
            last_net_probe_at: Instant::now(),
            was_online: is_system_network_online(),
            was_visible: initially_visible,
            was_focused: initially_visible,
            check_busy: Arc::new(AtomicBool::new(false)),
            check_slot: Arc::new(Mutex::new(None)),
            install_state: Arc::new(Mutex::new(InstallOverlayState::default())),
        }
    }

    pub fn is_checking(&self) -> bool {
        self.check_busy.load(Ordering::Relaxed)
    }

    pub fn overlay_snapshot(&self) -> InstallOverlayState {
        self.install_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn is_installing(&self) -> bool {
        self.install_state
            .lock()
            .map(|g| g.installing)
            .unwrap_or(false)
    }

    /// Drives smart polling, check result ingestion, and `autoInstallOnDue` deadline triggers.
    pub fn tick(
        &mut self,
        ctx: &egui::Context,
        window_visible: bool,
        hw: &HardwareController,
        poller: &SensorPoller,
    ) {
        self.ingest_completed_check();

        if self.is_installing() {
            ctx.request_repaint_after(Duration::from_millis(16));
            return;
        }

        // Check if an active postpone record with `autoInstallOnDue` has reached its deadline.
        if let (Some(avail), Some(rec)) = (self.available.clone(), self.postpone_record.clone()) {
            match rec.evaluate(&avail.version, current_unix_ms()) {
                PostponeDisposition::AutoInstallNow => {
                    self.postpone_record = None;
                    PostponeRecord::clear_default();
                    self.start_install(ctx, hw, poller);
                    return;
                }
                PostponeDisposition::PromptUser {
                    invalidated_record: true,
                } => {
                    self.postpone_record = None;
                    PostponeRecord::clear_default();
                    if window_visible {
                        self.dialog_open = true;
                    }
                }
                _ => {}
            }
        }

        let now = Instant::now();

        // 1. Silent automatic check 3 seconds after startup.
        if !self.initial_check_fired {
            let elapsed = now.saturating_duration_since(self.boot_instant);
            if elapsed >= STARTUP_CHECK_DELAY {
                self.initial_check_fired = true;
                self.trigger_check(ctx, false);
            } else {
                ctx.request_repaint_after(STARTUP_CHECK_DELAY - elapsed);
            }
        }

        let focused = window_visible && ctx.input(|i| i.focused);
        let regained_visibility = window_visible && !self.was_visible;
        let regained_focus = focused && !self.was_focused;
        self.was_visible = window_visible;
        self.was_focused = focused;

        let mut regained_online = false;
        if now.saturating_duration_since(self.last_net_probe_at) >= NETWORK_PROBE_INTERVAL {
            self.last_net_probe_at = now;
            let online_now = is_system_network_online();
            if online_now && !self.was_online {
                regained_online = true;
            }
            self.was_online = online_now;
        }

        if !self.initial_check_fired || !window_visible {
            if regained_online && self.initial_check_fired {
                self.notify_network_online(ctx);
            }
            return;
        }

        let throttle_ok = self
            .last_auto_check_at
            .map(|last| now.saturating_duration_since(last) >= AUTO_CHECK_MIN_THROTTLE)
            .unwrap_or(true);

        // 2. Foreground focus, wake/restore, or network reconnection check (throttled to 60s min).
        if (regained_visibility || regained_focus || regained_online) && throttle_ok {
            self.trigger_check(ctx, false);
            return;
        }

        // 3. Periodic check every 5 minutes strictly while window is visible.
        let periodic_due = self
            .last_auto_check_at
            .map(|last| now.saturating_duration_since(last) >= PERIODIC_VISIBLE_INTERVAL)
            .unwrap_or(true);
        if periodic_due && throttle_ok {
            self.trigger_check(ctx, false);
        }
    }

    /// Manual `"Vérifier les mises à jour"` button handler (bypasses auto-throttle and snooze).
    pub fn check_now_manual(&mut self, ctx: &egui::Context) {
        self.trigger_check(ctx, true);
    }

    ///Notifies the updater of a network reconnection event, triggering a throttled (`60 s`) check.
    pub fn notify_network_online(&mut self, ctx: &egui::Context) {
        let throttle_ok = self
            .last_auto_check_at
            .map(|last| Instant::now().saturating_duration_since(last) >= AUTO_CHECK_MIN_THROTTLE)
            .unwrap_or(true);
        if throttle_ok {
            self.trigger_check(ctx, false);
        }
    }

    fn trigger_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.is_installing() || self.check_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        if !manual {
            self.last_auto_check_at = Some(Instant::now());
        } else {
            self.status = CheckStatusBadge::Checking;
        }

        let channel = self.channel;
        let slot = Arc::clone(&self.check_slot);
        let busy = Arc::clone(&self.check_busy);
        let ctx_bg = ctx.clone();

        std::thread::Builder::new()
            .name("mygiga-update-check".into())
            .spawn(move || {
                let result = update_check(channel);
                if let Ok(mut g) = slot.lock() {
                    *g = Some(CheckCompletion { manual, result });
                }
                busy.store(false, Ordering::SeqCst);
                ctx_bg.request_repaint();
            })
            .ok();
    }

    fn ingest_completed_check(&mut self) {
        let completed = self.check_slot.lock().ok().and_then(|mut g| g.take());
        let Some(done) = completed else {
            return;
        };

        match done.result {
            Ok(Some(update)) => {
                let ver = update.version.clone();
                self.status = CheckStatusBadge::Available(ver.clone());
                self.available = Some(update);

                if done.manual {
                    self.dialog_open = true;
                } else if let Some(ref rec) = self.postpone_record {
                    match rec.evaluate(&ver, current_unix_ms()) {
                        PostponeDisposition::PromptUser { invalidated_record } => {
                            if invalidated_record {
                                self.postpone_record = None;
                                PostponeRecord::clear_default();
                            }
                            self.dialog_open = true;
                        }
                        PostponeDisposition::Suppressed => {}
                        PostponeDisposition::AutoInstallNow => {
                            // Handled immediately in `tick()` with access to `hw` and `poller`.
                        }
                    }
                } else {
                    self.dialog_open = true;
                }
            }
            Ok(None) => {
                self.available = None;
                self.dialog_open = false;
                self.status = CheckStatusBadge::UpToDate;
            }
            Err(err_msg) => {
                if done.manual || matches!(self.status, CheckStatusBadge::Idle) {
                    self.status = CheckStatusBadge::Error(err_msg);
                }
            }
        }
    }

    /// Persists the user's selected postpone choice (`1h / 4h / 8h / 24h / never` + `autoInstallOnDue`)
    /// and closes `UpdateDialog`.
    pub fn apply_postpone(&mut self) {
        if let Some(ref avail) = self.available {
            let rec = PostponeRecord::new(
                avail.version.clone(),
                self.selected_postpone,
                self.auto_install_on_due,
                current_unix_ms(),
            );
            rec.save_default();
            self.postpone_record = Some(rec);
        }
        self.dialog_open = false;
    }

    /// Launches the fullscreen `UpdateScreen` and performs verified download + atomic installation.
    pub fn start_install(
        &mut self,
        ctx: &egui::Context,
        hw: &HardwareController,
        poller: &SensorPoller,
    ) {
        let Some(update) = self.available.clone() else {
            return;
        };

        {
            let Ok(mut st) = self.install_state.lock() else {
                return;
            };
            if st.installing {
                return;
            }
            *st = InstallOverlayState {
                installing: true,
                stage: InstallStage::Preparing,
                got_bytes: 0,
                total_bytes: 0,
                percent: 0,
                target_version: update.version.clone(),
                last_error: None,
            };
        }

        self.dialog_open = false;
        let channel = self.channel;
        let state_arc = Arc::clone(&self.install_state);
        let hw_clone = hw.clone();
        let poller_ctrl = poller.shutdown_handle();
        let ctx_bg = ctx.clone();

        std::thread::Builder::new()
            .name("mygiga-update-install".into())
            .spawn(move || {
                let state_events = Arc::clone(&state_arc);
                let ctx_events = ctx_bg.clone();
                let res = update_install(
                    &update,
                    channel,
                    move || {
                        poller_ctrl();
                        hw_clone.shutdown_watchers();
                    },
                    move |evt| {
                        if let Ok(mut g) = state_events.lock() {
                            match evt {
                                UpdateInstallEvent::Stage { stage } => {
                                    g.stage = stage;
                                }
                                UpdateInstallEvent::Progress {
                                    got,
                                    total,
                                    percent,
                                } => {
                                    g.got_bytes = got;
                                    g.total_bytes = total;
                                    g.percent = percent;
                                }
                            }
                        }
                        ctx_events.request_repaint();
                    },
                );

                if let Err(err) = res {
                    if let Ok(mut g) = state_arc.lock() {
                        g.installing = false;
                        g.last_error = Some(err);
                    }
                    ctx_bg.request_repaint();
                }
            })
            .ok();
    }
}
