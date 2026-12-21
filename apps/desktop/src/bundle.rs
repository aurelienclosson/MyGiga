//! Deterministic `MGPKV1` companion bundle reader and `MGPKTAIL` PE overlay extractor.
//!
//! Used by `updater::shadow` when a signed `mygiga-windows-x64.exe` update embeds companion
//! runtime files (`flutter_windows.dll`, `mygigadesktop.dll`, `data/...`) in the trailing
//! `[raw PE][MGPKV1 companion bundle][u64 len LE][b"MGPKTAIL"]` layout while keeping the outer
//! `MyGiga.exe` bytes bit-for-bit intact for Minisign `.sig` re-verification.

use anyhow::{bail, Result};

/// 8-byte magic header for deterministic `MGPKV1` companion bundles.
pub const MGPK_V1_MAGIC: &[u8; 8] = b"MGPKV1\0\0";

/// 8-byte footer magic marking a PE payload with an appended `MGPKV1` companion bundle.
pub const MGPK_TAIL_MAGIC: &[u8; 8] = b"MGPKTAIL";

/// Maximum entries permitted in a single `MGPKV1` archive to guard against corrupt headers.
const MAX_BUNDLE_ENTRIES: usize = 4096;

/// Single borrowed file entry inside a verified `MGPKV1` archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleEntry<'a> {
    pub rel_path: &'a str,
    pub data: &'a [u8],
}

/// Validates that a bundle entry path is a clean, relative POSIX-style path with zero traversal.
pub fn validate_bundle_rel_path(rel: &str) -> Result<()> {
    if rel.is_empty()
        || rel.starts_with('/')
        || rel.ends_with('/')
        || rel.contains('\\')
        || rel.contains(':')
        || rel.bytes().any(|b| b < 0x20 || b == 0x7F)
    {
        bail!("Invalid bundle entry path: '{rel}'");
    }
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            bail!("Unsafe path segment '{seg}' in bundle entry '{rel}'");
        }
    }
    Ok(())
}

/// Returns `true` when `payload` ends with the 8-byte `MGPKTAIL` footer magic and a valid
/// `u64` length pointing to an `MGPKV1` header inside `payload`.
pub fn has_mgpktail_trailer(payload: &[u8]) -> bool {
    extract_mgpktail_slice(payload).is_some()
}

/// Extracts the raw `MGPKV1` archive slice from a `[PE][MGPKV1][u64 len LE][b"MGPKTAIL"]`
/// buffer, returning `None` if `payload` does not carry a `MGPKTAIL` footer.
pub fn extract_mgpktail_slice(payload: &[u8]) -> Option<&[u8]> {
    if payload.len() < 16 {
        return None;
    }
    let tail_start = payload.len() - 8;
    if &payload[tail_start..] != MGPK_TAIL_MAGIC {
        return None;
    }
    let len_start = tail_start - 8;
    let len_bytes: [u8; 8] = payload[len_start..tail_start].try_into().ok()?;
    let archive_len = usize::try_from(u64::from_le_bytes(len_bytes)).ok()?;
    let archive_start = len_start.checked_sub(archive_len)?;
    let archive = &payload[archive_start..len_start];
    if archive.len() < MGPK_V1_MAGIC.len() || &archive[..8] != MGPK_V1_MAGIC {
        return None;
    }
    Some(archive)
}

/// Parses a `MGPKV1` archive byte slice into validated `(rel_path, data)` entries.
pub fn parse_mgpk_v1(archive: &[u8]) -> Result<Vec<BundleEntry<'_>>> {
    if archive.len() < 12 || &archive[..8] != MGPK_V1_MAGIC {
        bail!("Invalid MGPKV1 header");
    }

    let count = u32::from_le_bytes(archive[8..12].try_into()?) as usize;
    if count > MAX_BUNDLE_ENTRIES {
        bail!("MGPKV1 entry count {count} exceeds limit {MAX_BUNDLE_ENTRIES}");
    }

    let mut pos = 12usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        if pos + 4 > archive.len() {
            bail!("Truncated MGPKV1 path length");
        }
        let path_len = u32::from_le_bytes(archive[pos..pos + 4].try_into()?) as usize;
        pos += 4;
        if path_len == 0 || pos + path_len > archive.len() {
            bail!("Invalid MGPKV1 path length {path_len}");
        }
        let rel_path = std::str::from_utf8(&archive[pos..pos + path_len])?;
        validate_bundle_rel_path(rel_path)?;
        pos += path_len;

        if pos + 8 > archive.len() {
            bail!("Truncated MGPKV1 data length");
        }
        let data_len = usize::try_from(u64::from_le_bytes(archive[pos..pos + 8].try_into()?))?;
        pos += 8;
        if pos + data_len > archive.len() {
            bail!("Truncated MGPKV1 data payload for '{rel_path}'");
        }
        let data = &archive[pos..pos + data_len];
        pos += data_len;
        entries.push(BundleEntry { rel_path, data });
    }

    if pos != archive.len() {
        bail!(
            "Trailing {} unexpected bytes in MGPKV1 archive",
            archive.len() - pos
        );
    }

    Ok(entries)
}

