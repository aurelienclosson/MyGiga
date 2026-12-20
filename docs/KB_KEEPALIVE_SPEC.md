# MyGiga v2.0 — Keyboard Always-Lit (`keep_awake_on_idle`) Hardware & USB/WMI Spec

> **Target Host Verified Live (Read-Only Probe):** `GIGABYTE GAMING A16 CVH` (`SKU: GA6CVH`, BIOS `FB06`, Internal USB Keyboard `VID_0414&PID_8105`, MCU FW `0CDB`)  
> **Author:** `hw-probe`  
> **Consumers:** `a16-hw` (`@core-hw`), `a16-app` (`@app-ui`), `@verifier`

---

## 1. Root Cause: Why the `0414:8105` Keyboard Backlight Turns Off on Idle

Live read-only probing of `root\WMI`, `HKLM\SYSTEM\CurrentControlSet\Enum\USB\VID_0414&PID_8105`, `HKCU\Software\Microsoft\Lighting`, and Gigabyte's `RgbLaptop.dll` identified **two** hardware/OS layers responsible for turning off the RGB backlight after ~5–60 seconds of typing inactivity:

### 1.1 Primary Smoking Gun: Windows USB Selective Suspend (`DeviceSelectiveSuspended = 1`)
Live inspection of `HKLM\SYSTEM\CurrentControlSet\Enum\USB\VID_0414&PID_8105` (`AP0000000003` and all 5 child interfaces `MI_00..MI_04`) while no keys were pressed revealed:

```text
HKLM\SYSTEM\CurrentControlSet\Enum\USB\VID_0414&PID_8105\AP0000000003\Device Parameters
  DeviceSelectiveSuspended       = 1   <-- ACTIVELY SUSPENDED ON IDLE!

HKLM\SYSTEM\CurrentControlSet\Enum\USB\VID_0414&PID_8105&MI_04\6&23beb6b2&0&0004\Device Parameters
  SelectiveSuspendEnabled        = 1
  EnhancedPowerManagementEnabled = 1
  AllowIdleIrpInD3               = 1
  DeviceSelectiveSuspended       = 1   <-- MI_04 (LampArray) SUSPENDED IN D2/D3!
```

