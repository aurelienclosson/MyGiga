# GigaHelper A16 — Hardware, WMI/HID Protocol & GiMATE Specification

> **Target Host Verified Live (Read-Only Probe):** `GIGABYTE GAMING A16 CVH` (`SKU: GA6CVH`, BIOS `FB06`)  
> **Author:** `hw-probe`  
> **Consumers:** `a16-hw` (`@core-hw`), `a16-perf` (`@perf-win`), `a16-app` (`@app-ui`), `@verifier`

---

## 1. Rust Toolchain & Build Environment Readiness

Verified ready on this machine (no blockers):

| Component | Version / Path | Status |
|---|---|---|
| `rustc` | `1.98.1 (48a229cea 2026-09-01)` (`x86_64-pc-windows-msvc`) at `C:\Program Files\Rust stable MSVC 1.98\bin\rustc.exe` | Ready (in `PATH`) |
| `cargo` | `1.98.1 (797e8a9bc 2026-08-05)` | Ready (in `PATH`) |
| MSVC Linker (`link.exe`) | VS 18 Community (`MSVC 14.51.36231`) & VS 2022 BuildTools (`MSVC 14.44.35207`) | Ready |
| Windows 10/11 SDK | `10.0.22621.0` & `10.0.26100.0` (`C:\Program Files (x86)\Windows Kits\10\Lib\...`) | Ready |

---

## 2. Host Hardware Profile (`GIGABYTE GAMING A16 CVH`)

| Subsystem | Live Probe Value | Implementation Notes |
|---|---|---|
| **Manufacturer / Model** | `GIGABYTE` / `GIGABYTE GAMING A16 CVH` | `Win32_ComputerSystem.Model` & `Win32_BaseBoard.Product` |
| **System SKU / Family** | `GA6CVH` / `GIGABYTE GAMING` | Gigabyte internal model ID: `MODEL_GA6CVH = 24` |
| **BIOS** | `FB06` (`GBT - 1072009`, release `2026-09-01`) | `Win32_BIOS.SMBIOSBIOSVersion` |
| **CPU** | `13th Gen Intel(R) Core(TM) i5-13420H` | 8 cores (4P + 4E), 12 threads, base 2100 MHz |
| **System RAM** | `16,789,200,896` bytes (16 GB) | `Win32_ComputerSystem.TotalPhysicalMemory` |
| **iGPU** | `Intel(R) UHD Graphics` | `PCI\VEN_8086&DEV_A7A8&SUBSYS_60191458&REV_04` (Driver `32.0.101.6556`) |
| **dGPU** | `NVIDIA GeForce RTX 5060 Laptop GPU` | `PCI\VEN_10DE&DEV_2D19&SUBSYS_60191458&REV_A1`, Bus `0000:01:00.0`, Driver `617.14`, `8151 MiB` VRAM, Default Power Limit `50.00 W`, Min `5.00 W`, Max `85.00 W` |
| **Internal Panel** | `BOE0B77` (`1920 x 1200`, 16:10 FHD+) | Win32 `\\.\DISPLAY1` -> `\\.\DISPLAY1\Monitor0`, `DeviceID`: `MONITOR\BOE0B77\{4d36e96e-e325-11ce-bfc1-08002be10318}\0002` |
| **Supported Native Refresh Rates** | **`60 Hz` and `165 Hz`** (currently `165 Hz`) | Enumerated at `1920x1200` via `EnumDisplaySettingsExW` |
| **Cooling System** | Dual-fan (`Fan 1` = CPU, `Fan 2` = GPU) | Fans 3 & 4 are absent (`getRpm3`/`getRpm4` return `WBEM_E_INVALID_OBJECT`) |
| **Battery** | `GAD-640` (`ACPI\PNP0C0A\0_0`) | Full Charged Capacity: `76,088 mWh` (~76 Wh), Nominal Voltage `14.7 V`, Cycle Count: `20` |
| **Internal RGB Keyboard** | `VID_0414&PID_8105` (`Ver 0x12DB`, MCU FW `0CDB`) | Single-Zone (`LampCount = 1`) Microsoft HID `LampArray` on `MI_04` (`UsagePage 0x0059`) |

### Display Detection Note for `a16-perf`
On this laptop, `\\.\DISPLAY1` (`StateFlags = 0x5`, `DISPLAY_DEVICE_ATTACHED_TO_DESKTOP | DISPLAY_DEVICE_PRIMARY_DEVICE`) reports `Monitor0.DeviceString = "Generic PnP Monitor"` while `Monitor0.DeviceID` contains `MONITOR\BOE0B77\...` (matching `WmiMonitorID` `BOE0B77`).
- When detecting the internal panel in `display.rs`, match `Monitor.DeviceID` against internal panel EDID prefixes (`BOE`, `AUO`, `CMN`, `LGD`, `SDC`, `CSO`, `NCP`, `SHP`, `EDP`) **or** fall back to the primary desktop display (`StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0`) so `"Generic PnP Monitor"` never causes internal display detection to fail.

