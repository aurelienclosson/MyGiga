# MyGiga Desktop & Standalone Installer Guide

Platform specification for the Windows desktop client (`apps/desktop/`, `mygiga_desktop` + `mygigadesktop.dll` -> `MyGiga.exe`), standalone installer (`apps/installer/`, `mygigainstaller` + `mygiga_installer` -> `MyGiga-Setup.exe`), and release tooling (`tools/desktop/`).

---

## 1. Material Design 3 Espresso UI (`apps/desktop/`)

`MyGiga.exe` renders an authentic **Flutter Desktop Material Design 3** interface backed by `mygigadesktop.dll` (`mygigacore`) in **Light, Dark, and System "Espresso"** `ColorScheme` palettes with bilingual **English (default) & French** (`EN` / `FR`) runtime switching:

- **Chrome & Geometry**: `80dp` M3 `NavigationRail` (`secondaryContainer` active indicator), `64dp` Top App Bar (with quick `EN`/`FR` language toggle and Espresso Light/Dark/System cycle button), `12dp` Cards (Filled, Outlined), M3 `SegmentedButton`s, pill `FilledButton` / `FilledButton.tonal` / `OutlinedButton`, `Switch`, `Slider`, `FilterChip` / `ActionChip`, `LinearProgressIndicator`, and `SnackBar`s.
- **Bundled Assets (`apps/desktop/assets/`)**: Static `roboto_regular.ttf`, `roboto_medium.ttf`, `material_symbols_rounded.ttf`, and multi-size `logo.ico` / `logo.png` — bundled inside `data/flutter_assets/` with zero external network font dependencies.
- **5 Navigation Views (`apps/desktop/lib/ui/views/`)**:
  1. `home_view.dart` (**Home**): Synchronized thermal + power profiles (`Silent`, `Balanced`, `Performance`, `Turbo`), Smart Auto toggle, live CPU/GPU/RPM/Battery telemetry, display `60 Hz / Max Hz` toggle, and EC battery charge limit (`60% / 80% / 100%`).
  2. `cooling_view.dart` + `widgets/fan_curve_canvas.dart` (**Cooling**): Interactive 2D manual fan curve studio (`CustomPainter` + `GestureDetector`), linked or independent CPU/GPU curves, 4 presets, hysteresis slider, and live thermal floor safety zone (`>= 85 °C -> >= 80%`, `>= 90 °C -> 100%`).
  3. `overclocking_view.dart` (**Overclocking**): Bounded RTX 5060 Core/VRAM clock offsets, 1-click Stock (`0 MHz`) reset, CPU Boost Mode (`Disabled · Efficient · Aggressive`), `PROCFREQMAX` cap, and EPP slider.
  4. `drivers_view.dart` (**Drivers**): Signed PnP driver & BIOS inventory, Windows Update WHQL check, and `WinVerifyTrust` Authenticode-verified installation.
  5. `system_view.dart` (**System**): Responsive 2×2 `LayoutBuilder` grid (`rgb_keyboard_card.dart`, GiMATE service card, Memory & Startup card, `appearance_updates_card.dart`) with strict column width containment and wrapped diagnostic banners (so HTTP 404 or long CDN errors never overflow or overlap adjacent cards), `LampArray` RGB effects, Espresso color swatches + custom RGB dialog, 1-click GiMATE unpin & service toggle, Gaming RAM Boost, UAC-free Windows startup switch, Espresso theme & `EN`/`FR` language selectors, and manual **Zero-Trust Auto-Updater** check (`modals/update_dialog.dart` + `#050507` fullscreen `modals/update_screen.dart` with draggable top strip via `mygiga/window`).

### Integrated GPU Affinity

