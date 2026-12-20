//! Headless CLI argument parser (`--verify-payload`, `--silent`, `--uninstall`,
//! `--screenshot-mode`, `--theme <light|dark|system>`, `--verify-minisig`, `--sign-minisig`,
//! `--keygen-minisig`, `--dir`, `--out`) and automatic uninstaller detection for `Uninstall.exe`.

use crate::i18n::Language;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// User or CLI Material Design 3 Espresso theme preference (`Light` · `Dark` · `System`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    Light,
    Dark,
    System,
}

impl ThemePreference {
    pub fn parse_str(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "light" | "clair" => Ok(Self::Light),
            "dark" | "sombre" => Ok(Self::Dark),
            "system" | "systeme" | "système" | "auto" => Ok(Self::System),
            other => bail!(
                "Unknown theme: '{other}'. Expected values for --theme: light, dark, or system."
            ),
        }
    }

    pub const fn as_config_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallerMode {
    /// Material Design 3 Espresso graphical Setup or Uninstaller wizard.
    Gui {
        uninstall: bool,
        screenshot_mode: bool,
        theme_override: Option<ThemePreference>,
        lang_override: Option<Language>,
        override_dir: Option<PathBuf>,
    },
    /// Embedded payload SHA-256 verification (`--verify-payload [--out <path>]`).
    VerifyPayload {
        out_path: Option<PathBuf>,
    },
    /// Detached Minisign `.minisig` cryptographic verification (defaults to built-in trust anchor when `pubkey` is `None`).
    VerifyMinisig {
        file: PathBuf,
        pubkey: Option<String>,
        sig_file: Option<PathBuf>,
        out_path: Option<PathBuf>,
    },
    /// Pure-Rust Ed25519 Minisign keypair generator (`--keygen-minisig`).
    KeygenMinisig {
        pubkey_out: Option<PathBuf>,
        seckey_out: Option<PathBuf>,
        passphrase_env: Option<String>,
        out_path: Option<PathBuf>,
    },
    /// In-memory stdin Minisign signing (zero secret key written to disk).
    SignMinisig {
        file: PathBuf,
        seckey_stdin: bool,
        passphrase_env: Option<String>,
        trusted_comment: Option<String>,
        untrusted_comment: Option<String>,
        sig_out: Option<PathBuf>,
        pubkey_out: Option<PathBuf>,
        out_path: Option<PathBuf>,
    },
    /// Unattended silent installation (`--silent ...`).
    SilentInstall {
        dir: Option<PathBuf>,
        no_shortcuts: bool,
        no_autostart: bool,
        no_register: bool,
        no_launch: bool,
        unpin_gimate: bool,
        out_path: Option<PathBuf>,
    },
    /// Unattended silent uninstallation (`--uninstall --silent ...`).
    SilentUninstall {
        dir: Option<PathBuf>,
        purge_config: bool,
        no_shortcuts: bool,
        no_autostart: bool,
        no_register: bool,
        out_path: Option<PathBuf>,
    },
    Help,
    Version,
}

/// Returns `true` when the executable stem matches `Uninstall.exe` (case-insensitive).
pub fn is_uninstall_exe_name(exe_path: &Path) -> bool {
    exe_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|stem| {
            let lower = stem.to_ascii_lowercase();
            lower == "uninstall" || lower.starts_with("uninstall-") || lower.starts_with("unins0")
        })
        .unwrap_or(false)
}

