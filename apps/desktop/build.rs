//! Build script for `mygigadesktop.dll` (`mygigadesktop`).
//!
//! Links Windows PE `VS_VERSION_INFO` metadata and watches embedded logo and Minisign trust
//! anchor environment overrides.

use std::env;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=assets/logo.png");
    println!("cargo:rerun-if-env-changed=MYGIGA_UPDATER_PUBKEY_B64");
    println!("cargo:rerun-if-env-changed=MYGIGA_MINISIGN_PUBKEY");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let logo_png = Path::new("assets/logo.png");
        assert!(
            logo_png.exists(),
            "Official logo PNG missing at apps/desktop/assets/logo.png"
        );

        let mut res = winresource::WindowsResource::new();
        res.set("ProductName", "MyGiga");
        res.set(
            "FileDescription",
            "MyGiga — Native Hardware, Fan Curve & Overclocking Core Library",
        );
        res.set("FileVersion", "2.1.0.0");
        res.set("ProductVersion", "2.1.0.0");
        res.set("CompanyName", "Aurélien Closson");
        res.set("LegalCopyright", "Copyright © 2026 Aurélien Closson");
        res.set("OriginalFilename", "mygigadesktop.dll");
        res.set("InternalName", "mygigadesktop");
        if let Err(err) = res.compile() {
            println!("cargo:warning=winresource compile warning: {err}");
        }
    }
}
