//! Official Google **Material Design 3 Design Kit** bilingual (`EN` default / `FR`) Setup &
//! Uninstaller application state, live `"Espresso"` Light/Dark/System theme synchronization,
//! async progress worker orchestration, and root `eframe::App` shell.
//!
//! Card and Top App Bar panes live in [`panes`].

mod panes;

use crate::cli::ThemePreference;
use crate::engine::{
    default_appdata_config_dir, default_install_dir, execute_install, execute_uninstall,
    resolve_uninstall_target_dir, InstallOptions, UninstallOptions,
};
use crate::i18n::{tr, Language};
use crate::platform::{is_elevated_admin, windows_uses_light_theme};
use crate::theme::tokens::{rgb, M3ColorTokens, ResolvedTheme};
use crate::theme::{
    apply_m3_theme, install_m3_fonts, load_brand_logo_texture, m3_button, m3_horizontal_divider,
    m3_snackbar, M3ButtonVariant, ICON_CHECK, ICON_DELETE, ICON_DOWNLOAD, ICON_REFRESH,
};
use eframe::egui::{self, Align, CentralPanel, Frame, Layout, Margin, Vec2};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

pub(super) enum WorkerEvent {
    Step(f32, String),
    Done(Result<String, String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WizardPhase {
    Configure,
    Running,
    FinishedSuccess(String),
    FinishedError(String),
}

pub struct InstallerApp {
    pub(super) logo_texture: egui::TextureHandle,
    pub(super) uninstall_mode: bool,
    pub(super) screenshot_mode: bool,
    pub(super) theme_pref: ThemePreference,
    pub(super) applied_theme: ResolvedTheme,
    pub(super) lang: Language,
    pub(super) dir_input: String,
    pub(super) opt_start_menu: bool,
    pub(super) opt_desktop: bool,
    pub(super) opt_launch_after: bool,
    pub(super) opt_purge_config: bool,
    pub(super) phase: WizardPhase,
    pub(super) target_progress: f32,
    pub(super) displayed_progress: f32,
    pub(super) step_logs: Vec<String>,
    pub(super) status_toast: Option<(String, bool)>,
    rx: Option<Receiver<WorkerEvent>>,
}

/// Builds `InstallOptions` for the minimalist 3-toggle GUI wizard while keeping no-UAC Windows
/// autostart (`\MyGiga` Scheduled Task) and Intel UHD iGPU rendering affinity enabled by default.
pub(crate) fn build_gui_install_options(
    install_dir: PathBuf,
    start_menu_shortcut: bool,
    desktop_shortcut: bool,
    launch_after_install: bool,
) -> InstallOptions {
    InstallOptions {
        install_dir,
        start_menu_shortcut,
        desktop_shortcut,
        autostart_windows: true,
        force_igpu: true,
        register_uninstall: true,
        unpin_gimate: false,
        launch_after_install,
    }
}

/// Reads an existing `%APPDATA%\MyGiga\config.json` (read-only) to respect the user's saved theme.
fn read_persisted_theme_preference() -> Option<ThemePreference> {
    let cfg_path = default_appdata_config_dir()?.join("config.json");
    let raw = fs::read_to_string(cfg_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    for key in ["theme", "theme_mode", "theme_preference"] {
        if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
            if let Ok(pref) = ThemePreference::parse_str(s) {
                return Some(pref);
            }
        }
    }
    None
}

/// Reads `"language"` from an existing `%APPDATA%\MyGiga\config.json` (read-only).
fn read_persisted_language() -> Option<Language> {
    let cfg_path = default_appdata_config_dir()?.join("config.json");
    let raw = fs::read_to_string(cfg_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let s = val.get("language").and_then(|v| v.as_str())?;
    Language::parse_str(s).ok()
}

/// Updates a string key inside `%APPDATA%\MyGiga\config.json` ONLY if `config.json` already exists
/// and we are not in `--screenshot-mode` (strict zero-mutation startup hygiene).
fn persist_config_string_if_exists(key: &str, value: &str, screenshot_mode: bool) {
    if screenshot_mode {
        return;
    }
    let Some(cfg_dir) = default_appdata_config_dir() else {
        return;
    };
    let cfg_path = cfg_dir.join("config.json");
    if !cfg_path.is_file() {
        return;
    }
    if let Ok(raw) = fs::read_to_string(&cfg_path) {
        if let Ok(mut root) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(obj) = root.as_object_mut() {
                obj.insert(
                    key.to_string(),
                    serde_json::Value::String(value.to_string()),
                );
                if let Ok(serialized) = serde_json::to_string_pretty(&root) {
                    let _ = fs::write(&cfg_path, serialized.as_bytes());
                }
            }
        }
    }
}

pub(super) fn persist_theme_if_config_exists(pref: ThemePreference, screenshot_mode: bool) {
    persist_config_string_if_exists("theme", pref.as_config_str(), screenshot_mode);
}

pub(super) fn persist_lang_if_config_exists(lang: Language, screenshot_mode: bool) {
    persist_config_string_if_exists("language", lang.as_config_str(), screenshot_mode);
}

impl InstallerApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        uninstall_mode: bool,
        screenshot_mode: bool,
        theme_override: Option<ThemePreference>,
        lang_override: Option<Language>,
        override_dir: Option<PathBuf>,
    ) -> Self {
        install_m3_fonts(&cc.egui_ctx);
        let logo_texture = load_brand_logo_texture(&cc.egui_ctx);

        let theme_pref = theme_override
            .or_else(read_persisted_theme_preference)
            .unwrap_or(ThemePreference::System);
        let lang = lang_override
            .or_else(read_persisted_language)
            .unwrap_or(Language::En);
        let applied_theme = theme_pref.resolve(windows_uses_light_theme());
        apply_m3_theme(&cc.egui_ctx, applied_theme.tokens());

        let is_admin = is_elevated_admin();
        let initial_dir = if uninstall_mode {
            resolve_uninstall_target_dir(override_dir, is_admin)
        } else {
            override_dir.unwrap_or_else(|| default_install_dir(is_admin))
        };

        let defaults = InstallOptions::default_for_privilege(is_admin);

        Self {
            logo_texture,
            uninstall_mode,
            screenshot_mode,
            theme_pref,
            applied_theme,
            lang,
            dir_input: initial_dir.to_string_lossy().into_owned(),
            opt_start_menu: defaults.start_menu_shortcut,
            opt_desktop: defaults.desktop_shortcut,
            opt_launch_after: defaults.launch_after_install,
            opt_purge_config: false,
            phase: WizardPhase::Configure,
            target_progress: 0.0,
            displayed_progress: 0.0,
            step_logs: Vec::new(),
            status_toast: None,
            rx: None,
        }
    }

