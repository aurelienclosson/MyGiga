# MyGiga Architecture & Invariants (v2.1.0 Native + Flutter M3)

Technical reference for **MyGiga** (`https://github.com/aurelienclosson/MyGiga`), shipping the **v2.1.0** hardware control, manual fan curve, GPU/CPU overclocking, signed driver management, and standalone installer suite for the **Gigabyte Gaming A16** laptop on Windows 10/11. Read [CONTRIBUTING.md](../CONTRIBUTING.md) first for governance, naming rules, and LLM calibration; see [docs/hardware.md](./hardware.md) and [docs/desktop.md](./desktop.md) for hardware protocol and desktop UI specifications.

---

## 1. Platform & Crate Layout

- **Pure-Rust Shared Domain Core (`core/`, crate `mygigacore`, zero UI framework dependencies)**:
  - `hw/`: Native Win32/COM WMI transport (`hw/wmi/`) against `root\WMI` (`ACPI\PNP0C14\DCK_0` `GB_WMIACPI_Get` / `GB_WMIACPI_Set`), hardware `FanMode` presets & `SmartAutoProfile` hysteresis (`hw/fan.rs`), monotonic 4..=8 point 2D manual fan curve controller (`hw/curve.rs`, `hw/controller.rs`) with `>= 85 °C -> >= 80%` and `>= 90 °C -> 100%` (`229` raw EC) thermal safety floor and multi-layer automatic EC fan restore (`stop_manual_fan_curve`, `Drop`, `atexit`), EC battery charge thresholds (`60% / 80% / 100%`, `hw/battery.rs`), and 51-byte USB-HID Microsoft `LampArray` (`0x0414:0x8105`, `UsagePage 0x0059`) RGB backlight control with display/sleep-aware 4-second idle keep-alive (`hw/keyboard.rs`, `hw/wmi/lamparray.rs`).
  - `perf/`: Windows `powrprof.dll` CPU Boost Mode (`PERFBOOSTMODE`), Max Frequency cap (`PROCFREQMAX`), and AC/DC Energy Performance Preference (`PERFEPP`, `perf/power.rs`); Win32 internal panel refresh-rate switching (`60 Hz` / `165 Hz`, `perf/display.rs`); `cfgmgr32` `D3cold`-safe dynamic `nvml.dll` RTX 5060 telemetry (`perf/gpu.rs`) and bounded Core/VRAM clock offsets (`perf/overclock/`) with crash-safe boot sentinel (`%APPDATA%\MyGiga\oc_guard.lock`); live `SetupDi` signed PnP driver inventory, Windows Update COM (`Microsoft.Update.Session`) WHQL update checker, and `WinHTTP` + `WinVerifyTrust` Authenticode installer (`perf/drivers/`); `K32EmptyWorkingSet` Gaming RAM Boost (`perf/boost.rs`); `.bak`-safe GiMATE taskbar unpinner & reversible user-space service toggle (`perf/gimate/`); and UAC-free `\MyGiga` Scheduled Task Windows autostart.
