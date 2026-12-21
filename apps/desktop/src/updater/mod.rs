//! Zero-Trust Auto-Updater cryptographic trust anchor, strict `cdn.seaow.com` HTTPS URL pinning,
//! `latest.json` manifest schema, SemVer comparison, and SHA-256 helpers for `MyGiga`.

pub mod acl;
pub mod client;
pub mod companion;
pub mod controller;
pub mod postpone;
pub mod shadow;
#[cfg(test)]
mod tests;

use crate::i18n::{tr, Language};
use base64::Engine as _;
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Default dedicated `MyGiga` Minisign Ed25519 public key Key ID (`A16C7B9E4D2F8051`).
pub const DEFAULT_MYGIGA_UPDATER_KEY_ID: &str = "A16C7B9E4D2F8051";

/// Default dedicated `MyGiga` Base64-encoded Minisign Ed25519 public key box.
///
/// Override at compile time via `MYGIGA_UPDATER_PUBKEY_B64` (or `MYGIGA_MINISIGN_PUBKEY`) to
/// inject the production public key generated on the Zero-Trust `workspace` oracle
/// (`seaowsign mygiga`). Never commit any private `.key` file to the repository.
pub const DEFAULT_MYGIGA_UPDATER_PUBKEY_B64: &str =
    "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEExNkM3QjlFNEQyRjgwNTEKUldSUmdDOU5ubnRzb2JJcVhobkNnQWl2MFVqaExDUGo4dGFHczMzQnN1a0JZMHl5bDNyK0gwVTcK";

/// Compile-time Base64-encoded Minisign Ed25519 public key dedicated to `MyGiga`.
pub const MYGIGA_UPDATER_PUBKEY_B64: &str = match option_env!("MYGIGA_UPDATER_PUBKEY_B64") {
    Some(v) => v,
    None => match option_env!("MYGIGA_MINISIGN_PUBKEY") {
        Some(v) => v,
        None => DEFAULT_MYGIGA_UPDATER_PUBKEY_B64,
    },
};

/// Pinned CDN hostname for all `MyGiga` update manifests and binaries.
pub const PINNED_UPDATE_HOST: &str = "cdn.seaow.com";

/// Required strict URL path prefix for all `MyGiga` update manifests and binaries.
pub const PINNED_UPDATE_PATH_PREFIX: &str = "/updates/mygiga/";

/// Native Windows x86_64 target identifier inside `latest.json` `platforms`.
pub const TARGET_PLATFORM_KEY: &str = "windows-x86_64";

/// Update distribution channels isolated both on CDN (`/updates/mygiga/<channel>/`) and inside
/// `%ProgramData%\Seaow\MyGiga[\ PTB|\ Canary]\`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ReleaseChannel {
    #[default]
    Release,
    Ptb,
    Canary,
}

impl ReleaseChannel {
    pub const fn as_slug(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Ptb => "ptb",
            Self::Canary => "canary",
        }
    }

    pub const fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Release => tr(lang, "Stable", "Stable"),
            Self::Ptb => "PTB",
            Self::Canary => "Canary",
        }
    }

    pub const fn program_data_dir_name(self) -> &'static str {
        match self {
            Self::Release => "MyGiga",
            Self::Ptb => "MyGiga PTB",
            Self::Canary => "MyGiga Canary",
        }
    }

    pub fn parse_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "release" | "stable" | "prod" => Some(Self::Release),
            "ptb" | "beta" => Some(Self::Ptb),
            "canary" | "nightly" => Some(Self::Canary),
            _ => None,
        }
    }

    /// Resolves the active update channel from `MYGIGA_UPDATE_CHANNEL` / `SEAOW_CHANNEL`
    /// environment variables or falls back to `configured` (`Release` by default).
    pub fn resolve_active(configured: Self) -> Self {
        for var_name in ["MYGIGA_UPDATE_CHANNEL", "SEAOW_CHANNEL"] {
            if let Ok(val) = std::env::var(var_name) {
                if let Some(ch) = Self::parse_slug(&val) {
                    return ch;
                }
            }
        }
        configured
    }

    pub fn manifest_url(self) -> String {
        format!(
            "https://{PINNED_UPDATE_HOST}{PINNED_UPDATE_PATH_PREFIX}{}/latest.json",
            self.as_slug()
        )
    }
}

/// Structured updater error preserving machine-readable security codes (`update_unpinned_host`)
/// alongside user-readable French diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    UnpinnedHost(String),
    TransientNetwork(String),
    HttpStatus { code: u32, message: String },
    InvalidManifest(String),
    InvalidSignature(String),
    UntrustedAcl(String),
    Io(String),
}

