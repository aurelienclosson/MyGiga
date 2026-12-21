//! Build script for `mygigainstaller` (`MyGiga-Setup.exe` & `mygigainstaller.dll`).
//!
//! Stages `../../target/release/MyGiga_bundle.mgpk` -> `$OUT_DIR/MyGiga_payload.bin` (`MYGIGA_PAYLOAD_REAL=0/1`)
//! and `../../target/installer_build/release/MyGiga_installer_ui.mgpk` -> `$OUT_DIR/MyGiga_installer_ui.bin`
//! (`MYGIGA_INSTALLER_UI_REAL=0/1`), embeds the official Espresso "G" `.ico` + `VS_VERSION_INFO` into
//! `MyGiga-Setup.exe`, and exports `NvOptimusEnablement = 0` / `AmdPowerXpressRequestHighPerformance = 0`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PLACEHOLDER_MARKER: &[u8] = b"MYGIGA_PLACEHOLDER_PAYLOAD_NOT_FOR_PRODUCTION_V2_0_0";
const UI_PLACEHOLDER_MARKER: &[u8] = b"MYGIGA_PLACEHOLDER_INSTALLER_UI_NOT_FOR_PRODUCTION_V2_0_0";

fn stage_optional_bundle(
    candidate: &Path,
    dest: &Path,
    placeholder: &[u8],
    min_real_bytes: u64,
    label: &str,
) -> bool {
    match fs::metadata(candidate) {
        Ok(meta) if meta.is_file() && meta.len() >= min_real_bytes => {
            fs::copy(candidate, dest).unwrap_or_else(|e| {
                panic!("Failed to copy {label} ({}): {e}", candidate.display())
            });
            true
        }
        _ => {
            fs::write(dest, placeholder)
                .unwrap_or_else(|e| panic!("Failed to write placeholder for {label}: {e}"));
            false
        }
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    let rel_payload = "../../target/release/MyGiga_bundle.mgpk";
    let rel_ui_bundle = "../../target/installer_build/release/MyGiga_installer_ui.mgpk";

    println!("cargo:rerun-if-changed={rel_payload}");
    println!("cargo:rerun-if-changed={rel_ui_bundle}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=assets/logo.png");
    println!("cargo:rerun-if-env-changed=MYGIGA_UPDATER_PUBKEY_B64");
    println!("cargo:rerun-if-env-changed=MYGIGA_MINISIGN_PUBKEY");

    let candidate_payload = manifest_dir.join(rel_payload);
    let staged_payload = out_dir.join("MyGiga_payload.bin");
    let payload_is_real = stage_optional_bundle(
        &candidate_payload,
        &staged_payload,
        PLACEHOLDER_MARKER,
        4096,
        "MyGiga_bundle.mgpk",
    );

    let candidate_ui = manifest_dir.join(rel_ui_bundle);
    let staged_ui = out_dir.join("MyGiga_installer_ui.bin");
    let ui_is_real = stage_optional_bundle(
        &candidate_ui,
        &staged_ui,
        UI_PLACEHOLDER_MARKER,
        4096,
        "MyGiga_installer_ui.mgpk",
    );

    println!(
        "cargo:rustc-env=MYGIGA_PAYLOAD_REAL={}",
        if payload_is_real { "1" } else { "0" }
    );
    println!(
        "cargo:rustc-env=MYGIGA_INSTALLER_UI_REAL={}",
        if ui_is_real { "1" } else { "0" }
    );

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        println!("cargo:rustc-link-arg-bin=MyGiga-Setup=/NOIMPLIB");
        println!("cargo:rustc-link-arg-bin=MyGiga-Setup=/NOEXP");
        println!("cargo:rustc-link-arg-bin=MyGiga-Setup=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=MyGiga-Setup=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'"
        );
        println!("cargo:rustc-link-arg-bin=MyGiga-Setup=/EXPORT:NvOptimusEnablement,DATA");
        println!(
            "cargo:rustc-link-arg-bin=MyGiga-Setup=/EXPORT:AmdPowerXpressRequestHighPerformance,DATA"
        );
    }

    if target_os == "windows" {
        let ico_path = manifest_dir.join("assets").join("logo.ico");
        assert!(
            ico_path.is_file(),
            "Missing official icon asset: {}",
            ico_path.display()
        );

        let rc_path = out_dir.join("mygiga_setup.rc");
        let res_path = out_dir.join("mygiga_setup.res");
        write_utf16le_rc(&rc_path, &ico_path);

        if let Some(rc_exe) = locate_windows_rc_exe() {
            let status = Command::new(&rc_exe)
                .arg("/nologo")
                .arg("/fo")
                .arg(&res_path)
                .arg(&rc_path)
                .status();

            match status {
                Ok(s) if s.success() && res_path.exists() => {
                    println!(
                        "cargo:rustc-link-arg-bin=MyGiga-Setup={}",
                        res_path.display()
                    );
                }
                Ok(s) => {
                    println!("cargo:warning=rc.exe exited with {s}, PE resources skipped");
                }
                Err(e) => {
                    println!("cargo:warning=Failed to invoke rc.exe ({e})");
                }
            }
        } else {
            println!("cargo:warning=rc.exe not found in Windows Kits");
        }
    }
}

fn write_utf16le_rc(rc_path: &Path, ico_path: &Path) {
    let escaped_ico = ico_path.to_string_lossy().replace('\\', "\\\\");
    let rc_text = format!(
        r#"1 ICON "{escaped_ico}"

1 VERSIONINFO
FILEVERSION 2,1,0,0
PRODUCTVERSION 2,1,0,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040c04b0"
        BEGIN
            VALUE "CompanyName", "Aurélien Closson\0"
            VALUE "FileDescription", "MyGiga Standalone Windows Installer & Uninstaller\0"
            VALUE "FileVersion", "2.1.0.0\0"
            VALUE "InternalName", "MyGiga-Setup\0"
            VALUE "LegalCopyright", "Copyright © 2026 Aurélien Closson\0"
            VALUE "OriginalFilename", "MyGiga-Setup.exe\0"
            VALUE "ProductName", "MyGiga Setup\0"
            VALUE "ProductVersion", "2.1.0\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x040c, 1200
    END
END
"#
    );

    let mut bytes = Vec::with_capacity(2 + rc_text.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for u in rc_text.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(rc_path, bytes).expect("Failed to write mygiga_setup.rc");
}

fn locate_windows_rc_exe() -> Option<PathBuf> {
    if let Ok(ver_bin) = env::var("WindowsSdkVerBinPath") {
        let p = PathBuf::from(ver_bin).join("x64").join("rc.exe");
        if p.is_file() {
            return Some(p);
        }
    }

    let kits_roots = [
        PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin"),
        PathBuf::from(r"C:\Program Files\Windows Kits\10\bin"),
    ];
    for root in &kits_roots {
        if let Ok(entries) = fs::read_dir(root) {
            let mut candidates: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("x64").join("rc.exe"))
                .filter(|p| p.is_file())
                .collect();
            candidates.sort();
            if let Some(newest) = candidates.pop() {
                return Some(newest);
            }
        }
    }

    None
}
