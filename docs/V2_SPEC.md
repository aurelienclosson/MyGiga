# MyGiga v2.0 — Phase 2 Live Hardware, Overclocking, Fan Curve, Driver, iGPU & Signing Spec

> **Target Host Verified Live (Read-Only Probe):** `GIGABYTE GAMING A16 CVH` (`SKU: GA6CVH`, BIOS `FB06`, `i5-13420H`, `RTX 5060 Laptop GPU` + `Intel(R) UHD Graphics`)  
> **Author:** `hw-probe`  
> **Companion Spec:** See `docs/HARDWARE_SPEC.md` for Phase 1 WMI/HID/GiMATE foundations (100% unchanged).  
> **Consumers:** `a16-hw` (`@core-hw`), `a16-perf` (`@perf-win`), `a16-app` (`@app-ui`), `mygiga-installer` (`@installer`), `@verifier`

---

## 1. RTX 5060 Overclocking & Hybrid Intel CPU Frequency Tuning (`a16-perf::overclock`)

### 1.1 Verified NVIDIA System Binaries on Host
- `C:\Windows\System32\nvml.dll` — `1,499,368` bytes, `FileVersion: 8.17.16.1714` (NVIDIA Driver `617.14` / `32.0.16.1714`)
- `C:\Windows\System32\nvapi64.dll` — `574,040` bytes, `FileVersion: 32.0.16.1714`

### 1.2 CRITICAL BLACKWELL RTX 5060 NVML API FINDING
All 17 clock/offset/power symbols are exported by `C:\Windows\System32\nvml.dll`, **HOWEVER live read-only testing on this RTX 5060 Laptop GPU proved:**

| NVML Exported Function | Export Status | Live Return Code on RTX 5060 | Verdict for `overclock.rs` |
|---|---|---|---|
| `nvmlDeviceGetGpcClkVfOffset` / `SetGpcClkVfOffset` | `PRESENT` | **`rc = 3` (`NVML_ERROR_NOT_SUPPORTED`)** | **DO NOT USE as primary** (legacy pre-Blackwell API; fails on RTX 5060! Keep only as fallback for older RTX 30/40 GPUs) |
| `nvmlDeviceGetMemClkVfOffset` / `SetMemClkVfOffset` | `PRESENT` | **`rc = 3` (`NVML_ERROR_NOT_SUPPORTED`)** | **DO NOT USE as primary** (fails on RTX 5060; fallback only) |
| **`nvmlDeviceGetClockOffsets`** | **`PRESENT`** | **`rc = 0` (`NVML_SUCCESS`)** | **PRIMARY WORKING READ API ON RTX 5060** |
| **`nvmlDeviceSetClockOffsets`** | **`PRESENT`** | *(write counterpart to `GetClockOffsets`)* | **PRIMARY WORKING WRITE API ON RTX 5060** (requires Admin) |
| `nvmlDeviceSetGpuLockedClocks` | `PRESENT` | Supported (`Max Graphics = 3090 MHz`) | Optional Core Clock Lock (`min_mhz, max_mhz`) |
| `nvmlDeviceResetGpuLockedClocks` | `PRESENT` | Supported | **MUST call** in `reset_overclock_to_stock()` |
| `nvmlDeviceSetMemoryLockedClocks` / `ResetMemoryLockedClocks` | `PRESENT` | Supported (`Max Mem = 12001 MHz`) | Call `ResetMemoryLockedClocks` in stock reset if present |
| `nvmlDeviceGetPowerManagementDefaultLimit` | `PRESENT` | **`rc = 0` -> `50,000 mW` (`50.0 W`)** | Working default TGP readout |
| `nvmlDeviceGetPowerManagementLimitConstraints` | `PRESENT` | **`rc = 0` -> `min = 5,000 mW` (`5.0 W`), `max = 85,000 mW` (`85.0 W`)** | Working min/max Dynamic Boost TGP readout |
| `nvmlDeviceGetPowerManagementLimit` / `SetPowerManagementLimit` | `PRESENT` | **`rc = 3` (`NVML_ERROR_NOT_SUPPORTED`)** | Laptop Dynamic Boost TGP (`50W..85W`) is governed by Gigabyte EC `SetFanModeNotify(0..=3)`, NOT NVML software power limit! Do not treat `rc = 3` here as an error. |
| `nvmlDeviceGetClockInfo` / `nvmlDeviceGetMaxClockInfo` | `PRESENT` | **`rc = 0`** (`Graphics: 1740 / 3090 MHz`, `Mem: 9001 / 12001 MHz`, `P4`) | Working live & max clock MHz readouts |

