//! Build script for `mygiga-installer` (`MyGiga-Setup.exe`).
//!
//! Owns self-contained payload staging (`../../target/release/MyGiga.exe` -> `$OUT_DIR/MyGiga_payload.bin`
//! with `MYGIGA_PAYLOAD_REAL=0/1`), official multi-size Espresso "G" `.ico` (`assets/logo.ico`) +
//! Windows PE `VS_VERSION_INFO` embedding via `rc.exe`, and PE `.edata` exports enforcing Intel UHD iGPU affinity.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PLACEHOLDER_MARKER: &[u8] = b"MYGIGA_PLACEHOLDER_PAYLOAD_NOT_FOR_PRODUCTION_V2_0_0";

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    // 1. Self-contained MyGiga.exe release payload staging
    let rel_payload = "../../target/release/MyGiga.exe";
    println!("cargo:rerun-if-changed={rel_payload}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=assets/logo.png");

    let candidate_payload = manifest_dir.join(rel_payload);
    let staged_payload = out_dir.join("MyGiga_payload.bin");

    let payload_is_real = match fs::metadata(&candidate_payload) {
        Ok(meta) if meta.is_file() && meta.len() > 4096 => {
            fs::copy(&candidate_payload, &staged_payload)
                .expect("Failed to copy target/release/MyGiga.exe into OUT_DIR");
            true
        }
        _ => {
            fs::write(&staged_payload, PLACEHOLDER_MARKER)
                .expect("Failed to write placeholder MyGiga_payload.bin");
            false
        }
    };

    println!(
        "cargo:rustc-env=MYGIGA_PAYLOAD_REAL={}",
        if payload_is_real { "1" } else { "0" }
    );

    // 2. Official repository Minisign public key override (if ../../minisign.pub exists)
    let rel_pubkey = "../../minisign.pub";
    println!("cargo:rerun-if-changed={rel_pubkey}");
    let pubkey_candidate = manifest_dir.join(rel_pubkey);
    if let Ok(raw_pub) = fs::read_to_string(&pubkey_candidate) {
        if let Some(rw_line) = raw_pub.lines().map(str::trim).find(|l| l.starts_with("RW")) {
            println!("cargo:rustc-env=MYGIGA_MINISIGN_PUBKEY={rw_line}");
        }
    }

    // 3. Explicit PE .edata exports pinning OpenGL/DXGI onto the Intel UHD iGPU + UAC requireAdministrator manifest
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

    // 4. Official multi-size Espresso "G" .ico + Windows PE VS_VERSION_INFO resource compilation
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
FILEVERSION 2,0,0,0
PRODUCTVERSION 2,0,0,0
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
            VALUE "FileVersion", "2.0.0.0\0"
            VALUE "InternalName", "MyGiga-Setup\0"
            VALUE "LegalCopyright", "Copyright © 2026 Aurélien Closson\0"
            VALUE "OriginalFilename", "MyGiga-Setup.exe\0"
            VALUE "ProductName", "MyGiga Setup\0"
            VALUE "ProductVersion", "2.0.0\0"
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