---

## 3. Gigabyte ACPI / WMI Architecture (`root\WMI`)

Cross-referenced against live CIM metadata on this `GA6CVH`, Gigabyte's `ucNotebook.dll` / `ComData.dll`, `HyperStrafee/a16-fan-control`, `justin-mecham/FanControl.GigabyteWMI`, `benedikthth/gigabyte-a16-linux-power`, and `Ixmoon/Gigabyte-Aorus-Battery-Manager`.

### 3.1 WMI Driver & MOF Prerequisite (CRITICAL SAFETY RULE)
- Gigabyte's ACPI WMI bridge (`\_SB.PC00.AMW0` -> `WMBC` Get / `WMBD` Set) is served by Windows' built-in `\SystemRoot\System32\drivers\wmiacpi.sys` (`HKLM\SYSTEM\CurrentControlSet\Services\WmiAcpi`) using the compiled MOF schema registered at:
  - `HKLM\SYSTEM\CurrentControlSet\Services\WmiAcpi` -> `MofImagePath = C:\Windows\SysWOW64\acpimof.dll` (26,160 bytes, verified present).
- **NEVER delete, unregister, or disable `WmiAcpi` or `C:\Windows\SysWOW64\acpimof.dll`** in `a16-perf`'s GiMATE cleaner.

### 3.2 WMI Classes Present on This Machine (`root\WMI`)

| Class Name | GUID | Active InstanceName | Role |
|---|---|---|---|
| `GB_WMIACPI_Get` | `{ABBC0F6F-8EA1-11d1-00A0-C90629100000}` | `ACPI\PNP0C14\DCK_0` | Read EC sensors, fan duties/RPM, charge limit (`WMBC`) |
| `GB_WMIACPI_Set` | `{ABBC0F75-8EA1-11d1-00A0-C90629100000}` | `ACPI\PNP0C14\DCK_0` | Write fan modes, TGP notify, duties, charge limit (`WMBD`) |
| `GB_WMIACPI_Data` | `{ABBC0F6C-8EA1-11d1-00A0-C90629100000}` | `ACPI\PNP0C14\DCK_0` | Test query/set `UInt32` (`Data = 1`) |
| `GB_WMIACPI_Event` | `{ABBC0F72-8EA1-11d1-00A0-C90629100000}` | *(extrinsic event)* | Hotkey / Fn WMI event (`UInt8[4]`) |
| `GMC_WMIEvent` | `{74286D6E-429C-427a-B34B-B5D15D032B05}` | *(extrinsic event)* | Gaming Center WMI event (`UInt8[32]`) |
| `RW_GMWMI` | `{644C5791-B7B0-4123-A90B-E93876E0DAAD}` | — | 32-byte IO buffer |

### 3.3 CRITICAL COM / WMI Method Execution Rules for `a16-hw`
1. **Instance Path Required:** All methods on `GB_WMIACPI_Get` and `GB_WMIACPI_Set` are **WMI instance methods** (not static class methods). You **MUST** invoke `IWbemServices::ExecMethod` against the instance path:
   ```text
   GB_WMIACPI_Get.InstanceName="ACPI\\PNP0C14\\DCK_0"
   GB_WMIACPI_Set.InstanceName="ACPI\\PNP0C14\\DCK_0"
   ```
   *(Best practice: query `SELECT InstanceName FROM GB_WMIACPI_Get WHERE Active = TRUE` at startup to discover `ACPI\PNP0C14\DCK_0` dynamically, and escape backslashes when constructing the object path or read `__RELPATH` directly from the instance.)*
2. **Input Parameter Type (`VT_UI1`):** Every single-byte setter in `GB_WMIACPI_Set` defines `in Data: UInt8`. When populating the `InParameters` `IWbemClassObject` via `Put("Data", ...)`, pass `VARIANT` with `VT_UI1` (`u8`) (or `VT_I4` if `wmi`/`windows` marshals CIM `UInt8`, though `VT_UI1` matches the MOF `UInt8` type directly). Some methods also define `out DataOut: UInt8` alongside `ReturnValue: Boolean` — ignore `DataOut` and check `HRESULT == S_OK`.
3. **Privilege Behavior:** WMI `root\WMI` `GB_WMIACPI_Set` writes (and `GB_WMIACPI_Get` method invocations under restricted tokens) require Administrator elevation (`WBEM_E_ACCESS_DENIED` `0x80041003` when non-admin). Always check `is_admin()` before `GB_WMIACPI_Set` calls and return `HwError::AdminRequired` cleanly without panicking. For `read_telemetry()` when non-admin, attempt WMI reads gracefully and fall back to readable `root\CIMV2` (`Win32_Battery`) / `GetSystemPowerStatus` where `GB_WMIACPI_Get` returns `WBEM_E_ACCESS_DENIED`.

### 3.4 Verified `GB_WMIACPI_Get` Methods on `GA6CVH` (Live Tested)

