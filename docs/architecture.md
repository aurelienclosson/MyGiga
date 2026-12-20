# MyGiga Architecture & Invariants (v2.0.0 Full Native)

Technical reference for **MyGiga** (`https://github.com/aurelienclosson/MyGiga`), shipping the **v2.0.0 Single-Process / Single-Banner Native Desktop** hardware control, manual fan curve, overclocking, driver management, and standalone installer suite for the **Gigabyte Gaming A16** laptop on Windows 10/11. Read [CONTRIBUTING.md](../CONTRIBUTING.md) first for governance, modularity, and LLM calibration; see [docs/HARDWARE_SPEC.md](./HARDWARE_SPEC.md) for low-level ACPI/WMI and USB-HID register maps, and [docs/OSS_REFERENCE_SPEC.md](./OSS_REFERENCE_SPEC.md) for `aurelienclosson/Music` 1:1 open-source alignment.

---

## 1. Single-Banner & Zero-Wake iGPU Philosophy

**MyGiga** enforces a strict **Single-Banner Native Desktop Invariant**:

> **One compact pure-Rust OS process (`MyGiga.exe`), one confined configuration directory (`%APPDATA%\MyGiga`), forced Intel UHD iGPU rendering so the RTX 5060 dGPU remains in `D3cold` sleep, zero WebView2/Chromium runtimes, zero persistent helper services, and zero console popups.**

| Dimension | Legacy OEM Stack (`GiMATE` + Services) | MyGiga v2.0.0 (`MyGiga.exe` + `MyGiga-Setup.exe`) |
| :--- | :--- | :--- |
| **OS Processes** | 7+ background processes & services (`GiMATE`, `GimateServiceHelper`, AI helpers, OSD daemons) | **1 single native Rust process**: `MyGiga` (`MyGiga.exe`) |
| **Steady-State RAM & Idle CPU** | ~145 MB to 900+ MB RAM, continuous background polling | **~15–25 MB RAM** open, **~0.0% CPU** when minimized to system tray |
| **GPU Rendering Affinity** | Unpinned WPF/.NET surfaces capable of waking the discrete GPU | **Pinned to `Intel(R) UHD Graphics` iGPU** (`NvOptimusEnablement = 0`, `GpuPreference=1`), preserving **RTX 5060 `D3cold` sleep** |
| **Taskbar Behavior** | Forcibly re-pins itself via `LayoutModification.xml` & watchdog tasks | **1-click `.bak`-safe permanent GiMATE unpin** + reversible service control |
| **Release Authenticity** | Unsigned or opaque OEM updaters | **Pure-Rust Minisign Ed25519 verification (`481DFBE96ADEDA3F`)** + Bitwarden CLI (`bw`) zero-disk-secret signing |

---

## 2. Crate & Module Topology

```mermaid
flowchart TD
    UI["crates/a16-app (MyGiga.exe v2.0.0)<br/>Official Material 3 Design Kit — Espresso Light & Dark (Intel UHD iGPU)<br/>5 Tabs: Accueil · Ventilation · Overclocking · Pilotes · Système"]
    TRAY["Single-Instance Win32 Mutex + System Tray + Headless CLI<br/>(--self-test, --unpin-gimate, --minimized, AttachConsole)"]
    HW["crates/a16-hw (Pure-Rust Hardware Domain Core)<br/>GB_WMIACPI (ACPI\\PNP0C14\\DCK_0) + Manual Fan Curve Engine<br/>EC Battery Limit (60/80/100%) + 51B USB-HID LampArray RGB"]
    PERF["crates/a16-perf (Pure-Rust Windows Performance & OC Engine)<br/>D3cold-Safe NVML/NVAPI RTX 5060 OC + powrprof CPU Boost/EPP/Freq<br/>Win32 Hz + Live GA6CVH Driver Checker/Installer + Anti-GiMATE"]
    SETUP["crates/mygiga-installer (Isolated Workspace: MyGiga-Setup.exe)<br/>Material 3 Graphical & --silent Setup/Uninstaller<br/>Embedded MyGiga.exe Payload + Pure-Rust Minisign Sign/Verify"]
    SIGN["scripts/sign_release.ps1 & dist/sign-release.ps1<br/>Bitwarden CLI (bw) In-Memory Vault -> Minisign (481DFBE96ADEDA3F)<br/>MyGiga.exe.minisig + MyGiga-Setup.exe.minisig + SHA256SUMS"]

    UI --> TRAY
    UI --> HW
    UI --> PERF
    SETUP -. "embeds verified release payload" .-> UI
    SIGN -. "signs & verifies out-of-tree" .-> SETUP
    SIGN -. "signs & verifies out-of-tree" .-> UI
```