impl UpdateError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnpinnedHost(_) => "update_unpinned_host",
            Self::TransientNetwork(_) => "update_network_transient",
            Self::HttpStatus { .. } => "update_http_status",
            Self::InvalidManifest(_) => "update_invalid_manifest",
            Self::InvalidSignature(_) => "update_invalid_signature",
            Self::UntrustedAcl(_) => "update_untrusted_acl",
            Self::Io(_) => "update_io_error",
        }
    }

    pub fn error_kind(&self) -> &'static str {
        match self {
            Self::UnpinnedHost(_) => "unpinned_host",
            Self::TransientNetwork(_) => "transient_network",
            Self::HttpStatus { .. } => "http_status",
            Self::InvalidManifest(_) => "invalid_manifest",
            Self::InvalidSignature(_) => "invalid_signature",
            Self::UntrustedAcl(_) => "untrusted_acl",
            Self::Io(_) => "io",
        }
    }

    pub fn http_status(&self) -> Option<u16> {
        match self {
            Self::HttpStatus { code, .. } => u16::try_from(*code).ok(),
            _ => None,
        }
    }

    pub fn detail(&self) -> Option<String> {
        match self {
            Self::UnpinnedHost(d)
            | Self::TransientNetwork(d)
            | Self::InvalidManifest(d)
            | Self::InvalidSignature(d)
            | Self::UntrustedAcl(d)
            | Self::Io(d) => Some(d.clone()),
            Self::HttpStatus { message, .. } => Some(message.clone()),
        }
    }

    pub fn is_transient(&self) -> bool {
        match self {
            Self::TransientNetwork(_) => true,
            Self::HttpStatus { code, .. } => matches!(*code, 502..=504),
            _ => false,
        }
    }

    pub fn message(&self, lang: Language) -> String {
        match (lang, self) {
            (Language::En, Self::UnpinnedHost(detail)) => {
                format!("Update URL rejected (update_unpinned_host): {detail}")
            }
            (Language::En, Self::TransientNetwork(msg)) => {
                format!("Network temporarily unavailable: {msg}")
            }
            (Language::En, Self::HttpStatus { code, message }) => {
                format!("CDN server returned HTTP {code} ({message})")
            }
            (Language::En, Self::InvalidManifest(msg)) => {
                format!("Invalid update manifest: {msg}")
            }
            (Language::En, Self::InvalidSignature(msg)) => {
                format!("Minisign cryptographic signature rejected: {msg}")
            }
            (Language::En, Self::UntrustedAcl(msg)) => {
                format!("Privilege-escalation ACL protection failed: {msg}")
            }
            (Language::En, Self::Io(msg)) => format!("System I/O error during update: {msg}"),
            (Language::Fr, Self::UnpinnedHost(detail)) => {
                format!("URL de mise à jour refusée (update_unpinned_host) : {detail}")
            }
            (Language::Fr, Self::TransientNetwork(msg)) => {
                format!("Réseau temporairement indisponible : {msg}")
            }
            (Language::Fr, Self::HttpStatus { code, message }) => {
                format!("Le serveur CDN a répondu HTTP {code} ({message})")
            }
            (Language::Fr, Self::InvalidManifest(msg)) => {
                format!("Manifeste de mise à jour invalide : {msg}")
            }
            (Language::Fr, Self::InvalidSignature(msg)) => {
                format!("Signature cryptographique Minisign refusée : {msg}")
            }
            (Language::Fr, Self::UntrustedAcl(msg)) => {
                format!("Protection anti-élévation de privilèges (ACL) : {msg}")
            }
            (Language::Fr, Self::Io(msg)) => {
                format!("Erreur système lors de la mise à jour : {msg}")
            }
        }
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code(), self.message(Language::En))
    }
}

impl std::error::Error for UpdateError {}

/// Validated HTTPS URL pinned exclusively to `https://cdn.seaow.com/updates/mygiga/...` on implicit port `443`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedHttpsUrl {
    pub host: String,
    pub path_and_query: String,
}