### 1.3 Exact C ABI Struct & Constants for `nvmlDeviceGetClockOffsets` / `nvmlDeviceSetClockOffsets`

Verified live (`ver = 0x0100_0018`, `sizeof = 24` bytes):

```rust
pub const NVML_SUCCESS: i32 = 0;
pub const NVML_ERROR_NOT_SUPPORTED: i32 = 3;
pub const NVML_ERROR_NO_PERMISSION: i32 = 4;

pub const NVML_CLOCK_GRAPHICS: i32 = 0;
pub const NVML_CLOCK_MEM: i32 = 2;

pub const NVML_PSTATE_0: i32 = 0; // Primary 3D boost P-state (also valid on P3=3, P4=4, P8=8)

/// `nvmlClockOffset_v1` = sizeof(NvmlClockOffsetV1) (24 = 0x18) | (1 << 24) = 0x0100_0018
pub const NVML_CLOCK_OFFSET_V1: u32 = 0x0100_0018;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct NvmlClockOffsetV1 {
    pub version: u32,              // MUST be set to NVML_CLOCK_OFFSET_V1 (0x0100_0018)
    pub clock_type: i32,           // NVML_CLOCK_GRAPHICS (0) or NVML_CLOCK_MEM (2)
    pub pstate: i32,               // NVML_PSTATE_0 (0)
    pub clock_offset_mhz: i32,     // Target offset on Set; current active offset on Get
    pub min_clock_offset_mhz: i32, // Populated by Get (-1000 Graphics, -2000 Mem on RTX 5060)
    pub max_clock_offset_mhz: i32, // Populated by Get (+1000 Graphics, +6000 Mem on RTX 5060)
}

type NvmlDeviceGetClockOffsetsFn = unsafe extern "C" fn(device: *mut c_void, info: *mut NvmlClockOffsetV1) -> i32;
type NvmlDeviceSetClockOffsetsFn = unsafe extern "C" fn(device: *mut c_void, info: *mut NvmlClockOffsetV1) -> i32;
```

- **Live Hardware Bounds Reported by RTX 5060 (`P0`, `P3`, `P4`, `P8`):**
  - Core (`NVML_CLOCK_GRAPHICS = 0`): `cur = 0 MHz`, driver min `-1000 MHz`, driver max `+1000 MHz`.
    - **MyGiga Safe Clamp:** **`-200..=+250 MHz`**
  - VRAM (`NVML_CLOCK_MEM = 2`): `cur = 0 MHz`, driver min `-2000 MHz`, driver max `+6000 MHz`.
    - **MyGiga Safe Clamp:** **`-500..=+1000 MHz`**
- **Recommended P-State Application:**
  - Read current offset from `pstate = NVML_PSTATE_0 (0)` (`NVML_CLOCK_GRAPHICS` and `NVML_CLOCK_MEM`).
  - When applying an offset, apply to `NVML_PSTATE_0 (0)` (primary 3D performance state; optionally also `P3` if desired, or keep `P8` idle untouched at `0 MHz` for low idle power).
  - On `reset_overclock_to_stock()`: set `clock_offset_mhz = 0` for both `NVML_CLOCK_GRAPHICS` and `NVML_CLOCK_MEM` on `P0` (and `P3`, `P4` if modified) **AND** call `nvmlDeviceResetGpuLockedClocks(dev)`.
