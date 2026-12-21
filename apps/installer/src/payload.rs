//! Payload metadata, `MGPKV1` / PE `MZ` validation, and SHA-256 verification (`--verify-payload`).
//!
//! Enforces the production guard refusing real installation when `MYGIGA_PAYLOAD_REAL != "1"` or
//! when the payload is neither a valid `MGPKV1` bundle containing `MyGiga.exe` nor a valid PE executable.

use crate::bundle::{find_mgpk_entry, is_mgpk_v1};
use crate::sha256::sha256_hex;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

pub const APP_VERSION: &str = "2.1.0";
pub const APP_NAME: &str = "MyGiga";
pub const APP_PUBLISHER: &str = "MyGiga Project";

/// Marker bytes written by `build.rs` when `MyGiga_bundle.mgpk` has not been staged yet.
pub const PLACEHOLDER_MARKER: &[u8] = b"MYGIGA_PLACEHOLDER_PAYLOAD_NOT_FOR_PRODUCTION_V2_0_0";

/// JSON report emitted by `--verify-payload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayloadVerifyReport {
    pub payload_real: bool,
    pub payload_size_bytes: usize,
    pub payload_sha256: String,
    pub version: String,
    pub payload_format: String,
    pub desktop_exe_sha256: Option<String>,
}

/// Computes the `PayloadVerifyReport` for an arbitrary payload buffer.
pub fn verify_payload_bytes(payload_real_flag: bool, payload_bytes: &[u8]) -> PayloadVerifyReport {
    let (payload_format, desktop_exe_sha256) =
        if !payload_real_flag || payload_bytes == PLACEHOLDER_MARKER {
            ("placeholder".to_string(), None)
        } else if is_mgpk_v1(payload_bytes) {
            let exe_sha = find_mgpk_entry(payload_bytes, "MyGiga.exe")
                .ok()
                .flatten()
                .map(sha256_hex);
            ("mgpk_v1".to_string(), exe_sha)
        } else if payload_bytes.len() >= 2 && &payload_bytes[..2] == b"MZ" {
            ("pe_exe".to_string(), Some(sha256_hex(payload_bytes)))
        } else {
            ("placeholder".to_string(), None)
        };

    PayloadVerifyReport {
        payload_real: payload_real_flag,
        payload_size_bytes: payload_bytes.len(),
        payload_sha256: sha256_hex(payload_bytes),
        version: APP_VERSION.to_string(),
        payload_format,
        desktop_exe_sha256,
    }
}

/// Refuses any production installation or packaging when `MYGIGA_PAYLOAD_REAL != "1"` or when
/// the payload is neither a valid `MGPKV1` bundle containing `MyGiga.exe` nor a valid `MZ` PE.
pub fn validate_production_payload(payload_real_flag: bool, payload_bytes: &[u8]) -> Result<()> {
    if !payload_real_flag || payload_bytes == PLACEHOLDER_MARKER {
        bail!(
            "MyGiga release payload is not embedded (MYGIGA_PAYLOAD_REAL=0). \
             Refusing production install: build MyGiga_bundle.mgpk first."
        );
    }

    if is_mgpk_v1(payload_bytes) {
        let exe_bytes = find_mgpk_entry(payload_bytes, "MyGiga.exe")?
            .ok_or_else(|| anyhow::anyhow!("Invalid MGPKV1 payload: missing MyGiga.exe entry"))?;
        if exe_bytes.len() < 4096 || &exe_bytes[0..2] != b"MZ" {
            bail!(
                "Invalid MyGiga.exe inside MGPKV1 payload ({} bytes, missing PE MZ header).",
                exe_bytes.len()
            );
        }
        return Ok(());
    }

    if payload_bytes.len() < 4096 || &payload_bytes[0..2] != b"MZ" {
        bail!(
            "Invalid MyGiga.exe payload ({} bytes, missing PE MZ header and not MGPKV1).",
            payload_bytes.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::pack_entries;

    #[test]
    fn production_guard_rejects_placeholder_payload() {
        let err = validate_production_payload(false, b"MYGIGA_PLACEHOLDER")
            .expect_err("Guard must reject MYGIGA_PAYLOAD_REAL=0");
        assert!(err.to_string().contains("MYGIGA_PAYLOAD_REAL=0"));
    }

    #[test]
    fn production_guard_rejects_non_pe_bytes_even_when_flagged_real() {
        let fake = vec![0u8; 8192];
        let err = validate_production_payload(true, &fake)
            .expect_err("Guard must verify MZ header or MGPKV1");
        assert!(err.to_string().contains("MZ"));
    }

    #[test]
    fn production_guard_accepts_valid_pe_payload() {
        let mut fake_pe = vec![0u8; 8192];
        fake_pe[0] = b'M';
        fake_pe[1] = b'Z';
        validate_production_payload(true, &fake_pe).expect("Valid MZ header accepted");
    }

    #[test]
    fn production_guard_and_report_accept_valid_mgpk_v1_bundle() {
        let mut fake_pe = vec![0x90u8; 8192];
        fake_pe[0] = b'M';
        fake_pe[1] = b'Z';
        let expected_exe_sha = sha256_hex(&fake_pe);

        let bundle = pack_entries(&[
            ("MyGiga.exe", fake_pe.as_slice()),
            ("flutter_windows.dll", b"MZ_DLL" as &[u8]),
            ("data/icudtl.dat", b"ICU" as &[u8]),
        ])
        .unwrap();

        validate_production_payload(true, &bundle).expect("Valid MGPKV1 bundle accepted");

        let report = verify_payload_bytes(true, &bundle);
        assert!(report.payload_real);
        assert_eq!(report.payload_format, "mgpk_v1");
        assert_eq!(
            report.desktop_exe_sha256.as_deref(),
            Some(expected_exe_sha.as_str())
        );

        let json = serde_json::to_string(&report).expect("Valid JSON");
        assert!(json.contains("\"payload_format\":\"mgpk_v1\""));
        assert!(json.contains("\"desktop_exe_sha256\":"));
    }

    #[test]
    fn verify_payload_report_serializes_required_fields() {
        let report = verify_payload_bytes(false, PLACEHOLDER_MARKER);
        assert_eq!(report.version, "2.1.0");
        assert_eq!(report.payload_sha256.len(), 64);
        assert_eq!(report.payload_format, "placeholder");
        assert!(report.desktop_exe_sha256.is_none());
        let json = serde_json::to_string(&report).expect("Valid JSON");
        assert!(json.contains("\"payload_real\":"));
        assert!(json.contains("\"payload_size_bytes\":"));
        assert!(json.contains("\"payload_sha256\":"));
        assert!(json.contains("\"version\":\"2.1.0\""));
        assert!(json.contains("\"payload_format\":\"placeholder\""));
    }
}
