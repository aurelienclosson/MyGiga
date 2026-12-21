use super::*;

#[test]
fn default_launch_opens_install_gui() {
    let mode = parse_cli_args_with_exe(Path::new(r"C:\dist\MyGiga-Setup.exe"), Vec::<&str>::new())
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

    let dark = parse_cli_args_with_exe(Path::new("MyGiga-Setup.exe"), ["--theme=dark"]).unwrap();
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

    assert!(parse_cli_args_with_exe(Path::new("MyGiga-Setup.exe"), ["--theme", "neon"]).is_err());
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
            pubkey: Some("RWRRgC9NnntsobIqXhnCgAiv0UjhLCPj8taGs33BsukBY0yyl3r+H0U7".to_string()),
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

    assert!(
        parse_cli_args_with_exe(Path::new("MyGiga-Setup.exe"), ["--sign-minisig", "foo.exe"])
            .is_err()
    );
}

#[test]
fn unknown_flag_returns_clear_error() {
    let err =
        parse_cli_args_with_exe(Path::new("MyGiga-Setup.exe"), ["--unknown-flag"]).unwrap_err();
    assert!(err.to_string().contains("Unknown option"));
}

#[test]
fn pack_mgpk_and_pack_tail_flags_parse() {
    let m1 = parse_cli_args_with_exe(
        Path::new("MyGiga-Setup.exe"),
        ["--pack-mgpk", r"target\bundle", r"target\out.mgpk"],
    )
    .unwrap();
    assert_eq!(
        m1,
        InstallerMode::PackMgpk {
            src_dir: PathBuf::from(r"target\bundle"),
            out_mgpk: PathBuf::from(r"target\out.mgpk"),
        }
    );

    let m2 = parse_cli_args_with_exe(
        Path::new("MyGiga-Setup.exe"),
        [
            "--pack-tail",
            r"target\MyGiga.exe",
            r"target\companion",
            r"dist\MyGiga.exe",
        ],
    )
    .unwrap();
    assert_eq!(
        m2,
        InstallerMode::PackTail {
            base_exe: PathBuf::from(r"target\MyGiga.exe"),
            companion_dir: PathBuf::from(r"target\companion"),
            out_exe: PathBuf::from(r"dist\MyGiga.exe"),
        }
    );
}