- **Zero-Wakeup Rule:** Check `is_dgpu_sleeping()` (`D3cold`) before calling `nvmlDeviceGetClockOffsets` during passive background polling so the RTX 5060 is never woken on battery; only query NVML when dGPU is `ActiveD0` or when the user explicitly opens/queries Overclocking / `--self-test`.

### 1.4 Hybrid Intel 13th Gen CPU Max Frequency Cap (`PROCFREQMAX` + `PROCFREQMAX1`)

Verified live via Win32 `powrprof.dll` (`PowerReadACValueIndex` / `PowerReadDCValueIndex`) on Active Scheme `381b4222-f694-41f0-9685-ff5bb260df2e` (`SUB_PROCESSOR` = `54533251-82be-4824-96c1-47b60b740d00`):

| Setting Name | GUID | Live Value (AC / DC) | Role on Intel Core i5-13420H (4P + 4E) |
|---|---|---|---|
| `PROCFREQMAX` | `75b0ae3f-bce0-45a7-8c89-c9611c25e100` | `0 MHz` / `0 MHz` | Caps Efficiency (E-core) cluster (`0` = uncapped, max `3400 MHz`) |
| **`PROCFREQMAX1`** | **`75b0ae3f-bce0-45a7-8c89-c9611c25e101`** | **`0 MHz` / `0 MHz`** | **Caps Performance (P-core) cluster (`0` = uncapped, max `4600 MHz`)** |

> **CRITICAL HYBRID INTEL CATCH:** On Intel 12th/13th/14th Gen hybrid processors (`i5-13420H`), writing only `PROCFREQMAX` (`...e100`) leaves the 4 P-cores completely uncapped! `overclock.rs` **MUST write the target MHz cap (`0` for uncapped stock, or `2000..=4800`) to BOTH `PROCFREQMAX` (`...e100`) AND `PROCFREQMAX1` (`...e101`)**, then call `PowerSetActiveScheme` to apply immediately.

---

## 2. Manual Fan Curve EC Scaling & Safety Protocol (`a16-hw::curve`)

Cross-referenced against `ComData.dll` (`FAN_ASSIGN`: `Fan_Number = 2`, `MODEL_GA6CVH = 24`), `ucNotebook.Helper.FanControl`, `justin-mecham/FanControl.GigabyteWMI`, and `Dapi34/GigabyteA16Tuner`.

### 2.1 Hardware Duty Register Scale (`0..=229`, 16-Step EC Table)
- Gigabyte's Embedded Controller does **NOT** use `0..=255`. Its maximum 100% raw duty byte is **`229` (`0xE5`)** (`SetFixedFanSpeed(229)` for CPU Fan 1, `SetGPUFanDuty(229)` for GPU Fan 2). Never pass values `> 229`.
- Internally, the EC hardware PWM comparator operates on Gigabyte's **16-step discrete duty table**:
  ```rust
  pub const EC_DUTY_STEPS_16: [u8; 16] = [
      57,  68,  80,  91, 103, 114, 125, 137,
      148, 160, 171, 183, 194, 206, 217, 229,
  ];
  ```
  - `0` (`0x00`): `0%` (Fan completely stopped — **only allow when temp `< 50 °C`**).
  - `57` (`0x39`, ~`25%`): Minimum reliable fan start/spin duty (values `1..56` can stall or under-drive the motor without producing airflow).
  - `183` (`0xB7`, ~`80%`): Mandatory minimum duty floor at **`>= 85 °C`**.
  - `229` (`0xE5`, `100%`): Mandatory emergency full-speed floor at **`>= 90 °C`**.