Both `MyGiga.exe` and `MyGiga-Setup.exe` (and `mygiga_setup_ui.exe`):
1. Export `NvOptimusEnablement = 0` and `AmdPowerXpressRequestHighPerformance = 0` in their PE export tables.
2. Register `GpuPreference=1;` under `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` in GUI mode (headless CLI modes such as `--self-test` and `--screenshot-mode` never mutate `HKCU` and rely on PE exports + `SHIM_MCCOMPAT=0x800000000`).
3. Ensure UI rendering stays on the Intel UHD iGPU so the discrete RTX 5060 remains in `D3cold` sleep on battery.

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
MyGiga-Setup.exe --screenshot-mode [--theme <light|dark|system>] [--lang <en|fr>]
MyGiga-Setup.exe --silent [--dir <path>] [--no-shortcuts] [--no-autostart] [--no-register] [--no-launch]
MyGiga-Setup.exe --uninstall --silent [--dir <path>] [--purge-config]
MyGiga-Setup.exe --verify-payload [--out payload.json]
MyGiga-Setup.exe --verify-minisig <file> [--pubkey <RW...|key.pub>] [--sig <file.minisig>]
MyGiga-Setup.exe --sign-minisig <file> --seckey-stdin [--passphrase-env <VAR>] [--trusted-comment <text>]
MyGiga-Setup.exe --pack-mgpk <src_dir> <out_mgpk>
MyGiga-Setup.exe --pack-tail <base_exe> <companion_dir> <out_exe>
```

---

## 3. Packaging & Zero-Trust Signing (`tools/desktop/`)

1. **Build & Stage (`tools/desktop/build_windows.ps1`)**:
   - Runs Rust (`fmt`, `clippy -D warnings`, `test`) and Flutter (`analyze`, `test`) verification gates.
   - Builds `mygigadesktop.dll` + `apps/desktop` (`flutter build windows --release`) and `mygigainstaller.dll` + `apps/installer` (`flutter build windows --release`), packing deterministic `MGPKV1` archives (`target/release/MyGiga_bundle.mgpk` and `target/installer_build/release/MyGiga_installer_ui.mgpk`).
   - Rebuilds `MyGiga-Setup.exe` (`apps/installer/Cargo.toml` in `target/installer_build`) embedding both real `MGPKV1` bundles (`MYGIGA_PAYLOAD_REAL=1`, `MYGIGA_INSTALLER_UI_REAL=1`).
   - Verifies `payload_real == true`, `payload_format == "mgpk_v1"`, `payload_sha256`, and `desktop_exe_sha256` via `--verify-payload`, packs `dist/MyGiga.exe` with the `MGPKTAIL` companion overlay (`[raw PE][MGPKV1][u64 len LE][b"MGPKTAIL"]`), stages `flutter_windows.dll`, `mygigadesktop.dll`, `data/`, `MyGiga-Setup.exe`, and emits `dist/SHA256SUMS`.
2. **Out-of-Tree Signing (`tools/desktop/sign_release.ps1`)**:
   - Retrieves the operator's Minisign secret key strictly in memory from **Bitwarden CLI (`bw`)** (`https://vault.seaow.com`), pipes it via stdin to `MyGiga-Setup.exe --sign-minisig`, verifies detached `.minisig` signatures against the built-in Rust trust anchor (`MYGIGA_MINISIGN_PUBKEY_B64`), and updates `dist/SHA256SUMS`.
3. **Verification Audit (`tools/desktop/verify_release.ps1`)**:
   - Audits `dist/` for zero key/secret files, validates runtime companions (`flutter_windows.dll`, `mygigadesktop.dll`, `data/app.so`) and `MGPKTAIL` trailer integrity, verifies the embedded `mgpk_v1` installer payload against the stripped PE prefix of `dist/MyGiga.exe` and `MyGiga_bundle.mgpk`, validates `SHA256SUMS`, and cryptographically checks `.minisig` signatures.
4. **Atomic CDN Auto-Update Deployment (`tools/publish_updates_ssh.mjs` & `tools/deploy_updates.mjs`)**:
   - Signs artifacts via `seaowsign mygiga` (or verified out-of-tree Minisign key), uploads versioned `MGPKTAIL`-enabled binaries, installers, `.sig` files, and `latest.json` atomically over SSH/SCP to `/opt/seaow/updates/mygiga/<channel>/`, and verifies the live `https://cdn.seaow.com/updates/mygiga/<channel>/latest.json` payload bit-for-bit via SHA-256.
