//! Pure-Rust deterministic `MGPKV1` archive & `MGPKTAIL` PE overlay pack/unpack helpers.
//!
//! Enforces strict relative path sanitization (UTF-8 `/` separators, zero `..`, zero drive letters,
//! zero leading slashes, deterministic lexicographical ordering) and bounds-checked parsing.

use anyhow::{bail, Context, Result};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// 8-byte magic header for deterministic `MGPKV1` archives.
pub const MGPK_MAGIC: &[u8; 8] = b"MGPKV1\0\0";

/// 8-byte trailing footer magic for standalone PE + companion `MGPKV1` bundles.
pub const MGPKTAIL_MAGIC: &[u8; 8] = b"MGPKTAIL";

/// Returns `true` when `bytes` begins with the `MGPKV1\0\0` magic header.
pub fn is_mgpk_v1(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[..8] == MGPK_MAGIC
}

/// Validates that an archive entry path is a clean relative UTF-8 path using `/` separators.
pub fn validate_rel_path(rel_path: &str) -> Result<()> {
    if rel_path.is_empty() {
        bail!("MGPKV1 entry path must not be empty");
    }
    if rel_path.starts_with('/') || rel_path.ends_with('/') {
        bail!("MGPKV1 entry path must not start or end with '/': '{rel_path}'");
    }
    if rel_path.contains('\\') || rel_path.contains(':') || rel_path.contains('\0') {
        bail!("MGPKV1 entry path contains forbidden characters: '{rel_path}'");
    }
    for segment in rel_path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            bail!("MGPKV1 entry path contains invalid segment '{segment}': '{rel_path}'");
        }
    }
    Ok(())
}

/// Encodes `(relative_path, data)` pairs into a deterministic `MGPKV1` byte buffer.
pub fn pack_entries<S: AsRef<str>, B: AsRef<[u8]>>(entries: &[(S, B)]) -> Result<Vec<u8>> {
    let mut normalized: Vec<(&str, &[u8])> = Vec::with_capacity(entries.len());
    for (p, data) in entries {
        let path_str = p.as_ref();
        validate_rel_path(path_str)?;
        normalized.push((path_str, data.as_ref()));
    }
    normalized.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));

    let mut seen = HashSet::with_capacity(normalized.len());
    let mut total_size = 12usize;
    for (p, data) in &normalized {
        if !seen.insert(*p) {
            bail!("Duplicate MGPKV1 entry path: '{p}'");
        }
        total_size = total_size
            .checked_add(4 + p.len() + 8 + data.len())
            .context("MGPKV1 archive exceeds addressable memory")?;
    }

    let count = u32::try_from(normalized.len()).context("Too many entries for MGPKV1")?;
    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(MGPK_MAGIC);
    out.extend_from_slice(&count.to_le_bytes());

    for (p, data) in normalized {
        let path_len = u32::try_from(p.len()).context("MGPKV1 entry path too long")?;
        let data_len = u64::try_from(data.len()).context("MGPKV1 entry data too long")?;
        out.extend_from_slice(&path_len.to_le_bytes());
        out.extend_from_slice(p.as_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(data);
    }

    Ok(out)
}

