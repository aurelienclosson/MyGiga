//! Headless command-line interface for **MyGiga v2.0** (`--self-test`, `--unpin-gimate [--dry-run]`,
//! `--tab <home|cooling|overclocking|drivers|system>`, `--theme <light|dark|system>`,
//! `--lang <en|fr>`, `--out <path>`, `--minimized`).
//!
//! Attaches cleanly to parent consoles or redirected pipes without flashing a CMD window under
//! `windows_subsystem = "windows"`.

use crate::config::{NavTab, ThemePreference};
use crate::i18n::Language;
use crate::platform::igpu::{
    check_self_minisign, is_directx_igpu_preference_registered, probe_dxgi_low_power_adapter,
    set_process_igpu_env_only, MinisignVerificationInfo, UiRendererReport,
};
use crate::platform::win32::{
    attach_parent_console_if_needed, read_machine_identity, MachineIdentity,
};
use anyhow::{bail, Context, Result};
use mygigacore::hw::{
    HardwareCapabilities, HardwareController, HardwareTelemetry, ManualCurveStatus,
};
use mygigacore::perf::{
    collect_perf_snapshot, unpin_gimate_permanently, PerfSnapshot, UnpinReport,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliMode {
    Gui {
        start_minimized: bool,
        initial_tab: NavTab,
        theme_override: Option<ThemePreference>,
        lang_override: Option<Language>,
    },
    SelfTest {
        out_path: Option<PathBuf>,
    },
    UnpinGimate {
        dry_run: bool,
        out_path: Option<PathBuf>,
    },
    Help,
    Version,
}

pub fn parse_cli_args<I, S>(args: I) -> Result<CliMode>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut self_test = false;
    let mut unpin_gimate = false;
    let mut dry_run = false;
    let mut start_minimized = false;
    let mut initial_tab = NavTab::Accueil;
    let mut theme_override: Option<ThemePreference> = None;
    let mut lang_override: Option<Language> = None;
    let mut out_path: Option<PathBuf> = None;

    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_ref() {
            "--self-test" => self_test = true,
            "--unpin-gimate" => unpin_gimate = true,
            "--dry-run" => dry_run = true,
            "--minimized" | "--tray" => start_minimized = true,
            "--tab" => {
                let Some(val) = iter.next() else {
                    bail!(
                        "Option --tab requires a tab name (home, cooling, overclocking, drivers, system)."
                    );
                };
                let Some(parsed) = NavTab::from_cli_slug(val.as_ref()) else {
                    bail!(
                        "Unknown tab '{}'. Accepted values: home, cooling, overclocking, drivers, system.",
                        val.as_ref()
                    );
                };
                initial_tab = parsed;
            }
            "--theme" => {
                let Some(val) = iter.next() else {
                    bail!("Option --theme requires a value (light, dark, system).");
                };
                let Some(parsed) = ThemePreference::from_cli_slug(val.as_ref()) else {
                    bail!(
                        "Unknown theme '{}'. Accepted values: light, dark, system.",
                        val.as_ref()
                    );
                };
                theme_override = Some(parsed);
            }
            "--lang" | "--language" => {
                let Some(val) = iter.next() else {
                    bail!("Option --lang requires a language code (en, fr).");
                };
                let Some(parsed) = Language::from_cli_slug(val.as_ref()) else {
                    bail!(
                        "Unknown language '{}'. Accepted values: en, fr.",
                        val.as_ref()
                    );
                };
                lang_override = Some(parsed);
            }
            "--out" | "-o" => {
                let Some(val) = iter.next() else {
                    bail!("Option --out requires a file path.");
                };
                out_path = Some(PathBuf::from(val.as_ref()));
            }
            "--help" | "-h" => return Ok(CliMode::Help),
            "--version" | "-V" => return Ok(CliMode::Version),
            other => {
                bail!("Unknown option: '{other}'. Use --help to view available options.");
            }
        }
    }

    if self_test && unpin_gimate {
        bail!("Specify either --self-test or --unpin-gimate, not both simultaneously.");
    }

    if self_test {
        Ok(CliMode::SelfTest { out_path })
    } else if unpin_gimate {
        Ok(CliMode::UnpinGimate { dry_run, out_path })
    } else {
        Ok(CliMode::Gui {
            start_minimized,
            initial_tab,
            theme_override,
            lang_override,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelfTestSummaryFr {
    pub application: String,
    pub mode_admin: bool,
    pub ui_on_igpu: bool,
    pub ui_renderer_name: String,
    pub modele_pc: String,
    pub processeur: String,
    pub gpu_dedie: String,
    pub alimentation: String,
    pub ecran_interne: String,
    pub wmi_ventilateurs_disponible: bool,
    pub clavier_rgb_hid_disponible: bool,
    pub overclock_gpu_supporte: bool,
    pub pilotes_detectes: usize,
    pub gimate_ram_mo: f64,
    pub gimate_processus_actifs: usize,
    pub gimate_sources_epingle_detectees: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelfTestReport {
    pub ui_on_igpu: bool,
    pub ui_renderer_name: String,
    pub resume_fr: SelfTestSummaryFr,
    pub ui_renderer: UiRendererReport,
    pub minisign: MinisignVerificationInfo,
    pub machine: MachineIdentity,
    pub hardware_capabilities: HardwareCapabilities,
    pub hardware_telemetry: std::result::Result<HardwareTelemetry, String>,
    pub manual_fan_curve: ManualCurveStatus,
    pub performance: PerfSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnpinCliOutput {
    pub resume_fr: String,
    pub dry_run: bool,
    pub report: UnpinReport,
}

fn emit_output(text: &str, out_path: Option<&PathBuf>) -> Result<()> {
    if let Some(path) = out_path {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).with_context(|| {
                    format!("Impossible de créer le dossier {}", parent.display())
                })?;
            }
        }
        fs::write(path, text.as_bytes())
            .with_context(|| format!("Impossible d'écrire le rapport dans {}", path.display()))?;
    }

    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
    Ok(())
}

pub fn run_headless_cli(mode: &CliMode, igpu_pref_ok: bool) -> Result<()> {
    attach_parent_console_if_needed();

    match mode {
        CliMode::Help => {
            let help = "\
MyGiga v2.1.0 — Native Material Design 3 Hardware Control Suite on iGPU (Gigabyte Gaming A16)

USAGE:
  MyGiga.exe [OPTIONS]

OPTIONS:
  (none)                       Launch the Material Design 3 desktop interface & system tray icon
  --tab <name>                 Open directly to a tab (home, cooling, overclocking, drivers, system)
  --theme <mode>               Force Material 3 Espresso theme (light, dark, system)
  --lang <en|fr>               Force UI language (en default, or fr)
  --minimized                  Start minimized in the Windows notification area
  --self-test [--out <path>]   Run a read-only hardware, iGPU, WMI/HID, driver & GiMATE diagnostic
  --unpin-gimate [--dry-run]   Remove (or simulate with --dry-run) GiMATE taskbar auto-pinning
  --out, -o <path>             Write JSON output to the specified file path
  --help, -h                   Show this help message
  --version, -V                Show version";
            emit_output(help, None)?;
        }
        CliMode::Version => {
            emit_output("MyGiga 2.1.0", None)?;
        }
        CliMode::SelfTest { out_path } => {
            set_process_igpu_env_only();
            let pref_ok = igpu_pref_ok || is_directx_igpu_preference_registered();
            let ui_renderer = probe_dxgi_low_power_adapter(pref_ok);
            let minisign = check_self_minisign();
            let machine = read_machine_identity();
            let hw = HardwareController::new();
            let caps = hw.probe_capabilities();
            let telemetry = hw.read_telemetry().map_err(|e| e.message_fr());
            let manual_fan_curve = hw.manual_curve_status();
            let perf = collect_perf_snapshot(true);

            let power_str = match &telemetry {
                Ok(t) => t.power_pill_fr(),
                Err(_) => match perf.on_ac_power {
                    Some(true) => "Secteur (AC)".to_string(),
                    Some(false) => "Batterie (DC)".to_string(),
                    None => "Inconnu".to_string(),
                },
            };

            let display_str = match &perf.internal_display {
                Ok(d) => format!(
                    "{}x{} @ {} Hz (supportés : {:?} Hz)",
                    d.width, d.height, d.current_hz, d.supported_hz
                ),
                Err(e) => format!("Indisponible ({e})"),
            };

            let model_display =
                if !caps.model_name.trim().is_empty() && caps.model_name != "Unknown" {
                    caps.model_name.clone()
                } else {
                    machine.product_name.clone()
                };

            let driver_count = perf
                .drivers
                .as_ref()
                .map(|inv| inv.drivers.len())
                .unwrap_or(0);

            let oc_supported = perf.overclock.capabilities.gpu_core_offset_supported
                || perf.overclock.capabilities.gpu_mem_offset_supported;

            let summary = SelfTestSummaryFr {
                application: "MyGiga v2.1.0".to_string(),
                mode_admin: caps.is_admin,
                ui_on_igpu: ui_renderer.ui_on_igpu,
                ui_renderer_name: ui_renderer.ui_renderer_name.clone(),
                modele_pc: model_display,
                processeur: machine.cpu_name.clone(),
                gpu_dedie: perf.gpu.name.clone(),
                alimentation: power_str,
                ecran_interne: display_str,
                wmi_ventilateurs_disponible: caps.fan_control_supported
                    || caps.fan_telemetry_supported,
                clavier_rgb_hid_disponible: caps.keyboard_hid_supported,
                overclock_gpu_supporte: oc_supported,
                pilotes_detectes: driver_count,
                gimate_ram_mo: (perf.gimate.total_ram_mb * 10.0).round() / 10.0,
                gimate_processus_actifs: perf.gimate.running_processes.len(),
                gimate_sources_epingle_detectees: perf.gimate.autopin_sources_summary.clone(),
            };

            let report = SelfTestReport {
                ui_on_igpu: ui_renderer.ui_on_igpu,
                ui_renderer_name: ui_renderer.ui_renderer_name.clone(),
                resume_fr: summary,
                ui_renderer,
                minisign,
                machine,
                hardware_capabilities: caps,
                hardware_telemetry: telemetry,
                manual_fan_curve,
                performance: perf,
            };

            let json = serde_json::to_string_pretty(&report)?;
            emit_output(&json, out_path.as_ref())?;
        }
        CliMode::UnpinGimate { dry_run, out_path } => {
            let report = unpin_gimate_permanently(*dry_run)
                .map_err(|e| anyhow::anyhow!("Échec désépinglage GiMATE : {e}"))?;
            let resume_fr = if *dry_run {
                format!(
                    "[SIMULATION --dry-run] {} action(s) planifiée(s), {} fichier(s) XML ciblé(s), aucune modification appliquée.",
                    report.actions_taken.len(),
                    report.xml_files_cleaned.len()
                )
            } else {
                format!(
                    "[APPLIQUÉ] {} sauvegarde(s) .bak créée(s), {} fichier(s) XML nettoyé(s), {} action(s) effectuée(s).",
                    report.backups_created.len(),
                    report.xml_files_cleaned.len(),
                    report.actions_taken.len()
                )
            };

            let output = UnpinCliOutput {
                resume_fr,
                dry_run: *dry_run,
                report,
            };
            let json = serde_json::to_string_pretty(&output)?;
            emit_output(&json, out_path.as_ref())?;
        }
        CliMode::Gui { .. } => {}
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parsing_variants_including_all_tabs() {
        assert_eq!(
            parse_cli_args(Vec::<&str>::new()).unwrap(),
            CliMode::Gui {
                start_minimized: false,
                initial_tab: NavTab::Accueil,
                theme_override: None,
                lang_override: None,
            }
        );
        assert_eq!(
            parse_cli_args([
                "--minimized",
                "--tab",
                "cooling",
                "--theme",
                "light",
                "--lang",
                "fr"
            ])
            .unwrap(),
            CliMode::Gui {
                start_minimized: true,
                initial_tab: NavTab::Ventilation,
                theme_override: Some(ThemePreference::Light),
                lang_override: Some(Language::Fr),
            }
        );
        assert_eq!(
            parse_cli_args(["--tab", "overclocking", "--theme", "dark"]).unwrap(),
            CliMode::Gui {
                start_minimized: false,
                initial_tab: NavTab::Overclocking,
                theme_override: Some(ThemePreference::Dark),
                lang_override: None,
            }
        );
        assert_eq!(
            parse_cli_args(["--tab", "drivers"]).unwrap(),
            CliMode::Gui {
                start_minimized: false,
                initial_tab: NavTab::Pilotes,
                theme_override: None,
                lang_override: None,
            }
        );
        assert_eq!(
            parse_cli_args(["--tab", "system", "--theme", "system"]).unwrap(),
            CliMode::Gui {
                start_minimized: false,
                initial_tab: NavTab::Systeme,
                theme_override: Some(ThemePreference::System),
                lang_override: None,
            }
        );
        assert_eq!(
            parse_cli_args(["--self-test", "--out", "report.json"]).unwrap(),
            CliMode::SelfTest {
                out_path: Some(PathBuf::from("report.json"))
            }
        );
        assert_eq!(
            parse_cli_args(["--unpin-gimate", "--dry-run"]).unwrap(),
            CliMode::UnpinGimate {
                dry_run: true,
                out_path: None
            }
        );
        assert!(parse_cli_args(["--tab", "unknown_tab"]).is_err());
        assert!(parse_cli_args(["--theme", "neon"]).is_err());
        assert!(parse_cli_args(["--unknown-flag"]).is_err());
    }
}