- **Recommended `% -> raw EC byte` Mapping Function:**
  - `duty_pct == 0` (and `temp_c < 50`) -> `0`
  - `duty_pct >= 100` -> `229`
  - Otherwise (`1..=99%`): either snap to `EC_DUTY_STEPS_16` (`idx = ((duty_pct.clamp(25, 100) as usize - 25) * 15 + 37) / 75` -> `EC_DUTY_STEPS_16[idx]`) or linear `((duty_pct as u16 * 229 + 50) / 100).clamp(57, 229) as u8`. Snapping to `EC_DUTY_STEPS_16` prevents redundant WMI writes on minor 1% curve interpolation changes and aligns 1:1 with the EC's native steps.

### 2.2 Exact WMI Engage, Update & Failsafe Disengage Sequences (`GB_WMIACPI_Set` on `ACPI\PNP0C14\DCK_0`)

1. **Engage Manual Curve Control (once when `start_manual_fan_curve` starts):**
   - `SetAutoFanStatus(Data = 0)` *(MethodId 113 — disable EC automatic table)*
   - `SetNvThermalTarget(Data = 0)` *(MethodId 87 — clear quiet thermal cap)*
   - `SetStepFanStatus(Data = 1)` *(MethodId 103 — enable manual step governance)*
   - `SetFixedFanStatus(Data = 1)` *(MethodId 106 — enable manual duty registers)*
   - `SetFixedFanSpeed(Data = initial_cpu_raw)` *(MethodId 107 — CPU Fan 1)*
   - `SetGPUFanDuty(Data = initial_gpu_raw)` *(MethodId 71 — GPU Fan 2)*
   *(Note: Do NOT reset `SetFanModeNotify` during curve ticks so the user's active 50W/85W platform TGP budget remains active.)*

2. **Periodic Curve Loop (~1.5 s – 2.0 s interval while active; 0 threads / 0% CPU when inactive):**
   - Read `getCpuTemp` (`225`) and `getGpuTemp1` (`226`) (if `getGpuTemp1 == 0` because dGPU is in D3cold sleep, treat GPU temp as `cpu_temp` or `35 °C` so GPU fan stays quiet unless CPU thermal load requires shared heatpipe cooling!).
   - Apply curve interpolation + downward hysteresis (`hysteresis_c: 1..=8 °C`) + ramp smoothing + **mandatory thermal safety clamp (`>= 85 °C -> >= 80% [183]`, `>= 90 °C -> 100% [229]`)**.
   - **Write Deduplication:** Call `SetFixedFanSpeed(cpu_raw)` ONLY if `cpu_raw != last_written_cpu_raw`, and `SetGPUFanDuty(gpu_raw)` ONLY if `gpu_raw != last_written_gpu_raw`.

3. **Hardware EC Failsafe Disengage (`stop_manual_fan_curve()` AND `Drop`):**
   **MUST** execute reliably whenever manual curve is toggled off or `HardwareController` / app exits:
   - `SetFixedFanStatus(Data = 0)` *(MethodId 106 — release fixed duty lock)*
   - `SetStepFanStatus(Data = 0)` *(MethodId 103 — release step override)*
   - `SetAutoFanStatus(Data = 1)` *(MethodId 113 — immediately restore EC autonomous thermal curve)*

---

## 3. Live `GA6CVH` Driver Inventory & Update Architecture (`a16-perf::drivers`)

### 3.1 Verified Live Installed Drivers on This Host (`GIGABYTE GAMING A16 CVH`)

| Category | Device Name | Provider | Installed Version | Driver Date | INF | Hardware ID |
|---|---|---|---|---|---|---|
| **GPU (dGPU)** | `NVIDIA GeForce RTX 5060 Laptop GPU` | `NVIDIA` | `32.0.16.1714` (617.14) | `2026-09-17` | `oem22.inf` | `PCI\VEN_10DE&DEV_2D19&SUBSYS_60191458` |
| **GPU (iGPU)** | `Intel(R) UHD Graphics` | `Intel Corporation` | `32.0.101.6556` | `2025-01-23` | `oem11.inf` | `PCI\VEN_8086&DEV_A7A8&SUBSYS_60191458` |
| **Wi-Fi** | `Intel(R) Wi-Fi 6E AX211 160MHz` | `Intel` | `24.60.0.3` | `2026-06-11` | `oem78.inf` | `PCI\VEN_8086&DEV_51F1&SUBSYS_00948086` |
| **Bluetooth** | `Intel(R) Wireless Bluetooth(R)` | `Intel Corporation` | `24.40.11.1` | `2026-07-02` | `oem79.inf` | `USB\VID_8087&PID_0033` |
| **Ethernet LAN** | `Realtek PCIe GbE Family Controller` | `Realtek` | `1168.31.50.603` | `2026-06-03` | `oem76.inf` | `PCI\VEN_10EC&DEV_8168&SUBSYS_60051458` |
| **Audio** | `Realtek High Definition Audio` | `Realtek Semiconductor Corp.` | `6.0.9835.1` | `2025-05-13` | `oem31.inf` | `INTELAUDIO\FUNC_01&VEN_10EC&DEV_0245&SUBSYS_14586011` |
| **Storage / VMD** | `Intel RST VMD Controller A77F` | `Intel Corporation` | `20.0.0.1038` | `2023-11-29` | `oem0.inf` | `PCI\VEN_8086&DEV_A77F` |
| **Chipset / MEI** | `Intel(R) Management Engine Interface #1` | `Intel` | `2603.9.4.0` | `2026-01-13` | `oem62.inf` | `PCI\VEN_8086&DEV_51E0&SUBSYS_60191458` |
| **Thermal / IPF** | `Intel(R) Innovation Platform Framework Manager` | `Intel` | `2.3.20306.4` | `2026-07-08` | `oem63.inf` | `ACPI\INTC10A0` |
| **Serial IO** | `Intel(R) Serial IO GPIO Host Controller - INTC1055` | `Intel Corporation` | `30.100.2531.31` | `2025-07-30` | `oem59.inf` | `ACPI\INTC1055` |
| **Touchpad / SMBus** | `ELAN SMBus Driver` | `ELAN SMBus` | `15.21.1.28` | `2022-06-30` | `oem58.inf` | `PCI\VEN_8086&DEV_51A3&SUBSYS_60191458` |
| **BIOS / UEFI** | `GIGABYTE GAMING A16 CVH BIOS` | `American Megatrends / GBT` | `FB06` | `2026-09-01` | SMBIOS | `GA6CVH` |

### 3.2 Fast `< 10 ms` Driver Enumeration Tip for `scan_system_drivers()`
- **Avoid `Win32_PnPSignedDriver` WMI**, which takes **15–30 seconds** per query on Windows 11!
- Instead, read `HKLM\SYSTEM\CurrentControlSet\Control\Class\{ClassGUID}\000x` (`DriverDesc`, `ProviderName`, `DriverVersion`, `DriverDate`, `InfPath`, `MatchingDeviceId`) **or** Win32 `SetupDiGetClassDevsW(DIGCF_PRESENT | DIGCF_ALLCLASSES)` + `SetupDiGetDevicePropertyW` (`DEVPKEY_Device_DriverVersion`, `DEVPKEY_Device_DriverDate`, `DEVPKEY_Device_DriverProvider`, `DEVPKEY_Device_HardwareIds`). Both execute in **`< 10 ms`** with zero subprocesses!

### 3.3 Verified Driver Update Sources & Official `GA6CVH` URLs
1. **Windows Update Agent (WUA) COM (`Microsoft.Update.Session`)**:
   - Verified working on this host (`CreateUpdateSearcher()` -> `Search("IsInstalled=0 and Type='Driver'")` succeeded in `< 2 s` offline and found 1 pending driver update).
   - Set `searcher.Online = false` for fast cached check (`--self-test`) and `searcher.Online = true` when the user clicks **`Vérifier les mises à jour`**.
   - Match returned `IUpdate` / `IWindowsDriverUpdate` items (`DriverHardwareID`, `DriverModel`, `DriverManufacturer`, `DriverVerDate`, `Title`) against the `GA6CVH` inventory, plus expose any other pending WHQL hardware driver updates!
2. **WinGet (`winget.exe`)**:
   - Verified installed at `C:\Users\aurel\AppData\Local\Microsoft\WindowsApps\winget.exe` (`v1.30.320`). Always invoke with `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`).
