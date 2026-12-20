# Security Policy

## Supported Versions

Only the latest **MyGiga v2.0.x** native Rust release series receives active security and hardware-safety updates.

| Version | Supported | Notes |
| :--- | :--- | :--- |
| `2.0.x` | Yes | Pure-Rust Material Design 3 suite + Minisign Ed25519 verification |
| `< 2.0` | No | Legacy `GigaHelper A16` builds superseded by `MyGiga v2.0.0` |

---

## Cryptographic Release Verification (Minisign + SHA-256)

Every official **MyGiga** Windows release (`MyGiga.exe` and `MyGiga-Setup.exe`) is signed out-of-tree by **Aurélien Closson** using **Minisign (Ed25519 + BLAKE2b prehashed)**, with private signing keys held exclusively in an encrypted vault and retrieved strictly in memory via **Bitwarden CLI (`bw`)**.

- **Official Public Key ([minisign.pub](./minisign.pub))**:
  - **Key ID**: `481DFBE96ADEDA3F`
  - **Public Key**: `RWQ/2t5q6fsdSPNaaDUO+hdLt9GqzAJ0o+IBqDOPJ3rOyfEImkKcZy4d`

Verify downloaded binaries before execution using either the official `minisign` CLI or `MyGiga-Setup.exe`:

```powershell
# Using official minisign CLI
minisign -Vm dist\MyGiga-Setup.exe -p minisign.pub -x dist\MyGiga-Setup.exe.minisig
minisign -Vm dist\MyGiga.exe -p minisign.pub -x dist\MyGiga.exe.minisig

# Using built-in pure-Rust verifier & SHA-256 audit script
.\dist\MyGiga-Setup.exe --verify-minisig .\dist\MyGiga.exe --pubkey .\minisign.pub
powershell -ExecutionPolicy Bypass -File scripts/verify_release.ps1 -RequireSignatures
```

---

## Hardware, Privilege & Zero-Secret Safety Model

1. **Zero Secrets in Repository**:
   - No private keys (`*.key`, `*.sec`, `*.pfx`), passphrases, API tokens, or `BW_SESSION` values are ever committed to Git, written to temporary files during signing, or passed on process command lines.
   - `scripts/sign_release.ps1` explicitly rejects any signing key path located inside the repository tree.
2. **Least-Privilege Execution**:
   - `MyGiga.exe` starts safely without Administrator privileges in degraded/read-only hardware mode (`HwError::AdminRequired`) and elevates via Win32 UAC (`ShellExecuteW("runas")`) only on explicit user action or opt-in Scheduled Task autostart.
   - Initial launch without an existing `%APPDATA%\MyGiga\config.json` is strictly read-only on hardware state.
3. **Thermal & Overclocking Hardware Failsafes**:
   - **EC Fan Failsafe**: Manual fan curves enforce a non-bypassable thermal floor (`>= 85 °C` -> `>= 80%` duty, `>= 90 °C` -> `100%` duty) and deterministically restore hardware automatic EC fan control on stop and `Drop`.
   - **Bounded & Crash-Safe Overclocking**: GPU Core (`-200..=+250 MHz`) and Memory (`-500..=+1000 MHz`) VF clock offsets are hard-clamped, default to `0 MHz` stock, and use a crash-safe sentinel that disables startup auto-apply if a prior apply failed to complete cleanly.
   - **Kernel ACPI/WMI Integrity**: Anti-GiMATE controls preserve `.bak` backups of `LayoutModification.xml` and never stop or disable Windows kernel ACPI/WMI drivers (`WmiAcpi`, `acpimof.dll`).

---

## Reporting a Vulnerability

If you discover a security vulnerability, privilege-escalation vector, signature-verification flaw, or hardware thermal/EC safety bug:

1. **Do not open a public GitHub issue** containing exploit details or unsafe register payloads.
2. Report the issue privately via [GitHub Private Vulnerability Reporting](https://github.com/aurelienclosson/MyGiga/security/advisories/new) or directly to **Aurélien Closson** (`aurelien@seaow.com`) with:
   - Affected version and SHA-256 of the binary
   - Laptop SKU & BIOS version (`MyGiga.exe --self-test` summary)
   - Minimal reproduction steps and impact analysis
3. You will receive an acknowledgment within **72 hours** and a coordinated fix timeline once validated.