### 2.1 `crates/a16-hw` — Pure-Rust Gigabyte A16 Hardware Core
- **ACPI/WMI Transport**: Native Win32/COM `IWbemServices::ExecMethod` against `root\WMI` (`ACPI\PNP0C14\DCK_0` `GB_WMIACPI_Get` / `GB_WMIACPI_Set`) with zero PowerShell subprocesses.
- **Preset & Smart Auto Thermal Control**: `FanMode` (`Silent`, `Balanced`, `Performance`, `TurboMax`) configuring TGP (`50 W..85 W`) and EC fan registers, plus `SmartAutoProfile` software hysteresis.
- **2D Manual Fan Curve Controller (`curve.rs`)**:
  - Supports 4–8 monotonic `CurvePoint { temp_c, duty_pct }` control points for independent or linked **CPU Fan 1** and **GPU Fan 2**, mapped onto the hardware `0..=229` raw EC duty domain (`SetFixedFanSpeed` / `SetGPUFanDuty`) with `1..=8 °C` hysteresis and delta-only writes (0% idle CPU when inactive).
  - **Mandatory Thermal Floor**: Clamps `>= 85 °C` to `>= 80%` duty and `>= 90 °C` to `100%` (`229` raw EC).
  - **Hardware EC Failsafe (`Drop`)**: Deterministically restores automatic hardware fan control (`SetFixedFanStatus(0)`, `SetStepFanStatus(0)`, `SetAutoFanStatus(1)`) whenever stopped or dropped.
- **EC Battery Health & HID `LampArray`**: `BatteryChargeLimit` (`Desktop60`, `Balanced80`, `Full100` via `SetChargePolicy` + `SetChargeStop`) and 51-byte USB-HID `LampArray` (`VID_0414&PID_8105`, `MI_04`, `UsagePage 0x0059`) RGB backlight control.

### 2.2 `crates/a16-perf` — Windows Performance, Overclocking, Drivers & Anti-GiMATE
- **Safe GPU & CPU Overclocking (`overclock.rs`)**:
  - Dynamic runtime loading of `nvml.dll` / `nvapi64.dll` for RTX 5060 Core Clock VF offsets (`-200..=+250 MHz`) and Memory Clock VF offsets (`-500..=+1000 MHz`), paired with `cfgmgr32` `CM_Get_DevNode_PowerState` `D3cold` sleep guards so passive polling never wakes a sleeping dGPU.
  - Crash-safe opt-in startup guard: defaults to `0 MHz` stock and automatically clears `apply_oc_on_startup` if a previous apply session failed to mark clean completion.
  - Windows `powrprof.dll` controls for hidden **Processor Performance Boost Mode** (`PERFBOOSTMODE`), **Maximum Processor Frequency** (`PROCFREQMAX`), and **Energy Performance Preference** (`PERFEPP`) across AC and DC power plans.
- **Driver Checker & Direct Installer (`drivers.rs`)**:
  - Queries signed PnP hardware drivers (`Win32_PnPSignedDriver` across Display, Media, Net, Bluetooth, System, and BIOS `FB06`), cross-checks pending driver updates via Windows Update COM (`Microsoft.Update.Session` `IsInstalled=0 and Type='Driver'`) and `winget`, and dispatches direct installation with `CREATE_NO_WINDOW`.
