//! Pure-Rust shared hardware and Windows performance domain core (`mygigacore`).
//!
//! Owns all UI-independent hardware and OS subsystems for **MyGiga**:
//! - [`hw`]: Gigabyte Gaming A16 (`GA6CVH`) ACPI/WMI (`GB_WMIACPI_Get` / `GB_WMIACPI_Set`),
//!   monotonic 2D manual fan curve controller with `>= 85 °C` / `>= 90 °C` thermal safety floor
//!   and deterministic EC `Drop` failsafe, EC battery charge thresholds (`60% / 80% / 100%`),
//!   and 51-byte USB-HID Microsoft `LampArray` RGB keyboard control with idle keep-alive.
//! - [`perf`]: Windows `powrprof` CPU Boost / Max Frequency / EPP tuning, internal panel refresh
//!   rate switching (`60 Hz` / `165 Hz+`), `D3cold`-safe dynamic `nvml.dll` RTX 5060 telemetry and
//!   bounded Core/VRAM clock offsets with crash-safe boot sentinel, signed PnP + Windows Update COM
//!   driver inventory & Authenticode-verified installer, Gaming RAM Boost, `.bak`-safe Anti-GiMATE
//!   unpinner/service toggle, and UAC-free Scheduled Task autostart.

pub mod hw;
pub mod perf;
