//! Pure-Rust Ed25519 **Minisign** signature verification and zero-disk in-memory signing.
//!
//! Owns detached `.minisig` / Base64 `.sig` verification against the built-in trust anchor
//! (`481DFBE96ADEDA3F` / `RWQ/2t5q6fsdSPNaaDUO+hdLt9GqzAJ0o+IBqDOPJ3rOyfEImkKcZy4d`) or external
//! public keys (2-line `minisign.pub`, raw 1-line `RW...`, or Base64-wrapped `dW50cnVzdGVk...`),
//! and `--sign-minisig --seckey-stdin` in-memory signing with volatile secret buffer zeroization.

use anyhow::{anyhow, bail, Context, Result};
use ct_codecs::{Base64, Decoder};
use minisign::{PublicKey, PublicKeyBox, SecretKey, SecretKeyBox, SignatureBox};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

/// Official MyGiga Minisign Ed25519 Key ID (`481DFBE96ADEDA3F`).
#[cfg(test)]
pub const OFFICIAL_MINISIGN_KEY_ID: &str = "481DFBE96ADEDA3F";

/// Official MyGiga Minisign Ed25519 public key (1-line Base64).
#[cfg(test)]
pub const OFFICIAL_MINISIGN_PUBKEY_RW: &str =
    "RWQ/2t5q6fsdSPNaaDUO+hdLt9GqzAJ0o+IBqDOPJ3rOyfEImkKcZy4d";

/// Official MyGiga Base64-wrapped 2-line `minisign.pub` trust anchor.
#[cfg(test)]
pub const MYGIGA_MINISIGN_PUBKEY_B64: &str =
    "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQ4MURGQkU5NkFERURBM0YKUldRLzJ0NXE2ZnNkU1BOYWFEVU8raGRMdDlHcXpBSjBvK0lCcURPUEozck95ZkVJbWtLY1p5NGQK";