    fn sync_theme(&mut self, ctx: &egui::Context) -> &'static M3ColorTokens {
        let resolved = self.theme_pref.resolve(windows_uses_light_theme());
        if resolved != self.applied_theme {
            self.applied_theme = resolved;
            apply_m3_theme(ctx, resolved.tokens());
        }
        resolved.tokens()
    }

    pub(super) fn cycle_theme(&mut self, ctx: &egui::Context) {
        self.theme_pref = match self.theme_pref {
            ThemePreference::System => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::Dark,
            ThemePreference::Dark => ThemePreference::System,
        };
        let resolved = self.theme_pref.resolve(windows_uses_light_theme());
        self.applied_theme = resolved;
        apply_m3_theme(ctx, resolved.tokens());
        persist_theme_if_config_exists(self.theme_pref, self.screenshot_mode);
    }

    pub(super) fn toggle_language(&mut self) {
        self.lang = self.lang.toggle();
        persist_lang_if_config_exists(self.lang, self.screenshot_mode);
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.rx {
            let mut finished = false;
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    WorkerEvent::Step(pct, msg) => {
                        self.target_progress = pct.clamp(0.0, 1.0);
                        self.step_logs.push(msg);
                    }
                    WorkerEvent::Done(Ok(summary)) => {
                        self.target_progress = 1.0;
                        self.phase = WizardPhase::FinishedSuccess(summary);
                        finished = true;
                    }
                    WorkerEvent::Done(Err(err)) => {
                        self.phase = WizardPhase::FinishedError(err);
                        finished = true;
                    }
                }
            }
            if finished {
                self.rx = None;
            }
        }

        let diff = self.target_progress - self.displayed_progress;
        if diff.abs() > 0.002 {
            self.displayed_progress += diff * 0.22;
            ctx.request_repaint();
        } else {
            self.displayed_progress = self.target_progress;
        }
    }

    fn start_install_worker(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let target_dir = PathBuf::from(self.dir_input.trim());
        if target_dir.as_os_str().is_empty() {
            self.status_toast = Some((
                tr(
                    lang,
                    "Please enter a valid installation directory.",
                    "Veuillez indiquer un dossier d'installation valide.",
                )
                .to_string(),
                true,
            ));
            return;
        }

        let opts = build_gui_install_options(
            target_dir,
            self.opt_start_menu,
            self.opt_desktop,
            self.opt_launch_after,
        );

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.phase = WizardPhase::Running;
        self.target_progress = 0.04;
        self.displayed_progress = 0.0;
        self.step_logs.clear();
        self.status_toast = None;

        let egui_ctx = ctx.clone();
        std::thread::Builder::new()
            .name("mygiga-install-worker".into())
            .spawn(move || {
                let res = execute_install(&opts, |pct, step| {
                    let _ = tx.send(WorkerEvent::Step(pct, step.to_string()));
                    egui_ctx.request_repaint();
                });
                match res {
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
                        let _ = tx.send(WorkerEvent::Done(Ok(summary)));
                    }
                    Err(e) => {
                        let _ = tx.send(WorkerEvent::Done(Err(format!("{e:#}"))));
                    }
                }
                egui_ctx.request_repaint();
            })
            .ok();
    }

    fn start_uninstall_worker(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let target_dir = PathBuf::from(self.dir_input.trim());
        let opts = UninstallOptions {
            install_dir: target_dir,
            purge_config: self.opt_purge_config,
            no_shortcuts: false,
            no_autostart: false,
            no_register: false,
            custom_config_dir: None,
        };

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.phase = WizardPhase::Running;
        self.target_progress = 0.06;
        self.displayed_progress = 0.0;
        self.step_logs.clear();
        self.status_toast = None;

        let egui_ctx = ctx.clone();
        std::thread::Builder::new()
            .name("mygiga-uninstall-worker".into())
            .spawn(move || {
                let res = execute_uninstall(&opts, |pct, step| {
                    let _ = tx.send(WorkerEvent::Step(pct, step.to_string()));
                    egui_ctx.request_repaint();
                });
                match res {
                    Ok(rep) => {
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
                        let _ = tx.send(WorkerEvent::Done(Ok(summary)));
                    }
                    Err(e) => {
                        let _ = tx.send(WorkerEvent::Done(Err(format!("{e:#}"))));
                    }
                }
                egui_ctx.request_repaint();
            })
            .ok();
    }
}

