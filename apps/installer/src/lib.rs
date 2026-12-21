//! Library crate root (`mygigainstaller.dll` / `rlib`) exposing domain logic and C-ABI FFI.
//!
//! Deliberately excludes `embedded_assets` so `mygigainstaller.dll` never embeds
//! `MyGiga_payload.bin` or `MyGiga_installer_ui.bin`.

pub mod bundle;
pub mod cli;
pub mod engine;
pub mod ffi;
pub mod i18n;
pub mod payload;
pub mod platform;
pub mod prefs;
pub mod sha256;
pub mod signing;
