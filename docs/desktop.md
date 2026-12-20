# MyGiga Desktop & Standalone Installer Guide

Platform specification for the native Windows desktop client (`apps/desktop/`, `mygigadesktop` -> `MyGiga.exe`), standalone installer (`apps/installer/`, `mygigainstaller` -> `MyGiga-Setup.exe`), and release tooling (`tools/desktop/`).

---

## 1. Material Design 3 Espresso UI (`apps/desktop/`)

`MyGiga.exe` renders an official Google **Material 3 Design Kit** interface using `eframe` + DirectX 12 `wgpu` (`PowerPreference::LowPower`) in **Light, Dark, and System "Espresso"** palettes with bilingual **English (default) & French** (`EN` / `FR`) runtime switching:

- **Chrome & Geometry**: `80dp` Navigation Rail (`56×32dp` `secondary-container` active pill), `64dp` Top App Bar (with quick `EN`/`FR` language toggle and Espresso theme button), `12dp` Cards (Filled, Elevated, Outlined), `40dp` pill Buttons & Segmented Buttons, `52×32dp` Switches, M3 Sliders, `8dp` Chips, and `4dp` Snackbars.
- **Embedded Assets (`apps/desktop/assets/`)**: Static `roboto_regular.ttf`, `roboto_medium.ttf`, `material_symbols_rounded.ttf`, and multi-size `logo.ico` / `logo.png` — zero external runtime files required.
- **5 Navigation Views (`apps/desktop/src/ui/`)**:
  1. `home.rs` (**Home**): Synchronized thermal + power profiles (`Silent`, `Balanced`, `Performance`, `Turbo`), live CPU/GPU/RPM/Battery telemetry, display `60 Hz / 165 Hz` toggle, and EC battery charge limit (`60% / 80% / 100%`).
  2. `cooling.rs` (**Cooling**): Interactive 2D manual fan curve studio (`fan_canvas.rs`), linked or independent CPU/GPU curves, 4 presets, hysteresis slider, and live thermal floor indicator.
  3. `overclocking.rs` (**Overclocking**): Bounded RTX 5060 Core/VRAM clock offsets, 1-click Stock (`0 MHz`) reset, CPU Boost Mode (`Disabled · Efficient · Aggressive`), and `PROCFREQMAX` cap.
  4. `drivers.rs` (**Drivers**): Signed PnP driver & BIOS inventory, Windows Update WHQL check, and `WinVerifyTrust` Authenticode-verified installation.
  5. `system.rs` (**System**): `LampArray` RGB effects, Espresso color swatches, brightness, `Keep backlit while idle`, 1-click GiMATE unpin & service toggle, Gaming RAM Boost, UAC-free Windows startup switch, Espresso theme & `EN`/`FR` language selectors, and manual **Zero-Trust Auto-Updater** check (`update_dialog.rs` modal + `#050507` fullscreen `update_screen.rs`).

### Integrated GPU Affinity

Both `MyGiga.exe` and `MyGiga-Setup.exe`:
1. Export `NvOptimusEnablement = 0` and `AmdPowerXpressRequestHighPerformance = 0` in their PE export tables.
2. Register `GpuPreference=1;` under `HKCU\Software\Microsoft\DirectX\UserGpuPreferences`.
3. Explicitly select `wgpu::DeviceType::IntegratedGpu` (`VID 0x8086`) on DirectX 12 so UI rendering never wakes the discrete RTX 5060.

---

## 2. Headless CLI Modes

### `MyGiga.exe`
```powershell
MyGiga.exe [--tab <home|cooling|overclocking|drivers|system>] [--theme <light|dark|system>] [--lang <en|fr>] [--minimized]
MyGiga.exe --self-test [--out diagnostic.json]
MyGiga.exe --unpin-gimate [--dry-run] [--out unpin.json]
```

### `MyGiga-Setup.exe`
```powershell
MyGiga-Setup.exe [--theme <light|dark|system>] [--lang <en|fr>]
MyGiga-Setup.exe --uninstall
MyGiga-Setup.exe --silent [--dir <path>] [--no-shortcuts] [--no-autostart] [--no-register] [--no-launch]
MyGiga-Setup.exe --uninstall --silent [--dir <path>] [--purge-config]
MyGiga-Setup.exe --verify-payload [--out payload.json]
MyGiga-Setup.exe --verify-minisig <file> [--pubkey <RW...|key.pub>] [--sig <file.minisig>]
MyGiga-Setup.exe --sign-minisig <file> --seckey-stdin [--passphrase-env <VAR>] [--trusted-comment <text>]
```

---

## 3. Packaging & Zero-Trust Signing (`tools/desktop/`)

1. **Build & Stage (`tools/desktop/build_windows.ps1`)**:
   - Compiles `MyGiga.exe` (`--release`), then compiles `MyGiga-Setup.exe` (`apps/installer/Cargo.toml` in `target/installer_build`) embedding `target/release/MyGiga.exe`.
   - Verifies `payload_real == true` and exact SHA-256 parity via `--verify-payload`, staging `MyGiga.exe`, `MyGiga-Setup.exe`, and `SHA256SUMS` into `dist/`.
2. **Out-of-Tree Signing (`tools/desktop/sign_release.ps1`)**:
   - Retrieves the operator's Minisign secret key strictly in memory from **Bitwarden CLI (`bw`)** (`https://vault.seaow.com`), pipes it via stdin to `MyGiga-Setup.exe --sign-minisig`, verifies detached `.minisig` signatures against the built-in Rust trust anchor (`MYGIGA_MINISIGN_PUBKEY_B64`), and updates `dist/SHA256SUMS`.
3. **Verification Audit (`tools/desktop/verify_release.ps1`)**:
   - Audits `dist/` for zero key/secret files, verifies the embedded installer payload, validates `SHA256SUMS`, and cryptographically checks `.minisig` signatures.
4. **Atomic CDN Auto-Update Deployment (`tools/publish_updates_ssh.mjs` & `tools/deploy_updates.mjs`)**:
   - Signs artifacts via `seaowsign mygiga` (or verified out-of-tree Minisign key), uploads versioned binaries, installers, `.sig` files, and `latest.json` atomically over SSH/SCP to `/opt/seaow/updates/mygiga/<release|ptb|canary>/`, and verifies the live `https://cdn.seaow.com/updates/mygiga/<channel>/latest.json` payload bit-for-bit via SHA-256.