| Method Name | `WmiMethodId` | Output Parameter | Live Result on `GA6CVH` | Notes |
|---|---|---|---|---|
| `getCpuTemp` | `225` (`0xE1`) | `Data: UInt16` | `58` (°C) | Primary CPU package/EC temperature in °C |
| `getGpuTemp1` | `226` (`0xE2`) | `Data: UInt16` | `54` (°C) | Primary dGPU EC temperature in °C ( returns `0` if dGPU is in D3cold sleep) |
| `getRpm1` | `228` (`0xE4`) | `Data: UInt16` | `0` (idle) | Fan 1 (CPU) RPM (`0` when fan is stopped) |
| `getRpm2` | `229` (`0xE5`) | `Data: UInt16` | `0` (idle) | Fan 2 (GPU) RPM (`0` when fan is stopped) |
| `GetCPUFanDuty` | `70` (`0x46`) | `Data: UInt8` | `0` | Raw EC duty `0..=229` (`pct = round(val * 100 / 229)`) |
| `GetGPUFanDuty` | `71` (`0x47`) | `Data: UInt8` | `0` | Raw EC duty `0..=229` |
| `GetAutoFanStatus` | `113` (`0x71`) | `Data: UInt8` | `0` | `1` = Gaming/Power auto curve, `0` = Normal/Quiet/Manual |
| `GetFixedFanStatus` | `106` (`0x6A`) | `Data: UInt16` | `0` | `1` = Fixed/TurboMax duty locked, `0` = Auto EC curve |
| `GetFixedFanSpeed` | `107` (`0x6B`) | `Data: UInt16` | `0` | Raw fixed speed `0..=229` |
| `GetStepFanStatus` | `103` (`0x67`) | `Data: UInt16` | `0` | `1` = Step/Fixed active, `0` = Standard |
| `GetChargePolicy` | `100` (`0x64`) | `Data: UInt16` | **`4`** | `0` = Full 100% policy, `4` = Custom threshold active |
| `GetChargeStop` | `101` (`0x65`) | `Data: UInt16` | **`80`** | Charge stop percentage (`60`, `80`, or `100`) |
| `GetBatteryHealth` | `97` (`0x61`) | `Data: UInt8` | `0` | Battery health status flag |
| `GetKeyBoardBackLight` | `246` (`0xF6`) | `Data: UInt8` | `0` | Legacy EC backlight level |
| `getAiPowerCtlCapability` | `235` (`0xEB`) | `Data: UInt8` | `1` | Confirms `SetFanModeNotify` (`237` / `0xED`) support! |
| `getFnKeyLockStatus` | `201` (`0xC9`) | `Data: UInt8` | `1` | Fn lock enabled |
| `getWinKeyLockStatus` | `203` (`0xCB`) | `Data: UInt8` | `0` | Win key lock status |

> **RPM Endianness Guard:** On older Gigabyte Aero/Aorus models `getRpm1`/`getRpm2` returned big-endian `u16`, whereas 2025/2026 ITE ECs return native `u16` (or `0` at idle). Guard with: `if raw > 8500 && raw.swap_bytes() <= 7500 { raw.swap_bytes() } else { raw }`.  
> **Methods Returning `WBEM_E_INVALID_OBJECT` on `GA6CVH` (Do NOT treat as fatal):** `getGpuTemp2` (227), `getRpm3` (232), `getRpm4` (233), `GetFan3Duty` (69), `GetFan4Duty` (68), `GetBatteryNCM` (141), `getKBSetting` (234), `GetKeyboardMatrix` (241), `GetPfmBridge` (77), `GetNvPowerConfig` (81).

### 3.5 Exact Fan & Platform Power Mode Sequences (`GB_WMIACPI_Set`)

Verified from `ucNotebook.Helper.FanControl::SetFanMode` + `ComData` (`MODEL_GA6CVH = 24`) and `benedikthth/gigabyte-a16-linux-power` (`0xED` = `237` = `SetFanModeNotify`).

On the **Gigabyte Gaming A16 CVH**, changing modes requires **both** notifying the BIOS/EC platform power manager via `SetFanModeNotify` (`WmiMethodId = 237` / `0xED`, which switches CPU PL1/PL2 and NVIDIA Dynamic Boost TGP between `50 W` Quiet and `85 W` Gaming/Turbo) **and** configuring the 4 fan control registers:

#### 1. `FanMode::Silent` (Silencieux / Quiet / Eco — 50W TGP cap, silent acoustic curve)
Invoke in order on `GB_WMIACPI_Set`:
1. `SetFanModeNotify(Data = 0)` *(MethodId 237 / `0xED` — Eco/Quiet platform power budget)*
2. `SetFixedFanStatus(Data = 0)` *(MethodId 106 — release fixed fan lock)*
3. `SetStepFanStatus(Data = 0)` *(MethodId 103 — disable step override)*
4. `SetAutoFanStatus(Data = 0)` *(MethodId 113 — disable aggressive gaming fan table)*
5. `SetNvThermalTarget(Data = 1)` *(MethodId 87 — enable Quiet thermal target)*