3. **Official Vendor Support & Download Portals (`GA6CVH` belongs to the `GIGABYTE-GAMING-A16-GA6H` support page)**:
   - **Gigabyte Gaming A16 CVH (`GA6H` Series) Official Drivers & BIOS:** `https://www.gigabyte.com/Laptop/GIGABYTE-GAMING-A16-GA6H/Support`
   - **NVIDIA GeForce Laptop Drivers:** `https://www.nvidia.com/fr-fr/geforce/drivers/`
   - **Intel Graphics & Wireless Drivers:** `https://www.intel.com/content/www/us/en/download-center/home.html`

---

## 4. iGPU Rendering & Graphics Adapter Affinity (`a16-app` & `mygiga-installer`)

### 4.1 Live DXGI Adapter Topology on This Host

| Enumeration Method | Index `0` Adapter Returned | `VID:DEV` | Dedicated VRAM |
|---|---|---|---|
| Default `IDXGIFactory1::EnumAdapters1(0)` | **`NVIDIA GeForce RTX 5060 Laptop GPU`** | `0x10DE:0x2D19` | `7899 MB` |
| Default `IDXGIFactory1::EnumAdapters1(1)` | `Intel(R) UHD Graphics` | `0x8086:0xA7A8` | `128 MB` |
| **`IDXGIFactory6::EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER = 1)`** | **`Intel(R) UHD Graphics`** | **`0x8086:0xA7A8`** | **`128 MB`** |

