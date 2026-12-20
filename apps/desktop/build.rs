//! Build script for `MyGiga.exe` (`mygigadesktop`).
//!
//! Embeds the official multi-resolution Espresso **"G"** Windows `.ico` asset
//! (`16, 24, 32, 48, 64, 128, 256 px`), links Windows PE `VS_VERSION_INFO` metadata and the
//! `requireAdministrator` UAC application manifest, and exports `NvOptimusEnablement` /
//! `AmdPowerXpressRequestHighPerformance` symbols so hybrid graphics drivers keep UI rendering
//! pinned to the integrated GPU.

use std::env;
use std::path::Path;

const UAC_ADMIN_MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=assets/logo.png");
    println!("cargo:rerun-if-env-changed=MYGIGA_UPDATER_PUBKEY_B64");
    println!("cargo:rerun-if-env-changed=MYGIGA_MINISIGN_PUBKEY");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-arg-bin=MyGiga=/EXPORT:NvOptimusEnablement,DATA");
        println!(
            "cargo:rustc-link-arg-bin=MyGiga=/EXPORT:AmdPowerXpressRequestHighPerformance,DATA"
        );

        let ico_path = Path::new("assets/logo.ico");
        assert!(
            ico_path.exists(),
            "Official multi-size icon missing at apps/desktop/assets/logo.ico"
        );

        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/logo.ico");
        res.set_manifest(UAC_ADMIN_MANIFEST);
        res.set("ProductName", "MyGiga");
        res.set(
            "FileDescription",
            "MyGiga — Native Hardware, Fan Curve & Overclocking Suite for Gigabyte Gaming A16",
        );
        res.set("FileVersion", "2.0.0.0");
        res.set("ProductVersion", "2.0.0.0");
        res.set("CompanyName", "Aurélien Closson");
        res.set("LegalCopyright", "Copyright © 2026 Aurélien Closson");
        res.set("OriginalFilename", "MyGiga.exe");
        res.set("InternalName", "MyGiga");
        if let Err(err) = res.compile() {
            println!("cargo:warning=winresource compile warning: {err}");
        }
    }
}