#### 2. `FanMode::Balanced` (Équilibré / Normal — standard daily curve & balanced power)
Invoke in order on `GB_WMIACPI_Set`:
1. `SetFanModeNotify(Data = 1)` *(MethodId 237 / `0xED` — Normal/Balanced platform power budget)*
2. `SetFixedFanStatus(Data = 0)` *(MethodId 106)*
3. `SetStepFanStatus(Data = 0)` *(MethodId 103)*
4. `SetAutoFanStatus(Data = 0)` *(MethodId 113)*
5. `SetNvThermalTarget(Data = 0)` *(MethodId 87 — standard thermal target)*

#### 3. `FanMode::Performance` (Performance / Gaming — unlocks 85W RTX 5060 Dynamic Boost + aggressive EC curve)
Invoke in order on `GB_WMIACPI_Set`:
1. `SetFanModeNotify(Data = 2)` *(MethodId 237 / `0xED` — Gaming/Performance 85W TGP unlocked)*
2. `SetFixedFanStatus(Data = 0)` *(MethodId 106)*
3. `SetStepFanStatus(Data = 0)` *(MethodId 103)*
4. `SetAutoFanStatus(Data = 1)` *(MethodId 113 — activate aggressive Gaming EC fan curve)*
5. `SetNvThermalTarget(Data = 0)` *(MethodId 87)*

#### 4. `FanMode::TurboMax` (Turbo 100% / Maximum — locks both fans at 100% `229` duty + max 85W TGP)
Invoke in order on `GB_WMIACPI_Set`:
1. `SetFanModeNotify(Data = 3)` *(MethodId 237 / `0xED` — Turbo/Max platform power budget)*
2. `SetAutoFanStatus(Data = 0)` *(MethodId 113)*
3. `SetNvThermalTarget(Data = 0)` *(MethodId 87)*
4. `SetFixedFanSpeed(Data = 229)` *(MethodId 107 — Fan 1 CPU 100% max duty `0xE5` = `229`)*
5. `SetGPUFanDuty(Data = 229)` *(MethodId 71 — Fan 2 GPU 100% max duty `0xE5` = `229`)*
6. `SetStepFanStatus(Data = 1)` *(MethodId 103)*
7. `SetFixedFanStatus(Data = 1)` *(MethodId 106 — engage fixed duty lock)*

> **Reset to Auto (`reset_fans_to_auto`):** Execute the `FanMode::Balanced` sequence above, which releases `SetFixedFanStatus(0)` and restores standard firmware thermal governance.

---

## 4. Battery Telemetry & Charge Limit Protocol (60% / 80% / 100%)

### 4.1 Charge Threshold Control (`GB_WMIACPI_Get` & `GB_WMIACPI_Set`)
**Hardware Support Status on `GA6CVH`:** **100% SUPPORTED & ACTIVE** (verified live: `GetChargePolicy() == 4`, `GetChargeStop() == 80`).

- **Capability Probe (`is_battery_limit_supported`):**
  - Query `GB_WMIACPI_Get::GetChargePolicy()` and `GB_WMIACPI_Get::GetChargeStop()`. If both succeed (`HRESULT == S_OK`) and `ChargeStop` is in `50..=100`, battery charge limiting is supported via `GB_WMIACPI`.
- **Reading Current Limit (`get_battery_charge_limit`):**
  - `ChargePolicy == 0` **or** `ChargeStop >= 95` -> `BatteryChargeLimit::Full100`
  - `ChargePolicy == 4` and `ChargeStop <= 65` -> `BatteryChargeLimit::Desktop60`
  - `ChargePolicy == 4` and `66 <= ChargeStop <= 94` -> `BatteryChargeLimit::Balanced80`
- **Writing Charge Limit (`set_battery_charge_limit` on `GB_WMIACPI_Set`):**
  *(Verified from `ucNotebook.Function.ChargeMode::ChargeModeChange` MSIL bytecode)*
  - **`Desktop60` (60% Bureau):**
    1. `SetChargePolicy(Data = 4)` *(MethodId 100, `UInt8` = `4`)*
    2. `SetChargeStop(Data = 60)` *(MethodId 101, `UInt8` = `60` / `0x3C`)*
  - **`Balanced80` (80% Équilibré):**
    1. `SetChargePolicy(Data = 4)` *(MethodId 100, `UInt8` = `4`)*
    2. `SetChargeStop(Data = 80)` *(MethodId 101, `UInt8` = `80` / `0x50`)*
  - **`Full100` (100% Voyage):**
    1. `SetChargePolicy(Data = 0)` *(MethodId 100, `UInt8` = `0`)*
    2. `SetChargeStop(Data = 100)` *(MethodId 101, `UInt8` = `100` / `0x64`)*