pub fn parse_cli_args_with_exe<I, S>(exe_path: &Path, args: I) -> Result<InstallerMode>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut verify_payload = false;
    let mut keygen_minisig = false;
    let mut verify_minisig_file: Option<PathBuf> = None;
    let mut sign_minisig_file: Option<PathBuf> = None;
    let mut pubkey: Option<String> = None;
    let mut sig_file: Option<PathBuf> = None;
    let mut sig_out: Option<PathBuf> = None;
    let mut pubkey_out: Option<PathBuf> = None;
    let mut seckey_out: Option<PathBuf> = None;
    let mut seckey_stdin = false;
    let mut passphrase_env: Option<String> = None;
    let mut trusted_comment: Option<String> = None;
    let mut untrusted_comment: Option<String> = None;

    let mut silent = false;
    let mut uninstall = is_uninstall_exe_name(exe_path);
    let mut screenshot_mode = false;
    let mut theme_override: Option<ThemePreference> = None;
    let mut lang_override: Option<Language> = None;
    let mut dir: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut no_shortcuts = false;
    let mut no_autostart = false;
    let mut no_register = false;
    let mut no_launch = false;
    let mut unpin_gimate = false;
    let mut purge_config = false;

    let mut iter = args.into_iter();
    while let Some(raw) = iter.next() {
        let arg = raw.as_ref();
        if let Some(inline_theme) = arg.strip_prefix("--theme=") {
            theme_override = Some(ThemePreference::parse_str(inline_theme)?);
            continue;
        }
        if let Some(inline_lang) = arg.strip_prefix("--lang=") {
            lang_override = Some(Language::parse_str(inline_lang)?);
            continue;
        }
        match arg {
            "--verify-payload" => verify_payload = true,
            "--keygen-minisig" => keygen_minisig = true,
            "--theme" => {
                let Some(val) = iter.next() else {
                    bail!("Option --theme requires a value: light, dark, or system.");
                };
                theme_override = Some(ThemePreference::parse_str(val.as_ref())?);
            }
            "--lang" | "--language" => {
                let Some(val) = iter.next() else {
                    bail!("Option --lang requires a language code: en or fr.");
                };
                lang_override = Some(Language::parse_str(val.as_ref())?);
            }
            "--seckey-out" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --seckey-out attend un chemin de sortie hors dépôt.");
                };
                seckey_out = Some(PathBuf::from(val.as_ref()));
            }
            "--verify-minisig" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --verify-minisig attend le chemin du fichier à vérifier.");
                };
                verify_minisig_file = Some(PathBuf::from(val.as_ref()));
            }
            "--sign-minisig" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --sign-minisig attend le chemin du fichier à signer.");
                };
                sign_minisig_file = Some(PathBuf::from(val.as_ref()));
            }
            "--pubkey" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --pubkey attend une clé publique RWS... ou un chemin .pub.");
                };
                pubkey = Some(val.as_ref().to_string());
            }
            "--sig" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --sig attend le chemin du fichier .minisig.");
                };
                sig_file = Some(PathBuf::from(val.as_ref()));
            }
            "--sig-out" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --sig-out attend le chemin de sortie .minisig.");
                };
                sig_out = Some(PathBuf::from(val.as_ref()));
            }
            "--pubkey-out" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --pubkey-out attend un chemin de fichier de sortie.");
                };
                pubkey_out = Some(PathBuf::from(val.as_ref()));
            }
            "--seckey-stdin" => seckey_stdin = true,
            "--passphrase-env" => {
                let Some(val) = iter.next() else {
                    bail!(
                        "L'option --passphrase-env attend le nom de la variable d'environnement."
                    );
                };
                passphrase_env = Some(val.as_ref().to_string());
            }
            "--trusted-comment" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --trusted-comment attend une chaîne de texte.");
                };
                trusted_comment = Some(val.as_ref().to_string());
            }
            "--untrusted-comment" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --untrusted-comment attend une chaîne de texte.");
                };
                untrusted_comment = Some(val.as_ref().to_string());
            }
            "--silent" | "/S" | "/quiet" => silent = true,
            "--uninstall" | "/uninstall" => uninstall = true,
            "--screenshot-mode" => screenshot_mode = true,
            "--no-shortcuts" => no_shortcuts = true,
            "--no-autostart" => no_autostart = true,
            "--no-register" => no_register = true,
            "--no-launch" => no_launch = true,
            "--unpin-gimate" => unpin_gimate = true,
            "--purge-config" => purge_config = true,
            "--dir" | "-d" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --dir attend un chemin de dossier d'installation.");
                };
                dir = Some(PathBuf::from(val.as_ref()));
            }
            "--out" | "-o" => {
                let Some(val) = iter.next() else {
                    bail!("L'option --out attend un chemin de fichier JSON.");
                };
                out_path = Some(PathBuf::from(val.as_ref()));
            }
            "--help" | "-h" | "/?" => return Ok(InstallerMode::Help),
            "--version" | "-V" => return Ok(InstallerMode::Version),
            other => {
                bail!("Unknown option: '{other}'. Use --help to view usage.");
            }
        }
    }

    if keygen_minisig {
        if verify_minisig_file.is_some()
            || sign_minisig_file.is_some()
            || verify_payload
            || silent
            || screenshot_mode
        {
            bail!("--keygen-minisig ne peut pas être combiné avec d'autres commandes.");
        }
        return Ok(InstallerMode::KeygenMinisig {
            pubkey_out,
            seckey_out,
            passphrase_env,
            out_path,
        });
    }

    if let Some(file) = verify_minisig_file {
        if sign_minisig_file.is_some() || verify_payload || silent || screenshot_mode {
            bail!("--verify-minisig ne peut pas être combiné avec d'autres commandes.");
        }
        return Ok(InstallerMode::VerifyMinisig {
            file,
            pubkey,
            sig_file,
            out_path,
        });
    }

    if let Some(file) = sign_minisig_file {
        if verify_payload || silent || screenshot_mode {
            bail!("--sign-minisig ne peut pas être combiné avec d'autres commandes.");
        }
        if !seckey_stdin {
            bail!(
                "--sign-minisig exige --seckey-stdin afin qu'aucune clé secrète ne transite par un fichier sur disque."
            );
        }
        return Ok(InstallerMode::SignMinisig {
            file,
            seckey_stdin,
            passphrase_env,
            trusted_comment,
            untrusted_comment,
            sig_out,
            pubkey_out,
            out_path,
        });
    }

    if verify_payload {
        if silent || screenshot_mode {
            bail!("--verify-payload ne peut pas être combiné avec --silent ou --screenshot-mode.");
        }
        return Ok(InstallerMode::VerifyPayload { out_path });
    }

    if silent && screenshot_mode {
        bail!("--silent et --screenshot-mode sont mutuellement exclusifs.");
    }

    if silent {
        if uninstall {
            Ok(InstallerMode::SilentUninstall {
                dir,
                purge_config,
                no_shortcuts,
                no_autostart,
                no_register,
                out_path,
            })
        } else {
            Ok(InstallerMode::SilentInstall {
                dir,
                no_shortcuts,
                no_autostart,
                no_register,
                no_launch,
                unpin_gimate,
                out_path,
            })
        }
    } else {
        Ok(InstallerMode::Gui {
            uninstall,
            screenshot_mode,
            theme_override,
            lang_override,
            override_dir: dir,
        })
    }
}

