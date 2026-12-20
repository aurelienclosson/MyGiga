//! Embedded `MyGiga.exe` release payload metadata and SHA-256 verification (`--verify-payload`).
//! Enforces the production guard refusing real installation when `MYGIGA_PAYLOAD_REAL != "1"`.

use crate::sha256::sha256_hex;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

pub const APP_VERSION: &str = "2.0.0";
pub const APP_NAME: &str = "MyGiga";
pub const APP_PUBLISHER: &str = "MyGiga Project";

/// Octets binaires de `MyGiga.exe` (ou marqueur factice si `MYGIGA_PAYLOAD_REAL=0`).
pub static EMBEDDED_PAYLOAD: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/MyGiga_payload.bin"));

/// Retourne `true` uniquement lorsque `build.rs` a embarqué le vrai `target/release/MyGiga.exe`.
pub const fn is_payload_real() -> bool {
    let raw = env!("MYGIGA_PAYLOAD_REAL").as_bytes();
    raw.len() == 1 && raw[0] == b'1'
}

/// Rapport JSON exact retourné par `--verify-payload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayloadVerifyReport {
    pub payload_real: bool,
    pub payload_size_bytes: usize,
    pub payload_sha256: String,
    pub version: String,
}

pub fn verify_payload_report() -> PayloadVerifyReport {
    PayloadVerifyReport {
        payload_real: is_payload_real(),
        payload_size_bytes: EMBEDDED_PAYLOAD.len(),
        payload_sha256: sha256_hex(EMBEDDED_PAYLOAD),
        version: APP_VERSION.to_string(),
    }
}

/// Refuse toute installation ou empaquetage de production tant que `MYGIGA_PAYLOAD_REAL != "1"`.
pub fn validate_production_payload(payload_real_flag: bool, payload_bytes: &[u8]) -> Result<()> {
    if !payload_real_flag {
        bail!(
            "Charge utile MyGiga.exe non embarquée (MYGIGA_PAYLOAD_REAL=0). \
             Refus de l'installation de production : compilez d'abord target\\release\\MyGiga.exe."
        );
    }
    if payload_bytes.len() < 4096 || &payload_bytes[0..2] != b"MZ" {
        bail!(
            "Charge utile MyGiga.exe invalide ({} octets, en-tête PE MZ manquant).",
            payload_bytes.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_guard_rejects_placeholder_payload() {
        let err = validate_production_payload(false, b"MYGIGA_PLACEHOLDER")
            .expect_err("La garde doit refuser MYGIGA_PAYLOAD_REAL=0");
        assert!(err.to_string().contains("MYGIGA_PAYLOAD_REAL=0"));
    }

    #[test]
    fn production_guard_rejects_non_pe_bytes_even_when_flagged_real() {
        let fake = vec![0u8; 8192];
        let err = validate_production_payload(true, &fake)
            .expect_err("La garde doit vérifier l'en-tête PE MZ");
        assert!(err.to_string().contains("MZ"));
    }

    #[test]
    fn production_guard_accepts_valid_pe_payload() {
        let mut fake_pe = vec![0u8; 8192];
        fake_pe[0] = b'M';
        fake_pe[1] = b'Z';
        validate_production_payload(true, &fake_pe).expect("En-tête MZ valide accepté");
    }

    #[test]
    fn verify_payload_report_serializes_required_fields() {
        let report = verify_payload_report();
        assert_eq!(report.version, "2.0.0");
        assert_eq!(report.payload_sha256.len(), 64);
        let json = serde_json::to_string(&report).expect("JSON valide");
        assert!(json.contains("\"payload_real\":"));
        assert!(json.contains("\"payload_size_bytes\":"));
        assert!(json.contains("\"payload_sha256\":"));
        assert!(json.contains("\"version\":\"2.0.0\""));
    }
}