### 4.2 Live Battery Power Rate & State (`root\WMI` `BatteryStatus` + `BatteryFullChargedCapacity`)
Verified live on `ACPI\PNP0C0A\0_0` (works even without Gigabyte services):
- `root\WMI` -> `BatteryStatus`:
  - `PowerOnline: bool` (AC plugged status; fallback `GetSystemPowerStatus`)
  - `Charging: bool`, `Discharging: bool`
  - `ChargeRate: u32` (**milliwatts**, `mW`)
  - `DischargeRate: u32` (**milliwatts**, `mW` — live readout on battery: `29514` = `-29.51 W`)
  - `RemainingCapacity: u32` (`mWh` — live `14471`)
  - `Voltage: u32` (`mV` — live `14698`)
- `root\WMI` -> `BatteryFullChargedCapacity`:
  - `FullChargedCapacity: u32` (`mWh` — live `76088`)
- **Signed Watts Calculation:**
  - If `Discharging && DischargeRate > 0` (and `DischargeRate < 300_000`): `-(DischargeRate as f32 / 1000.0)`
  - Else if `Charging && ChargeRate > 0` (and `ChargeRate < 300_000`): `+(ChargeRate as f32 / 1000.0)`
  - Else: `0.0`
- **Battery Percentage:** `(RemainingCapacity * 100 / FullChargedCapacity).clamp(0, 100)` (fallback: `Win32_Battery.EstimatedChargeRemaining` or `GetSystemPowerStatus().BatteryLifePercent`).

---

## 5. USB-HID Keyboard RGB Protocol (`VID 0x0414`, `PID 0x8105` — HID LampArray)

Cross-referenced against live Win32 `HidD_GetFeature` / `HidP_GetValueCaps` / `HidP_SetUsageValue` inspection on this machine, `GbtFusionData\NbInfo.json`, and `aasray123/gigabyte-keyboard-ctl`.

### 5.1 USB Composite HID Topology of `VID_0414&PID_8105` (`Ver 0x12DB`, FW `0CDB`)

| Interface | `UsagePage` | `Usage` | Report Lengths (`In` / `Out` / `Feat`) | Function |
|---|---|---|---|---|
| `MI_00` | `0x0001` | `0x0006` | `37 / 2 / 0` | Standard Boot/6KRO Keyboard |
| `MI_01` | `0xFF00` | `0x0001` | `65 / 65 / 0` | Vendor ITE MCU Raw Interface |
| `MI_02&Col02` | `0x000C` | `0x0001` | `3 / 0 / 0` | Consumer Control (Media keys) |
| `MI_02&Col06` | `0xFF89` | `0x0010` | `0 / 0 / 17` | Vendor Feature Interface |
| `MI_02&Col07` | `0x0001` | `0x000C` | `2 / 0 / 0` | Wireless Radio Controls |
| `MI_03` | `0xFF01` | `0x0001` | `65 / 65 / 9` | Vendor Macro / Fusion Interface |
| **`MI_04`** | **`0x0059`** | **`0x0001`** | **`0 / 0 / 51`** | **Microsoft HID `LampArray` RGB Backlight (PRIMARY TARGET)** |

### 5.2 Exact `MI_04` (`UsagePage = 0x0059`, `Usage = 0x0001`) LampArray Specification

- **Device Discovery (`hidapi` / `windows`):**
  Match `vendor_id == 0x0414`, `product_id == 0x8105` (also accept `0x8104` for A16 CTH sibling compatibility), `usage_page == 0x0059`, `usage == 0x0001` (path contains `mi_04`).
  *(Note: HID device open & `HidD_SetFeature` on `MI_04` uses standard user-accessible HID permissions with `FILE_SHARE_READ | FILE_SHARE_WRITE` — works even without Admin on Windows!)*

- **CRITICAL WINDOWS 51-BYTE FEATURE REPORT RULE:**
  `HIDP_CAPS.FeatureReportByteLength` on `MI_04` is **`51` bytes** (sized to the largest feature report, `ReportID 0x04`).
  On Windows, `HidD_SetFeature` / `hidapi::HidDevice::send_feature_report(&buf)` **MUST always pass a 51-byte slice (`[u8; 51]`)** with unused trailing bytes zeroed (`0x00`). Passing a shorter 10-byte or 2-byte slice causes Windows `hid.dll` to reject the call with `ERROR_INVALID_PARAMETER`!

- **Live `ReportID 0x01` (`LampArrayAttributesReport` — `GetFeature`, 51 bytes):**
  Live bytes read from this laptop: `01 01 00 E0 2E 00 00 80 3E 00 00 D0 07 00 00 06 00 00 00 64 00 00 00 ...`
  - `buf[0] = 0x01` (`ReportID`)
  - `buf[1..=2]` (`u16` LE) = **`1`** (`LampCount = 1` — single-zone RGB keyboard; valid `LampId` is `0`)
  - `buf[3..=6]` (`u32` LE) = `12000` µm (`Width`)
  - `buf[7..=10]` (`u32` LE) = `16000` µm (`Height`)
  - `buf[11..=14]` (`u32` LE) = `2000` µm (`Depth`)
  - `buf[15..=18]` (`u32` LE) = `6` (`LampArrayKind`)
  - `buf[19..=22]` (`u32` LE) = `100` µs (`MinUpdateInterval`)