impl eframe::App for InstallerApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        rgb(self.applied_theme.tokens().surface).to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker(ctx);
        let t = self.sync_theme(ctx);

        CentralPanel::default()
            .frame(Frame::NONE.fill(rgb(t.surface)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;

                self.render_top_app_bar(ui, ctx, t);
                m3_horizontal_divider(ui, t, 0.0);

                Frame::NONE
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;

                        self.render_theme_and_subtitle_bar(ui, ctx, t);

                        let editable = matches!(
                            self.phase,
                            WizardPhase::Configure | WizardPhase::FinishedError(_)
                        );

                        self.render_folder_card(ui, editable, t);

                        match &self.phase {
                            WizardPhase::Configure => {
                                if self.uninstall_mode {
                                    self.render_uninstall_options_card(ui, true, t);
                                } else {
                                    self.render_install_options_card(ui, true, t);
                                }
                            }
                            WizardPhase::Running
                            | WizardPhase::FinishedSuccess(_)
                            | WizardPhase::FinishedError(_) => {
                                self.render_progress_card(ui, t);
                            }
                        }

                        if let Some((msg, is_err)) = &self.status_toast {
                            m3_snackbar(ui, msg, *is_err, t);
                        }

                        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                            ui.add_space(2.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(ui.available_width(), 40.0),
                                Layout::right_to_left(Align::Center),
                                |ui| match &self.phase {
                                    WizardPhase::Configure => {
                                        let lang = self.lang;
                                        if self.uninstall_mode {
                                            if m3_button(
                                                ui,
                                                tr(lang, "Uninstall MyGiga", "Désinstaller MyGiga"),
                                                Some(ICON_DELETE),
                                                M3ButtonVariant::FilledError,
                                                true,
                                                t,
                                            )
                                            .clicked()
                                            {
                                                self.start_uninstall_worker(ctx);
                                            }
                                        } else if m3_button(
                                            ui,
                                            tr(lang, "Install MyGiga", "Installer MyGiga"),
                                            Some(ICON_DOWNLOAD),
                                            M3ButtonVariant::Filled,
                                            true,
                                            t,
                                        )
                                        .clicked()
                                        {
                                            self.start_install_worker(ctx);
                                        }

                                        if m3_button(
                                            ui,
                                            tr(lang, "Cancel", "Annuler"),
                                            None,
                                            M3ButtonVariant::Outlined,
                                            true,
                                            t,
                                        )
                                        .clicked()
                                        {
                                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                        }
                                    }
                                    WizardPhase::Running => {
                                        let _ = m3_button(
                                            ui,
                                            tr(self.lang, "Working…", "Traitement…"),
                                            None,
                                            M3ButtonVariant::FilledTonal,
                                            false,
                                            t,
                                        );
                                    }
                                    WizardPhase::FinishedSuccess(_) => {
                                        if m3_button(
                                            ui,
                                            tr(self.lang, "Finish", "Terminer"),
                                            Some(ICON_CHECK),
                                            M3ButtonVariant::Filled,
                                            true,
                                            t,
                                        )
                                        .clicked()
                                        {
                                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                        }
                                    }
                                    WizardPhase::FinishedError(_) => {
                                        if m3_button(
                                            ui,
                                            tr(self.lang, "Retry", "Réessayer"),
                                            Some(ICON_REFRESH),
                                            M3ButtonVariant::FilledTonal,
                                            true,
                                            t,
                                        )
                                        .clicked()
                                        {
                                            self.phase = WizardPhase::Configure;
                                        }
                                        if m3_button(
                                            ui,
                                            tr(self.lang, "Close", "Fermer"),
                                            None,
                                            M3ButtonVariant::Outlined,
                                            true,
                                            t,
                                        )
                                        .clicked()
                                        {
                                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                        }
                                    }
                                },
                            );
                        });
                    });
            });
    }
}
