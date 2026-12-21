# Contributing to MyGiga (Humans & LLMs)

Welcome to **MyGiga** (`https://github.com/aurelienclosson/MyGiga`), an independent Material Design 3 hardware control, manual fan curve, overclocking, driver management, and standalone installer suite powered by a **Rust** domain core (`mygigacore`) and **Flutter Desktop** UI for the **Gigabyte Gaming A16** laptop on Windows 11, created and maintained by **Aurélien Closson**.

This document is the **single calibration reference** for both **human contributors** and **LLM / AI coding agents**. Every contribution—whether written by a person or assisted by an AI model—must follow these architecture, naming, design, hardware-safety, security, and licensing rules without exception.

---

## 1. License, Attribution & Brand Boundaries

- **Code License**: [PolyForm Noncommercial License 1.0.0](./LICENSE) (`PolyForm-Noncommercial-1.0.0`).
  - Personal, educational, research, and noncommercial use/modification is welcome.
  - **Commercial use or monetization is prohibited** without explicit written permission from **Aurélien Closson**.
- **Mandatory Attribution**: Preserve [NOTICE](./NOTICE) and its `Required Notice:` line in all copies and derivative works.
- **Brand Protection**: See [TRADEMARK.md](./TRADEMARK.md). Distributed forks must rebrand their app name, executable/installer filenames, Windows registry identity, signing key, and icon while crediting the original project.
- **Contribution Terms**: By opening a pull request, you agree that your contribution is licensed under the repository's [LICENSE](./LICENSE) and that the project author retains the right to maintain and distribute it under the project's licensing terms.

---

## 2. Repository Architecture & Naming Convention

### Strict Naming Rules
- **No hyphens (`-`) and no spaces (` `)** in directory names, Cargo crate names, Dart package names (`mygiga_desktop`, `mygiga_installer`), Dart source/test filenames, Rust module names, asset filenames, and doc/tool filenames (framework-mandated files such as `Cargo.toml`, `Cargo.lock`, `pubspec.yaml`, `pubspec.lock`, `analysis_options.yaml`, `CMakeLists.txt`, `Runner.rc` and final Windows deliverable names `MyGiga.exe` / `MyGiga-Setup.exe` are the only exceptions).
- Prefer short, single-word, lowercase folder names reflecting clear ownership (`core`, `apps`, `desktop`, `installer`, `tools`, `docs`).
- Ecosystem casing must stay uniform across the entire repository:
  - **Rust (`core/`, `apps/desktop/src/`, `apps/installer/src/`), Dart (`apps/desktop/lib/`, `apps/installer/lib/`), assets (`assets/`), tooling (`tools/`), and docs (`docs/`)**: `snake_case` (e.g., `fan_curve_canvas.dart`, `roboto_regular.ttf`, `build_windows.ps1`, `hardware.md`).

### Target Repository Structure

All new modules and refactoring work must preserve this exact structure:

```text
MyGiga/
├── core/                              # Pure-Rust domain core (`mygigacore`, zero UI deps)
│   ├── src/
│   │   ├── hw/                        # ACPI/WMI (`wmi/`), fan presets, 2D curve engine, battery, HID LampArray
│   │   └── perf/                      # `powrprof` CPU, display Hz, RTX 5060 OC (`overclock/`), `drivers/`, `gimate/`
│   └── Cargo.toml
│
├── apps/
│   ├── desktop/                       # Flutter Desktop M3 app + `mygigadesktop.dll` (`MyGiga.exe`)
│   │   ├── assets/                    # `logo.ico`, `logo.png`, `fonts/` (`snake_case` TTFs + `OFL.txt`)
│   │   ├── lib/                       # Dart M3 Espresso theme, `DesktopBackend` FFI/fake bridge, 5 views & modals
│   │   ├── test/                      # Deterministic Flutter widget & layout overflow tests
│   │   ├── windows/                   # Win32 runner (`NvOptimusEnablement = 0`, `mygiga_bridge`, `mygiga/window`)
│   │   ├── src/                       # Rust `cdylib`/`rlib` (`ffi.rs`, `cli.rs`, `platform/`, `updater/`)
│   │   ├── pubspec.yaml
│   │   └── Cargo.toml
│   │
│   └── installer/                     # Isolated `[workspace]` Setup, Flutter UI & Minisign CLI (`MyGiga-Setup.exe`)
│       ├── assets/                    # `logo.ico`, `logo.png`, `fonts/`
│       ├── lib/                       # Dart M3 Setup/Uninstaller wizard, `InstallerBackend` FFI/fake bridge
│       ├── test/                      # Deterministic Flutter installer widget tests
│       ├── windows/                   # Win32 runner (`mygiga_setup_ui.exe`, iGPU exports, `SHIM_MCCOMPAT`)
│       ├── src/                       # `bundle.rs` (`MGPKV1`/`MGPKTAIL`), `embedded_assets.rs` (bin-only), `engine/`, `ffi.rs`, `platform/`, `signing/`
│       ├── pubspec.yaml
│       └── Cargo.toml
│
├── tools/
│   └── desktop/                       # `build_windows.ps1`, `sign_release.ps1`, `verify_release.ps1`
├── docs/                              # `architecture.md`, `hardware.md`, `desktop.md`
└── Cargo.toml                         # Root Rust workspace unifying `core` + `apps/desktop`
```

### Code Craft & Modularity Standards
- **File size budget**: Keep every production source file **≤ 700 lines** (hard ceiling **800 lines**). If a feature pushes a file past 700 lines, refactor it into cohesive domain submodules **before** merging.
- **Cohesive modularization, never arbitrary slicing**: Split modules by real domain responsibility behind a thin facade (`mod.rs` / barrel export) preserving clean public APIs.
- **Module doc headers**: Every Rust source file must start with a concise English `//!` header stating what it owns and which hardware/security invariants it enforces.
- **English-first surface & bilingual UI**: All code identifiers, comments, module headers, docs (`README.md`, `docs/`), scripts (`tools/`), and commit messages must be written in 100% clear English; user-facing UI inside `MyGiga.exe` and `MyGiga-Setup.exe` defaults to **English** with an in-app toggle for **French** (`EN` / `FR`).
- **Zero dead code & zero warnings**: Every workspace must compile with `0` errors and `0` warnings under `cargo clippy --all-targets -- -D warnings` and `flutter analyze`. Delete obsolete helpers immediately rather than commenting them out.
- **Zero test weakening**: Never delete, skip, or dilute an assertion to make a test pass, and **never mutate real host hardware, registry keys, shortcuts, or services during automated unit tests**.

---

## 3. Calibration Protocol for LLMs & AI Coding Agents

If you are an AI agent (or a human prompting an AI agent) working in this repository, **follow these rules strictly**:

1. **Read before editing**: Always inspect [docs/architecture.md](./docs/architecture.md), [docs/hardware.md](./docs/hardware.md), [docs/desktop.md](./docs/desktop.md), and existing crate/Dart APIs before modifying code. Never guess WMI method IDs, EC register scales, or NVML signatures.
2. **Design & Rendering Invariants (Non-Negotiable)**:
   - **Authentic Material Design 3 (Espresso Light & Dark)**: Maintain strict parity between **Light**, **Dark**, and **System** Espresso `ColorScheme` tokens (`useMaterial3: true`) and embedded `Roboto` + `Material Symbols Rounded` typography (zero emojis, zero `□` missing-glyph boxes, zero ad-hoc hardcoded colors).
   - **Strict Intel UHD iGPU Pinning**: Both `MyGiga.exe` and `MyGiga-Setup.exe` (and `mygiga_setup_ui.exe`) export `NvOptimusEnablement = 0` and `AmdPowerXpressRequestHighPerformance = 0`; GUI `MyGiga.exe` and `MyGiga-Setup.exe` register `GpuPreference=1;` (headless CLI and `--screenshot-mode` rely strictly on PE exports and `SHIM_MCCOMPAT=0x800000000` without mutating `HKCU`) so UI rendering never wakes the `RTX 5060` dGPU from `D3cold` sleep.
   - **Zero Console Flashes**: Both GUI binaries compile with `WIN32` / `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`, and every unavoidable child OS command enforces `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`).