pub fn help_text() -> &'static str {
    concat!(
        "MyGiga-Setup v2.0.0 — Native Installer, Uninstaller & Minisign Verifier for MyGiga\n\n",
        "USAGE:\n",
        "  MyGiga-Setup.exe [--theme <light|dark|system>] [--lang <en|fr>]  Open Material Design 3 Espresso wizard\n",
        "  MyGiga-Setup.exe --uninstall                                     Open graphical Uninstaller wizard\n",
        "  MyGiga-Setup.exe --screenshot-mode [--theme <mode>]              Open centered UI (visual verification mode)\n",
        "  MyGiga-Setup.exe --verify-payload [--out <file>]                 Verify embedded MyGiga.exe SHA-256 integrity\n",
        "  MyGiga-Setup.exe --silent [OPTIONS]                              Unattended silent installation\n",
        "  MyGiga-Setup.exe --uninstall --silent [OPTIONS]                  Unattended silent clean uninstallation\n",
        "  MyGiga-Setup.exe --verify-minisig <file> [--pubkey <RW...|key.pub>] [--sig <f.minisig>]\n",
        "  MyGiga-Setup.exe --sign-minisig <file> --seckey-stdin [--passphrase-env <VAR>] [--trusted-comment <str>]\n",
        "  MyGiga-Setup.exe --keygen-minisig [--pubkey-out <f.pub>] [--seckey-out <f.key>] [--passphrase-env <VAR>]\n\n",
        "OPTIONS:\n",
        "  --theme <light|dark|system>  Select Material Design 3 Espresso theme (Light, Dark, System)\n",
        "  --lang <en|fr>               Select UI language (en default, or fr)\n",
        "  --dir <path>                 Target installation or uninstallation directory\n",
        "  --no-shortcuts               Skip creating/removing Start Menu and Desktop shortcuts\n",
        "  --no-autostart               Skip registering/removing the \\MyGiga Scheduled Task\n",
        "  --no-register                Skip Windows Uninstall / UserGpuPreferences registry updates\n",
        "  --no-launch                  Do not launch MyGiga.exe after installation\n",
        "  --unpin-gimate               Run MyGiga.exe --unpin-gimate after installation\n",
        "  --purge-config               Also delete %APPDATA%\\MyGiga during uninstallation\n",
        "  --out <path.json>            Write JSON output report to the specified path\n",
        "  -h, --help                   Show this help text\n",
        "  -V, --version                Show version\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_launch_opens_install_gui() {
        let mode =
            parse_cli_args_with_exe(Path::new(r"C:\dist\MyGiga-Setup.exe"), Vec::<&str>::new())
                .unwrap();
        assert_eq!(
            mode,
            InstallerMode::Gui {
                uninstall: false,
                screenshot_mode: false,
                theme_override: None,
                lang_override: None,
                override_dir: None,
            }
        );
    }

    #[test]
    fn uninstall_exe_filename_auto_switches_to_uninstall_gui() {
        let mode = parse_cli_args_with_exe(
            Path::new(r"C:\Program Files\MyGiga\Uninstall.exe"),
            Vec::<&str>::new(),
        )
        .unwrap();
        assert_eq!(
            mode,
            InstallerMode::Gui {
                uninstall: true,
                screenshot_mode: false,
                theme_override: None,
                lang_override: None,
                override_dir: None,
            }
        );
    }

    #[test]
    fn theme_cli_flag_parses_light_dark_system_and_rejects_invalid() {
        let light = parse_cli_args_with_exe(
            Path::new("MyGiga-Setup.exe"),
            ["--screenshot-mode", "--theme", "light", "--lang", "fr"],
        )
        .unwrap();
        assert_eq!(
            light,
            InstallerMode::Gui {
                uninstall: false,
                screenshot_mode: true,
                theme_override: Some(ThemePreference::Light),
                lang_override: Some(Language::Fr),
                override_dir: None,
            }
        );

        let dark =
            parse_cli_args_with_exe(Path::new("MyGiga-Setup.exe"), ["--theme=dark"]).unwrap();
        assert_eq!(
            dark,
            InstallerMode::Gui {
                uninstall: false,
                screenshot_mode: false,
                theme_override: Some(ThemePreference::Dark),
                lang_override: None,
                override_dir: None,
            }
        );

        let sys = parse_cli_args_with_exe(
            Path::new("MyGiga-Setup.exe"),
            ["--theme", "system", "--uninstall"],
        )
        .unwrap();
        assert_eq!(
            sys,
            InstallerMode::Gui {
                uninstall: true,
                screenshot_mode: false,
                theme_override: Some(ThemePreference::System),
                lang_override: None,
                override_dir: None,
            }
        );

        assert!(
            parse_cli_args_with_exe(Path::new("MyGiga-Setup.exe"), ["--theme", "neon"]).is_err()
        );
    }

    #[test]
    fn uninstall_exe_with_silent_runs_silent_uninstall() {
        let mode = parse_cli_args_with_exe(
            Path::new(r"C:\Program Files\MyGiga\Uninstall.exe"),
            ["--silent", "--purge-config"],
        )
        .unwrap();
        assert_eq!(
            mode,
            InstallerMode::SilentUninstall {
                dir: None,
                purge_config: true,
                no_shortcuts: false,
                no_autostart: false,
                no_register: false,
                out_path: None,
            }
        );
    }

    #[test]
    fn isolated_silent_install_flags_parse_cleanly() {
        let mode = parse_cli_args_with_exe(
            Path::new("MyGiga-Setup.exe"),
            [
                "--silent",
                "--dir",
                r"C:\Temp\mygiga-test",
                "--no-shortcuts",
                "--no-autostart",
                "--no-register",
                "--no-launch",
                "--out",
                r"C:\Temp\report.json",
            ],
        )
        .unwrap();
        assert_eq!(
            mode,
            InstallerMode::SilentInstall {
                dir: Some(PathBuf::from(r"C:\Temp\mygiga-test")),
                no_shortcuts: true,
                no_autostart: true,
                no_register: true,
                no_launch: true,
                unpin_gimate: false,
                out_path: Some(PathBuf::from(r"C:\Temp\report.json")),
            }
        );
    }

    #[test]
    fn minisign_verify_and_sign_cli_flags_parse() {
        let vm_default = parse_cli_args_with_exe(
            Path::new("MyGiga-Setup.exe"),
            ["--verify-minisig", r"dist\MyGiga.exe"],
        )
        .unwrap();
        assert_eq!(
            vm_default,
            InstallerMode::VerifyMinisig {
                file: PathBuf::from(r"dist\MyGiga.exe"),
                pubkey: None,
                sig_file: None,
                out_path: None,
            }
        );

        let vm = parse_cli_args_with_exe(
            Path::new("MyGiga-Setup.exe"),
            [
                "--verify-minisig",
                r"dist\MyGiga.exe",
                "--pubkey",
                "RWRRgC9NnntsobIqXhnCgAiv0UjhLCPj8taGs33BsukBY0yyl3r+H0U7",
            ],
        )
        .unwrap();
        assert_eq!(
            vm,
            InstallerMode::VerifyMinisig {
                file: PathBuf::from(r"dist\MyGiga.exe"),
                pubkey: Some(
                    "RWRRgC9NnntsobIqXhnCgAiv0UjhLCPj8taGs33BsukBY0yyl3r+H0U7".to_string()
                ),
                sig_file: None,
                out_path: None,
            }
        );

        let sm = parse_cli_args_with_exe(
            Path::new("MyGiga-Setup.exe"),
            [
                "--sign-minisig",
                r"dist\MyGiga-Setup.exe",
                "--seckey-stdin",
                "--passphrase-env",
                "MYGIGA_SIGN_PASS",
                "--trusted-comment",
                "MyGiga 2.0.0",
            ],
        )
        .unwrap();
        assert_eq!(
            sm,
            InstallerMode::SignMinisig {
                file: PathBuf::from(r"dist\MyGiga-Setup.exe"),
                seckey_stdin: true,
                passphrase_env: Some("MYGIGA_SIGN_PASS".to_string()),
                trusted_comment: Some("MyGiga 2.0.0".to_string()),
                untrusted_comment: None,
                sig_out: None,
                pubkey_out: None,
                out_path: None,
            }
        );

        assert!(parse_cli_args_with_exe(
            Path::new("MyGiga-Setup.exe"),
            ["--sign-minisig", "foo.exe"]
        )
        .is_err());
    }

    #[test]
    fn unknown_flag_returns_clear_error() {
        let err =
            parse_cli_args_with_exe(Path::new("MyGiga-Setup.exe"), ["--unknown-flag"]).unwrap_err();
        assert!(err.to_string().contains("Unknown option"));
    }
}
