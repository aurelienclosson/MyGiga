//! Binary-only embedded payload and Flutter Installer UI bundle slices (`[[bin]] MyGiga-Setup` only).
//!
//! Kept strictly outside `src/lib.rs` (`mygigainstaller.dll`) to eliminate recursive self-embedding
//! and prevent duplicating the desktop payload inside the FFI DLL.

/// Embedded `MyGiga_bundle.mgpk` archive (or placeholder marker when `MYGIGA_PAYLOAD_REAL=0`).
pub static EMBEDDED_PAYLOAD: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/MyGiga_payload.bin"));

/// Embedded `MyGiga_installer_ui.mgpk` Flutter UI bundle (or placeholder marker when `MYGIGA_INSTALLER_UI_REAL=0`).
pub static EMBEDDED_INSTALLER_UI: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/MyGiga_installer_ui.bin"));

/// Returns `true` only when `build.rs` staged a real `MyGiga_bundle.mgpk`.
pub const fn is_payload_real() -> bool {
    let raw = env!("MYGIGA_PAYLOAD_REAL").as_bytes();
    raw.len() == 1 && raw[0] == b'1'
}

/// Returns `true` only when `build.rs` staged a real `MyGiga_installer_ui.mgpk`.
pub const fn is_installer_ui_real() -> bool {
    let raw = env!("MYGIGA_INSTALLER_UI_REAL").as_bytes();
    raw.len() == 1 && raw[0] == b'1'
}
