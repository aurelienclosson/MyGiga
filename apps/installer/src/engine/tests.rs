//! Isolated unit tests for install/uninstall file layout, Windows 11 registry metadata formatting,
//! `MGPKV1` bundle extraction/cleanup, deferred self-delete, and zero-host-mutation round-trips.

use super::*;
use crate::bundle::pack_entries;

#[test]
fn default_install_dirs_match_privilege_level() {
    let admin_dir = default_install_dir(true);
    assert!(admin_dir.to_string_lossy().ends_with("MyGiga"));
    assert!(admin_dir.to_string_lossy().contains("Program Files"));

    let user_dir = default_install_dir(false);
    assert!(user_dir.to_string_lossy().ends_with(r"Programs\MyGiga"));
}

#[test]
fn default_and_gui_install_options_enable_autostart_and_igpu_by_default() {
    let admin_defaults = InstallOptions::default_for_privilege(true);
    assert!(admin_defaults.start_menu_shortcut);
    assert!(admin_defaults.desktop_shortcut);
    assert!(admin_defaults.autostart_windows);
    assert!(admin_defaults.force_igpu);
    assert!(admin_defaults.register_uninstall);
    assert!(!admin_defaults.unpin_gimate);
    assert!(admin_defaults.launch_after_install);

    let gui_opts = build_gui_install_options(
        PathBuf::from(r"C:\Program Files\MyGiga"),
        false,
        true,
        false,
    );
    assert!(!gui_opts.start_menu_shortcut);
    assert!(gui_opts.desktop_shortcut);
    assert!(!gui_opts.launch_after_install);
    assert!(
        gui_opts.autostart_windows,
        "No-UAC autostart must stay enabled by default in GUI installs"
    );
    assert!(
        gui_opts.force_igpu,
        "Intel UHD iGPU rendering affinity must stay enabled by default in GUI installs"
    );
    assert!(gui_opts.register_uninstall);
    assert!(!gui_opts.unpin_gimate);
}

#[test]
fn uninstall_registry_metadata_matches_windows11_spec() {
    let dir = Path::new(r"C:\Program Files\MyGiga");
    let meta = format_uninstall_registry_metadata(dir, 5_654_016 + 2_100_000);
    assert_eq!(meta.display_name, "MyGiga");
    assert_eq!(meta.display_version, "2.1.0");
    assert_eq!(meta.publisher, "MyGiga Project");
    assert_eq!(meta.display_icon, r"C:\Program Files\MyGiga\MyGiga.exe,0");
    assert_eq!(meta.install_location, r"C:\Program Files\MyGiga");
    assert_eq!(
        meta.uninstall_string,
        r#""C:\Program Files\MyGiga\Uninstall.exe" --uninstall"#
    );
    assert_eq!(
        meta.quiet_uninstall_string,
        r#""C:\Program Files\MyGiga\Uninstall.exe" --uninstall --silent"#
    );
    assert_eq!(meta.estimated_size_kb, 7573);
    assert_eq!(meta.no_modify, 1);
    assert_eq!(meta.no_repair, 1);
}

