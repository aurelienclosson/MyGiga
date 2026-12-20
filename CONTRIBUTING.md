# Contributing to MyGiga (Humans & LLMs)

Welcome to **MyGiga** (`https://github.com/aurelienclosson/MyGiga`), a pure-Rust Material Design 3 hardware control, manual fan curve, GPU/CPU overclocking, driver checker/installer, and standalone setup suite for the **Gigabyte Gaming A16** laptop on Windows 11, created and maintained by **Aurélien Closson**.

This document is the **single calibration reference** for both **human contributors** and **LLM / AI coding agents**. Every contribution—whether written by a person or assisted by an AI model—must follow these architecture, safety, design, security, and licensing rules without exception.

---

## 1. License, Attribution & Brand Boundaries

- **Code License**: [PolyForm Noncommercial License 1.0.0](./LICENSE) (`PolyForm-Noncommercial-1.0.0`).
  - Personal, educational, research, and noncommercial use/modification is welcome.
  - **Commercial use or monetization is prohibited** without explicit written permission from **Aurélien Closson**.
- **Mandatory Attribution**: Preserve [NOTICE](./NOTICE) and its `Required Notice:` line in all copies and derivative works.
- **Brand Protection**: See [TRADEMARK.md](./TRADEMARK.md). Distributed forks must rebrand their application name, executable/installer filenames, Windows registry identity, Minisign public key, and icon while crediting the original project.
- **Contribution Terms**: By opening a pull request, you agree that your contribution is licensed under the repository's [LICENSE](./LICENSE) and that the project author retains the right to maintain and distribute it under the project's licensing terms.

---

## 2. Repository Architecture & Code Craft

### Single-Banner Tier B Native Architecture

```text
MyGiga/
├── crates/
│   ├── a16-hw/                        # Pure-Rust Gigabyte A16 hardware domain core (zero UI deps)
│   │   ├── src/
│   │   │   ├── lib.rs                 # Public API, FanMode, HardwareTelemetry, BatteryChargeLimit, HID RGB
│   │   │   └── curve.rs               # Monotonic 2D manual fan curve engine, >=85°C floor & EC Drop failsafe
│   │   └── Cargo.toml
│   │
│   ├── a16-perf/                      # Pure-Rust Windows performance, OC, driver & Anti-GiMATE engine
│   │   ├── src/
│   │   │   ├── lib.rs                 # powrprof CPU Boost/EPP, Win32 refresh rate, D3cold NVML, RAM boost, GiMATE
│   │   │   ├── overclock.rs           # RTX 5060 Core/VRAM clock offsets & crash-safe opt-in startup guard
│   │   │   └── drivers.rs             # Live GA6CVH signed PnP + Windows Update COM driver scan & installer
│   │   └── Cargo.toml
│   │
│   ├── a16-app/                       # Single-process Material Design 3 iGPU desktop app (MyGiga.exe)
│   │   ├── src/                       # 5-tab M3 Dark UI (Accueil, Ventilation, Overclocking, Pilotes, Système),
│   │   │                              # tray icon, single-instance Win32 mutex, %APPDATA%\MyGiga, headless CLI
│   │   ├── build.rs                   # Windows PE metadata ("MyGiga") & icon embedding
│   │   └── Cargo.toml
│   │
│   └── mygiga-installer/              # Isolated [workspace] standalone M3 Setup/Uninstaller (MyGiga-Setup.exe)
│       ├── src/                       # Graphical & --silent install/uninstall, IShellLinkW .lnk, Minisign Ed25519
│       ├── scripts/sign-release.ps1   # Bitwarden CLI (bw) + Minisign release signing source
│       ├── build.rs                   # Embeds target/release/MyGiga.exe payload + Windows PE resources
│       └── Cargo.toml
│
├── dist/                              # Staged release artifacts, detached .minisig files & SHA256SUMS
├── scripts/                           # Build, Bitwarden + Minisign signing & verification PowerShell scripts
├── docs/                              # Architecture, WMI/HID hardware spec, v2 spec & OSS reference spec
├── .github/                           # GitHub Actions CI/Release workflows, Dependabot & templates
├── minisign.pub                       # Official Minisign Ed25519 public key (481DFBE96ADEDA3F)
└── Cargo.toml                         # Root Rust workspace unifying a16-hw, a16-perf, and a16-app
```

### Code Craft & Modularity Standards

- **File size budget**: Keep newly created or refactored production source files **≤ 700 lines** (hard ceiling **800 lines**). Split growing modules by cohesive domain responsibility behind clean `mod.rs` facades rather than arbitrary line-count slices.
- **Module doc headers**: Every Rust source file must start with a concise English `//!` header stating what it owns and which hardware/security invariants it enforces.
- **100% English engineering surface**: All code identifiers, comments, module headers, docs (`docs/`), scripts (`scripts/`), and commit messages must be written in clear English; user-facing UI copy inside `MyGiga.exe` and `MyGiga-Setup.exe` uses crisp French localization.
- **Zero dead code & zero warnings**: Every workspace must compile with `0` errors and `0` warnings under `cargo clippy --workspace --all-targets -- -D warnings`. Delete obsolete helpers immediately rather than commenting them out.
- **Zero test weakening**: Never delete, skip, or dilute an assertion to make a test pass, and **never mutate real host hardware, registry keys, shortcuts, or services during automated unit tests**.

---

## 3. Calibration Protocol for LLMs & AI Coding Agents

If you are an AI agent (or a human prompting an AI agent) working in this repository, **follow these rules strictly**:

1. **Read before editing**: Always inspect [docs/architecture.md](./docs/architecture.md), [docs/HARDWARE_SPEC.md](./docs/HARDWARE_SPEC.md), and existing crate APIs before modifying code. Never guess WMI method IDs, EC register scales, or NVML/NVAPI signatures.
2. **Design & Rendering Invariants (Non-Negotiable)**:
   - **Official Material Design 3 Design Kit (Espresso Light & Dark)**: Strictly official M3 Design Kit components (`80dp` Navigation Rail with `56×32dp` `secondary-container` active pill, `64dp` Top App Bar, `12dp` Filled/Elevated/Outlined Cards, `40dp` pill Buttons & Segmented Buttons, `52×32dp` M3 Switches, M3 Sliders, `8dp` M3 Chips, `56dp`/`72dp` M3 List Items + `1dp outline-variant` Dividers, `4dp` Progress & Snackbars), `md.sys.color.*` **Espresso Light & Dark** tokens (`Clair · Sombre · Système`, `--theme <light|dark|system>`, `8%` hover / `12%` press state layers), and embedded **Material Symbols Rounded** (`24dp` / `18dp`) typography (zero emojis, zero `□` tofu missing-glyph boxes, zero cold-blue remnants).
   - **Strict Intel UHD iGPU Pinning**: Both `MyGiga.exe` and `MyGiga-Setup.exe` export `NvOptimusEnablement = 0` and `AmdPowerXpressRequestHighPerformance = 0` and register `GpuPreference=1;` in `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` so rendering never wakes the `RTX 5060` dGPU from `D3cold` sleep.
   - **Zero Console Flashes**: Both GUI binaries compile with `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` (attaching to parent consoles via `AttachConsole(ATTACH_PARENT_PROCESS)` or `--out <path>` for CLI flags), and every unavoidable child process (`schtasks`, `winget`, installer helper) enforces `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`).
3. **Hardware & OS Safety Invariants (Non-Negotiable)**:
   - **Thermal Fan Curve Failsafe**: Manual fan curves (`0..=229` EC duty scale) must enforce `>= 85 °C -> >= 80%` duty and `>= 90 °C -> 100%` (`229` raw EC), and **always** restore hardware automatic EC fan control (`SetFixedFanStatus(0)`, `SetStepFanStatus(0)`, `SetAutoFanStatus(1)`) on stop and `Drop`.
   - **Crash-Safe Overclocking**: GPU Core (`-200..=+250 MHz`) and VRAM (`-500..=+1000 MHz`) clock offsets are strictly bounded, default to `0 MHz` stock, never auto-apply on boot unless explicitly opted-in, and clear startup auto-apply if a previous OC apply crashed before marking clean completion.
   - **Kernel WMI & `.bak` Protection**: Anti-GiMATE actions must preserve `.bak` backups before editing `LayoutModification.xml` and must **never** disable kernel ACPI/WMI drivers (`WmiAcpi`, `acpimof.dll`).
   - **Graceful Non-Admin Execution**: Never panic when running unprivileged; keep readable sensors and user-space settings functional while surfacing `HwError::AdminRequired` and 1-click UAC elevation (`ShellExecuteW("runas")`).
4. **Minimal, Honest Verification**:
   - Run `cargo clippy` (`-D warnings`), `cargo test`, and `--self-test` / isolated `--silent` temp-dir round-trips before declaring work done. Never claim a check passed without running it and observing exit code `0`.

---

## 4. Security & Zero-Secret Hygiene

- **Zero secrets in Git**: Never commit `.env` files, Minisign secret keys (`*.key`, `*.sec`), Authenticode certificates (`*.pfx`, `*.p12`), passwords, passphrases, or `BW_SESSION` tokens.
- **Out-of-tree Bitwarden CLI + Minisign signing**: Release signatures (`.minisig`) are produced strictly out-of-tree via `scripts/sign_release.ps1` (and `dist/sign-release.ps1`), retrieving key material in memory from **Bitwarden CLI (`bw`)** and verifying against [minisign.pub](./minisign.pub) (`481DFBE96ADEDA3F`). Any in-repository private key file is automatically rejected.
- Report security or hardware-safety vulnerabilities privately per [SECURITY.md](./SECURITY.md).

---

## 5. Git Workflow & Signed Commits

1. **SSH-Signed Commits**: Maintainer and trusted commits are signed with SSH (`gpg.format = ssh`, `commit.gpgsign = true`). Contributors are strongly encouraged to sign commits as well.
2. **Conventional Commits**: Use clear, concise English commit messages:
   - `feat(hw): add monotonic 2D manual fan curve controller with EC Drop failsafe`
   - `feat(perf): add bounded RTX 5060 clock offset control and GA6CVH driver audit`
   - `fix(app): enforce Intel UHD iGPU preference to preserve RTX 5060 D3cold sleep`
   - `build(installer): embed pure-Rust Minisign verification into MyGiga-Setup`
3. **Scoped Diffs**: Keep pull requests focused on a single concern. Never stage `target/`, `dist/*.exe`, `.bak` files, or scratch artifacts.
4. **Required Checks Before Opening a PR** (all must pass with **0 warnings / 0 failures**):
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo clippy --manifest-path crates/mygiga-installer/Cargo.toml --all-targets -- -D warnings
   cargo test --manifest-path crates/mygiga-installer/Cargo.toml
   ```

---

## 6. Questions & Proposals

For new Gigabyte laptop SKUs, WMI/EC register additions, or new Material Design 3 tabs:
- Open an issue or hardware report (`MyGiga.exe --self-test --out diagnostic.json`) describing the **SKU/BIOS**, **verified WMI/HID behavior**, and **safety bounds** before submitting large changes.