3. **Hardware & OS Safety Invariants (Non-Negotiable)**:
   - **Thermal Fan Curve Failsafe**: Manual fan curves (`0..=229` EC duty scale) must enforce `>= 85 °C -> >= 80%` duty and `>= 90 °C -> 100%` (`229` raw EC), and deterministically restore automatic hardware EC fan control on stop, `Drop`, `mygiga_desktop_shutdown()`, and `atexit`.
   - **Crash-Safe Overclocking**: GPU Core (`-200..=+250 MHz`) and VRAM (`-500..=+1000 MHz`) clock offsets default to `0 MHz` stock, never auto-apply on boot unless opted-in, and disarm auto-apply via `oc_guard.lock` after any unclean shutdown.
   - **Kernel WMI & `.bak` Protection**: Anti-GiMATE actions must preserve `.bak` backups before editing `LayoutModification.xml` and must **never** disable kernel ACPI/WMI drivers (`WmiAcpi`, `acpimof.dll`).
4. **Minimal, Honest Verification**:
   - Run `cargo fmt --check`, `cargo clippy` (`-D warnings`), `cargo test` across both Rust workspaces, and `flutter analyze` + `flutter test` across `apps/desktop` and `apps/installer` before declaring work done. Never execute host-installing actions on a development machine.

---

## 4. Security & Zero-Secret Hygiene

- **Zero secrets or key files in Git**: Never commit `.env` files, Minisign secret keys (`*.key`, `*.sec`), public key files (`*.pub`), Authenticode certificates (`*.pfx`, `*.p12`), passwords, passphrases, or `BW_SESSION` tokens.
- **Out-of-tree Signing & Zero-Trust Verification**: Release and update signatures (`.sig` / `.minisig`) are produced strictly out-of-tree via `seaowsign mygiga` (`tools/deploy_updates.mjs`) or Bitwarden CLI (`tools/desktop/sign_release.ps1`) and verified against the dedicated built-in Rust trust anchor (`MYGIGA_UPDATER_PUBKEY_B64`). Any in-repository key file is automatically rejected.
- If you discover a security or hardware-safety vulnerability, report it privately to the maintainer (`aurelien@seaow.com`) rather than opening a public issue.

---

## 5. Git Workflow & Signed Commits

1. **SSH-Signed Commits**: Maintainer and trusted commits are signed with SSH (`gpg.format = ssh`, `commit.gpgsign = true`). Contributors are strongly encouraged to sign commits as well.
2. **Conventional Commits**: Use clear, concise English commit messages:
   - `feat(core): add monotonic 2D manual fan curve controller with EC Drop failsafe`
   - `fix(desktop): enforce Intel UHD iGPU preference to preserve RTX 5060 D3cold sleep`
   - `refactor(core): split hardware WMI and driver modules under 700-line ceiling`
3. **Scoped Diffs**: Keep pull requests focused on a single concern. Never stage `target/`, `dist/`, `.bak` files, or scratch artifacts.
4. **Required Checks Before Opening a PR** (all must pass with **0 warnings / 0 failures**):
   ```powershell
   cargo fmt --all -- --check
   cargo fmt --manifest-path apps/installer/Cargo.toml --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo clippy --manifest-path apps/installer/Cargo.toml --target-dir target/installer_build --all-targets -- -D warnings
   cargo test --manifest-path apps/installer/Cargo.toml --target-dir target/installer_build
   Push-Location apps/desktop; flutter analyze; flutter test; Pop-Location
   Push-Location apps/installer; flutter analyze; flutter test; Pop-Location
   node --test tools/tests/updater_deploy_test.mjs
   ```

---

## 6. Questions & Proposals

For major architectural changes, new Gigabyte laptop SKUs, or new Material Design 3 screens:
- Open an issue or short design proposal first describing the **problem**, **target structure**, and **hardware safety bounds** before writing large amounts of code.
