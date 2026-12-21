//! Domain action dispatcher (`DesktopAction`) for [`MyGigaApp`].
//!
//! Routes tagged JSON commands from Flutter (`mygiga_desktop_dispatch`) into state mutations
//! and hardware/system handlers implemented in [`handlers`].

mod handlers;

use crate::app::MyGigaApp;
use crate::bridge::{from_hw_manual_curve, to_hw_fan_mode, to_hw_manual_curve};
use crate::config::{
    sanitize_curve_points, BatteryLimitChoice, CpuBoostChoice, EditingFanTarget,
    FanCurvePresetChoice, KbEffectChoice, NavTab, PerfMode, ThemePreference,
};
use crate::i18n::{tr, Language};
use crate::platform::win32::{open_official_https_url, post_window_message, WM_APP_TRAY_QUIT};
use crate::updater::postpone::PostponeMode;
use mygigacore::perf::DriverUpdateCandidate;
use serde::{Deserialize, Serialize};

/// Target selector for the Cooling view's 3-segment target bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManualCurveTarget {
    Linked,
    CpuFan1,
    GpuFan2,
}

/// Tagged JSON action contract dispatched from Flutter via `mygiga_desktop_dispatch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DesktopAction {
    SetTab {
        tab: NavTab,
    },
    SetLanguage {
        language: Language,
    },
    ToggleLanguage,
    SetTheme {
        theme: ThemePreference,
    },
    CycleTheme,
    SelectPerfMode {
        mode: PerfMode,
    },
    SetSmartAutoFan {
        enabled: bool,
    },
    SetRefresh60Hz,
    SetRefreshMaxHz,
    SetAuto60HzOnBattery {
        enabled: bool,
    },
    SetBatteryLimit {
        limit: BatteryLimitChoice,
    },
    SetManualCurveEnabled {
        enabled: bool,
    },
    SetManualCurveTarget {
        target: ManualCurveTarget,
    },
    ApplyFanCurvePreset {
        preset: FanCurvePresetChoice,
    },
    UpdateFanCurvePoints {
        linked_fans: bool,
        cpu_points: Vec<[u8; 2]>,
        gpu_points: Vec<[u8; 2]>,
        hysteresis_c: u8,
        #[serde(default)]
        commit: bool,
    },
    SetGpuCoreOffset {
        mhz: i32,
    },
    SetGpuMemOffset {
        mhz: i32,
    },
    SetCpuBoost {
        boost: CpuBoostChoice,
    },
    SetCpuMaxFreq {
        mhz: u32,
    },
    SetCpuEpp {
        epp: u8,
    },
    ApplyOverclock,
    ResetOverclockStock,
    CheckDriverUpdates,
    InstallDriver {
        candidate: DriverUpdateCandidate,
    },
    OpenUrl {
        url: String,
    },
    SetKeyboardConfig {
        r: u8,
        g: u8,
        b: u8,
        brightness: u8,
        effect: KbEffectChoice,
        keep_awake_on_idle: bool,
        #[serde(default)]
        commit: bool,
    },
    RefreshGimateAudit,
    DisableGimate,
    RestoreGimate,
    RunGamingBoost,
    SetWindowsStartup {
        enabled: bool,
    },
    UpdaterCheckNow,
    UpdaterOpenDialog {
        open: bool,
    },
    UpdaterSetPostponeMode {
        mode: PostponeMode,
    },
    UpdaterSetAutoInstall {
        enabled: bool,
    },
    UpdaterPostpone,
    UpdaterStartInstall,
    RequestQuit,
}

