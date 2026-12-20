# MyGiga

<img src="./crates/a16-app/assets/logo.png" alt="MyGiga Logo" width="88" align="right" />

[![CI](https://github.com/aurelienclosson/MyGiga/actions/workflows/ci.yml/badge.svg)](https://github.com/aurelienclosson/MyGiga/actions/workflows/ci.yml)
[![Version](https://img.shields.io/badge/version-2.0.0-72543C?style=flat-square)](./CHANGELOG.md)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4?style=flat-square)](./docs/architecture.md)
[![Minisign](https://img.shields.io/badge/minisign-481DFBE96ADEDA3F-2EA043?style=flat-square)](./minisign.pub)
[![License](https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-F59E0B?style=flat-square)](./LICENSE)

Pure-Rust Material Design 3 hardware control, interactive manual fan curve studio, RTX 5060 & Intel CPU overclocking, live driver manager, Anti-GiMATE unpinner, and Minisign-verified standalone installer suite for the **Gigabyte Gaming A16** laptop on Windows 11, created and maintained by **Aurélien Closson**.

---

## Highlights

- **Single-Process Native Rust & Official Material 3 Espresso UI (`MyGiga.exe`)**: Instant startup (`requireAdministrator` UAC manifest), ~0% idle CPU in tray, official Google Material 3 Design Kit components (`Roboto` & `Material Symbols Rounded` embedded) in both **Light & Dark "Espresso"** palettes (`Clair · Sombre · Système`), 5-tab French Navigation Rail (`Accueil · Ventilation · Overclocking · Pilotes · Système`), pinned silently to the **Intel UHD iGPU** (`NvOptimusEnablement = 0`, `GpuPreference=1`, DirectX 12 `LowPower`) so the discrete **RTX 5060** stays in `D3cold` sleep on battery.
- **Interactive 2D Manual Fan Curve & Thermal Failsafe (`a16-hw`)**: Independent or linked CPU Fan 1 & GPU Fan 2 curves (`0..=229` EC scaling via `GB_WMIACPI`), programmable hysteresis, mandatory thermal safety floor (`>= 85 °C` -> `>= 80%`, `>= 90 °C` -> `100%`), and deterministic `Drop` failsafe restoring hardware auto-fan control on exit.
- **Safe GPU & CPU Overclocking (`a16-perf`)**: Dynamic `nvml.dll` / `nvapi64.dll` RTX 5060 Core & VRAM clock offsets (`nvmlDeviceSetClockOffsets`) with opt-in crash-safe startup guard (`oc_guard.lock`), paired with `powrprof` Windows CPU Boost Mode (`Désactivé · Efficace -10°C · Agressif`), Hybrid P/E-core Max Frequency cap (`PROCFREQMAX` / `PROCFREQMAX1`), and AC/DC EPP profiles.
- **Live Driver Checker, Keyboard Keep-Lit & Unified GiMATE Replacement**: Fast `< 15 ms` signed PnP + Windows Update COM driver audit & direct Authenticode-verified installer for `GA6CVH`, 51-byte USB-HID `LampArray` (`0x0414:0x8105`) RGB backlight control with dual-layer **Always-Lit on Idle** (`Maintenir allumé en inactivité`: EC `SetPs2KbAutoMode(0)` + 4s zero-flicker HID keep-alive with automatic screen-off/sleep pause), EC battery charge thresholds (`60% / 80% / 100%`), and 1-click `.bak`-safe `Services Gigabyte (GiMATE)` replacement.
- **Standalone Material 3 Setup & Zero-Trust Minisign Pipeline (`MyGiga-Setup.exe`)**: Self-contained `requireAdministrator` graphical (3 clean shortcut/launch toggles with Intel UHD iGPU affinity and UAC-free `\MyGiga` Scheduled Task Windows autostart enabled automatically by default) & `--silent` installer/uninstaller embedding `MyGiga.exe`, pure-Rust Minisign Ed25519 signature verification (`481DFBE96ADEDA3F`), and out-of-tree Bitwarden CLI (`bw` on `https://vault.seaow.com`) in-memory release signing.

---

## Repository Structure

```text
MyGiga/
├── crates/
│   ├── a16-hw/                # Pure-Rust Gigabyte A16 ACPI/WMI, manual fan curves, EC battery & HID LampArray
│   ├── a16-perf/              # Windows power, RTX 5060 OC, driver checker/installer, RAM boost & Anti-GiMATE
│   ├── a16-app/               # Single-process Material Design 3 iGPU desktop app (MyGiga.exe)
│   └── mygiga-installer/      # Standalone M3 graphical/silent installer & Minisign CLI (MyGiga-Setup.exe)
├── dist/                      # Staged release executables, detached .minisig signatures & SHA256SUMS
├── scripts/                   # Release build, verification & Bitwarden CLI + Minisign signing scripts
├── docs/                      # Architecture, WMI/HID hardware spec, v2 spec & OSS reference spec
├── .github/                   # GitHub Actions CI/Release workflows, Dependabot & issue/PR templates
├── minisign.pub               # Official Minisign Ed25519 public key (481DFBE96ADEDA3F)
├── AGENTS.md                  # AI coding agent calibration & engineering handoff
├── CONTRIBUTING.md            # Single calibration guide for humans and LLMs
├── SECURITY.md                # Zero-secret signing posture, hardware safety & disclosure policy
├── CHANGELOG.md               # Release history
├── LICENSE                    # PolyForm Noncommercial License 1.0.0
├── NOTICE                     # Required attribution notice
└── TRADEMARK.md               # MyGiga brand protection policy
```

---

## Quick Validation & CLI Usage

```powershell
# Workspace lint & unit tests (0 warnings)
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Standalone installer lint & unit tests
cargo clippy --manifest-path crates/mygiga-installer/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/mygiga-installer/Cargo.toml

# Optimized release builds (MyGiga.exe -> MyGiga-Setup.exe)
powershell -ExecutionPolicy Bypass -File scripts/build_release.ps1

# Launch directly onto a specific Material 3 Navigation Rail view (in Light, Dark, or System Espresso)
.\dist\MyGiga.exe --tab accueil --theme dark
.\dist\MyGiga.exe --tab accueil --theme light
.\dist\MyGiga.exe --tab ventilation --theme dark
.\dist\MyGiga.exe --tab overclocking --theme light
.\dist\MyGiga.exe --tab pilotes --theme dark
.\dist\MyGiga.exe --tab systeme --theme light

# Read-only live hardware, iGPU renderer, manual curve, OC & driver diagnostic
.\dist\MyGiga.exe --self-test | Out-String
.\dist\MyGiga.exe --unpin-gimate --dry-run | Out-String

# Out-of-tree Bitwarden CLI (bw) + Minisign release signing & verification
powershell -ExecutionPolicy Bypass -File scripts/sign_release.ps1
powershell -ExecutionPolicy Bypass -File scripts/verify_release.ps1 -RequireSignatures
```

---

## Contributing & Licensing

- **Contributors & AI Agents**: Read [CONTRIBUTING.md](./CONTRIBUTING.md) and [docs/architecture.md](./docs/architecture.md) before making any changes.
- **Security**: Review [SECURITY.md](./SECURITY.md) for hardware safety boundaries, Minisign verification, and private vulnerability reporting.
- **License**: [PolyForm Noncommercial License 1.0.0](./LICENSE) — noncommercial use, study, and modification are permitted; commercial use or monetization is prohibited without written permission from **Aurélien Closson**.
- **Attribution & Brand**: Preserve [NOTICE](./NOTICE) in all copies and forks, and follow [TRADEMARK.md](./TRADEMARK.md) (distributed forks must rebrand while crediting the original project).
