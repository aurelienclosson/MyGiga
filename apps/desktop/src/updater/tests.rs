//! Comprehensive automated unit tests for `MyGiga`'s Zero-Trust Auto-Updater:
//! 1. Strict `cdn.seaow.com` `/updates/mygiga/` URL pinning
//! 2. Ephemeral Ed25519 + Blake2b-512 (`ED`) Minisign verification (raw & Base64) + tamper rejection
//! 3. Exact SHA-256 companion DLL synchronization (same byte size, different content) + shadow delegation
//! 4. Case B Windows DACL / SDDL EoP protection (`SYSTEM` + `Administrators` only)
//! 5. `Postpone` (`1h / 4h / 8h / 24h / never`), higher-version reset, and `autoInstallOnDue`

use super::acl::{
    is_forbidden_user_writable_root, validate_sddl_is_admin_only, ADMIN_ONLY_DIR_SDDL,
    ADMIN_ONLY_FILE_SDDL,
};
use super::client::{evaluate_manifest_for_current, retry_with_backoff};
use super::postpone::{PostponeDisposition, PostponeMode, PostponeRecord};
use super::shadow::{
    evaluate_shadow_delegation_in_dir, stage_verified_shadow_binary_in_dir,
    sync_companion_dlls_by_sha256, ShadowDecision,
};
use super::{
    active_updater_key_id_hex, extract_minisign_pubkey_id_hex, is_pinned_update_url, sha256_file,
    sha256_hex, verify_minisign_bytes, ParsedSemVer, PlatformArtifact, ReleaseChannel, UpdateError,
    UpdateManifest, MYGIGA_UPDATER_PUBKEY_B64, TARGET_PLATFORM_KEY,
};
use base64::Engine as _;
use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;

fn sign_ephemeral_ed(payload: &[u8]) -> (String, String, String) {
    let minisign::KeyPair { pk, sk } =
        minisign::KeyPair::generate_unencrypted_keypair().expect("ephemeral minisign keypair");
    let pk_box = pk.to_box().expect("pk box").into_string();
    let pk_box_b64 = base64::engine::general_purpose::STANDARD.encode(pk_box.as_bytes());
    let sig_box = minisign::sign(
        Some(&pk),
        &sk,
        Cursor::new(payload),
        Some("timestamp:1766232000\tfile:mygiga-windows-x64.exe\tversion:2.1.0"),
        Some("mygiga ephemeral test signature"),
    )
    .expect("minisign sign");
    let sig_raw = sig_box.into_string();
    let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig_raw.as_bytes());
    (pk_box_b64, sig_raw, sig_b64)
}

#[test]
fn url_pinning_accepts_only_cdn_seaow_mygiga_https_default_port() {
    let valid_urls = [
        "https://cdn.seaow.com/updates/mygiga/release/1.0.0/app.exe",
        "https://CDN.SEAOW.COM/updates/mygiga/release/2.0.1/mygiga-windows-x64.exe",
        "https://cdn.seaow.com/updates/mygiga/ptb/latest.json",
        "https://cdn.seaow.com/updates/mygiga/canary/latest.json?verify=1766232000",
        "https://cdn.seaow.com/updates/mygiga/release/2.0.1/MyGiga_2.0.1_x64-setup.exe",
    ];
    for url in valid_urls {
        let pinned = is_pinned_update_url(url)
            .unwrap_or_else(|e| panic!("expected valid pinned URL {url}, got {e}"));
        assert_eq!(pinned.host, "cdn.seaow.com");
    }

    let rejected_urls = [
        // Plaintext HTTP
        "http://cdn.seaow.com/updates/mygiga/release/1.0.0/app.exe",
        // Wrong domains / subdomain spoofing
        "https://evil.seaow.com/updates/mygiga/release/1.0.0/app.exe",
        "https://cdn.seaow.com.attacker.net/updates/mygiga/release/1.0.0/app.exe",
        "https://example.com/updates/mygiga/release/1.0.0/app.exe",
        // Explicit ports (even 443!)
        "https://cdn.seaow.com:8443/updates/mygiga/release/1.0.0/app.exe",
        "https://cdn.seaow.com:443/updates/mygiga/release/1.0.0/app.exe",
        // Credentials in authority
        "https://user:pass@cdn.seaow.com/updates/mygiga/release/1.0.0/app.exe",
        "https://admin@cdn.seaow.com/updates/mygiga/release/1.0.0/app.exe",
        // Paths outside /updates/mygiga/ — INCLUDING Seaow Music's /updates/release/!
        "https://cdn.seaow.com/updates/release/latest.json",
        "https://cdn.seaow.com/updates/release/1.0.0/seaow-music.exe",
        "https://cdn.seaow.com/updates/mygiga_evil/release/1.0.0/app.exe",
        "https://cdn.seaow.com/updates/mygiga/",
        // Traversals, backslashes, percent-encodings, double slashes, fragments
        "https://cdn.seaow.com/updates/mygiga/../release/latest.json",
        "https://cdn.seaow.com/updates/mygiga/release/..%2frelease/app.exe",
        "https://cdn.seaow.com/updates/mygiga/release\\1.0.0\\app.exe",
        "https://cdn.seaow.com/updates/mygiga//release/1.0.0/app.exe",
        "https://cdn.seaow.com/updates/mygiga/release/1.0.0/app.exe#frag",
    ];

    for bad in rejected_urls {
        let err = is_pinned_update_url(bad)
            .expect_err(&format!("expected URL {bad} to be rejected by pinning"));
        assert_eq!(
            err.code(),
            "update_unpinned_host",
            "wrong error code for {bad}"
        );
    }
}