### 4.2 CRITICAL iGPU Rendering Architecture for `MyGiga.exe` & `MyGiga-Setup.exe`
Because `\\.\DISPLAY1` is currently attached to `NVIDIA GeForce RTX 5060 Laptop GPU` as default `Adapter[0]`, **naive OpenGL (`glow` / WGL) initialization on first run (before `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` existed at process launch) will bind to the RTX 5060!**

To **100% guarantee** `ui_on_igpu == true` (`Intel(R) UHD Graphics`, `VID 0x8086`) on every run—including the very first launch and `--self-test`:

1. **PE Exports (in both `MyGiga.exe` and `MyGiga-Setup.exe`):**
   ```rust
   #[no_mangle]
   pub static NvOptimusEnablement: u32 = 0;
   #[no_mangle]
   pub static AmdPowerXpressRequestHighPerformance: i32 = 0;
   ```
2. **DirectX User GPU Preference Registry (`HKCU\Software\Microsoft\DirectX\UserGpuPreferences`):**
   - Currently this registry key does **not** exist yet on this host — create it via `RegCreateKeyExW` (no Admin required, `HKCU`!) at the very top of `main()` **before** any graphics/windowing initialization:
     - Key: `HKCU\Software\Microsoft\DirectX\UserGpuPreferences`
     - Value Name: `<std::env::current_exe() full canonical path without \\?\ prefix>` (e.g. `C:\Users\aurel\...\MyGiga.exe`)
     - Value Type / Data: `REG_SZ` = `"GpuPreference=1;"` (`1` = Power Saving iGPU `Intel(R) UHD Graphics`).