- **`ReportID 0x06` (`LampArrayControlReport` — `SetFeature`, 51 bytes):**
  Verified byte layout via `HidP_SetUsageValue`:
  ```text
  Byte 0     : 0x06  (ReportID = LampArrayControlReport)
  Byte 1     : mode  (0x00 = Host/Software RGB control; 0x01 = Firmware Autonomous mode)
  Bytes 2..50: 0x00  (49 zero padding bytes; total length = 51)
  ```
  **Always send `[0x06, 0x00, 0, ...]` (51 bytes) first** to claim host control from autonomous mode!

- **`ReportID 0x05` (`LampRangeUpdateReport` — `SetFeature`, 51 bytes — PRIMARY COLOR COMMAND):**
  Verified byte layout via `HidP_SetUsageValue` (`05-11-33-22-55-44-AA-BB-CC-DD-00...`):
  ```text
  Byte 0     : 0x05        (ReportID = LampRangeUpdateReport)
  Byte 1     : 0x01        (LampUpdateFlags: 0x01 = LAMP_UPDATE_COMPLETE)
  Bytes 2..3 : 0x00, 0x00  (LampIdStart: u16 LE = 0)
  Bytes 4..5 : 0x00, 0x00  (LampIdEnd:   u16 LE = lamp_count.saturating_sub(1), i.e. 0)
  Byte 6     : r_scaled    (RedUpdateChannel:       (r as u16 * brightness as u16 / 100) as u8)
  Byte 7     : g_scaled    (GreenUpdateChannel:     (g as u16 * brightness as u16 / 100) as u8)
  Byte 8     : b_scaled    (BlueUpdateChannel:      (b as u16 * brightness as u16 / 100) as u8)
  Byte 9     : intensity   (IntensityUpdateChannel: 0xFF when active & brightness > 0, 0x00 when Off)
  Bytes 10..50: 0x00       (41 zero padding bytes; total length = 51)
  ```
  *(Why pre-scale RGB + `intensity = 0xFF`? Windows' own `Windows.Devices.Lights.LampArray.SetColor` passes `A = 0xFF` and pre-scales `R, G, B` by brightness; doing both ensures linear 0–100% brightness dimming even on MCUs that treat `IntensityUpdateChannel` as a boolean on/off gate.)*

- **`ReportID 0x04` (`LampMultiUpdateReport` — `SetFeature`, 51 bytes — Alternative Update Command):**
  ```text
  Byte 0      : 0x04        (ReportID = LampMultiUpdateReport)
  Byte 1      : 0x01        (LampCount = 1, max 8)
  Byte 2      : 0x01        (LampUpdateFlags = LAMP_UPDATE_COMPLETE)
  Bytes 3..18 : [u16; 8] LE (LampIds[0] = 0 at bytes 3..4; bytes 5..18 = 0x00)
  Bytes 19..50: [(u8,u8,u8,u8); 8] (Slot 0 at bytes 19..22 = [r_scaled, g_scaled, b_scaled, intensity]; bytes 23..50 = 0x00)
  ```

- **Windows 11 Dynamic Lighting Coexistence (`HKCU\Software\Microsoft\Lighting`):**
  On this laptop, `HKCU\Software\Microsoft\Lighting` has global `AmbientLightingEnabled = 1`, while the device subkey `HKCU\Software\Microsoft\Lighting\Devices\HID#VID_0414&PID_8105&MI_04#...` currently has `AmbientLightingEnabled = 0` (which prevents Windows `LightingService` from overriding colors). When applying keyboard lighting in `a16-hw`, ensure any subkey under `HKCU\Software\Microsoft\Lighting\Devices` containing `VID_0414&PID_8105` has `AmbientLightingEnabled = 0` (`REG_DWORD`, user hive `HKCU` — requires no Admin elevation!).

- **Software Animation Effects (`Static`, `Breathing`, `Wave`, `Cycling`, `Off`):**
  - `Off`: Send Report `0x06` (`mode = 0x00`) + Report `0x05` (`0, 0, 0, intensity = 0x00`), stop any animation thread (0% idle CPU).
  - `Static`: Send Report `0x06` (`mode = 0x00`) + Report `0x05` (`r_scaled, g_scaled, b_scaled, 0xFF`), stop any animation thread (0% idle CPU).
  - `Breathing`, `Wave`, `Cycling`: Run a lightweight cancellable background worker (~25 Hz / 40 ms tick) streaming Report `0x05` frames (sine-wave pulse for `Breathing`, warm/cool phase wave for `Wave`, HSV hue rotation for `Cycling`).

---

## 6. GiMATE Footprint & Taskbar Auto-Pinning Root Cause (`a16-perf`)

### 6.1 Measured Live RAM & Disk Footprint on This PC
Even while sitting idle in the background, Gigabyte's GiMATE / Control Center stack is currently consuming **~277.0 MB Private Commit / ~168.2 MB Working Set** across **7 background processes**, plus **>800 MB on disk**:

| Process | PID (Live) | Working Set | Private RAM | Executable Path |
|---|---|---|---|---|
| `GCC.exe` | 3392 | 42.29 MB | **114.02 MB** | `C:\Program Files\GIGABYTE\Control Center\GCC.exe` |
| `OSDwindow.exe` | 12464 | 11.41 MB | **50.46 MB** | `C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\OSDwindow.exe` |
| `GprocSrvc.exe` | 4216 | 38.61 MB | **48.86 MB** | `C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\GprocSrvc.exe` |
| `GimateServiceHelper.exe` | 16664 | 8.52 MB | **27.23 MB** | `C:\Program Files\GIGABYTE\Control Center\GimateServiceHelper.exe` |
| `Gbt.GpuPowerGear.Service.exe` | 17064 | 59.15 MB | **20.57 MB** | `C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\PgSvc\Gbt.GpuPowerGear.Service.exe` |
| `Gbt.GpuPowerGear.Proxy.exe` | 23128 | 6.35 MB | **8.56 MB** | `C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\PgSvc\Gbt.GpuPowerGear.Proxy.exe` |
| `AudioCaptureService.exe` | 23376 | 1.84 MB | **7.32 MB** | `C:\Program Files\GIGABYTE\AudioCaptureService\AudioCaptureService.exe` |

Additional installed GiMATE locations found on this host:
- `C:\Program Files\GIGABYTE\Control Center`
- `C:\Program Files\GIGABYTE\GIGABYTE Control Center` (contains cached installers `GiMATE_26.904.1.0.exe` [209 MB], `GiMATE_Service_Image_26.08.28.02.exe` [128 MB], `GBT_NbSrv_26.09.07.01.exe` [115 MB])
- `C:\Program Files\GIGABYTE\AudioCaptureService`
- `C:\Program Files\GIGABYTE\GiMATE_ai` (referenced by `\AI` logon scheduled task)
- MSIX/AppX Package: `GiMATE` (`PackageFullName`: `GiMATE_26.904.1.0_x64__1mmjbktjj1mkp`, `PackageFamilyName`: `GiMATE_1mmjbktjj1mkp`) at `C:\Program Files\WindowsApps\GiMATE_26.904.1.0_x64__1mmjbktjj1mkp`

### 6.2 EXACT Root Cause of GiMATE's Persistent Taskbar Re-Pinning

1. **Active OEM `LayoutModification.xml` Pinning (`PinListPlacement="Append"`):**
   `C:\Users\aurel\AppData\Local\Microsoft\Windows\Shell\LayoutModification.xml` (`%LOCALAPPDATA%\Microsoft\Windows\Shell\LayoutModification.xml`, 631 bytes, written `2026-09-21 01:41:02`) is **present and active right now** with this exact XML:
   ```xml
   <?xml version="1.0" encoding="utf-8"?>
   <LayoutModificationTemplate xmlns:defaultlayout="http://schemas.microsoft.com/Start/2014/FullDefaultLayout" xmlns:taskbar="http://schemas.microsoft.com/Start/2014/TaskbarLayout" Version="1" xmlns="http://schemas.microsoft.com/Start/2014/LayoutModification">
     <CustomTaskbarLayoutCollection PinListPlacement="Append">
       <defaultlayout:TaskbarLayout>
         <taskbar:TaskbarPinList>
           <taskbar:UWA AppUserModelID="GiMATE_1mmjbktjj1mkp!App" />
         </taskbar:TaskbarPinList>
       </defaultlayout:TaskbarLayout>
     </CustomTaskbarLayoutCollection>
   </LayoutModificationTemplate>
   ```
   *(Note: `C:\Users\Default\AppData\Local\Microsoft\Windows\Shell\LayoutModification.xml.bak` also exists with the exact same 631-byte content, showing where Windows provisioned new user profiles from.)*

2. **Why Unpinning in Windows 11 Fails to Stick:**
   - Because `GiMATE_1mmjbktjj1mkp!App` is a **packaged MSIX/UWA app** (`<taskbar:UWA>`), Windows 11 does **not** store a `.lnk` file for it in `%APPDATA%\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar` (verified: that folder only has `.lnk` shortcuts for Chrome, File Explorer, Antigravity, etc.).
   - Instead, Windows 11 Shell (`Taskbar.dll` / `CloudStore`) evaluates `%LOCALAPPDATA%\Microsoft\Windows\Shell\LayoutModification.xml`. Because `<CustomTaskbarLayoutCollection PinListPlacement="Append">` lists `<taskbar:UWA AppUserModelID="GiMATE_1mmjbktjj1mkp!App" />`, **every time** `GiMATE_1mmjbktjj1mkp` is updated/re-registered by `GimateServiceHelper.exe` (`LiveUpdateHelper.Check_Run_LiveUpdate` runs every 60 seconds!) or Windows Explorer refreshes/re-evaluates OEM layout state across Windows updates or CloudStore resyncs, Windows re-appends `GiMATE_1mmjbktjj1mkp!App` onto the taskbar!

3. **Self-Healing Task Watchdog Inside `GimateServiceHelper.exe` (CRITICAL CATCH):**
   - Inspection of `GimateServiceHelperWF.Form1::Check_Task()` revealed that on launch, `GimateServiceHelper.exe` checks whether the Scheduled Task `\GimateServiceHelper` exists; **if it was deleted, it immediately re-creates it** from `C:\Program Files\GIGABYTE\Control Center\Lib\COMMDLL\GimateServiceHelper.xml`!
   - Therefore, `a16-perf` **MUST disable** (`Enabled = false` / `schtasks /Change /TN ... /Disable`) Gigabyte's scheduled tasks rather than deleting them, and **terminate `GimateServiceHelper.exe` first** when disabling GiMATE background services.

### 6.3 Complete Inventory of GiMATE Persistence Vectors for `audit_gimate()` & Remediation

1. **Shell Layout XML Files (`unpin_gimate_permanently`):**
   - `%LOCALAPPDATA%\Microsoft\Windows\Shell\LayoutModification.xml` *(per-user — writable WITHOUT Admin!)*
   - `C:\Users\Default\AppData\Local\Microsoft\Windows\Shell\LayoutModification.xml` *(default profile template — check & clean when Admin; also check `C:\Windows\OEM\TaskbarLayoutModification.xml`)*
   - **Remediation rule:**
     - Create a `.bak` backup alongside the XML first (if `.bak` already exists, do **not** overwrite the original backup with a modified file).
     - Strip any `<taskbar:UWA ... />` or `<taskbar:DesktopApp ... />` element whose `AppUserModelID` or `DesktopApplicationLinkPath` / `DesktopApplicationID` contains `GiMATE` (case-insensitive, specifically `GiMATE_1mmjbktjj1mkp!App`), `GIGABYTE`, or `GCC.exe`, leaving a valid empty `<taskbar:TaskbarPinList />` XML document so Windows sees an explicit empty OEM pin list rather than regenerating it.
     - Also scan `%APPDATA%\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\*.lnk` for any shortcut matching `GiMATE` or `GCC` just in case a desktop shortcut was pinned.

2. **Scheduled Tasks (Root Task Path `\`):**
   - `\AI` -> Executes `"C:\Program Files\GIGABYTE\GiMATE_ai\GiMATE_ai.exe"` (`LogonTrigger`, `SYSTEM`, currently `Ready`)
   - `\GiMATE Service` -> Executes `"C:\Program Files\GIGABYTE\Control Center\GCC.exe" -h` (`LogonTrigger` + `SessionStateChangeTrigger`, `SYSTEM`, currently `Ready`)
   - `\GimateServiceHelper` -> Executes `"C:\Program Files\GIGABYTE\Control Center\GimateServiceHelper.exe"` (`LogonTrigger`, `InteractiveToken`, `HighestAvailable`, currently `Running`)

3. **Windows Services (`Win32_Service`):**
   - `Gbt.GpuPowerGear.Service` (`GIGABYTE PowerGear Service`, `StartMode: Auto`, `State: Running`, `C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\PgSvc\Gbt.GpuPowerGear.Service.exe`)
   - `GprocSrvc` (`GIGABYTE GPROC SERVICE`, `StartMode: Auto`, `State: Running`, `"C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\GprocSrvc.exe"`)
   - *(Note: `AudioCaptureService.exe` runs as a child process spawned by GCC/GiMATE, not a standalone SCM service; terminate it when stopping GiMATE processes.)*

4. **Registry `Run` Keys (IMPORTANT — Check `WOW6432Node`!):**
   - **`HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run`** *(verified present here, NOT in 64-bit `HKLM\...\Run`!)*:
     - `GCCOSD` = `C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\OSDwindow.exe`
     - `GbtPgOSD` = `"C:\Program Files\GIGABYTE\Control Center\Lib\GBT_NbSrv\PgSvc\Gbt.GpuPowerGear.Proxy.exe" --magic=GiGABYTE`
   - Also scan `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run` and `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run` in `audit_gimate()`.
   - When `set_gimate_services_disabled(true)` runs (requires Admin), persist original service `StartMode`, scheduled task enabled state, and `WOW6432Node\...\Run` values (`GCCOSD`, `GbtPgOSD`) into `%APPDATA%\GigaHelperA16\gimate_restore_state.json` so `set_gimate_services_disabled(false)` (**Restaurer GiMATE**) restores every entry 1:1.

---

## 7. Subprocess & Console Safety Checklist (All Crates)

- Release GUI binary must compile with `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`.
- **Every** `std::process::Command` fallback anywhere in `a16-hw`, `a16-perf`, or `a16-app` (e.g., `nvidia-smi`, `schtasks`, `sc`) **MUST** call `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW` via `std::os::windows::process::CommandExt`) so black console windows never flash.