#[test]
fn minisign_verification_accepts_raw_and_base64_and_rejects_tampering() {
    // Verify dedicated MyGiga trust anchor parses cleanly
    let mygiga_key_id = active_updater_key_id_hex();
    assert_eq!(mygiga_key_id.len(), 16);
    assert_eq!(
        extract_minisign_pubkey_id_hex(MYGIGA_UPDATER_PUBKEY_B64).as_deref(),
        Some(mygiga_key_id.as_str())
    );

    let payload = b"MZ\x90\x00MyGiga_ZeroTrust_Signed_Binary_Payload_v2.1.0";
    let (pk_b64, sig_raw, sig_b64) = sign_ephemeral_ed(payload);

    // 1. Accepts raw multi-line Minisign `.sig`
    let norm1 = verify_minisign_bytes(payload, &sig_raw, &pk_b64)
        .expect("raw ASCII Minisign signature must verify");
    assert!(norm1.starts_with("untrusted comment:"));

    // 2. Accepts standard Base64-encoded `.sig` (as in latest.json platforms.<target>.signature)
    let norm2 = verify_minisign_bytes(payload, &sig_b64, &pk_b64)
        .expect("Base64 Minisign signature must verify");
    assert_eq!(norm1, norm2);

    // 3. Rejects empty signature, garbage signature, and empty payload
    assert!(verify_minisign_bytes(payload, "", &pk_b64).is_err());
    assert!(verify_minisign_bytes(payload, "not_a_valid_signature", &pk_b64).is_err());
    assert!(verify_minisign_bytes(b"", &sig_b64, &pk_b64).is_err());

    // 4. Rejects payload modified by a single bit/byte
    let mut tampered = payload.to_vec();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert!(
        verify_minisign_bytes(&tampered, &sig_raw, &pk_b64).is_err(),
        "1-byte modified binary must be rejected"
    );
    assert!(
        verify_minisign_bytes(&tampered, &sig_b64, &pk_b64).is_err(),
        "1-byte modified binary (Base64 sig) must be rejected"
    );

    // 5. Rejects forged signature signed by any other keypair (inter-project isolation)
    let (_other_pk, other_sig_raw, other_sig_b64) = sign_ephemeral_ed(payload);
    assert!(verify_minisign_bytes(payload, &other_sig_raw, &pk_b64).is_err());
    assert!(verify_minisign_bytes(payload, &other_sig_b64, &pk_b64).is_err());
    assert!(verify_minisign_bytes(payload, &sig_b64, MYGIGA_UPDATER_PUBKEY_B64).is_err());
}