3. **Deterministic Runtime Adapter Selection & Verification (`wgpu` `LowPower` or DXGI `MINIMUM_POWER`):**
   - **Strongly Recommended (`eframe` with `wgpu` DX12 `PowerPreference::LowPower`):** `wgpu` on Windows DX12 calls `IDXGIFactory6::EnumAdapterByGpuPreference(DXGI_GPU_PREFERENCE_MINIMUM_POWER)` (verified live above to return `'Intel(R) UHD Graphics'`, `VID=0x8086`, `DEV=0xA7A8` as index `0`!), so `eframe` deterministically renders on `Intel(R) UHD Graphics` even on the very first run without needing a process restart, and `cc.wgpu_render_state` exposes `AdapterInfo { name: "Intel(R) UHD Graphics", vendor: 0x8086, device_type: IntegratedGpu }` directly!
   - **If using `eframe` `glow` (OpenGL):** note that Windows evaluates `UserGpuPreferences` when `opengl32.dll`/`dxgi.dll` first loads into the process. If `UserGpuPreferences` was just written for the first time in `main()`, either write it before dynamically/lazily touching OpenGL, or if `GL_VENDOR` still reports `NVIDIA` on initial cold write, re-exec once with a `--gpu-reinit-done` guard so `opengl32.dll` launches cleanly onto `Intel(R) UHD Graphics`!
   - **For `--self-test` (headless CLI):** verify `UserGpuPreferences` (`GpuPreference=1;`) + query `IDXGIFactory6::EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER)` (or active renderer) to confirm `ui_on_igpu: true` and `ui_renderer_name: "Intel(R) UHD Graphics"`.

---

## 5. Bitwarden CLI (`bw`) & Minisign Environment Status (`mygiga-installer` & `oss-arch`)

*(Probed under strict zero-secret policy: no secret keys, notes, passwords, or session tokens were accessed or printed.)*

| Tool / Path | Live Status on Host | Notes for `@installer` & `sign-release.ps1` |
|---|---|---|
| `bw` (Bitwarden CLI) | **Not installed / not in `PATH`** | Bitwarden Desktop (`%LOCALAPPDATA%\Programs\Bitwarden\Bitwarden.exe`) is installed; `winget` (`v1.30.320`) is available (`winget install Bitwarden.CLI`) when user runs interactive release signing |
| `minisign` / `rsign` CLI | **Not in `PATH`** | **Confirms `MyGiga-Setup.exe --sign-minisig` & `--verify-minisig` (pure-Rust `minisign` + `minisign-verify` crates) is mandatory** so signing & verification work natively on this PC without external `minisign.exe`! |
| `%USERPROFILE%\.minisign\*.pub` | **Directory does not exist** | Check `@oss-arch`'s `docs/OSS_REFERENCE_SPEC.md` / `minisign.pub` from `aurelienclosson/Music` for any repository public key `RWS...` |

### Implementation Guidance for `dist\sign-release.ps1` & `MyGiga-Setup.exe`:
1. Because `minisign.exe` is not in `PATH`, `dist\sign-release.ps1` should prefer `MyGiga-Setup.exe --sign-minisig` / `--verify-minisig` (falling back to `minisign.exe` if installed), ensuring zero external tool dependency for Minisign cryptography.
2. When `sign-release.ps1` is run interactively by the user, check `Get-Command bw -ErrorAction SilentlyContinue`:
   - If `bw` is missing, print a clear actionable message (`winget install Bitwarden.CLI`).
   - If `bw` is present, check `(bw status | ConvertFrom-Json).status`: handle `unauthenticated` (`bw login`), `locked` (`$env:BW_SESSION = bw unlock --raw` strictly in local scope, cleared in `finally { Remove-Item Env:\BW_SESSION -ErrorAction SilentlyContinue }`), fetch the Minisign item in memory, pipe secret key via stdin to `MyGiga-Setup.exe --sign-minisig` (never writing secret key material to disk or stdout!), write `.minisig` files, and verify with `MyGiga-Setup.exe --verify-minisig`.