- **Display, RAM Boost & Anti-GiMATE**:
  - Win32 `EnumDisplaySettingsExW` / `ChangeDisplaySettingsExW` instant `60 Hz` <-> `Max Hz` switching (with automatic `60 Hz` on battery), `K32EmptyWorkingSet` background RAM purge, `.bak`-safe `LayoutModification.xml` GiMATE unpinning (protecting kernel `WmiAcpi` / `acpimof.dll`), and UAC-free `\MyGiga` Scheduled Task autostart.

### 2.3 `crates/a16-app` — Single-Process Material Design 3 Desktop Client (`MyGiga.exe`)
- Compiles as a pure-Windows GUI binary (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`) pinned to the **Intel UHD iGPU** (`NvOptimusEnablement = 0`, `AmdPowerXpressRequestHighPerformance = 0`, `GpuPreference=1`).
- Embeds **Material Symbols Rounded** (`.ttf` via `include_bytes!`) + clean UI typography into an official **Material 3 Design Kit** 5-tab layout (`Accueil`, `Ventilation`, `Overclocking`, `Pilotes`, `Système`) supporting live **Espresso Light, Dark & System** themes (`--theme <light|dark|system>`), keeping initial startup non-blocking (`< 300 ms`) via background probe threads.
- Confines user state to `%APPDATA%\MyGiga\config.json` with strictly read-only hardware startup when `config.json` is absent.

### 2.4 `crates/mygiga-installer` — Standalone Setup & Pure-Rust Minisign (`MyGiga-Setup.exe`)
- Isolated Cargo `[workspace]` excluded from root `Cargo.toml` so `MyGiga.exe` compiles first and embeds cleanly into `$OUT_DIR/MyGiga_payload.bin` (`MYGIGA_PAYLOAD_REAL=1` verified via `--verify-payload`).
- Provides both a Material Design 3 French Setup/Uninstall wizard (with 1-click Admin elevation, Win32 COM `IShellLinkW` shortcuts, `\MyGiga` Scheduled Task autostart, iGPU registry pinning, optional GiMATE unpin, and Windows 11 Installed Apps registration) and unattended `--silent` / `--uninstall --silent` CLI modes.
- Embeds pure-Rust **Minisign Ed25519** signature verification (`--verify-minisig`) and zero-disk-touch stdin signing (`--sign-minisig --seckey-stdin`) anchored to [minisign.pub](../minisign.pub) (`481DFBE96ADEDA3F`).

---

## 3. Storage, Process & Signing Confinement Matrix

| Subsystem | Confined Location / Mechanism | Forbidden Anti-Pattern |
| :--- | :--- | :--- |
| **User Profiles & Curves** | `%APPDATA%\MyGiga\config.json` | Root `%APPDATA%` clutter or unprompted first-boot EC/OC writes |
| **Installed Runtime** | `C:\Program Files\MyGiga\{MyGiga.exe,Uninstall.exe}` (Admin) or `%LOCALAPPDATA%\Programs\MyGiga\` (User) | WebView2 runtime, `.NET` services, or background watchdog daemons |
| **GPU Surface Binding** | `Intel(R) UHD Graphics` (`NvOptimusEnablement = 0`, `GpuPreference=1;`) | Binding UI swapchains to `RTX 5060` and blocking `D3cold` battery sleep |
| **Child OS Commands** | Win32/COM native APIs first; `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`) when required | Visible `cmd.exe` / `powershell.exe` console flashes |
| **Release Signing Keys** | Bitwarden vault via `bw` CLI in-memory stdin pipe (`scripts/sign_release.ps1`) | In-repository `.key`/`.sec`/`.env` files or CLI-argument passphrases |

---

## 4. Full Verification Suite

```powershell
# 1. Main workspace lint & unit tests (0 warnings)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 2. Standalone installer lint & unit tests (0 warnings)
cargo clippy --manifest-path crates/mygiga-installer/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/mygiga-installer/Cargo.toml

# 3. Release packaging & payload verification
powershell -ExecutionPolicy Bypass -File scripts/build_release.ps1
.\dist\MyGiga-Setup.exe --verify-payload | Out-String
.\dist\MyGiga.exe --self-test | Out-String

# 4. SHA-256 & Minisign cryptographic audit
powershell -ExecutionPolicy Bypass -File scripts/verify_release.ps1
```