#[test]
fn sha256_companion_sync_replaces_same_size_modified_dll_and_shadow_purges_tamper() {
    let root = std::env::temp_dir().join(format!("mygiga_shadow_ut_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let pkg_dir = root.join("pkg");
    let bin_dir = root.join("bin");
    fs::create_dir_all(&pkg_dir).unwrap();
    fs::create_dir_all(&bin_dir).unwrap();

    // Two 4096-byte DLL payloads with IDENTICAL file size (4096 bytes) but 1 byte different
    let dll_v1 = vec![0xAA_u8; 4096];
    let mut dll_v2 = vec![0xAA_u8; 4096];
    dll_v2[2048] = 0x55;
    assert_eq!(dll_v1.len(), dll_v2.len());

    fs::write(pkg_dir.join("companion.dll"), &dll_v2).unwrap();
    fs::write(bin_dir.join("companion.dll"), &dll_v1).unwrap();
    // Stale .old file must also get cleaned during shadow delegation check
    fs::write(bin_dir.join("MyGiga.exe.old"), b"stale").unwrap();

    let replaced = sync_companion_dlls_by_sha256(&pkg_dir, &bin_dir, false).unwrap();
    assert_eq!(
        replaced, 1,
        "DLL with identical byte length but different SHA-256 must be replaced"
    );
    assert_eq!(
        sha256_file(&pkg_dir.join("companion.dll")).unwrap(),
        sha256_hex(&dll_v2)
    );
    assert_eq!(
        sha256_file(&pkg_dir.join("companion.dll")).unwrap(),
        sha256_file(&bin_dir.join("companion.dll")).unwrap()
    );

    // Second sync when SHA-256 already matches performs 0 writes
    let replaced_again = sync_companion_dlls_by_sha256(&pkg_dir, &bin_dir, false).unwrap();
    assert_eq!(replaced_again, 0);

    // Stage a valid signed shadow binary v2.1.0 and verify delegation
    let launcher_exe = pkg_dir.join("MyGiga.exe");
    fs::write(&launcher_exe, b"launcher_v2.0.0").unwrap();

    let shadow_payload = b"MZ_shadow_binary_v2.1.0_signed";
    let (pk_b64, sig_raw, _sig_b64) = sign_ephemeral_ed(shadow_payload);
    stage_verified_shadow_binary_in_dir(
        &bin_dir,
        "MyGiga.exe",
        shadow_payload,
        &sig_raw,
        "2.1.0",
        Some(&pkg_dir),
        false,
    )
    .unwrap();

    // Anti-loop when MYGIGA_NO_SHADOW=1
    assert_eq!(
        evaluate_shadow_delegation_in_dir(
            &launcher_exe,
            ParsedSemVer::parse("2.0.0").unwrap(),
            &bin_dir,
            "MyGiga.exe",
            &pk_b64,
            true,
            false,
        ),
        ShadowDecision::ContinueCurrent
    );

    // Valid signature + newer version -> Delegate (and cleans .old!)
    let decision = evaluate_shadow_delegation_in_dir(
        &launcher_exe,
        ParsedSemVer::parse("2.0.0").unwrap(),
        &bin_dir,
        "MyGiga.exe",
        &pk_b64,
        false,
        false,
    );
    assert!(!bin_dir.join("MyGiga.exe.old").exists());
    assert!(matches!(
        decision,
        ShadowDecision::Delegate {
            shadow_version,
            ..
        } if shadow_version == ParsedSemVer::parse("2.1.0").unwrap()
    ));

    // Tamper 1 byte in bin/MyGiga.exe -> must immediately purge MyGiga.exe, MyGiga.exe.sig, and version.txt!
    let mut corrupted = shadow_payload.to_vec();
    corrupted[5] ^= 0xFF;
    fs::write(bin_dir.join("MyGiga.exe"), &corrupted).unwrap();

    let purged = evaluate_shadow_delegation_in_dir(
        &launcher_exe,
        ParsedSemVer::parse("2.0.0").unwrap(),
        &bin_dir,
        "MyGiga.exe",
        &pk_b64,
        false,
        false,
    );
    assert!(matches!(purged, ShadowDecision::PurgedTamperedShadow(_)));
    assert!(!bin_dir.join("MyGiga.exe").exists());
    assert!(!bin_dir.join("MyGiga.exe.sig").exists());
    assert!(!bin_dir.join("version.txt").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn case_b_eop_acl_validator_enforces_protected_system_and_admins_only() {
    // Hardened directory and file SDDLs pass
    assert!(validate_sddl_is_admin_only(ADMIN_ONLY_DIR_SDDL).is_ok());
    assert!(validate_sddl_is_admin_only(ADMIN_ONLY_FILE_SDDL).is_ok());

    // Unprotected DACL (missing `P` flag -> inherits %ProgramData% CREATOR OWNER / Users write ACEs) fails!
    assert!(
        validate_sddl_is_admin_only("D:(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)").is_err(),
        "unprotected DACL without SE_DACL_PROTECTED must be rejected"
    );

    // Protected DACL granting write/modify (`FA` or `GW`) to `BUILTIN\Users` (`BU`) or `Everyone` (`WD`) fails!
    assert!(
        validate_sddl_is_admin_only("D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;BU)")
            .is_err()
    );
    assert!(validate_sddl_is_admin_only("D:PAI(A;OICI;FA;;;SY)(A;OICI;GW;;;WD)").is_err());

    // %TEMP% / %LOCALAPPDATA% paths are flagged as forbidden user-writable roots
    assert!(is_forbidden_user_writable_root(
        &std::env::temp_dir().join("Seaow")
    ));
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        assert!(is_forbidden_user_writable_root(
            &std::path::PathBuf::from(local).join("Seaow\\MyGiga\\bin")
        ));
    }

    // Channel isolation under %ProgramData%\Seaow\...
    assert_eq!(ReleaseChannel::Release.program_data_dir_name(), "MyGiga");
    assert_eq!(ReleaseChannel::Ptb.program_data_dir_name(), "MyGiga PTB");
    assert_eq!(
        ReleaseChannel::Canary.program_data_dir_name(),
        "MyGiga Canary"
    );
}

#[test]
fn postpone_snooze_expiries_never_mode_version_reset_and_auto_install() {
    let t0 = 1_700_000_000_000_u64;
    let hour = 3_600_000_u64;

    for (mode, hours) in [
        (PostponeMode::Hours1, 1_u64),
        (PostponeMode::Hours4, 4_u64),
        (PostponeMode::Hours8, 8_u64),
        (PostponeMode::Hours24, 24_u64),
    ] {
        let rec = PostponeRecord::new("2.1.0", mode, false, t0);
        assert_eq!(rec.until, Some(t0 + hours * hour));
        assert_eq!(
            rec.evaluate("2.1.0", t0 + hours * hour - 1),
            PostponeDisposition::Suppressed
        );
        assert_eq!(
            rec.evaluate("2.1.0", t0 + hours * hour),
            PostponeDisposition::PromptUser {
                invalidated_record: true
            }
        );
        // Newer version on CDN invalidates active snooze immediately!
        assert_eq!(
            rec.evaluate("2.1.1", t0 + 1_000),
            PostponeDisposition::PromptUser {
                invalidated_record: true
            }
        );
    }

    // `autoInstallOnDue` triggers automatic install at deadline
    let auto_rec = PostponeRecord::new("2.1.0", PostponeMode::Hours4, true, t0);
    assert!(auto_rec.auto_install_on_due);
    assert_eq!(
        auto_rec.evaluate("2.1.0", t0 + 4 * hour - 1),
        PostponeDisposition::Suppressed
    );
    assert_eq!(
        auto_rec.evaluate("2.1.0", t0 + 4 * hour),
        PostponeDisposition::AutoInstallNow
    );
    // Even with autoInstallOnDue, if a newer version 2.2.0 arrives before deadline, prompt user cleanly
    assert_eq!(
        auto_rec.evaluate("2.2.0", t0 + 60_000),
        PostponeDisposition::PromptUser {
            invalidated_record: true
        }
    );

    // `never` mode stays suppressed strictly for the ignored version, and resets on any newer version
    let never_rec = PostponeRecord::new("2.1.0", PostponeMode::Never, true, t0);
    assert!(!never_rec.auto_install_on_due);
    assert_eq!(never_rec.until, None);
    assert_eq!(
        never_rec.evaluate("2.1.0", t0 + 365 * 24 * hour),
        PostponeDisposition::Suppressed
    );
    assert_eq!(
        never_rec.evaluate("2.1.1", t0 + 5_000),
        PostponeDisposition::PromptUser {
            invalidated_record: true
        }
    );
}

#[test]
fn manifest_evaluation_and_transient_retry_backoff_invariants() {
    let mut platforms = BTreeMap::new();
    platforms.insert(
        TARGET_PLATFORM_KEY.to_string(),
        PlatformArtifact {
            signature: "dW50cnVzdGVkIGNvbW1lbnQ6IHRlc3Q=".to_string(),
            url: "https://cdn.seaow.com/updates/mygiga/release/2.1.0/mygiga-windows-x64.exe"
                .to_string(),
        },
    );
    let manifest = UpdateManifest {
        version: "2.1.0".to_string(),
        notes: "Améliorations de stabilité.".to_string(),
        pub_date: Some("2026-12-20T12:00:00Z".to_string()),
        platforms,
    };

    let avail =
        evaluate_manifest_for_current(manifest.clone(), ParsedSemVer::parse("2.0.0").unwrap())
            .unwrap()
            .expect("2.1.0 > 2.0.0 must yield AvailableUpdate");
    assert_eq!(avail.version, "2.1.0");

    // Equal or older version returns None
    assert!(
        evaluate_manifest_for_current(manifest, ParsedSemVer::parse("2.1.0").unwrap())
            .unwrap()
            .is_none()
    );

    // Retry logic: retries transient 503 twice then succeeds on 3rd attempt
    let mut calls = 0usize;
    let ok_val = retry_with_backoff(|_| {
        calls += 1;
        if calls < 3 {
            Err(UpdateError::HttpStatus {
                code: 503,
                message: "Service Unavailable".to_string(),
            })
        } else {
            Ok(42_u32)
        }
    })
    .unwrap();
    assert_eq!(ok_val, 42);
    assert_eq!(calls, 3);

    // Non-transient error (e.g. UnpinnedHost or HTTP 404) does NOT retry
    let mut bad_calls = 0usize;
    let err = retry_with_backoff::<(), _>(|_| {
        bad_calls += 1;
        Err(UpdateError::HttpStatus {
            code: 404,
            message: "Not Found".to_string(),
        })
    })
    .unwrap_err();
    assert_eq!(bad_calls, 1);
    assert_eq!(err.code(), "update_http_status");
}

#[test]
fn mgpktail_shadow_staging_preserves_verbatim_sig_and_extracts_companions() {
    let root = std::env::temp_dir().join(format!("mygiga_mgpktail_ut_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let pkg_dir = root.join("pkg");
    let bin_dir = root.join("bin");
    fs::create_dir_all(&pkg_dir).unwrap();
    fs::create_dir_all(&bin_dir).unwrap();

    // Older v2.0.0 launcher & DLL in package_dir
    let launcher_exe = pkg_dir.join("MyGiga.exe");
    fs::write(&launcher_exe, b"MZ_launcher_v2.0.0").unwrap();
    fs::write(pkg_dir.join("mygigadesktop.dll"), b"OLD_DESKTOP_DLL_V200").unwrap();
    fs::write(pkg_dir.join("flutter_windows.dll"), b"OLD_FLUTTER_DLL_V200").unwrap();

    // Newer v2.1.0 PE + MGPKV1 companion bundle + MGPKTAIL trailer signed as a single unit
    let new_pe = b"MZ_shadow_binary_v2.1.0_pe";
    let new_desktop_dll = b"NEW_DESKTOP_DLL_V210";
    let new_flutter_dll = b"NEW_FLUTTER_DLL_V210";
    let new_icu = b"NEW_ICU_DAT_V210";
    let new_asset = b"NEW_ASSET_BLOB_V210";

    let signed_payload = crate::bundle::append_mgpk_tail(
        new_pe,
        &[
            ("flutter_windows.dll", new_flutter_dll),
            ("mygigadesktop.dll", new_desktop_dll),
            ("data/icudtl.dat", new_icu),
            ("data/flutter_assets/kernel_blob.bin", new_asset),
        ],
    )
    .unwrap();

    let (pk_b64, sig_raw, _sig_b64) = sign_ephemeral_ed(&signed_payload);
    stage_verified_shadow_binary_in_dir(
        &bin_dir,
        "MyGiga.exe",
        &signed_payload,
        &sig_raw,
        "2.1.0",
        Some(&pkg_dir),
        false,
    )
    .unwrap();

    // Full MyGiga.exe bytes must remain bit-for-bit identical for Minisign re-verification
    assert_eq!(
        fs::read(bin_dir.join("MyGiga.exe")).unwrap(),
        signed_payload
    );
    assert_eq!(
        fs::read(bin_dir.join("flutter_windows.dll")).unwrap(),
        new_flutter_dll
    );
    assert_eq!(
        fs::read(bin_dir.join("mygigadesktop.dll")).unwrap(),
        new_desktop_dll
    );
    assert_eq!(fs::read(bin_dir.join("data/icudtl.dat")).unwrap(), new_icu);
    assert_eq!(
        fs::read(bin_dir.join("data/flutter_assets/kernel_blob.bin")).unwrap(),
        new_asset
    );

    // Delegation from older v2.0.0 launcher must verify signature AND keep v2.1.0 DLLs intact!
    let decision = evaluate_shadow_delegation_in_dir(
        &launcher_exe,
        ParsedSemVer::parse("2.0.0").unwrap(),
        &bin_dir,
        "MyGiga.exe",
        &pk_b64,
        false,
        false,
    );
    assert!(matches!(
        decision,
        ShadowDecision::Delegate {
            shadow_version,
            ..
        } if shadow_version == ParsedSemVer::parse("2.1.0").unwrap()
    ));
    assert_eq!(
        fs::read(bin_dir.join("mygigadesktop.dll")).unwrap(),
        new_desktop_dll,
        "evaluate_shadow_delegation_in_dir must not overwrite newer MGPKTAIL companion DLLs"
    );

    let _ = fs::remove_dir_all(&root);
}