fn collect_dir_files(base: &Path, current: &Path, out: &mut Vec<(String, Vec<u8>)>) -> Result<()> {
    let mut children: Vec<PathBuf> = fs::read_dir(current)
        .with_context(|| format!("Failed to read directory {}", current.display()))?
        .filter_map(|res| res.ok().map(|e| e.path()))
        .collect();
    children.sort();

    for path in children {
        let meta = fs::symlink_metadata(&path)
            .with_context(|| format!("Failed to stat {}", path.display()))?;
        if meta.file_type().is_symlink() {
            bail!("Refusing to pack symlink into MGPKV1: {}", path.display());
        }
        if meta.is_dir() {
            collect_dir_files(base, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(base)
                .with_context(|| format!("Failed to strip prefix for {}", path.display()))?;
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            validate_rel_path(&rel_str)?;
            let data = fs::read(&path)
                .with_context(|| format!("Failed to read file {}", path.display()))?;
            out.push((rel_str, data));
        }
    }
    Ok(())
}

/// Recursively packs all regular files inside `src_dir` into a deterministic `MGPKV1` archive.
pub fn pack_directory(src_dir: &Path) -> Result<Vec<u8>> {
    if !src_dir.is_dir() {
        bail!(
            "MGPKV1 source directory does not exist: {}",
            src_dir.display()
        );
    }
    let mut collected = Vec::new();
    collect_dir_files(src_dir, src_dir, &mut collected)?;
    if collected.is_empty() {
        bail!(
            "MGPKV1 source directory contains no files: {}",
            src_dir.display()
        );
    }
    pack_entries(&collected)
}

/// Parses and validates all entries of an `MGPKV1` archive without copying file payloads.
pub fn parse_mgpk_entries(archive: &[u8]) -> Result<Vec<(&str, &[u8])>> {
    if archive.len() < 12 || &archive[..8] != MGPK_MAGIC {
        bail!("Invalid MGPKV1 header magic or truncated archive");
    }

    let count = u32::from_le_bytes(archive[8..12].try_into().unwrap()) as usize;
    let mut offset = 12usize;
    let mut entries = Vec::with_capacity(count.min(4096));
    let mut seen = HashSet::new();

    for idx in 0..count {
        if offset + 4 > archive.len() {
            bail!("Truncated MGPKV1 entry #{idx} path length");
        }
        let path_len = u32::from_le_bytes(archive[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4;

        let path_end = offset
            .checked_add(path_len)
            .filter(|&end| end <= archive.len())
            .with_context(|| format!("Truncated MGPKV1 entry #{idx} path bytes"))?;
        let rel_path = std::str::from_utf8(&archive[offset..path_end])
            .with_context(|| format!("Non-UTF-8 MGPKV1 entry #{idx} path"))?;
        validate_rel_path(rel_path)?;
        if !seen.insert(rel_path) {
            bail!("Duplicate MGPKV1 entry path: '{rel_path}'");
        }
        offset = path_end;

        if offset + 8 > archive.len() {
            bail!("Truncated MGPKV1 entry #{idx} data length");
        }
        let data_len_u64 = u64::from_le_bytes(archive[offset..offset + 8].try_into().unwrap());
        let data_len = usize::try_from(data_len_u64)
            .with_context(|| format!("MGPKV1 entry #{idx} size overflows usize"))?;
        offset += 8;

        let data_end = offset
            .checked_add(data_len)
            .filter(|&end| end <= archive.len())
            .with_context(|| format!("Truncated MGPKV1 entry #{idx} payload bytes"))?;
        let data = &archive[offset..data_end];
        offset = data_end;

        entries.push((rel_path, data));
    }

    if offset != archive.len() {
        bail!(
            "MGPKV1 archive contains {} trailing byte(s)",
            archive.len() - offset
        );
    }

    Ok(entries)
}

/// Finds an entry inside a validated `MGPKV1` archive (case-insensitive relative path lookup).
pub fn find_mgpk_entry<'a>(archive: &'a [u8], rel_path: &str) -> Result<Option<&'a [u8]>> {
    let entries = parse_mgpk_entries(archive)?;
    Ok(entries
        .into_iter()
        .find(|(p, _)| p.eq_ignore_ascii_case(rel_path))
        .map(|(_, data)| data))
}

/// Extracts all validated entries of an `MGPKV1` archive into `dest_dir`.
pub fn unpack_mgpk_to_dir(archive: &[u8], dest_dir: &Path) -> Result<Vec<PathBuf>> {
    let entries = parse_mgpk_entries(archive)?;
    fs::create_dir_all(dest_dir).with_context(|| {
        format!(
            "Failed to create extraction directory {}",
            dest_dir.display()
        )
    })?;

    let mut written = Vec::with_capacity(entries.len());
    for (rel_path, data) in entries {
        let mut target = dest_dir.to_path_buf();
        for seg in rel_path.split('/') {
            target.push(seg);
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create directory {}", parent.display()))?;
        }
        fs::write(&target, data)
            .with_context(|| format!("Failed to write extracted file {}", target.display()))?;
        written.push(target);
    }

    Ok(written)
}

/// Appends a validated `MGPKV1` companion archive to a Windows PE executable with an `MGPKTAIL` footer:
/// `[PE bytes][MGPKV1 bytes][u64 len LE][b"MGPKTAIL"]`.
pub fn append_mgpktail(pe_bytes: &[u8], companion_mgpk: &[u8]) -> Result<Vec<u8>> {
    if pe_bytes.len() < 2 || &pe_bytes[..2] != b"MZ" {
        bail!("Base PE executable does not start with MZ header");
    }
    parse_mgpk_entries(companion_mgpk).context("Invalid companion MGPKV1 archive for MGPKTAIL")?;

    let companion_len =
        u64::try_from(companion_mgpk.len()).context("Companion archive too large")?;
    let mut out = Vec::with_capacity(pe_bytes.len() + companion_mgpk.len() + 16);
    out.extend_from_slice(pe_bytes);
    out.extend_from_slice(companion_mgpk);
    out.extend_from_slice(&companion_len.to_le_bytes());
    out.extend_from_slice(MGPKTAIL_MAGIC);
    Ok(out)
}

/// Reads and validates an appended `MGPKTAIL` companion `MGPKV1` archive if present.
/// Returns `Ok(None)` when `bytes` does not carry the `MGPKTAIL` magic footer.
pub fn read_mgpktail(bytes: &[u8]) -> Result<Option<&[u8]>> {
    if bytes.len() < 16 || &bytes[bytes.len() - 8..] != MGPKTAIL_MAGIC {
        return Ok(None);
    }

    let len_offset = bytes.len() - 16;
    let payload_len_u64 = u64::from_le_bytes(bytes[len_offset..len_offset + 8].try_into().unwrap());
    let payload_len =
        usize::try_from(payload_len_u64).context("MGPKTAIL length overflows addressable memory")?;

    if payload_len > len_offset {
        bail!("Corrupted MGPKTAIL length ({payload_len} > available prefix {len_offset})");
    }

    let start = len_offset - payload_len;
    let slice = &bytes[start..len_offset];
    parse_mgpk_entries(slice).context("Corrupted MGPKV1 payload inside MGPKTAIL")?;
    Ok(Some(slice))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_and_unpack_is_deterministic_and_preserves_nested_paths() {
        let tmp = std::env::temp_dir().join(format!("mygiga_mgpk_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let src = tmp.join("src");
        let dst = tmp.join("dst");
        fs::create_dir_all(src.join("data/flutter_assets")).unwrap();
        fs::write(src.join("MyGiga.exe"), b"MZ_DESKTOP_EXE").unwrap();
        fs::write(src.join("flutter_windows.dll"), b"MZ_FLUTTER_DLL").unwrap();
        fs::write(src.join("data/icudtl.dat"), b"ICU_DATA").unwrap();
        fs::write(src.join("data/flutter_assets/AssetManifest.json"), b"{}").unwrap();

        let packed1 = pack_directory(&src).unwrap();
        let packed2 = pack_directory(&src).unwrap();
        assert_eq!(packed1, packed2, "MGPKV1 output must be byte-deterministic");
        assert!(is_mgpk_v1(&packed1));

        let entries = parse_mgpk_entries(&packed1).unwrap();
        let names: Vec<&str> = entries.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            vec![
                "MyGiga.exe",
                "data/flutter_assets/AssetManifest.json",
                "data/icudtl.dat",
                "flutter_windows.dll",
            ]
        );

        let extracted = unpack_mgpk_to_dir(&packed1, &dst).unwrap();
        assert_eq!(extracted.len(), 4);
        assert_eq!(fs::read(dst.join("MyGiga.exe")).unwrap(), b"MZ_DESKTOP_EXE");
        assert_eq!(
            fs::read(dst.join("data/flutter_assets/AssetManifest.json")).unwrap(),
            b"{}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pack_and_parse_reject_path_traversal_and_drive_letters() {
        for bad in [
            "",
            "/abs/file",
            "trailing/",
            r"win\sep.dll",
            "C:/Windows/win.ini",
            "../escape.exe",
            "sub/../escape.exe",
            "./dot.exe",
        ] {
            assert!(
                validate_rel_path(bad).is_err(),
                "Must reject unsafe relative path: {bad}"
            );
        }

        // Craft an archive containing "../evil.txt"
        let bad_path = b"../evil.txt";
        let mut crafted = Vec::new();
        crafted.extend_from_slice(MGPK_MAGIC);
        crafted.extend_from_slice(&1u32.to_le_bytes());
        crafted.extend_from_slice(&(bad_path.len() as u32).to_le_bytes());
        crafted.extend_from_slice(bad_path);
        crafted.extend_from_slice(&3u64.to_le_bytes());
        crafted.extend_from_slice(b"abc");
        assert!(parse_mgpk_entries(&crafted).is_err());
    }

    #[test]
    fn mgpktail_roundtrip_and_corruption_detection() {
        let mut pe = vec![0u8; 64];
        pe[0] = b'M';
        pe[1] = b'Z';
        let companion = pack_entries(&[("flutter_windows.dll", b"DLL" as &[u8])]).unwrap();

        let combined = append_mgpktail(&pe, &companion).unwrap();
        assert_eq!(read_mgpktail(&pe).unwrap(), None);

        let extracted = read_mgpktail(&combined).unwrap().expect("MGPKTAIL present");
        assert_eq!(extracted, companion.as_slice());

        // Corrupt length field
        let mut bad = combined.clone();
        let len_pos = bad.len() - 16;
        bad[len_pos..len_pos + 8].copy_from_slice(&999_999u64.to_le_bytes());
        assert!(read_mgpktail(&bad).is_err());
    }
}
