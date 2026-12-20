# MyGiga — Agent Calibration & Engineering Handoff (v2.0.0 Full Native)

This file is the entry point for **AI coding agents** working in `https://github.com/aurelienclosson/MyGiga`.

---

## 1. Mandatory Reading Order

Before editing code, read:
1. [CONTRIBUTING.md](./CONTRIBUTING.md) — licensing (`PolyForm-Noncommercial-1.0.0`), strict naming rules (no hyphens/spaces in paths, `snake_case` everywhere), `<= 700` lines/file budget, 100% English engineering/docs surface + bilingual **English (default) / French** Material Design 3 UI, hardware safety invariants, and zero-secret hygiene.
2. [docs/architecture.md](./docs/architecture.md) — v2.0.0 Full Native repository layout (`core/` `mygigacore`, 1-process `apps/desktop/` `mygigadesktop`, standalone `apps/installer/` `mygigainstaller`), Intel UHD iGPU confinement, `%APPDATA%\MyGiga` storage hierarchy, and verification commands.
3. [docs/hardware.md](./docs/hardware.md) and [docs/desktop.md](./docs/desktop.md) — Gigabyte Gaming A16 (`GA6CVH`) `GB_WMIACPI` method map, `0x0414:0x8105` 51-byte HID `LampArray` packets & idle keep-alive, RTX 5060 Blackwell NVML clock offsets, and Material Design 3 Espresso UI/CLI contracts.

---

## 2. v2.0.0 Full Native Stack

- **Shared Rust Domain Core (`core/`, `mygigacore`)**:
  - `hw/`: Native COM WMI (`ACPI\PNP0C14\DCK_0` `GB_WMIACPI_Get`/`Set`), `FanMode` + `SmartAutoProfile`, live 2D `ManualFanCurveConfig` controller (`0..=229` EC duty, `>= 85 °C -> >= 80%` and `>= 90 °C -> 100%` thermal safety floor, deterministic `Drop` & `atexit` automatic EC fan restore), EC battery charge thresholds (`60% / 80% / 100%`), and 51-byte USB-HID `LampArray` RGB control with display/sleep-aware 4s idle keep-alive.
  - `perf/`: `powrprof` CPU Boost Mode (`PERFBOOSTMODE`), `PROCFREQMAX`, and AC/DC EPP; Win32 `60 Hz / 165 Hz` panel switching; `cfgmgr32` `D3cold`-safe dynamic `nvml.dll` RTX 5060 telemetry & crash-safe bounded Core/VRAM overclocking (`oc_guard.lock`); `SetupDi` + Windows Update COM driver scanner & Authenticode-verified installer; `K32EmptyWorkingSet` RAM boost; `.bak`-safe GiMATE unpinner & service toggle; and UAC-free `\MyGiga` Scheduled Task autostart.
- **Production Desktop Client (`apps/desktop/`, `mygigadesktop` -> `MyGiga.exe`)**: 1-process pure-Rust `eframe` + DirectX 12 `wgpu` (`LowPower`) client pinned to `Intel(R) UHD Graphics`, embedded `Roboto` + `Material Symbols Rounded`, Light/Dark/System Espresso palettes, bilingual **English (default) & French** UI across 5 views (**Home · Cooling · Overclocking · Drivers · System**), system tray, single-instance mutex, and headless CLI (`--self-test`, `--unpin-gimate`, `--minimized`, `--lang`).
- **Standalone Setup & Minisign Verifier (`apps/installer/`, `mygigainstaller` -> `MyGiga-Setup.exe`)**: Isolated `[workspace]` bilingual (**English default & French**) Material 3 installer/uninstaller embedding `MyGiga.exe` (`MYGIGA_PAYLOAD_REAL=1`), COM `IShellLinkW` shortcuts, Windows 11 `Uninstall` registration, and pure-Rust Ed25519 Minisign verification (`--verify-minisig`) & zero-disk stdin signing (`--sign-minisig --seckey-stdin`).
- **Zero-Trust Delivery & Auto-Updater (`apps/desktop/src/updater/`, `tools/`)**: Dedicated `MYGIGA_UPDATER_PUBKEY_B64` Minisign `ED` trust anchor (isolated from Seaow Music), strict `https://cdn.seaow.com/updates/mygiga/` URL pinning, Case-B DACL-protected `%ProgramData%\Seaow\MyGiga[\ PTB|\ Canary]\bin\` shadow updates, and atomic SSH/SCP CDN deployment (`tools/publish_updates_ssh.mjs`, `tools/deploy_updates.mjs`). Operator keys live strictly outside Git (`seaowsign mygiga` oracle or Bitwarden `https://vault.seaow.com`).

---

## 3. Non-Negotiable Engineering & Safety Invariants

- **Build isolation**: Keep `--target-dir target/installer_build` isolated when checking or compiling `apps/installer/Cargo.toml` so concurrent `cargo` runs never contend on `.cargo-lock`.
- **Zero host mutation**: Never run `MyGiga-Setup.exe` in install mode or mutate real hardware registers, GPU clocks, `Program Files`, shortcuts, or Windows registry keys during development or automated tests.
- **Zero console popups**: Every spawned Windows subprocess must set `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`).

---

## 4. Verification Suite

```powershell
cargo fmt --all -- --check
cargo fmt --manifest-path apps/installer/Cargo.toml --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo clippy --manifest-path apps/installer/Cargo.toml --target-dir target/installer_build --all-targets -- -D warnings
cargo test --manifest-path apps/installer/Cargo.toml --target-dir target/installer_build
node --test tools/tests/updater_deploy_test.mjs
```