- **Production Single-Process Desktop App (`apps/desktop/`, Flutter `mygiga_desktop` + Rust `mygigadesktop.dll` -> `MyGiga.exe` — see [docs/desktop.md](./desktop.md))**:
  - Single-process Windows Flutter Desktop runner paired with C-ABI Rust library `mygigadesktop.dll` (`src/ffi.rs`), rendering authentic **Material Design 3** components (`Roboto` & `Material Symbols Rounded` TTFs, **Espresso** Light/Dark/System themes, bilingual **English (default) & French** UI across 5 Navigation Rail views: **Home · Cooling · Overclocking · Drivers · System**).
  - Pre-VM bootstrap (`mygiga_desktop_bootstrap` in `windows/runner/main.cpp`) executes headless CLI flags (`--self-test`, `--unpin-gimate`, `--help`, `--version`) cleanly in Rust with zero Dart VM startup, while GUI mode initializes a Win32 main-thread `thread_local!` `TrayController` (`WM_APP + 101..104`), single-instance Win32 mutex, and visibility-aware `SensorPoller`.
  - Strictly pinned to `Intel(R) UHD Graphics` (`NvOptimusEnablement = 0`, `AmdPowerXpressRequestHighPerformance = 0`, `GpuPreference=1;`) so the discrete `NVIDIA GeForce RTX 5060 Laptop GPU` sleeps undisturbed in `D3cold` on battery.
  - **Zero-Trust Auto-Updater (`apps/desktop/src/updater/`)**: Dedicated `MYGIGA_UPDATER_PUBKEY_B64` Minisign `ED` (`Ed25519` + `Blake2b-512`) trust anchor isolated from Seaow Music, strict `https://cdn.seaow.com/updates/mygiga/<channel>/` pinning, Case-B EoP-safe protected shadow binary directory (`%ProgramData%\Seaow\MyGiga[\ PTB|\ Canary]\bin\` with `D:PAI` `SYSTEM` + `Administrators`-only DACL + startup Minisign re-verification + `MGPKTAIL` companion extraction for `flutter_windows.dll` / `mygigadesktop.dll` / `data/`) + `-setup.exe` silent installer support, `UpdateDialog` snooze (`1h / 4h / 8h / 24h / never` + `autoInstallOnDue`), and `#050507` fullscreen `UpdateScreen`.
- **Standalone Native Installer & Verifier (`apps/installer/`, isolated workspace `mygigainstaller` + Flutter `mygiga_installer`, binary `MyGiga-Setup.exe`)**:
  - Isolated Cargo `[workspace]` excluded from root `Cargo.toml` (`--target-dir target/installer_build`) shipping both `mygigainstaller.dll` (C-ABI FFI for Flutter Setup UI) and standalone `MyGiga-Setup.exe`.
  - Strictly isolates `include_bytes!` assets in `[[bin]]`-only `src/embedded_assets.rs` (zero self-recursion into `mygigainstaller.dll`), embedding deterministic `MGPKV1` archives `MyGiga_bundle.mgpk` (`MYGIGA_PAYLOAD_REAL=1`) and `MyGiga_installer_ui.mgpk` (`MYGIGA_INSTALLER_UI_REAL=1`).
  - Headless CLI (`--verify-payload`, `--verify-minisig`, `--sign-minisig --seckey-stdin`, `--keygen-minisig`, `--silent`, `--uninstall --silent`, `--pack-mgpk`, `--pack-tail`) executes 100% in Rust with zero temp extraction; GUI mode unpacks `mygiga_setup_ui.exe` into a RAII `%TEMP%` directory with explicit `uninstall_done.flag` self-delete handshaking.
- **Desktop Packaging, Signing & CDN Deployment Tooling (`tools/`)**:
  - `tools/desktop/build_windows.ps1`: Runs Rust + Flutter verification gates, builds `mygigadesktop.dll` + `MyGiga.exe` and `mygigainstaller.dll` + `mygiga_setup_ui.exe`, packs `MGPKV1` archives, rebuilds `MyGiga-Setup.exe`, verifies `--verify-payload` (`mgpk_v1`, `desktop_exe_sha256`), packs `dist/MyGiga.exe` with `MGPKTAIL`, and emits `dist/SHA256SUMS`.
  - `tools/desktop/sign_release.ps1`: Out-of-tree Bitwarden CLI (`bw` on `https://vault.seaow.com`) in-memory secret retrieval and detached `.minisig` signing.
  - `tools/desktop/verify_release.ps1`: Zero-secret audit, runtime companion & `MGPKTAIL` validation, `--verify-payload` + stripped PE SHA-256 parity check, `SHA256SUMS` verification, and cryptographic `.minisig` verification.
  - `tools/publish_updates_ssh.mjs` & `tools/deploy_updates.mjs`: Atomic 3-step SSH/SCP upload (`.part.<pid>.<randHex>` -> `chmod 0664 && mv -f`) to `/opt/seaow/updates/mygiga/<channel>/`, `seaowsign mygiga` Zero-Trust oracle support, multi-platform `latest.json` merging, and post-publish bit-for-bit public CDN SHA-256 verification.

---

## 2. Single-Process Runtime & Storage Hierarchy (`MyGiga`)

- **Process Confinement**: 1 single native OS process (`MyGiga.exe` + `flutter_windows.dll` + `mygigadesktop.dll`, ~0.0% CPU minimized to tray) — zero WebView2, zero `.NET` helper services, zero background watchdog daemons, and zero console window flashes (`CREATE_NO_WINDOW = 0x08000000` on every unavoidable OS utility call).
- **Configuration Confinement**: `%APPDATA%\MyGiga\config.json`, `%APPDATA%\MyGiga\updater_postpone.json`, `%APPDATA%\MyGiga\oc_guard.lock`, and `%APPDATA%\MyGiga\gimate_restore_state.json`. First launch without an existing `config.json` is strictly read-only on hardware state.
- **Installed Runtime & Protected Shadow Binaries**: `C:\Program Files\MyGiga\{MyGiga.exe,flutter_windows.dll,mygigadesktop.dll,data/,Uninstall.exe,install-manifest.json}` and EoP-hardened `%ProgramData%\Seaow\MyGiga[\ PTB|\ Canary]\bin\` (`SYSTEM` + `Administrators` write-only DACL; `%LOCALAPPDATA%` shadow execution is strictly forbidden under `requireAdministrator`).

---

## 3. Non-Negotiable Hardware & Security Invariants

1. **Thermal Fan Curve Failsafe**: Manual fan curves (`0..=229` raw EC scale) enforce `>= 85 °C -> >= 80%` duty and `>= 90 °C -> 100%` (`229` raw EC), and deterministically restore automatic EC fan control (`SetFixedFanStatus(0)`, `SetStepFanStatus(0)`, `SetAutoFanStatus(1)`) on stop, `Drop`, `mygiga_desktop_shutdown()`, and `atexit`.
2. **Bounded & Crash-Safe Overclocking**: GPU Core (`-200..=+250 MHz`) and VRAM (`-500..=+1000 MHz`) clock offsets default to `0 MHz` stock, never auto-apply on boot unless explicitly opted-in, and block auto-reapply via `oc_guard.lock` after any unclean shutdown.
3. **Kernel WMI & `.bak` Integrity**: Anti-GiMATE actions preserve pristine `.bak` backups before editing `LayoutModification.xml` and **never** stop or disable kernel ACPI/WMI drivers (`WmiAcpi`, `wmiacpi.sys`, `acpimof.dll`).
4. **Zero Secrets or Key Files in Git**: No `.env`, private signing keys (`*.key`, `*.sec`, `*.pfx`), or `.pub` key files are stored in the repository; release & auto-update verification relies on the dedicated `MYGIGA_UPDATER_PUBKEY_B64` Rust trust anchor (overrideable at build time via `MYGIGA_UPDATER_PUBKEY_B64` for the `seaowsign mygiga` oracle) and out-of-tree signing.

---

## 4. Full Verification Suite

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
