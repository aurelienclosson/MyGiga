# MyGiga — Open-Source Reference Specification (`aurelienclosson/Music` 1:1 Alignment)

Authoritative open-source architecture, licensing, governance, directory layout, `README.md`, `Cargo.toml`, and Minisign + Bitwarden CLI (`bw`) signing specification for **MyGiga** (`v2.0.0`), derived directly from **Aurélien Closson**'s reference repository:
`https://github.com/aurelienclosson/Music.git` (inspected at `v2.0.0 Full Native`, commit `3e6461afce07d81484eac12188801b45a5b412a1`).

---

## 1. Exact License, Attribution & Package Metadata

### 1.1 Legal & Brand Triad (`LICENSE` + `NOTICE` + `TRADEMARK.md`)

`aurelienclosson/Music` is **single-licensed** (not dual-licensed MIT/Apache) under a strict 3-file noncommercial open-source governance triad at the repository root:

1. **`LICENSE` — PolyForm Noncommercial License 1.0.0**
   - **Canonical URL**: `<https://polyformproject.org/licenses/noncommercial/1.0.0>`
   - **Official SPDX Identifier**: `PolyForm-Noncommercial-1.0.0` (verified valid in Cargo `edition = "2021"` manifests with zero warnings).
   - **Summary**: Permits personal, educational, research, and noncommercial use, modification, and redistribution; strictly prohibits commercial use, monetization, paid redistribution, ad-supported packaging, or resale without prior written authorization from **Aurélien Closson**.
2. **`NOTICE` — Mandatory `Required Notice:` Attribution**
   - Required by Section *Notices* of `PolyForm-Noncommercial-1.0.0`:
     ```text
     Required Notice: Copyright (c) 2026 Aurélien Closson — MyGiga (https://github.com/aurelienclosson/MyGiga)
     ```
   - Every copy, fork, or derivative work must preserve `NOTICE`, its `Required Notice:` line, and `LICENSE`.
3. **`TRADEMARK.md` — Brand & Rebranding Policy**
   - Protects the **MyGiga** product identity and visual marks created by **Aurélien Closson**. Distributed forks must credit the original repository while rebranding their distributed binary name, identifier, and application icon so users never confuse a third-party fork with an official signed release.

### 1.2 Exact `Cargo.toml` Metadata (for `@app-ui` and `@installer`)

Apply the following exact metadata modeled on `Music/Cargo.toml`, `Music/core/Cargo.toml`, and `Music/apps/desktop/native/Cargo.toml`:

#### Root `Cargo.toml` (owned by `@app-ui`)

```toml
[workspace]
resolver = "2"
members = [
    "crates/a16-hw",
    "crates/a16-perf",
    "crates/a16-app",
]
exclude = [
    "crates/mygiga-installer",
]

[workspace.package]
version = "2.0.0"
edition = "2021"
authors = ["Aurélien Closson <aurelien@seaow.com>"]
license = "PolyForm-Noncommercial-1.0.0"
repository = "https://github.com/aurelienclosson/MyGiga"
homepage = "https://github.com/aurelienclosson/MyGiga"
publish = false

[profile.release]
codegen-units = 1
lto = "thin"
opt-level = 3
strip = true
```

#### Crate `Cargo.toml` Headers (`crates/a16-app/Cargo.toml`, `crates/mygiga-installer/Cargo.toml`, and sibling crates)

```toml
version = "2.0.0"
edition = "2021"
authors = ["Aurélien Closson <aurelien@seaow.com>"]
license = "PolyForm-Noncommercial-1.0.0"
repository = "https://github.com/aurelienclosson/MyGiga"
publish = false
```

#### Windows PE Version Metadata (`build.rs`, matching `Music/apps/desktop/native/build.rs`)

- **`MyGiga.exe` (`crates/a16-app/build.rs`)**:
  - `ProductName` = `"MyGiga"`
  - `FileDescription` = `"MyGiga — Native Hardware, Fan Curve & Overclocking Suite for Gigabyte Gaming A16"` (or `"MyGiga"`)
  - `CompanyName` = `"Aurélien Closson"`
  - `LegalCopyright` = `"Copyright © 2026 Aurélien Closson"`
  - `OriginalFilename` = `"MyGiga.exe"`
  - `InternalName` = `"MyGiga"`