/// Strictly validates that `raw_url` satisfies all 5 Zero-Trust CDN pinning rules:
/// 1. Exact `https` scheme
/// 2. Exact `cdn.seaow.com` hostname (case-insensitive ASCII)
/// 3. No explicit `:port` (`port == None`, implicit `443` only)
/// 4. Empty `username` and `password == None` (no `@` credentials in authority)
/// 5. Path starting strictly with `/updates/mygiga/` with zero path-traversal or encoding tricks
pub fn is_pinned_update_url(raw_url: &str) -> Result<PinnedHttpsUrl, UpdateError> {
    if raw_url.is_empty()
        || raw_url != raw_url.trim()
        || raw_url.bytes().any(|b| b <= 0x1F || b == 0x7F)
        || raw_url.contains('\\')
        || raw_url.contains('#')
    {
        return Err(UpdateError::UnpinnedHost(
            "caractères interdits ou fragment dans l'URL".to_string(),
        ));
    }

    let Some((scheme, rest)) = raw_url.split_once("://") else {
        return Err(UpdateError::UnpinnedHost("schéma URL manquant".to_string()));
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(UpdateError::UnpinnedHost(format!(
            "schéma '{scheme}' interdit (https requis)"
        )));
    }

    let Some(slash_idx) = rest.find('/') else {
        return Err(UpdateError::UnpinnedHost(
            "chemin /updates/mygiga/ manquant".to_string(),
        ));
    };
    let authority = &rest[..slash_idx];
    let path_and_query = &rest[slash_idx..];

    if authority.is_empty()
        || authority.contains('@')
        || authority.contains(':')
        || authority.contains('?')
    {
        return Err(UpdateError::UnpinnedHost(
            "identifiants ou port explicite interdits".to_string(),
        ));
    }

    if !authority.eq_ignore_ascii_case(PINNED_UPDATE_HOST) {
        return Err(UpdateError::UnpinnedHost(format!(
            "hôte '{authority}' non autorisé"
        )));
    }

    let (path, query_opt) = match path_and_query.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path_and_query, None),
    };

    if !path.starts_with(PINNED_UPDATE_PATH_PREFIX)
        || path.len() <= PINNED_UPDATE_PATH_PREFIX.len()
        || path.contains("//")
        || path.contains('%')
    {
        return Err(UpdateError::UnpinnedHost(format!(
            "chemin '{path}' hors de {PINNED_UPDATE_PATH_PREFIX}"
        )));
    }

    let rel = &path[PINNED_UPDATE_PATH_PREFIX.len()..];
    if rel.ends_with('/') {
        return Err(UpdateError::UnpinnedHost(
            "le chemin doit pointer vers un fichier explicite".to_string(),
        ));
    }
    for seg in rel.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || !seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return Err(UpdateError::UnpinnedHost(format!(
                "segment de chemin invalide '{seg}'"
            )));
        }
    }

    if let Some(q) = query_opt {
        if q.is_empty()
            || q.contains("..")
            || !q
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'=' | b'&' | b'_' | b'-' | b'.'))
        {
            return Err(UpdateError::UnpinnedHost(
                "paramètres de requête invalides".to_string(),
            ));
        }
    }

    Ok(PinnedHttpsUrl {
        host: PINNED_UPDATE_HOST.to_string(),
        path_and_query: path_and_query.to_string(),
    })
}

/// Strict `(major, minor, patch)` semantic version parser and comparator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ParsedSemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl ParsedSemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
        let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed).trim();
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }

    pub fn current_compiled() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self {
            major: 2,
            minor: 0,
            patch: 0,
        })
    }
}

impl fmt::Display for ParsedSemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Platform artifact descriptor inside `latest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformArtifact {
    pub signature: String,
    pub url: String,
}

/// Remote `latest.json` manifest served from `https://cdn.seaow.com/updates/mygiga/<channel>/latest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: Option<String>,
    pub platforms: BTreeMap<String, PlatformArtifact>,
}

/// Verified update candidate returned by `update_check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvailableUpdate {
    pub version: String,
    pub notes: String,
    pub pub_date: Option<String>,
    pub url: String,
    pub signature: String,
}

/// Parses a Minisign Ed25519 public key across 2-line ASCII box, raw `RW...` Base64, or Base64-wrapped box.
pub fn parse_minisign_pubkey(input: &str) -> Option<PublicKey> {
    let trimmed = input.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(pk) = PublicKey::decode(trimmed) {
        return Some(pk);
    }
    if let Ok(pk) = PublicKey::from_base64(trimmed) {
        return Some(pk);
    }
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if let Ok(decoded_bytes) = base64::engine::general_purpose::STANDARD.decode(&compact) {
        if let Ok(decoded_str) = std::str::from_utf8(&decoded_bytes) {
            let inner = decoded_str.trim();
            if let Ok(pk) = PublicKey::decode(inner) {
                return Some(pk);
            }
            if let Ok(pk) = PublicKey::from_base64(inner) {
                return Some(pk);
            }
        }
    }
    None
}