/// Compile-time override from root `minisign.pub` if present, falling back to `OFFICIAL_MINISIGN_PUBKEY_RW`.
#[cfg(test)]
pub const DEFAULT_EMBEDDED_PUBKEY: &str = match option_env!("MYGIGA_MINISIGN_PUBKEY") {
    Some(pk) => pk,
    None => OFFICIAL_MINISIGN_PUBKEY_RW,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinisigVerifyReport {
    pub verified: bool,
    pub file: String,
    pub signature_file: String,
    pub public_key_base64: String,
    pub key_id_hex: String,
    pub trusted_comment: String,
    pub untrusted_comment: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinisigKeygenReport {
    pub encrypted: bool,
    pub key_id_hex: String,
    pub public_key_base64: String,
    pub public_key_box: String,
    pub public_key_file: Option<String>,
    pub secret_key_file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinisigSignReport {
    pub signed: bool,
    pub verified_roundtrip: bool,
    pub file: String,
    pub signature_file: String,
    pub public_key_file: Option<String>,
    pub public_key_base64: String,
    pub key_id_hex: String,
    pub trusted_comment: String,
}

fn format_keynum_hex(keynum: &[u8]) -> String {
    if keynum.len() == 8 {
        let id = u64::from_le_bytes(keynum.try_into().unwrap_or([0u8; 8]));
        format!("{id:016X}")
    } else {
        keynum.iter().map(|b| format!("{b:02X}")).collect()
    }
}

fn try_decode_base64_utf8(input: &str) -> Option<String> {
    let compact: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return None;
    }
    let decoded = Base64::decode_to_vec(&compact, None).ok()?;
    String::from_utf8(decoded).ok()
}

/// Loads a Minisign public key from a `.pub` path or inline string supporting all 3 encodings:
/// 1. 2-line `minisign.pub` starting with `untrusted comment:`
/// 2. Raw 1-line Base64 public key (`RWQ/...` / `RWS...`)
/// 3. Base64-wrapped `minisign.pub` (`dW50cnVzdGVk...`)
pub fn load_public_key(spec_or_path: &str) -> Result<PublicKey> {
    let trimmed = spec_or_path.trim();
    if trimmed.is_empty() {
        bail!("Clé publique Minisign vide.");
    }

    let candidate_path = Path::new(trimmed);
    if candidate_path.is_file() {
        let raw = fs::read_to_string(candidate_path).with_context(|| {
            format!(
                "Impossible de lire le fichier de clé publique {}",
                candidate_path.display()
            )
        })?;
        return parse_public_key_text(&raw);
    }

    parse_public_key_text(trimmed)
}

pub fn parse_public_key_text(raw: &str) -> Result<PublicKey> {
    let clean = raw.trim().trim_start_matches('\u{feff}');
    if clean.is_empty() {
        bail!("Clé publique Minisign vide.");
    }

    // Format 1: 2-line minisign.pub ("untrusted comment:...\nRW...")
    if clean.contains("untrusted comment:") {
        let normalized = clean
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let pk_box = PublicKeyBox::from_string(&normalized)
            .map_err(|e| anyhow!("Format PublicKeyBox Minisign invalide : {e}"))?;
        return pk_box
            .into_public_key()
            .map_err(|e| anyhow!("Décodage PublicKeyBox Minisign échoué : {e}"));
    }

    // Format 3: Base64-wrapped full minisign.pub ("dW50cnVzdGVk...")
    if !clean.starts_with("RW") {
        if let Some(unwrapped) = try_decode_base64_utf8(clean) {
            if unwrapped.contains("untrusted comment:") || unwrapped.trim_start().starts_with("RW")
            {
                return parse_public_key_text(&unwrapped);
            }
        }
    }

    // Format 2: Single-line raw Base64 ("RWQ/..." / "RWS...")
    let b64_line = clean
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("RW"))
        .unwrap_or(clean);

    PublicKey::from_base64(b64_line)
        .map_err(|e| anyhow!("Clé publique Minisign base64 invalide : {e}"))
}

fn load_signature_box_flexible(sig_path: &Path) -> Result<SignatureBox> {
    let raw = fs::read_to_string(sig_path)
        .with_context(|| format!("Impossible de lire la signature {}", sig_path.display()))?;
    let clean = raw.trim().trim_start_matches('\u{feff}');

    if clean.contains("untrusted comment:") {
        let normalized = clean
            .lines()
            .map(|l| l.trim_end_matches('\r'))
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        return SignatureBox::from_string(&normalized)
            .map_err(|e| anyhow!("Format SignatureBox Minisign invalide : {e}"));
    }

    if let Some(unwrapped) = try_decode_base64_utf8(clean) {
        if unwrapped.contains("untrusted comment:") {
            let normalized = unwrapped
                .lines()
                .map(|l| l.trim_end_matches('\r'))
                .filter(|l| !l.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            return SignatureBox::from_string(&normalized)
                .map_err(|e| anyhow!("Format SignatureBox Base64 invalide : {e}"));
        }
    }

    SignatureBox::from_file(sig_path).map_err(|e| {
        anyhow!(
            "Lecture de la signature {} échouée : {e}",
            sig_path.display()
        )
    })
}

/// Decodes an encrypted or unencrypted Minisign secret key strictly in memory without TTY prompts.
pub fn decode_secret_key_in_memory(
    raw_secret_text: &str,
    passphrase: Option<&str>,
) -> Result<SecretKey> {
    let clean = raw_secret_text.trim().trim_start_matches('\u{feff}');
    if clean.is_empty() {
        bail!("Aucune clé secrète Minisign reçue sur l'entrée standard (stdin vide).");
    }

    // Support Base64-wrapped 2-line secret key box as well if passed
    let effective = if !clean.contains("untrusted comment:") && !clean.starts_with("RW") {
        try_decode_base64_utf8(clean).unwrap_or_else(|| clean.to_string())
    } else {
        clean.to_string()
    };

    let lines: Vec<&str> = effective
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();

    let box_str = if lines.len() >= 2 && lines[0].starts_with("untrusted comment:") {
        format!("{}\n{}\n", lines[0], lines[1])
    } else if lines.len() == 1 {
        format!("untrusted comment: minisign secret key\n{}\n", lines[0])
    } else if let Some(rw_line) = lines.iter().find(|l| l.starts_with("RW")) {
        format!("untrusted comment: minisign secret key\n{rw_line}\n")
    } else {
        bail!("Format de clé secrète Minisign non reconnu.");
    };

    if passphrase.map(str::is_empty).unwrap_or(true) {
        let sk_box = SecretKeyBox::from_string(&box_str)
            .map_err(|_| anyhow!("Enveloppe de clé secrète Minisign invalide."))?;
        if let Ok(unenc) = sk_box.into_unencrypted_secret_key() {
            return Ok(unenc);
        }
    }

    if let Some(pw) = passphrase {
        if !pw.is_empty() {
            let sk_box_unenc = SecretKeyBox::from_string(&box_str)
                .map_err(|_| anyhow!("Enveloppe de clé secrète Minisign invalide."))?;
            if let Ok(unenc) = sk_box_unenc.into_unencrypted_secret_key() {
                return Ok(unenc);
            }

            let sk_box = SecretKeyBox::from_string(&box_str)
                .map_err(|_| anyhow!("Enveloppe de clé secrète Minisign invalide."))?;
            return sk_box
                .into_secret_key(Some(pw.to_string()))
                .map_err(|_| {
                    anyhow!(
                        "Échec du déchiffrement de la clé secrète Minisign (phrase de passe incorrecte ou clé corrompue)."
                    )
                });
        }
    }

    bail!(
        "La clé secrète Minisign est chiffrée par mot de passe : spécifiez --passphrase-env <NOM_VAR>."
    )
}

/// Cryptographically verifies `<file>` against `<file>.minisig` (or `.sig` / `sig_override`) and `pubkey_spec`.
pub fn verify_minisig_file(
    file_path: &Path,
    sig_override: Option<&Path>,
    pubkey_spec: &str,
) -> Result<MinisigVerifyReport> {
    if !file_path.is_file() {
        bail!("Fichier à vérifier introuvable : {}", file_path.display());
    }
    let default_minisig = PathBuf::from(format!("{}.minisig", file_path.display()));
    let fallback_sig = PathBuf::from(format!("{}.sig", file_path.display()));
    let sig_path: &Path = if let Some(ov) = sig_override {
        ov
    } else if default_minisig.is_file() || !fallback_sig.is_file() {
        &default_minisig
    } else {
        &fallback_sig
    };

    if !sig_path.is_file() {
        bail!(
            "Fichier de signature Minisign introuvable : {}",
            sig_path.display()
        );
    }

    let pk = load_public_key(pubkey_spec)?;
    let sig_box = load_signature_box_flexible(sig_path)?;

    let data_file = File::open(file_path)
        .with_context(|| format!("Impossible d'ouvrir {}", file_path.display()))?;

    minisign::verify(&pk, &sig_box, data_file, true, false, false).map_err(|e| {
        anyhow!(
            "Échec de la vérification cryptographique Minisign pour {} : {e}",
            file_path.display()
        )
    })?;

    let trusted_comment = sig_box.trusted_comment().unwrap_or_default();
    let untrusted_comment = sig_box.untrusted_comment().unwrap_or_default();

    Ok(MinisigVerifyReport {
        verified: true,
        file: file_path.to_string_lossy().into_owned(),
        signature_file: sig_path.to_string_lossy().into_owned(),
        public_key_base64: pk.to_base64(),
        key_id_hex: format_keynum_hex(pk.keynum()),
        trusted_comment,
        untrusted_comment,
    })
}

/// Signs `<file>` strictly in memory from stdin key material, writes `<file>.minisig`,
/// optionally emits `minisign.pub`, and immediately verifies the detached signature.
pub fn sign_minisig_file_in_memory(
    file_path: &Path,
    raw_secret_text: &str,
    passphrase: Option<&str>,
    trusted_comment: Option<&str>,
    untrusted_comment: Option<&str>,
    sig_out: Option<&Path>,
    pubkey_out: Option<&Path>,
) -> Result<MinisigSignReport> {
    if !file_path.is_file() {
        bail!("Fichier à signer introuvable : {}", file_path.display());
    }

    let sk = decode_secret_key_in_memory(raw_secret_text, passphrase)?;
    let pk = PublicKey::from_secret_key(&sk).map_err(|e| {
        anyhow!("Impossible de dériver la clé publique depuis la clé secrète : {e}")
    })?;

    let data_file = File::open(file_path)
        .with_context(|| format!("Impossible d'ouvrir {}", file_path.display()))?;

    let default_untrusted = format!(
        "signature minisign MyGiga ({})",
        file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("MyGiga")
    );
    let sig_box = minisign::sign(
        Some(&pk),
        &sk,
        data_file,
        trusted_comment,
        Some(untrusted_comment.unwrap_or(&default_untrusted)),
    )
    .map_err(|e| anyhow!("Échec de la signature Minisign : {e}"))?;

    let resolved_trusted = sig_box.trusted_comment().unwrap_or_default();
    let default_sig_path = PathBuf::from(format!("{}.minisig", file_path.display()));
    let target_sig_path = sig_out.unwrap_or(&default_sig_path);

    if let Some(parent) = target_sig_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(target_sig_path, sig_box.to_bytes()).with_context(|| {
        format!(
            "Impossible d'écrire la signature {}",
            target_sig_path.display()
        )
    })?;

    let mut written_pubkey_file = None;
    if let Some(pk_path) = pubkey_out {
        if let Some(parent) = pk_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let pk_box = pk
            .to_box()
            .map_err(|e| anyhow!("Sérialisation PublicKeyBox échouée : {e}"))?;
        fs::write(pk_path, pk_box.to_bytes())
            .with_context(|| format!("Impossible d'écrire {}", pk_path.display()))?;
        written_pubkey_file = Some(pk_path.to_string_lossy().into_owned());
    }

    let verify_rep = verify_minisig_file(file_path, Some(target_sig_path), &pk.to_base64())?;

    Ok(MinisigSignReport {
        signed: true,
        verified_roundtrip: verify_rep.verified,
        file: file_path.to_string_lossy().into_owned(),
        signature_file: target_sig_path.to_string_lossy().into_owned(),
        public_key_file: written_pubkey_file,
        public_key_base64: pk.to_base64(),
        key_id_hex: format_keynum_hex(pk.keynum()),
        trusted_comment: resolved_trusted,
    })
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelfSignatureStatus {
    Verified { key_id_hex: String },
    Invalid(String),
    NotPresent,
}

/// Automatically checks `<exe>.minisig` (or `<exe>.sig`) against adjacent `minisign.pub`
/// and the built-in trust anchor (`481DFBE96ADEDA3F`).
#[cfg(test)]
pub fn probe_self_minisig_status(exe_path: &Path) -> SelfSignatureStatus {
    let minisig_path = PathBuf::from(format!("{}.minisig", exe_path.display()));
    let sig_alt_path = PathBuf::from(format!("{}.sig", exe_path.display()));
    let sig_path = if minisig_path.is_file() {
        minisig_path
    } else if sig_alt_path.is_file() {
        sig_alt_path
    } else {
        return SelfSignatureStatus::NotPresent;
    };

    let mut candidate_pubkeys: Vec<String> = Vec::new();
    if let Some(dir) = exe_path.parent() {
        let local_pub = dir.join("minisign.pub");
        if local_pub.is_file() {
            candidate_pubkeys.push(local_pub.to_string_lossy().into_owned());
        }
        if let Some(parent) = dir.parent() {
            let parent_pub = parent.join("minisign.pub");
            if parent_pub.is_file() {
                candidate_pubkeys.push(parent_pub.to_string_lossy().into_owned());
            }
        }
    }
    if !DEFAULT_EMBEDDED_PUBKEY.trim().is_empty() {
        candidate_pubkeys.push(DEFAULT_EMBEDDED_PUBKEY.trim().to_string());
    }
    candidate_pubkeys.push(MYGIGA_MINISIGN_PUBKEY_B64.to_string());

    let mut last_err = String::new();
    for pk_spec in &candidate_pubkeys {
        match verify_minisig_file(exe_path, Some(&sig_path), pk_spec) {
            Ok(rep) => {
                return SelfSignatureStatus::Verified {
                    key_id_hex: rep.key_id_hex,
                };
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }

    SelfSignatureStatus::Invalid(last_err)
}

/// Generates a new Ed25519 Minisign keypair (`PublicKeyBox`, `SecretKeyBox` ASCII strings),
/// optionally writing them to explicit output paths (`--keygen-minisig`).
pub fn generate_keypair_strings(
    passphrase: Option<&str>,
) -> Result<(String, String, String, String)> {
    let minisign::KeyPair { pk, sk } = match passphrase {
        Some(pw) if !pw.is_empty() => {
            minisign::KeyPair::generate_encrypted_keypair(Some(pw.to_string()))
                .map_err(|e| anyhow!("Génération de paire de clés chiffrée échouée : {e}"))?
        }
        _ => minisign::KeyPair::generate_unencrypted_keypair()
            .map_err(|e| anyhow!("Génération de paire de clés non chiffrée échouée : {e}"))?,
    };

    let key_id_hex = format_keynum_hex(pk.keynum());
    let pub_b64 = pk.to_base64();
    let pk_str = pk
        .to_box()
        .map_err(|e| anyhow!("pk.to_box: {e}"))?
        .into_string();
    let sk_str = sk
        .to_box(Some(&format!("minisign secret key: {key_id_hex}")))
        .map_err(|e| anyhow!("sk.to_box: {e}"))?
        .into_string();
    Ok((pk_str, sk_str, pub_b64, key_id_hex))
}

pub fn execute_keygen_minisig(
    pubkey_out: Option<&Path>,
    seckey_out: Option<&Path>,
    passphrase: Option<&str>,
) -> Result<MinisigKeygenReport> {
    let encrypted = passphrase.map(|p| !p.is_empty()).unwrap_or(false);
    let (pk_box, mut sk_box, pub_b64, key_id_hex) = generate_keypair_strings(passphrase)?;

    let mut written_pub = None;
    if let Some(p) = pubkey_out {
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(p, pk_box.as_bytes())
            .with_context(|| format!("Impossible d'écrire {}", p.display()))?;
        written_pub = Some(p.to_string_lossy().into_owned());
    }

    let mut written_sec = None;
    if let Some(s) = seckey_out {
        if let Some(parent) = s.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(s, sk_box.as_bytes())
            .with_context(|| format!("Impossible d'écrire {}", s.display()))?;
        written_sec = Some(s.to_string_lossy().into_owned());
    }

    unsafe {
        for b in sk_box.as_bytes_mut() {
            core::ptr::write_volatile(b, 0);
        }
    }

    Ok(MinisigKeygenReport {
        encrypted,
        key_id_hex,
        public_key_base64: pub_b64,
        public_key_box: pk_box,
        public_key_file: written_pub,
        secret_key_file: written_sec,
    })
}

#[cfg(test)]
pub fn generate_ephemeral_keypair_strings(passphrase: Option<&str>) -> Result<(String, String)> {
    let (pk, sk, _, _) = generate_keypair_strings(passphrase)?;
    Ok((pk, sk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_trust_anchor_481dfbe96adeda3f_parses_in_all_three_encodings() {
        // 1. Raw 1-line RW... Base64
        let pk1 = parse_public_key_text(OFFICIAL_MINISIGN_PUBKEY_RW).unwrap();
        assert_eq!(format_keynum_hex(pk1.keynum()), OFFICIAL_MINISIGN_KEY_ID);

        // 2. 2-line minisign.pub ASCII box
        let two_line = format!(
            "untrusted comment: minisign public key: {OFFICIAL_MINISIGN_KEY_ID}\n{OFFICIAL_MINISIGN_PUBKEY_RW}\n"
        );
        let pk2 = parse_public_key_text(&two_line).unwrap();
        assert_eq!(format_keynum_hex(pk2.keynum()), OFFICIAL_MINISIGN_KEY_ID);
        assert_eq!(pk1.to_base64(), pk2.to_base64());

        // 3. Base64-wrapped full minisign.pub
        let pk3 = parse_public_key_text(MYGIGA_MINISIGN_PUBKEY_B64).unwrap();
        assert_eq!(format_keynum_hex(pk3.keynum()), OFFICIAL_MINISIGN_KEY_ID);
        assert_eq!(pk1.to_base64(), pk3.to_base64());
    }

    #[test]
    fn ephemeral_unencrypted_minisign_roundtrip_and_tamper_detection() {
        let tmp_dir =
            std::env::temp_dir().join(format!("mygiga_minisig_test_unenc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let payload_path = tmp_dir.join("MyGiga-Test.bin");
        let pub_path = tmp_dir.join("minisign.pub");
        fs::write(
            &payload_path,
            b"MyGiga Gigabyte Gaming A16 Signed Binary Test",
        )
        .unwrap();

        let (_pk_box_str, sk_box_str) = generate_ephemeral_keypair_strings(None).unwrap();

        let sign_rep = sign_minisig_file_in_memory(
            &payload_path,
            &sk_box_str,
            None,
            Some("release:MyGiga-2.0.0"),
            Some("untrusted:test"),
            None,
            Some(&pub_path),
        )
        .expect("Signature Minisign non chiffrée réussie");

        assert!(sign_rep.signed);
        assert!(sign_rep.verified_roundtrip);
        assert_eq!(sign_rep.trusted_comment, "release:MyGiga-2.0.0");
        assert!(pub_path.is_file());

        let ver_from_file =
            verify_minisig_file(&payload_path, None, &pub_path.to_string_lossy()).unwrap();
        assert!(ver_from_file.verified);

        let ver_from_b64 =
            verify_minisig_file(&payload_path, None, &sign_rep.public_key_base64).unwrap();
        assert!(ver_from_b64.verified);
        assert_eq!(ver_from_b64.key_id_hex, sign_rep.key_id_hex);

        assert_eq!(
            probe_self_minisig_status(&payload_path),
            SelfSignatureStatus::Verified {
                key_id_hex: sign_rep.key_id_hex.clone()
            }
        );

        fs::write(
            &payload_path,
            b"MyGiga Gigabyte Gaming A16 TAMPERED Binary Test",
        )
        .unwrap();
        assert!(verify_minisig_file(&payload_path, None, &sign_rep.public_key_base64).is_err());

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn ephemeral_encrypted_single_line_seckey_roundtrip() {
        let tmp_dir =
            std::env::temp_dir().join(format!("mygiga_minisig_test_enc_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let payload_path = tmp_dir.join("MyGiga-Enc.bin");
        fs::write(&payload_path, vec![0x42u8; 4096]).unwrap();

        let test_pw = "TestOnlyEphemeralPassphrase_NotReal!";
        let (_pk_str, sk_box_str) = generate_ephemeral_keypair_strings(Some(test_pw)).unwrap();

        let raw_rw_line = sk_box_str.lines().nth(1).expect("Ligne RW présente").trim();

        assert!(sign_minisig_file_in_memory(
            &payload_path,
            raw_rw_line,
            None,
            Some("v2.0.0"),
            None,
            None,
            None,
        )
        .is_err());

        let rep = sign_minisig_file_in_memory(
            &payload_path,
            raw_rw_line,
            Some(test_pw),
            Some("trusted:MyGiga-2.0.0-GA6CVH"),
            None,
            None,
            None,
        )
        .expect("Signature avec clé chiffrée 1-ligne réussie");
        assert!(rep.verified_roundtrip);

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