- **`MyGiga-Setup.exe` (`crates/mygiga-installer/build.rs`)**:
  - `ProductName` = `"MyGiga Setup"`
  - `FileDescription` = `"MyGiga Standalone Windows Installer & Uninstaller"`
  - `CompanyName` = `"Aurélien Closson"`
  - `LegalCopyright` = `"Copyright © 2026 Aurélien Closson"`
  - `OriginalFilename` = `"MyGiga-Setup.exe"`

---

## 2. Directory Tree (Arborescence) & Architectural Conventions

### 2.1 Reference Tree of `aurelienclosson/Music` (`v2.0.0 Full Native`)

```text
Music/
├── core/                      # Pure Rust domain core (seaowcore, zero UI framework deps)
├── apps/
│   ├── desktop/
│   │   ├── native/            # 1-process pure-Rust GPU desktop client (seaowdesktop + updater/)
│   │   ├── shell/             # Legacy compatibility shell
│   │   ├── web/               # Legacy web tests
│   │   └── assets/            # Icons, native staging outputs
│   └── android/               # Pure-native Kotlin + Compose Android app
├── services/                  # Self-hosted backend services
├── tools/                     # Build, verification, and release automation scripts (build_native_windows.ps1, deploy_updates.*)
├── docs/                      # Architecture & platform specs (docs/architecture.md, docs/native_desktop.md)
├── .gitignore                 # Zero-secret & build artifact exclusions
├── AGENTS.md                  # AI coding agent calibration & handoff entry point
├── Cargo.toml                 # Root Rust workspace (resolver = "2", thin LTO, strip = true)
├── CONTRIBUTING.md            # Single calibration guide for Humans & LLMs
├── LICENSE                    # PolyForm Noncommercial License 1.0.0
├── NOTICE                     # Mandatory Required Notice attribution
├── README.md                  # Concise English overview, structure, validation, licensing
└── TRADEMARK.md               # Brand & fork rebranding policy
```

*(Note: `Music` does not use `rustfmt.toml`, `clippy.toml`, `deny.toml`, or `.editorconfig`, relying directly on standard `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`.)*

### 2.2 1:1 Mapping in `MyGiga` (`v2.0.0`)

Because **MyGiga** is a dedicated Windows 10/11 native Rust desktop suite (with no Android or remote backend services), it maps `Music`'s **Tier B Single-Process / Single-Banner Native Desktop Architecture** cleanly onto a Cargo workspace while preserving `crates/*` paths intact across active parallel builds:

| `aurelienclosson/Music` Layer | `MyGiga` (`v2.0.0`) Equivalent | Architectural Role |
| :--- | :--- | :--- |
| `core/` (`seaowcore`) | `crates/a16-hw/` + `crates/a16-perf/` | Pure-Rust domain & platform engines (zero `egui` UI dependencies): ACPI/WMI `GB_WMIACPI`, manual fan curve controller with EC `Drop` failsafe, USB-HID `LampArray`, NVML/NVAPI RTX 5060 OC, `powrprof` CPU Boost/EPP, driver checker/installer, Anti-GiMATE engine |
| `apps/desktop/native/` (`seaowdesktop`) | `crates/a16-app/` (`MyGiga.exe`) | Single-process pure-Rust Material Design 3 desktop client (`eframe`/`egui` pinned to `Intel(R) UHD Graphics` iGPU, `windows_subsystem = "windows"`, system tray, single-instance mutex, headless CLI) |
| `tools/desktop/native_installer.nsi` + `apps/desktop/native/src/updater/` | `crates/mygiga-installer/` (`MyGiga-Setup.exe`) | Standalone `[workspace]` pure-Rust Material Design 3 Setup & Uninstaller embedding `MyGiga.exe` + pure-Rust Minisign Ed25519 verification and zero-disk stdin signing |
| `tools/desktop/*.ps1` | `scripts/*.ps1` (+ `dist/sign-release.ps1`) | PowerShell release build (`build_release.ps1`), Bitwarden CLI + Minisign signing (`sign_release.ps1` / `sign-release.ps1`), and SHA-256 + Minisign audit (`verify_release.ps1`) |
| `apps/desktop/assets/windows/out_native/release/` | `dist/` | Staged release deliverables (`MyGiga.exe`, `MyGiga.exe.minisig`, `MyGiga-Setup.exe`, `MyGiga-Setup.exe.minisig`, `minisign.pub`, `SHA256SUMS`, `sign-release.ps1`) |
| `docs/architecture.md` | `docs/architecture.md`, `docs/HARDWARE_SPEC.md`, `docs/V2_SPEC.md`, `docs/OSS_REFERENCE_SPEC.md` | Complete English architectural, hardware WMI/HID, v2 OC/curve/driver, and OSS governance specifications |
| `LICENSE`, `NOTICE`, `TRADEMARK.md`, `CONTRIBUTING.md`, `AGENTS.md` | `LICENSE`, `NOTICE`, `TRADEMARK.md`, `CONTRIBUTING.md`, `AGENTS.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `CHANGELOG.md`, `minisign.pub`, `.github/**` | Full open-source legal triad, human + LLM calibration rules, security disclosure policy, public Minisign trust anchor, and GitHub Actions CI/Release automation |

### 2.3 Core Engineering & Design Invariants Inherited from `aurelienclosson/Music`

1. **Single-Banner Runtime Confinement**:
   - **1 single OS process** (`MyGiga.exe`), zero WebView2/Chromium, zero background helper daemons, zero flashing console popups (`CREATE_NO_WINDOW = 0x08000000` on every unavoidable OS utility call).
   - **1 confined storage directory**: `%APPDATA%\MyGiga\config.json` (with automatic migration from legacy `%APPDATA%\GigaHelperA16\config.json` if supported) — zero scattered root `%APPDATA%` or `%TEMP%` pollution.
   - **iGPU Affinity**: Both `MyGiga.exe` and `MyGiga-Setup.exe` force `Intel(R) UHD Graphics` (`NvOptimusEnablement = 0`, `AmdPowerXpressRequestHighPerformance = 0`, `GpuPreference=1;`) so the discrete `NVIDIA GeForce RTX 5060 Laptop GPU` sleeps undisturbed in `D3cold` on battery.
2. **100% English Engineering Surface + French User-Facing UI**:
   - Following `Music/CONTRIBUTING.md` Section 2 (*Code Craft & Modularity Standards*): all repository documentation (`README.md`, `CONTRIBUTING.md`, `AGENTS.md`, `SECURITY.md`, `CHANGELOG.md`, `docs/*.md`), comments, module `//!` doc headers, and Git commit messages are written in **clear English**, while the localized **MyGiga** desktop & installer user interfaces serve crisp **French** labels (`Accueil`, `Ventilation`, `Overclocking`, `Pilotes`, `Système`).
3. **Code Craft, Modularity & Verification**:
   - Keep newly written/refactored production source files **≤ 700 lines** (hard ceiling **800 lines**) split by cohesive domain responsibility behind thin `mod.rs` facades.
   - Start every Rust module with a concise `//!` English header stating what it owns and which safety invariants it enforces.
   - Zero compiler warnings (`cargo clippy --workspace --all-targets -- -D warnings`), zero dead code, zero test weakening, and SSH-signed Conventional Commits (`gpg.format = ssh`, `commit.gpgsign = true`).

---

## 3. Exact `README.md` Template Structure & Badges (for `@app-ui`)

In `aurelienclosson/Music`, `README.md` is a **concise, high-craft English document** separated by `---` horizontal rules into clean sections (`# Title` + author/stack tagline -> `## Highlights` -> `## Repository Structure` -> `## Quick Validation` -> `## Contributing & Licensing`), avoiding bloated marketing walls.

`@app-ui` should format root `README.md` using the following structure and badges:

````markdown
# MyGiga

[![CI](https://github.com/aurelienclosson/MyGiga/actions/workflows/ci.yml/badge.svg)](https://github.com/aurelienclosson/MyGiga/actions/workflows/ci.yml)
[![Version](https://img.shields.io/badge/version-2.0.0-72543C?style=flat-square)](./CHANGELOG.md)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4?style=flat-square)](./docs/architecture.md)
[![Minisign](https://img.shields.io/badge/minisign-481DFBE96ADEDA3F-2EA043?style=flat-square)](./minisign.pub)
[![License](https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-F59E0B?style=flat-square)](./LICENSE)

Pure-Rust Material Design 3 hardware control, interactive manual fan curve studio, RTX 5060 & Intel CPU overclocking, live driver manager, Anti-GiMATE unpinner, and Minisign-verified standalone installer suite for the **Gigabyte Gaming A16** laptop on Windows 11, created and maintained by **Aurélien Closson**.

---

## Highlights

- **Single-Process Native Rust & Material Design 3 Espresso (`MyGiga.exe`)**: Instant startup, ~0% idle CPU in tray, official Google Material 3 Design Kit components (`Material Symbols Rounded` icons, `80dp` Navigation Rail, `12dp` Cards, `40dp` Buttons, `52x32dp` Switches, `8dp` Chips) in **Light & Dark Espresso** (`Clair · Sombre · Système`, `--theme <light|dark|system>`) across 5 French tabs (`Accueil · Ventilation · Overclocking · Pilotes · Système`), pinned exclusively to the **Intel UHD iGPU** (`NvOptimusEnablement = 0`, `GpuPreference=1`) so the discrete **RTX 5060** stays in `D3cold` sleep on battery.
- **Interactive 2D Manual Fan Curve & Thermal Failsafe (`a16-hw`)**: Independent or linked CPU Fan 1 & GPU Fan 2 curves (`0..=229` EC scaling via `GB_WMIACPI`), programmable hysteresis, mandatory thermal safety floor (`>= 85 °C` -> `>= 80%`, `>= 90 °C` -> `100%`), and deterministic `Drop` failsafe restoring hardware auto-fan control on exit.
- **Safe GPU & CPU Overclocking (`a16-perf`)**: Dynamic `nvml.dll` / `nvapi64.dll` RTX 5060 Core & VRAM clock offsets with opt-in crash-safe startup guard, paired with `powrprof` Windows CPU Boost Mode (`Désactivé · Efficace -10°C · Agressif`), Max Frequency cap (`PROCFREQMAX`), and AC/DC EPP profiles.
- **Live Driver Checker, Anti-GiMATE & System Controls**: Signed PnP + Windows Update COM driver audit & direct installer for `GA6CVH`, 51-byte USB-HID `LampArray` (`0x0414:0x8105`) RGB backlight control, EC battery charge thresholds (`60% / 80% / 100%`), 1-click `.bak`-safe GiMATE taskbar auto-pin removal, and UAC-free Windows autostart.
- **Standalone Setup & Zero-Trust Minisign Verification (`MyGiga-Setup.exe`)**: Self-contained graphical & silent Windows installer/uninstaller embedding `MyGiga.exe` with pure-Rust Minisign Ed25519 signature verification (`481DFBE96ADEDA3F`) and out-of-tree Bitwarden CLI (`bw`) in-memory release signing.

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

# Read-only live hardware, iGPU, OC & driver diagnostic
.\dist\MyGiga.exe --self-test | Out-String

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
````

---

## 4. Exact Minisign Public Key & Bitwarden CLI (`bw`) Signing Architecture (for `@app-ui` and `@installer`)

### 4.1 Official Public Key Published in `aurelienclosson/Music` (`minisign.pub`)

Extracted verbatim from `Music/apps/desktop/native/src/updater/mod.rs` (`SEAOW_DESKTOP_MINISIGN_PUBKEY_B64`), `Music/apps/desktop/native/src/ui/settings_panes.rs` (`Updater Trust Anchor: Minisign Key 481DFBE96ADEDA3F`), and `Music/apps/desktop/shell/tauri.conf.json`:

- **Minisign Key ID**: **`481DFBE96ADEDA3F`**
- **Repository Root `minisign.pub` (2-line standard Minisign ASCII format)**:
  ```text
  untrusted comment: minisign public key: 481DFBE96ADEDA3F
  RWQ/2t5q6fsdSPNaaDUO+hdLt9GqzAJ0o+IBqDOPJ3rOyfEImkKcZy4d
  ```
- **Single-Line Raw Base64 Public Key (`PublicKey::from_base64`)**:
  ```text
  RWQ/2t5q6fsdSPNaaDUO+hdLt9GqzAJ0o+IBqDOPJ3rOyfEImkKcZy4d
  ```
- **Base64-Wrapped Full `minisign.pub` Constant (`MYGIGA_MINISIGN_PUBKEY_B64`)**:
  ```text
  dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQ4MURGQkU5NkFERURBM0YKUldRLzJ0NXE2ZnNkU1BOYWFEVU8raGRMdDlHcXpBSjBvK0lCcURPUEozck95ZkVJbWtLY1p5NGQK
  ```

### 4.2 Pure-Rust Multi-Format Verification Pattern (`Music/apps/desktop/native/src/updater/mod.rs`)

Both `@app-ui` (for displaying the official trust anchor `481DFBE96ADEDA3F` and local binary signature status in the **Système** tab) and `@installer` (in `MyGiga-Setup.exe` UI badge + `--verify-minisig`) should embed `481DFBE96ADEDA3F` (`RWQ/2t5q6fsdSPNaaDUO+hdLt9GqzAJ0o+IBqDOPJ3rOyfEImkKcZy4d`) as the default built-in trust anchor and support all 3 public-key encodings just like `Music`:

1. Multi-line `minisign.pub` file text starting with `"untrusted comment:"` -> `minisign_verify::PublicKey::decode(trimmed)`
2. Raw 1-line Base64 public key (`RWQ/...` / `RWS...`) -> `minisign_verify::PublicKey::from_base64(trimmed)`
3. Base64-wrapped `minisign.pub` (`dW50cnVzdGVk...`) -> `base64::STANDARD.decode(trimmed)` -> `PublicKey::decode(...)`

And when checking detached signatures alongside an executable (`<exe>.minisig` or `<exe>.sig`), accept both standard multi-line ASCII `.minisig` (`Signature::decode`) and Base64-wrapped `.sig` (`base64::STANDARD.decode` -> `Signature::decode`).

### 4.3 Bitwarden CLI (`bw`) + Out-of-Tree Minisign Signing Pipeline (`scripts/sign_release.ps1` & `dist/sign-release.ps1`)

Following `Music/AGENTS.md` (*Zero-Trust Delivery*), `Music/CONTRIBUTING.md` Section 4 (*Zero-Secret Hygiene*), and `Music/tools/desktop/build_native_windows.ps1`:

1. **Zero In-Repository Private Keys**:
   - Private keys (`*.key`, `*.sec`), passphrases, and `BW_SESSION` tokens are **never** stored inside the repository, printed to stdout/stderr, logged, or passed as raw CLI arguments.
   - Any file-based fallback (`-OutOfTreeKeyPath` / `$env:MYGIGA_MINISIGN_KEY` / `$env:SEAOW_MINISIGN_KEY`) checks `[System.IO.Path]::GetFullPath(...)` and aborts immediately with `"Refusing in-repository signing key"` if the path resolves inside the repository root (exact guard from `Music/tools/desktop/build_native_windows.ps1:67-72`).
2. **Bitwarden CLI (`bw`) In-Memory Secret Retrieval**:
   - Checks `bw status`:
     - If `unauthenticated`, aborts cleanly instructing the maintainer to run `bw login`.
     - If `locked` (or if `unlocked` without `$env:BW_SESSION` in the current shell), runs `$bwSession = (& bw unlock --raw)` interactively on the operator console, holding `$bwSession` strictly in a local variable.
   - Resolves the operator's Minisign vault item (`-ItemName`, defaulting to `$env:MYGIGA_BW_MINISIGN_ITEM`, otherwise searching `minisign` then `seaow` via `bw list items --search ... --session $bwSession`).
   - Fetches the item JSON in memory (`bw get item <id> --session $bwSession`) and extracts:
     - **Secret key ASCII text** (`untrusted comment:...\nRW...`) from custom field `minisign_key` / `secret_key` / `private_key` / `seckey`, or item `.notes`.
     - **Optional key passphrase** from custom field `passphrase` / `password` / `minisign_password`, or `.login.password`.
     - **Optional public key override** from custom field `public_key` / `pubkey` (defaulting to repository `minisign.pub`: `RWQ/2t5q6fsdSPNaaDUO+hdLt9GqzAJ0o+IBqDOPJ3rOyfEImkKcZy4d`).
3. **Zero-Disk-Touch Signing & Immediate Verification**:
   - Sets `$env:MYGIGA_EPHEMERAL_PASSPHRASE` strictly for the signing call (cleared in `finally {}`) and pipes the secret key string via **stdin** directly into:
     ```powershell
     $secretKeyText | & $setupExe --sign-minisig $targetFile --seckey-stdin --passphrase-env MYGIGA_EPHEMERAL_PASSPHRASE --trusted-comment $trustedComment
     ```
     (with automatic fallback to `minisign.exe -Sm <file> -s <outOfTreeKey> -t <trustedComment> -x <file>.minisig` when `-OutOfTreeKeyPath` / `$env:MYGIGA_MINISIGN_KEY` / `$env:SEAOW_MINISIGN_KEY` is supplied).
   - Produces:
     - `dist\MyGiga.exe.minisig`
     - `dist\MyGiga-Setup.exe.minisig`
     - `dist\minisign.pub`
     - `dist\SHA256SUMS` (UTF-8 without BOM, lowercase `<sha256>  <filename>`, matching `Music/tools/desktop/build_native_windows.ps1:190-198`).
   - Cryptographically verifies **both** `.minisig` signatures against `dist\minisign.pub` (`MyGiga-Setup.exe --verify-minisig` and/or `minisign.exe -Vm`) before reporting success, and wipes all ephemeral variables in `finally {}`.