/// Detects and parses an embedded `MGPKV1` companion bundle from a `MGPKTAIL`-suffixed buffer.
/// Returns `Ok(None)` when `payload` does not end with `b"MGPKTAIL"`.
pub fn parse_mgpktail_companion(payload: &[u8]) -> Result<Option<Vec<BundleEntry<'_>>>> {
    if payload.len() < 8 || &payload[payload.len() - 8..] != MGPK_TAIL_MAGIC {
        return Ok(None);
    }
    let Some(archive) = extract_mgpktail_slice(payload) else {
        bail!("Malformed MGPKTAIL footer or missing MGPKV1 header");
    };
    let entries = parse_mgpk_v1(archive)?;
    Ok(Some(entries))
}

/// Encodes `(rel_path, data)` pairs into a deterministic `MGPKV1` archive (used by tests).
#[cfg(test)]
pub fn encode_mgpk_v1<'a>(entries: &[(&'a str, &'a [u8])]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(MGPK_V1_MAGIC);
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (rel, data) in entries {
        validate_bundle_rel_path(rel)?;
        let path_bytes = rel.as_bytes();
        out.extend_from_slice(&(path_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(path_bytes);
        out.extend_from_slice(&(data.len() as u64).to_le_bytes());
        out.extend_from_slice(data);
    }
    Ok(out)
}

/// Appends an `MGPKV1` companion archive + `u64 len LE` + `MGPKTAIL` footer onto `pe_bytes`.
#[cfg(test)]
pub fn append_mgpk_tail(pe_bytes: &[u8], entries: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let archive = encode_mgpk_v1(entries)?;
    let mut out = Vec::with_capacity(pe_bytes.len() + archive.len() + 16);
    out.extend_from_slice(pe_bytes);
    out.extend_from_slice(&archive);
    out.extend_from_slice(&(archive.len() as u64).to_le_bytes());
    out.extend_from_slice(MGPK_TAIL_MAGIC);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mgpktail_roundtrip_and_non_tail_detection() {
        let pe = b"MZ\x90\x00FAKE_PE_HEADER";
        assert!(parse_mgpktail_companion(pe).unwrap().is_none());

        let entries = [
            ("flutter_windows.dll", b"FLUTTER_DLL_BYTES".as_slice()),
            ("mygigadesktop.dll", b"DESKTOP_DLL_BYTES".as_slice()),
            ("data/icudtl.dat", b"ICU_DATA".as_slice()),
            ("data/flutter_assets/kernel_blob.bin", b"KERNEL".as_slice()),
        ];
        let packed = append_mgpk_tail(pe, &entries).unwrap();
        assert!(has_mgpktail_trailer(&packed));

        let parsed = parse_mgpktail_companion(&packed)
            .unwrap()
            .expect("expected MGPKTAIL entries");
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].rel_path, "flutter_windows.dll");
        assert_eq!(parsed[0].data, b"FLUTTER_DLL_BYTES");
        assert_eq!(parsed[3].rel_path, "data/flutter_assets/kernel_blob.bin");
        assert_eq!(parsed[3].data, b"KERNEL");
    }

    #[test]
    fn mgpk_v1_rejects_path_traversal_and_absolute_paths() {
        assert!(validate_bundle_rel_path("../evil.dll").is_err());
        assert!(validate_bundle_rel_path("data/../evil.dll").is_err());
        assert!(validate_bundle_rel_path("/windows/system32/evil.dll").is_err());
        assert!(validate_bundle_rel_path("C:/evil.dll").is_err());
        assert!(validate_bundle_rel_path("data\\evil.dll").is_err());
        assert!(validate_bundle_rel_path("data/flutter_assets/font.ttf").is_ok());
    }
}