#[test]
fn isolated_temp_install_and_uninstall_roundtrip_without_host_mutation() {
    let root_tmp =
        std::env::temp_dir().join(format!("mygiga_engine_roundtrip_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root_tmp);
    fs::create_dir_all(&root_tmp).unwrap();

    let install_dir = root_tmp.join("installed");
    let fake_cfg_dir = root_tmp.join("appdata_mygiga");
    fs::create_dir_all(&fake_cfg_dir).unwrap();
    fs::write(fake_cfg_dir.join("config.json"), b"{}").unwrap();

    let fake_installer_src = root_tmp.join("MyGiga-Setup.exe");
    let mut fake_pe = vec![0x90u8; 8192];
    fake_pe[0] = b'M';
    fake_pe[1] = b'Z';
    fs::write(&fake_installer_src, &fake_pe).unwrap();

    let opts = InstallOptions {
        install_dir: install_dir.clone(),
        start_menu_shortcut: false,
        desktop_shortcut: false,
        autostart_windows: false,
        force_igpu: false,
        register_uninstall: false,
        unpin_gimate: false,
        launch_after_install: false,
        payload_path: None,
    };

    assert!(execute_install_internal(
        &opts,
        false,
        b"PLACEHOLDER",
        &fake_installer_src,
        false,
        |_, _| {}
    )
    .is_err());

    let inst_rep =
        execute_install_internal(&opts, true, &fake_pe, &fake_installer_src, false, |_, _| {})
            .expect("Isolated PE install succeeded");

    assert!(inst_rep.success);
    assert!(install_dir.join("MyGiga.exe").is_file());
    assert!(install_dir.join("Uninstall.exe").is_file());
    assert!(install_dir.join("install-manifest.json").is_file());
    assert!(inst_rep.start_menu_shortcut.is_none());
    assert!(inst_rep.desktop_shortcut.is_none());
    assert!(inst_rep.autostart_method.is_none());
    assert!(!inst_rep.igpu_registered);
    assert!(inst_rep.uninstall_registry_hive.is_none());

    let uninst_opts = UninstallOptions {
        install_dir: install_dir.clone(),
        purge_config: true,
        no_shortcuts: true,
        no_autostart: true,
        no_register: true,
        custom_config_dir: Some(fake_cfg_dir.clone()),
        defer_uninstaller_self_delete: false,
    };

    let uninst_rep =
        execute_uninstall_internal(&uninst_opts, &fake_installer_src, false, |_, _| {})
            .expect("Isolated uninstall succeeded");

    assert!(uninst_rep.success);
    assert!(!install_dir.exists(), "Empty install dir must be removed");
    assert!(
        !fake_cfg_dir.exists(),
        "Fake config dir must be purged when purge_config is true"
    );

    let _ = fs::remove_dir_all(&root_tmp);
}

#[test]
fn mgpk_bundle_install_and_deferred_uninstall_roundtrip() {
    let root_tmp = std::env::temp_dir().join(format!(
        "mygiga_engine_mgpk_roundtrip_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root_tmp);
    fs::create_dir_all(&root_tmp).unwrap();

    let install_dir = root_tmp.join("installed_bundle");
    let fake_installer_src = root_tmp.join("MyGiga-Setup.exe");
    let mut fake_pe = vec![0x90u8; 8192];
    fake_pe[0] = b'M';
    fake_pe[1] = b'Z';
    fs::write(&fake_installer_src, &fake_pe).unwrap();

    let bundle_bytes = pack_entries(&[
        ("MyGiga.exe", fake_pe.as_slice()),
        ("flutter_windows.dll", b"MZ_FLUTTER" as &[u8]),
        ("mygigadesktop.dll", b"MZ_RUST" as &[u8]),
        ("data/flutter_assets/AssetManifest.json", b"{}" as &[u8]),
    ])
    .unwrap();
    let bundle_path = root_tmp.join("MyGiga_payload.mgpk");
    fs::write(&bundle_path, &bundle_bytes).unwrap();

    let opts = InstallOptions {
        install_dir: install_dir.clone(),
        start_menu_shortcut: false,
        desktop_shortcut: false,
        autostart_windows: false,
        force_igpu: false,
        register_uninstall: false,
        unpin_gimate: false,
        launch_after_install: false,
        payload_path: Some(bundle_path.clone()),
    };

    let inst_rep = execute_install_from_path(&opts, &bundle_path, &fake_installer_src, |_, _| {})
        .expect("Bundle install succeeded");

    assert_eq!(inst_rep.installed_files.len(), 4);
    assert!(install_dir.join("MyGiga.exe").is_file());
    assert!(install_dir.join("flutter_windows.dll").is_file());
    assert!(install_dir.join("mygigadesktop.dll").is_file());
    assert!(install_dir
        .join("data/flutter_assets/AssetManifest.json")
        .is_file());
    assert!(install_dir.join("Uninstall.exe").is_file());

    // Simulate Uninstall.exe -> MyGiga-Setup.exe -> mygiga_setup_ui.exe deferred self-delete:
    let deferred_opts = UninstallOptions {
        install_dir: install_dir.clone(),
        purge_config: false,
        no_shortcuts: true,
        no_autostart: true,
        no_register: true,
        custom_config_dir: None,
        defer_uninstaller_self_delete: true,
    };
    let rep_deferred = execute_uninstall_internal(
        &deferred_opts,
        &install_dir.join("Uninstall.exe"),
        false,
        |_, _| {},
    )
    .expect("Deferred uninstall succeeded");

    assert!(!rep_deferred.scheduled_self_delete);
    assert!(!install_dir.join("MyGiga.exe").exists());
    assert!(!install_dir.join("flutter_windows.dll").exists());
    assert!(!install_dir.join("mygigadesktop.dll").exists());
    assert!(!install_dir.join("data").exists());
    assert!(
        install_dir.join("Uninstall.exe").is_file(),
        "Uninstall.exe must remain intact while deferred"
    );

    let _ = fs::remove_dir_all(&root_tmp);
}
