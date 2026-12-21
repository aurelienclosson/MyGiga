# MyGiga

Native hardware control, interactive manual fan curve studio, RTX 5060 & Intel CPU overclocking, signed driver manager, Anti-GiMATE unpinner, and standalone installer suite powered by a **Rust** hardware core (`mygigacore`) and **Flutter Desktop Material Design 3** UI for the **Gigabyte Gaming A16** laptop on Windows 11, created and maintained by **Aurélien Closson**.

---

## Highlights

- **Single-Process Flutter Desktop & Native Rust Core (`MyGiga.exe` + `mygigadesktop.dll`)**: Instant startup, ~0% idle CPU in system tray, authentic **Material Design 3** components (`Roboto` & `Material Symbols Rounded` embedded) in **Light, Dark, and System Espresso** themes across 5 views (**Home · Cooling · Overclocking · Drivers · System**), bilingual **English (default) & French** UI, pinned exclusively to the **Intel UHD iGPU** (`NvOptimusEnablement = 0`, `AmdPowerXpressRequestHighPerformance = 0`, `GpuPreference=1`) so the discrete **RTX 5060** stays in `D3cold` sleep on battery.
- **Interactive 2D Manual Fan Curve & Thermal Failsafe (`mygigacore::hw`)**: Linked or independent CPU Fan 1 & GPU Fan 2 curves (`0..=229` EC scaling via `GB_WMIACPI`), programmable hysteresis, mandatory thermal safety floor (`>= 85 °C` -> `>= 80%`, `>= 90 °C` -> `100%`), and deterministic EC failsafe restoring automatic hardware fan control on stop and exit.
- **Safe GPU & CPU Overclocking (`mygigacore::perf::overclock`)**: Dynamic `nvml.dll` RTX 5060 Core & VRAM clock offsets (`nvmlDeviceSetClockOffsets`) with crash-safe boot sentinel (`oc_guard.lock`), paired with `powrprof` Windows CPU Boost Mode, `PROCFREQMAX` frequency cap, and AC/DC EPP profiles.
- **Signed Driver Manager, Keyboard Keep-Lit & Anti-GiMATE**: Fast `< 20 ms` signed PnP + Windows Update WHQL driver inventory & `WinVerifyTrust` Authenticode installer, 51-byte USB-HID `LampArray` (`0x0414:0x8105`) RGB backlight with display/sleep-aware idle keep-alive, EC battery charge thresholds (`60% / 80% / 100%`), and 1-click `.bak`-safe GiMATE taskbar auto-pin & service replacement.
- **Standalone Setup & Zero-Trust Auto-Updater (`MyGiga-Setup.exe` & `cdn.seaow.com`)**: Self-contained Material Design 3 installer/uninstaller (`MGPKV1` embedded runtime + Flutter installer UI), dedicated `Ed25519` + `Blake2b-512` Minisign `ED` verification (`MYGIGA_UPDATER_PUBKEY_B64`), EoP-hardened `%ProgramData%\Seaow\MyGiga` instant shadow updates (with `MGPKTAIL` companion extraction), and atomic SSH/SCP CDN release tooling (`tools/deploy_updates.mjs`).

---

## Repository Structure

```text
MyGiga/
├── core/                  # Pure-Rust hardware & Windows performance domain core (mygigacore: hw, perf)
├── apps/
│   ├── desktop/           # Flutter Desktop M3 app + mygigadesktop.dll FFI host (MyGiga.exe)
│   └── installer/         # Standalone Setup, Uninstaller, Flutter UI & Minisign CLI (MyGiga-Setup.exe)
├── tools/                 # Release packaging, Bitwarden CLI signing, and verification scripts
├── docs/                  # Architecture, hardware WMI/HID protocol, and desktop specifications
├── AGENTS.md              # AI coding agent calibration & handoff entry point
├── CONTRIBUTING.md        # Single calibration guide for humans and LLMs
├── LICENSE                # PolyForm Noncommercial License 1.0.0
├── NOTICE                 # Required attribution notice
└── TRADEMARK.md           # MyGiga brand protection policy
```

---

## Quick Validation

```powershell
# Main Rust workspace (core + mygigadesktop)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Standalone installer workspace (mygigainstaller + MyGiga-Setup)
cargo fmt --manifest-path apps/installer/Cargo.toml --all -- --check
cargo clippy --manifest-path apps/installer/Cargo.toml --target-dir target/installer_build --all-targets -- -D warnings
cargo test --manifest-path apps/installer/Cargo.toml --target-dir target/installer_build

# Flutter Desktop & Installer UI (resolve flutter.bat from PATH or %USERPROFILE%\flutter\bin\flutter.bat)
Push-Location apps/desktop; flutter analyze; flutter test; Pop-Location
Push-Location apps/installer; flutter analyze; flutter test; Pop-Location

# CDN publisher & release orchestrator tests
node --test tools/tests/updater_deploy_test.mjs

# Release packaging & verification
powershell -ExecutionPolicy Bypass -File tools/desktop/build_windows.ps1
powershell -ExecutionPolicy Bypass -File tools/desktop/verify_release.ps1
```

---

## Contributing & Licensing

- **Contributors & AI Agents**: Read [CONTRIBUTING.md](./CONTRIBUTING.md) and [docs/architecture.md](./docs/architecture.md) before making any changes.
- **License**: [PolyForm Noncommercial License 1.0.0](./LICENSE) — noncommercial use, study, and modification are permitted; commercial use or monetization is prohibited without written permission.
- **Attribution & Brand**: Preserve [NOTICE](./NOTICE) in all copies and forks, and follow [TRADEMARK.md](./TRADEMARK.md) (distributed forks must rebrand while crediting the original project).