impl MyGigaApp {
    pub fn dispatch_action(&mut self, action: DesktopAction) {
        let on_ac = self.live.on_ac;
        let lang = self.lang();

        match action {
            DesktopAction::SetTab { tab } => {
                self.active_tab = tab;
            }
            DesktopAction::SetLanguage { language } => {
                self.set_language(language);
            }
            DesktopAction::ToggleLanguage => {
                self.set_language(lang.toggle());
            }
            DesktopAction::SetTheme { theme } => {
                self.set_theme_preference(theme);
            }
            DesktopAction::CycleTheme => {
                let next = self.effective_theme_pref().next();
                self.set_theme_preference(next);
            }
            DesktopAction::SelectPerfMode { mode } => {
                if self.config.manual_curve.enabled {
                    self.config.manual_curve.enabled = false;
                    let _ = self.hw.stop_manual_fan_curve();
                }
                self.select_perf_mode(mode);
            }
            DesktopAction::SetSmartAutoFan { enabled } => {
                self.config.smart_auto_fan = enabled;
                if enabled && self.config.manual_curve.enabled {
                    self.config.manual_curve.enabled = false;
                    let _ = self.hw.stop_manual_fan_curve();
                }
                let active_mode = self.config.active_profile(on_ac);
                self.smart_auto.reset(to_hw_fan_mode(active_mode));
                self.persist_config();
                self.set_status(
                    if enabled {
                        tr(
                            lang,
                            "Smart Auto hysteresis cooling enabled.",
                            "Régulation Smart Auto à hystérésis activée.",
                        )
                    } else {
                        tr(
                            lang,
                            "Smart Auto cooling disabled.",
                            "Régulation Smart Auto désactivée.",
                        )
                    },
                    false,
                );
            }
            DesktopAction::SetRefresh60Hz => self.apply_refresh_60hz(),
            DesktopAction::SetRefreshMaxHz => self.apply_refresh_max_hz(),
            DesktopAction::SetAuto60HzOnBattery { enabled } => {
                self.config.auto_60hz_on_battery = enabled;
                self.persist_config();
                if enabled && !on_ac {
                    self.apply_refresh_60hz();
                }
            }
            DesktopAction::SetBatteryLimit { limit } => self.apply_battery_limit_choice(limit),
            DesktopAction::SetManualCurveEnabled { enabled } => {
                self.config.manual_curve.enabled = enabled;
                if enabled {
                    self.config.smart_auto_fan = false;
                }
                let hw_curve = to_hw_manual_curve(&self.config.manual_curve);
                self.config.manual_curve = from_hw_manual_curve(&hw_curve);
                self.persist_config();
                self.apply_manual_curve_state(hw_curve);
            }
            DesktopAction::SetManualCurveTarget { target } => {
                match target {
                    ManualCurveTarget::Linked => {
                        self.config.manual_curve.linked_fans = true;
                        self.config.manual_curve.gpu_points =
                            self.config.manual_curve.cpu_points.clone();
                    }
                    ManualCurveTarget::CpuFan1 => {
                        self.config.manual_curve.linked_fans = false;
                        self.editing_fan = EditingFanTarget::CpuFan1;
                    }
                    ManualCurveTarget::GpuFan2 => {
                        self.config.manual_curve.linked_fans = false;
                        self.editing_fan = EditingFanTarget::GpuFan2;
                    }
                }
                let hw_curve = to_hw_manual_curve(&self.config.manual_curve);
                self.config.manual_curve = from_hw_manual_curve(&hw_curve);
                self.persist_config();
                if hw_curve.enabled {
                    self.apply_manual_curve_state(hw_curve);
                }
            }
            DesktopAction::ApplyFanCurvePreset { preset } => {
                let pts = preset.points();
                if self.config.manual_curve.linked_fans {
                    self.config.manual_curve.cpu_points = pts.clone();
                    self.config.manual_curve.gpu_points = pts;
                } else if self.editing_fan == EditingFanTarget::GpuFan2 {
                    self.config.manual_curve.gpu_points = pts;
                } else {
                    self.config.manual_curve.cpu_points = pts;
                }
                let hw_curve = to_hw_manual_curve(&self.config.manual_curve);
                self.config.manual_curve = from_hw_manual_curve(&hw_curve);
                self.persist_config();
                self.apply_manual_curve_state(hw_curve);
            }
            DesktopAction::UpdateFanCurvePoints {
                linked_fans,
                mut cpu_points,
                mut gpu_points,
                hysteresis_c,
                commit,
            } => {
                sanitize_curve_points(&mut cpu_points);
                sanitize_curve_points(&mut gpu_points);
                self.config.manual_curve.linked_fans = linked_fans;
                self.config.manual_curve.cpu_points = cpu_points;
                self.config.manual_curve.gpu_points = if linked_fans {
                    self.config.manual_curve.cpu_points.clone()
                } else {
                    gpu_points
                };
                self.config.manual_curve.hysteresis_c = hysteresis_c.clamp(1, 8);
                let hw_curve = to_hw_manual_curve(&self.config.manual_curve);
                self.config.manual_curve = from_hw_manual_curve(&hw_curve);
                if commit {
                    self.persist_config();
                    self.apply_manual_curve_state(hw_curve);
                }
            }
            DesktopAction::SetGpuCoreOffset { mhz } => {
                self.config.overclock.gpu_core_offset_mhz = mhz.clamp(-200, 250);
            }
            DesktopAction::SetGpuMemOffset { mhz } => {
                self.config.overclock.gpu_mem_offset_mhz = mhz.clamp(-500, 1000);
            }
            DesktopAction::SetCpuBoost { boost } => {
                self.config.set_active_cpu_boost(on_ac, boost);
            }
            DesktopAction::SetCpuMaxFreq { mhz } => {
                self.config.overclock.cpu_max_freq_mhz = if mhz == 0 || mhz > 4800 {
                    0
                } else {
                    mhz.clamp(2000, 4800)
                };
            }
            DesktopAction::SetCpuEpp { epp } => {
                self.config.set_active_epp(on_ac, epp);
            }
            DesktopAction::ApplyOverclock => self.apply_current_overclock(),
            DesktopAction::ResetOverclockStock => self.reset_overclock_stock(),
            DesktopAction::CheckDriverUpdates => self.trigger_online_driver_check(),
            DesktopAction::InstallDriver { candidate } => self.start_driver_install(candidate),
            DesktopAction::OpenUrl { url } => {
                if let Err(e) = open_official_https_url(&url) {
                    self.set_status(
                        format!(
                            "{}: {e}",
                            tr(lang, "Browser launch", "Ouverture navigateur")
                        ),
                        true,
                    );
                }
            }
            DesktopAction::SetKeyboardConfig {
                r,
                g,
                b,
                brightness,
                effect,
                keep_awake_on_idle,
                commit,
            } => {
                self.config.keyboard.r = r;
                self.config.keyboard.g = g;
                self.config.keyboard.b = b;
                self.config.keyboard.brightness = brightness.min(100);
                self.config.keyboard.effect = effect;
                self.config.keyboard.keep_awake_on_idle = keep_awake_on_idle;
                if commit {
                    self.apply_current_keyboard_config();
                }
            }
            DesktopAction::RefreshGimateAudit => self.refresh_gimate_audit_async(),
            DesktopAction::DisableGimate => self.disable_gimate_services(),
            DesktopAction::RestoreGimate => self.restore_gimate_services(),
            DesktopAction::RunGamingBoost => self.execute_gaming_boost(),
            DesktopAction::SetWindowsStartup { enabled } => self.toggle_windows_startup(enabled),
            DesktopAction::UpdaterCheckNow => self.updater.check_now_manual(),
            DesktopAction::UpdaterOpenDialog { open } => {
                self.updater.dialog_open = open;
            }
            DesktopAction::UpdaterSetPostponeMode { mode } => {
                self.updater.selected_postpone = mode;
                if !mode.supports_auto_install_on_due() {
                    self.updater.auto_install_on_due = false;
                }
            }
            DesktopAction::UpdaterSetAutoInstall { enabled } => {
                self.updater.auto_install_on_due = enabled
                    && self
                        .updater
                        .selected_postpone
                        .supports_auto_install_on_due();
            }
            DesktopAction::UpdaterPostpone => self.updater.apply_postpone(),
            DesktopAction::UpdaterStartInstall => {
                self.updater.start_install(&self.hw, &self.poller);
            }
            DesktopAction::RequestQuit => {
                self.shutdown();
                post_window_message(self.hwnd, WM_APP_TRAY_QUIT);
            }
        }
    }
}
