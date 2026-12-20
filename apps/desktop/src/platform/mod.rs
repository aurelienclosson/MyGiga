//! Windows platform integration for `mygigadesktop`: DirectX 12 low-power iGPU affinity & built-in
//! Minisign trust anchor verification (`igpu`), system tray controller (`tray`), and Win32
//! single-instance mutex, elevation, and window geometry helpers (`win32`).

pub mod igpu;
pub mod tray;
pub mod win32;
