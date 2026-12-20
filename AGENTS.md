# MyGiga — Agent Calibration & Engineering Handoff (v2.0.0 Full Native)

This file is the entry point for **AI coding agents** working in `https://github.com/aurelienclosson/MyGiga`.

---

## 1. Mandatory Reading Order

Before editing any code, read:
1. [CONTRIBUTING.md](./CONTRIBUTING.md) — licensing (`PolyForm-Noncommercial-1.0.0`), modularity (`<= 700` lines/file target), 100% English engineering surface + French Material Design 3 UI, hardware safety invariants, and zero-secret hygiene.
2. [docs/architecture.md](./docs/architecture.md) — v2.0.0 single-process native desktop architecture (`a16-hw`, `a16-perf`, `a16-app`, `mygiga-installer`), Intel UHD iGPU confinement, storage layout (`%APPDATA%\MyGiga`), and Minisign trust model (`481DFBE96ADEDA3F`).
3. [docs/HARDWARE_SPEC.md](./docs/HARDWARE_SPEC.md) & [docs/OSS_REFERENCE_SPEC.md](./docs/OSS_REFERENCE_SPEC.md) — exact Gigabyte Gaming A16 (`GA6CVH`) `GB_WMIACPI` WMI methods, `0x0414:0x8105` 51-byte HID `LampArray` packets, GiMATE auto-pin mechanics, and `aurelienclosson/Music` 1:1 open-source conventions.

---

## 2. v2.0.0 Native Stack & Crate Ownership

- **Hardware Domain Core (`crates/a16-hw`)**: Pure-Rust Gigabyte Gaming A16 ACPI/WMI (`ACPI\PNP0C14\DCK_0` `GB_WMIACPI_Get`/`Set`), `FanMode` + `SmartAutoProfile`, live 2D `ManualFanCurveConfig` background controller (`0..=229` EC duty, `>= 85 °C` -> `>= 80%` and `>= 90 °C` -> `100%` thermal floor, deterministic `Drop` hardware auto-fan restore), EC battery charge thresholds (`60% / 80% / 100%`), and 51-byte USB-HID `LampArray` RGB backlight control.
- **Windows Performance, Overclocking & Drivers (`crates/a16-perf`)**: Pure-Rust `powrprof` CPU Boost Mode (`PERFBOOSTMODE`), Max Frequency cap (`PROCFREQMAX`), and AC/DC EPP (`PERFEPP`); Win32 internal panel refresh-rate switching (`60 Hz` / `165 Hz+`); `cfgmgr32` D3cold-safe dynamic `nvml.dll` / `nvapi64.dll` RTX 5060 telemetry & crash-safe bounded Core/VRAM overclocking; signed PnP + Windows Update COM driver checker & `winget`/direct installer; `K32EmptyWorkingSet` RAM boost; `.bak`-safe GiMATE taskbar unpinning; and UAC-free Scheduled Task / `HKCU\...\Run` Windows autostart.
- **Single-Process Material Design 3 Desktop Client (`crates/a16-app` -> `MyGiga.exe`)**: 1-process pure-Rust `eframe`/`egui` app (`windows_subsystem = "windows"`, pinned to `Intel(R) UHD Graphics` via `NvOptimusEnablement = 0` and `GpuPreference=1`), Windows `Segoe UI` + custom vector icons, 5 French Material 3 Dark tabs (`Accueil`, `Ventilation`, `Overclocking`, `Pilotes`, `Système`), dynamic tray menu, single-instance Win32 mutex, and headless CLI (`--self-test`, `--unpin-gimate`, `--minimized`).
- **Standalone Setup & Minisign Verifier (`crates/mygiga-installer` -> `MyGiga-Setup.exe`)**: Isolated `[workspace]` pure-Rust Material 3 French installer & uninstaller embedding `MyGiga.exe` at compile time (`MYGIGA_PAYLOAD_REAL=1`), native COM `IShellLinkW` shortcuts, Windows 11 Installed Apps registration, headless `--silent` / `--verify-payload` CLI, and built-in pure-Rust Minisign signing (`--sign-minisig --seckey-stdin`) & verification (`--verify-minisig`) anchored to [minisign.pub](./minisign.pub) (`481DFBE96ADEDA3F`).
- **Zero-Trust Out-of-Tree Signing (`scripts/sign_release.ps1` & `dist/sign-release.ps1`)**: Operator Minisign secret keys and passphrases live exclusively in **Bitwarden** (or out-of-tree operator storage) and are piped strictly in memory via `bw` CLI — never stored in Git, echoed, or written to disk.

---

## 3. Non-Negotiable Engineering & Safety Invariants

- **Build isolation**: When running parallel checks across crates, isolate `--target-dir` (`target/hw-check`, `target/perf-check`, `target/installer-build`) so concurrent `cargo` invocations never contend on `.cargo-lock` or lock running `.exe` outputs.
- **Zero host mutation in tests**: Automated tests must never mutate real hardware EC registers, GPU clocks, `Program Files`, Desktop/Start Menu shortcuts, or Windows `Uninstall` registry keys (always test installer flows with `--silent --dir <temp_dir> --no-shortcuts --no-autostart --no-register --no-launch`).
- **Zero console popups**: Every spawned Windows command must set `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`).

---

## 4. Verification Suite

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo clippy --manifest-path crates/mygiga-installer/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/mygiga-installer/Cargo.toml
powershell -ExecutionPolicy Bypass -File scripts/build_release.ps1
.\dist\MyGiga.exe --self-test | Out-String
powershell -ExecutionPolicy Bypass -File scripts/verify_release.ps1
```
