# Changelog

All notable changes to **MyGiga** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [2.0.0] - 2026-12-20

### Added
- **Rebrand & Official Material Design 3 Espresso Suite (`MyGiga.exe`)**:
  - Upgraded and unified the application into **MyGiga v2.0.0** (`requireAdministrator` Win32 UAC manifest) with an official Google **Material 3 Design Kit** 5-tab French interface (`Accueil`, `Ventilation`, `Overclocking`, `Pilotes`, `Système`) in **Light & Dark "Espresso"** (`Clair · Sombre · Système`), embedded `Roboto` + `Material Symbols Rounded` fonts, de-speckled Espresso `"G"` emblem, unified 1-click `Services Gigabyte (GiMATE)` replacement, and `%APPDATA%\MyGiga\config.json` confinement.
  - Forced **Intel UHD iGPU** DirectX 12 `LowPower` rendering affinity (`NvOptimusEnablement = 0`, `AmdPowerXpressRequestHighPerformance = 0`, `GpuPreference=1;`) across both `MyGiga.exe` and `MyGiga-Setup.exe` so the discrete `NVIDIA GeForce RTX 5060 Laptop GPU` stays in `D3cold` sleep on battery.
  - Added dual-layer **Keyboard Always-Lit on Idle** (`Maintenir allumé en inactivité` / `keep_awake_on_idle`): combines WMI EC `SetPs2KbAutoMode(0)` (`MethodId 217`) and 4-second zero-flicker 51-byte USB-HID `LampArray` refreshes preventing Windows USB Selective Suspend on `VID_0414&PID_8105`, while pausing automatically when the display turns off or the laptop sleeps (`GUID_CONSOLE_DISPLAY_STATE`).
- **Interactive 2D Manual Fan Curve Engine (`crates/a16-hw`)**:
  - Monotonic 4–8 point 2D fan curves for **CPU Fan 1** and **GPU Fan 2** (`0..=229` EC scaling via `GB_WMIACPI_Set`), independent or linked mode, programmable hysteresis (`1..=8 °C`), 4 curve presets (`Silencieux`, `Linéaire`, `Gaming`, `Max 100%`), mandatory thermal safety floor (`>= 85 °C` -> `>= 80%`, `>= 90 °C` -> `100%`), and deterministic `Drop` failsafe restoring hardware auto-fan control.
- **GPU & CPU Overclocking Studio (`crates/a16-perf`)**:
  - Dynamic `nvml.dll` / `nvapi64.dll` RTX 5060 Core Clock VF offset (`-200..=+250 MHz`) and VRAM Clock VF offset (`-500..=+1000 MHz`) with 1-click Stock (`0 MHz`) reset and crash-safe opt-in startup guard, paired with Windows `powrprof` CPU Boost Mode, `PROCFREQMAX` frequency cap, and AC/DC EPP controls.
- **Live Driver Checker & Direct Installer (`crates/a16-perf`)**:
  - Live `GA6CVH` signed PnP driver inventory (`Win32_PnPSignedDriver` for RTX 5060, Intel UHD, Wi-Fi/BT, Audio, LAN, Chipset, BIOS), Windows Update COM (`Microsoft.Update.Session`) + `winget` update checking, and direct silent/interactive update installation.
- **Standalone Material 3 Installer & Pure-Rust Minisign Pipeline (`crates/mygiga-installer`, `scripts/`)**:
  - Self-contained `requireAdministrator` `MyGiga-Setup.exe` graphical (streamlined 3-option shortcut/launch wizard with automatic Intel UHD iGPU pinning and UAC-free `\MyGiga` Scheduled Task Windows autostart enabled by default) & `--silent` Windows installer/uninstaller embedding `MyGiga.exe` (`MYGIGA_PAYLOAD_REAL=1`), Win32 COM `IShellLinkW` shortcuts, and Windows 11 Installed Apps registration.
  - Embedded pure-Rust **Minisign (Ed25519)** verification (`--verify-minisig`) and zero-disk stdin signing (`--sign-minisig --seckey-stdin`) anchored to [minisign.pub](./minisign.pub) (`481DFBE96ADEDA3F`), paired with **Bitwarden CLI (`bw` on `https://vault.seaow.com`)** in-memory release signing scripts (`scripts/sign_release.ps1` and `crates/mygiga-installer/scripts/sign-release.ps1`).
- **Open-Source Governance & CI/CD**:
  - Adopted `PolyForm-Noncommercial-1.0.0` ([LICENSE](./LICENSE), [NOTICE](./NOTICE), [TRADEMARK.md](./TRADEMARK.md)), [CONTRIBUTING.md](./CONTRIBUTING.md), [AGENTS.md](./AGENTS.md), [SECURITY.md](./SECURITY.md), [docs/architecture.md](./docs/architecture.md), and GitHub Actions CI/Release workflows (`.github/workflows/`).

---

## [1.0.0] - 2026-12-20

### Added
- Initial pure-Rust **GigaHelper A16** foundation verified on **GIGABYTE GAMING A16 CVH (`GA6CVH`, BIOS `FB06`, Intel Core i5-13420H + NVIDIA GeForce RTX 5060 Laptop GPU)**:
  - `GB_WMIACPI` (`ACPI\PNP0C14\DCK_0`) fan profiles (`Silencieux`, `Équilibré`, `Performance`, `Turbo 100%`) + `SmartAutoProfile` hysteresis, live CPU/GPU/RPM/Battery telemetry, and EC battery charge limits (`60% / 80% / 100%`).
  - 51-byte USB-HID `LampArray` (`0x0414:0x8105`, `UsagePage 0x0059`) RGB keyboard lighting effects and brightness control.
  - `powrprof` CPU Boost Mode & EPP control, Win32 internal display `60 Hz / 165 Hz` switching, `D3cold`-safe NVML polling, `K32EmptyWorkingSet` RAM boost, and `.bak`-safe GiMATE taskbar auto-pin removal (`--unpin-gimate`) + headless `--self-test`.
