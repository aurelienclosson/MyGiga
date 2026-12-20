# Gigabyte Gaming A16 Hardware & Protocol Specification

Low-level ACPI/WMI, Embedded Controller (EC), USB-HID `LampArray`, NVIDIA Blackwell NVML, and GiMATE coexistence specification implemented in `core/` (`mygigacore`), verified on **GIGABYTE GAMING A16 CVH** (`SKU: GA6CVH`, BIOS `FB06`, Intel Core i5-13420H + Intel UHD Graphics + NVIDIA GeForce RTX 5060 Laptop GPU).

---

## 1. ACPI / WMI Transport (`root\WMI`)

Gigabyte's ACPI WMI bridge (`\_SB.PC00.AMW0` -> `WMBC` Get / `WMBD` Set) is served by Windows' inbox `\SystemRoot\System32\drivers\wmiacpi.sys` (`WmiAcpi`) backed by `C:\Windows\SysWOW64\acpimof.dll`.

| WMI Class | GUID | Active `InstanceName` | Role |
| :--- | :--- | :--- | :--- |
| `GB_WMIACPI_Get` | `{ABBC0F6F-8EA1-11d1-00A0-C90629100000}` | `ACPI\PNP0C14\DCK_0` | Read EC temperatures, fan RPMs, battery charge policy, and capability flags |
| `GB_WMIACPI_Set` | `{ABBC0F75-8EA1-11d1-00A0-C90629100000}` | `ACPI\PNP0C14\DCK_0` | Write fan modes, Dynamic Boost TGP notify, manual fan duties, battery limit, and keyboard sleep mode |

- **CRITICAL SAFETY INVARIANT**: `mygigacore::perf::gimate` must **never** disable, unregister, or delete `WmiAcpi`, `wmiacpi.sys`, or `C:\Windows\SysWOW64\acpimof.dll`.

### Verified WMI Method Map (`core/src/hw/wmi/acpi.rs`)

- **Telemetry (`GB_WMIACPI_Get`)**:
  - `getCpuTemp` -> CPU package/EC temperature in °C
  - `getGpuTemp1` -> dGPU EC temperature in °C (returns `0` while RTX 5060 is in `D3cold` sleep; normalized to `None`)
  - `getRpm1` / `getRpm2` -> Fan 1 (CPU) and Fan 2 (GPU) rotational speeds in RPM
  - `GetChargePolicy` / `GetChargeStop` -> Active EC battery charge policy (`0` = full 100%, `4` = custom threshold) and stop percentage (`60` / `80` / `100`)
  - `getPs2KbAutoMode` (`MethodId 217`) -> EC keyboard idle auto-sleep (`0` = stay lit, `1` = auto-off)
- **Thermal Presets & Manual Fan Control (`GB_WMIACPI_Set`)**:
  - `SetFanModeNotify(0..=3)` -> Platform Dynamic Boost TGP target (`50 W..85 W`)
  - **Manual Engage Sequence**: `SetAutoFanStatus(0)` -> `SetNvThermalTarget(0)` -> `SetStepFanStatus(1)` -> `SetFixedFanStatus(1)`
  - **Raw EC Duty Domain (`0..=229`)**: `SetFixedFanSpeed(u8)` (CPU Fan 1) and `SetGPUFanDuty(u8)` (GPU Fan 2), scaled across Gigabyte's 16-step duty table (`57..=229`, with `0` permitted strictly below `50 °C`).
  - **Mandatory Thermal Floor**: `>= 85 °C` clamps to `>= 80%` duty; `>= 90 °C` clamps to `100%` (`229` raw EC).
  - **Hardware Auto Failsafe Sequence**: `SetFixedFanStatus(0)` -> `SetStepFanStatus(0)` -> `SetAutoFanStatus(1)`.
- **Battery Health (`GB_WMIACPI_Set`)**:
  - `60%` / `80%`: `SetChargePolicy(4)` -> `SetChargeStop(60 | 80)`
  - `100%`: `SetChargePolicy(0)` -> `SetChargeStop(100)`

---

## 2. 51-Byte USB-HID `LampArray` RGB & Idle Keep-Alive (`VID_0414&PID_8105`)

The internal RGB keyboard (`VID_0414`, `PID_8105` on `GA6CVH` / `PID_8104` on `GA6CTH`) exposes a standard Microsoft HID `LampArray` collection on `MI_04` (`UsagePage 0x0059`, `Usage 0x0001`) using fixed **51-byte** feature reports:

1. `ReportID 0x01` (`LampArrayAttributesReport`): Read-only query returning `LampCount` (`1` single-zone on `GA6CVH`).
2. `ReportID 0x06` (`LampArrayControlReport`): `[0x06, autonomous_mode, 0..]` (`0x00` claims host control).
3. `ReportID 0x05` (`LampRangeUpdateReport`): `[0x05, 0x01, start_lo, start_hi, end_lo, end_hi, R, G, B, intensity, 0..]`.

### Dual-Layer Idle Keep-Alive (`keep_awake_on_idle`)

Windows places `USB\VID_0414&PID_8105` into USB Selective Suspend (`D2`/`D3`) after ~5–10 seconds of typing inactivity, extinguishing the keyboard LEDs. When `keep_awake_on_idle` is enabled:
1. **WMI EC Layer**: Best-effort `GB_WMIACPI_Set::SetPs2KbAutoMode(0)` (restoring the original factory byte when disabled).
2. **USB-HID Layer**: Zero-flicker 4-second `ReportID 0x06` + `ReportID 0x05` feature-report refresh that automatically pauses via `PowerSettingRegisterNotification(GUID_CONSOLE_DISPLAY_STATE)` and `PowerRegisterSuspendResumeNotification` whenever the display turns off or the laptop enters Modern Standby.

---

## 3. RTX 5060 Overclocking & `D3cold` Protection (`core/src/perf/overclock/`)

- **Zero-Wake `D3cold` Check**: Passive telemetry queries `CM_Get_DevNode_PropertyW(DEVPKEY_Device_PowerData)` via `cfgmgr32` before touching `nvml.dll`, ensuring polling never wakes a sleeping RTX 5060 on battery.
- **Blackwell NVML Clock Offsets**: RTX 50-series drivers return `NVML_ERROR_NOT_SUPPORTED` (`3`) on legacy `nvmlDeviceSetGpcClkVfOffset`; `mygigacore::perf::overclock` uses `nvmlDeviceGetClockOffsets` / `nvmlDeviceSetClockOffsets` (`NvmlClockOffsetV1`, version `0x0100_0018`, `P0`) as primary with legacy VF fallback:
  - Safe Core offset envelope: `-200..=+250 MHz` (`0 MHz` stock)
  - Safe VRAM offset envelope: `-500..=+1000 MHz` (`0 MHz` stock)
  - Crash-safe boot sentinel: `%APPDATA%\MyGiga\oc_guard.lock` blocks automatic startup re-application if a prior session exited uncleanly.