- Because `SelectiveSuspendEnabled = 1` and `EnhancedPowerManagementEnabled = 1` on `MI_00..MI_04`, whenever no key is pressed on `MI_00`/`MI_02` and no host `HidD_SetFeature` transfer is sent to `MI_04` (`UsagePage 0x0059` `LampArray`) for ~5–10 seconds, Windows `hidusb.sys` / `usbccgp.sys` transitions the entire `USB\VID_0414&PID_8105` composite device into **USB Selective Suspend (`D2`/`D3`)**, causing the keyboard MCU to extinguish its RGB LEDs until the next keystroke wakes the USB bus.
- **IMPORTANT ACL WARNING:** Do **NOT** attempt to mutate `HKLM\SYSTEM\CurrentControlSet\Enum\USB\...` registry keys at runtime — those keys are owned exclusively by `NT AUTHORITY\SYSTEM` (even elevated `Administrators` receive `ERROR_ACCESS_DENIED` without modifying kernel Enum ACLs, and toggling them requires a PnP device restart that momentarily disconnects the user's keyboard).

### 1.2 Secondary Layer: MCU `LampArray` Idle Timeout & EC `SetPs2KbAutoMode` (`WmiMethodId = 217`)
1. **Complete `GB_WMIACPI_Get` / `GB_WMIACPI_Set` Audit:**
   - Full enumeration of all 45 `GB_WMIACPI_Get` methods and 49 `GB_WMIACPI_Set` methods on `GA6CVH` confirmed there is **only one** keyboard auto-sleep WMI method pair:
     - `GB_WMIACPI_Get::getPs2KbAutoMode(out Data: UInt8)` (`WmiMethodId = 217`) — **Verified working live on `GA6CVH`: `ReturnValue = True, Data = 0`**.
     - `GB_WMIACPI_Set::SetPs2KbAutoMode(in Data: UInt8)` (`WmiMethodId = 217`) — Verified from `RgbLaptop.CWMI::SetPs2PwrSavingMode(bool bSleep)` MSIL bytecode:
       - `Data = 0` (`bSleep = false`): **Disable** EC keyboard backlight idle auto-off.
       - `Data = 1` (`bSleep = true`): **Enable** EC keyboard backlight idle auto-off.
   - *(No other `SetLEDTimer` / `SetSleep*` WMI method exists on `GA6CVH`; `GetKeyBoardBackLight` / `SetKeyBoardBackLight` `MethodId = 246` is legacy EC brightness level, returning `0` on USB `LampArray` models.)*
2. **MCU Internal `LampArray` Host Watchdog (`0414:8105` FW `0CDB`):**
   - Even with `getPs2KbAutoMode() == 0` and `HKCU\Software\Microsoft\Lighting\Devices\HID#VID_0414&PID_8105&MI_04...\AmbientLightingEnabled == 0`, the `0414:8105` USB MCU enforces its own internal ~15–60s host-inactivity / typing-inactivity LED timeout unless periodic `LampArray` feature reports (`ReportID 0x06` / `0x05`) keep the session alive.

---

## 2. Exact Implementation Specification for `a16-hw` (`crates/a16-hw/src/keyboard.rs`)

### 2.1 Public Config Addition
Add to `KeyboardBacklightConfig` (backwards-compatible via `#[serde(default)]`):
```rust
#[serde(default)]
pub keep_awake_on_idle: bool,
```

### 2.2 Dual-Layer Keep-Alive Protocol (`keep_awake_on_idle == true`)
When `cfg.keep_awake_on_idle == true`, `cfg.effect != LightingEffect::Off`, and `cfg.brightness > 0`:

1. **Layer 1 — WMI EC Auto-Sleep Disable (Best-Effort when `is_admin()`):**
   - Invoke `GB_WMIACPI_Set::SetPs2KbAutoMode(Data = 0)` (`WmiMethodId = 217` on `ACPI\PNP0C14\DCK_0`). Ignore errors gracefully if non-admin so USB-HID keep-alive still works in all privilege modes.
   - When `cfg.keep_awake_on_idle == false` (and `is_admin()`), optionally invoke `SetPs2KbAutoMode(Data = 1)` (or leave EC default) when restoring standard idle sleep behavior.

2. **Layer 2 — Zero-Flicker 4-Second USB-HID `LampArray` Keep-Alive Worker (`Static` + Animated Modes):**
   - Note that animated effects (`Breathing`, `Wave`, `Cycling`) already stream `ReportID 0x05` at 25 Hz (`40 ms`), which naturally keeps `USB\VID_0414&PID_8105` out of USB Selective Suspend (`D0`) and resets the MCU idle watchdog!
   - When `cfg.effect == LightingEffect::Static` **and** `cfg.keep_awake_on_idle == true` **and** `cfg.brightness > 0`:
     - Spawn/reuse the cancellable keyboard background worker thread with a **`4`-second tick** (`Duration::from_secs(4)` — broken into e.g. `100 ms` condvar/park wait slices or `RecvTimeoutError` on a stop channel so `stop` / config updates / `Drop` return in `< 5 ms`!).
     - Every `4` seconds (well below Windows `hidusb.sys`'s ~5–10s Selective Suspend idle threshold AND the MCU's 15–60s idle fade-out timer):
       1. Keep or open the `VID_0414&PID_8105` (`UsagePage 0x0059`, `Usage 0x0001`) `HidDevice` handle.
       2. Send the 51-byte `ReportID 0x06` host-control claim (`[0x06, 0x00, 0, ...]`).
       3. Immediately send the 51-byte `ReportID 0x05` `LampRangeUpdateReport` (`[0x05, 0x01, 0x00, 0x00, 0x00, 0x00, r_scaled, g_scaled, b_scaled, 0xFF, 0, ...]`) with the exact current static color.
       *(Because `r_scaled, g_scaled, b_scaled, 0xFF` matches the already-latched PWM registers in the `0414:8105` MCU, re-latching identical values causes **zero visual flicker** while issuing a real USB EP0 `SET_REPORT` control transfer that prevents `DeviceSelectiveSuspended = 1` and resets the MCU idle timer!)*
     - If `send_feature_report` returns an error (e.g. across transient USB bus reset during sleep/resume), drop and re-open the `HidDevice` handle on the next tick.

3. **Display-Off & System Sleep / Modern Standby Pause + Instant Wake Restore:**
   - So the keyboard does **not** stay illuminated all night when the user locks/turns off the screen, closes the lid, or enters Modern Standby (`S0 Low Power Idle`):
     - Register a windowless Win32 power notification callback via `powrprof.dll` `PowerRegisterSuspendResumeNotification` (`DEVICE_NOTIFY_CALLBACK`) **and/or** `PowerSettingRegisterNotification` for `GUID_CONSOLE_DISPLAY_STATE` (`{6fe69556-704a-47a0-8f24-c28d936fda47}`, where `DWORD` payload `0` = Display Off, `1` = Display On, `2` = Display Dimmed) updating a shared `AtomicBool` (`display_awake`, defaulting to `true`). *(Alternatively/additionally, `GB_WMIACPI_Get::GetLid1Status` `MethodId = 239` returns `0` when lid is closed.)*
     - **While `display_awake == false` (screen off / system suspended):** pause sending the 4-second `HidD_SetFeature` packets (allowing Windows USB Selective Suspend and the MCU to turn the keyboard LEDs off naturally while the display is off!).
     - **On transition `display_awake: false -> true` (display wake / resume from sleep):** immediately wake the worker condvar/channel and re-send `ReportID 0x06` + `ReportID 0x05` within `< 100 ms` so the keyboard lights right back up!

4. **Zero-Overhead Idle When Disabled:**
   - When `cfg.keep_awake_on_idle == false` in `LightingEffect::Static` (or when `cfg.effect == LightingEffect::Off` or `cfg.brightness == 0`), **terminate the background worker thread immediately** (`0` background threads, `0%` CPU).