/// Extracts the 16-hex-character Minisign Key ID (big-endian u64 representation of little-endian `keynum`)
/// directly from a Minisign public key string.
pub fn extract_minisign_pubkey_id_hex(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_start_matches('\u{feff}');
    let decoded_cow = if trimmed.contains("untrusted comment:") || trimmed.starts_with("RW") {
        trimmed.to_string()
    } else {
        let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&compact)
            .ok()?;
        String::from_utf8(bytes).ok()?
    };

    let rw_line = decoded_cow
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("RW"))
        .unwrap_or(decoded_cow.trim());
    let raw = base64::engine::general_purpose::STANDARD
        .decode(rw_line)
        .ok()?;
    if raw.len() != 42 || &raw[0..2] != b"Ed" {
        return None;
    }
    let id = u64::from_le_bytes(raw[2..10].try_into().ok()?);
    Some(format!("{id:016X}"))
}

/// Returns the active Minisign Key ID hex for `MyGiga`.
pub fn active_updater_key_id_hex() -> String {
    extract_minisign_pubkey_id_hex(MYGIGA_UPDATER_PUBKEY_B64)
        .unwrap_or_else(|| DEFAULT_MYGIGA_UPDATER_KEY_ID.to_string())
}

/// Decodes a detached `.sig` Minisign signature in either raw multi-line ASCII (`untrusted comment: ...`)
/// or standard Base64-encoded form (as stored in `latest.json` `platforms.<target>.signature`).
pub fn decode_minisign_signature(input: &str) -> Option<(Signature, String)> {
    let trimmed = input.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return None;
    }
    let normalize = |txt: &str| -> String {
        txt.lines()
            .map(|l| l.trim_end_matches('\r'))
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    };

    if trimmed.contains("untrusted comment:") {
        let norm = normalize(trimmed);
        if let Ok(sig) = Signature::decode(&norm) {
            return Some((sig, norm));
        }
    }

    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&compact) {
        if let Ok(text) = std::str::from_utf8(&bytes) {
            let norm = normalize(text.trim());
            if let Ok(sig) = Signature::decode(&norm) {
                return Some((sig, norm));
            }
        }
    }
    None
}

/// Verifies `payload` in RAM against `signature_raw_or_b64` and `pubkey_spec` using strict
/// `Ed25519` + `Blake2b-512` pre-hashed Minisign (`ED`, `allow_legacy = false`), returning the
/// canonical multi-line `.sig` ASCII box on success.
pub fn verify_minisign_bytes(
    payload: &[u8],
    signature_raw_or_b64: &str,
    pubkey_spec: &str,
) -> Result<String, UpdateError> {
    if payload.is_empty() {
        return Err(UpdateError::InvalidSignature(
            "binaire téléchargé vide".to_string(),
        ));
    }

    let pk = parse_minisign_pubkey(pubkey_spec).ok_or_else(|| {
        UpdateError::InvalidSignature("clé publique Minisign MyGiga invalide".to_string())
    })?;

    let (sig, normalized_box) =
        decode_minisign_signature(signature_raw_or_b64).ok_or_else(|| {
            UpdateError::InvalidSignature(
                "signature Minisign absente ou malformée (texte brut ou Base64 attendu)"
                    .to_string(),
            )
        })?;

    let sig_b64_line = normalized_box.lines().nth(1).map(str::trim).unwrap_or("");
    let sig_raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(sig_b64_line)
        .map_err(|_| {
            UpdateError::InvalidSignature("encodage Base64 de signature invalide".to_string())
        })?;
    if sig_raw_bytes.len() < 2 || &sig_raw_bytes[0..2] != b"ED" {
        return Err(UpdateError::InvalidSignature(
            "algorithme Minisign ED (Ed25519 + Blake2b-512 pré-haché) requis".to_string(),
        ));
    }

    pk.verify(payload, &sig, false).map_err(|e| {
        UpdateError::InvalidSignature(format!("échec de vérification Ed25519/Blake2b-512 : {e}"))
    })?;

    Ok(normalized_box)
}

/// Computes the lowercase 64-char SHA-256 hex digest of an in-memory byte slice.
#[cfg(test)]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let out = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in out {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

/// Streams a file on disk and returns its lowercase 64-char SHA-256 hex digest.
pub fn sha256_file(path: &Path) -> Result<String, UpdateError> {
    let mut file = File::open(path)
        .map_err(|e| UpdateError::Io(format!("impossible d'ouvrir {} : {e}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| {
            UpdateError::Io(format!("erreur lecture SHA-256 {} : {e}", path.display()))
        })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let out = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in out {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    Ok(s)
}
