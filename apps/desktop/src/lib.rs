//! Native Rust domain library (`mygigadesktop.dll`) for the **MyGiga** Flutter Desktop
//! Material Design 3 application on Windows 11.
//!
//! Exposes a panic-safe C-ABI FFI surface ([`ffi`]) backed by `mygigacore` hardware/performance
//! controllers, headless application state ([`app`], [`actions`], [`snapshot`]), Win32 tray and
//! single-instance integration ([`platform`]), CLI diagnostics ([`cli`]), and the Zero-Trust
//! Minisign auto-updater ([`updater`]) with `MGPKTAIL` shadow bundle continuity ([`bundle`]).

pub mod actions;
pub mod app;
pub mod bridge;
pub mod bundle;
pub mod cli;
pub mod config;
pub mod ffi;
pub mod i18n;
pub mod platform;
pub mod snapshot;
pub mod updater;
