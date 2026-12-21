//! Atomic file writing, SHA-256 companion DLL/`data` synchronization, and `MGPKTAIL`
//! companion bundle extraction into the protected shadow `bin\` directory.

use super::acl::{apply_admin_protected_file_acl, ensure_admin_protected_dir};
use super::{sha256_file, UpdateError};
use crate::bundle::BundleEntry;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

pub(crate) fn same_directory(a: &Path, b: &Path) -> bool {
    let ca = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let cb = fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    ca.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(cb.to_string_lossy().trim_end_matches(['\\', '/']))
}

/// Atomically writes `contents` to `target` via `<target>.tmp.<pid>` + `sync_all()` + `rename`,
/// optionally applying `ADMIN_ONLY_FILE_SDDL` when `enforce_admin_acl` is `true`.
pub fn write_atomic_bytes(
    target: &Path,
    contents: &[u8],
    enforce_admin_acl: bool,
) -> Result<(), UpdateError> {
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("artifact");
    let tmp_name = format!("{file_name}.tmp.{}", std::process::id());
    let tmp_path = target.with_file_name(tmp_name);

    {
        let mut f = File::create(&tmp_path).map_err(|e| {
            UpdateError::Io(format!("création temporaire {} : {e}", tmp_path.display()))
        })?;
        f.write_all(contents).map_err(|e| {
            UpdateError::Io(format!("écriture temporaire {} : {e}", tmp_path.display()))
        })?;
        f.sync_all()
            .map_err(|e| UpdateError::Io(format!("sync_all {} : {e}", tmp_path.display())))?;
    }

    if enforce_admin_acl {
        if let Err(e) = apply_admin_protected_file_acl(&tmp_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
    }

    if let Err(e) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(UpdateError::Io(format!(
            "renommage atomique {} -> {} : {e}",
            tmp_path.display(),
            target.display()
        )));
    }
    Ok(())
}

/// Synchronizes all companion native `.dll` files from `source_dir` into `bin_dir` by comparing
/// their **exact SHA-256 cryptographic digest** (never file size alone!). Returns the number of
/// DLL files copied or replaced.
pub fn sync_companion_dlls_by_sha256(
    source_dir: &Path,
    bin_dir: &Path,
    enforce_admin_acl: bool,
) -> Result<usize, UpdateError> {
    if !source_dir.is_dir() || !bin_dir.is_dir() || same_directory(source_dir, bin_dir) {
        return Ok(0);
    }

    let entries = fs::read_dir(source_dir).map_err(|e| {
        UpdateError::Io(format!(
            "lecture dossier package {} : {e}",
            source_dir.display()
        ))
    })?;

    let mut updated_count = 0usize;
    for entry in entries.flatten() {
        let src_path = entry.path();
        if !src_path.is_file() {
            continue;
        }
        let is_dll = src_path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("dll"))
            .unwrap_or(false);
        if !is_dll {
            continue;
        }

        let Some(name) = src_path.file_name() else {
            continue;
        };
        let dst_path = bin_dir.join(name);

        let needs_copy = if dst_path.is_file() {
            let src_hash = sha256_file(&src_path)?;
            let dst_hash = sha256_file(&dst_path).unwrap_or_default();
            src_hash != dst_hash
        } else {
            true
        };

        if needs_copy {
            let bytes = fs::read(&src_path).map_err(|e| {
                UpdateError::Io(format!("lecture DLL {} : {e}", src_path.display()))
            })?;
            write_atomic_bytes(&dst_path, &bytes, enforce_admin_acl)?;
            updated_count += 1;
        }
    }

    Ok(updated_count)
}

fn sha256_bytes_hex(bytes: &[u8]) -> String {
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

fn ensure_dir_chain(
    bin_dir: &Path,
    target_dir: &Path,
    enforce_admin_acl: bool,
) -> Result<(), UpdateError> {
    if !enforce_admin_acl {
        return fs::create_dir_all(target_dir).map_err(|e| {
            UpdateError::Io(format!("création dossier {} : {e}", target_dir.display()))
        });
    }
    let Ok(rel) = target_dir.strip_prefix(bin_dir) else {
        return ensure_admin_protected_dir(target_dir);
    };
    let mut cur = bin_dir.to_path_buf();
    for comp in rel.components() {
        cur.push(comp);
        ensure_admin_protected_dir(&cur)?;
    }
    Ok(())
}

/// Recursively synchronizes `data/` assets from `src_data_dir` into `dst_data_dir` by exact
/// SHA-256 comparison (fallback when no `MGPKTAIL` companion bundle is attached).
pub fn sync_data_dir_by_sha256(
    src_data_dir: &Path,
    dst_data_dir: &Path,
    enforce_admin_acl: bool,
) -> Result<usize, UpdateError> {
    if !src_data_dir.is_dir() || same_directory(src_data_dir, dst_data_dir) {
        return Ok(0);
    }
    if enforce_admin_acl {
        ensure_admin_protected_dir(dst_data_dir)?;
    } else {
        fs::create_dir_all(dst_data_dir)
            .map_err(|e| UpdateError::Io(format!("création {} : {e}", dst_data_dir.display())))?;
    }

    let mut count = 0usize;
    let entries = fs::read_dir(src_data_dir)
        .map_err(|e| UpdateError::Io(format!("lecture {} : {e}", src_data_dir.display())))?;
    for entry in entries.flatten() {
        let src_path = entry.path();
        let Some(name) = src_path.file_name() else {
            continue;
        };
        let dst_path = dst_data_dir.join(name);
        if src_path.is_dir() {
            count += sync_data_dir_by_sha256(&src_path, &dst_path, enforce_admin_acl)?;
        } else if src_path.is_file() {
            let needs_copy = if dst_path.is_file() {
                let src_hash = sha256_file(&src_path)?;
                let dst_hash = sha256_file(&dst_path).unwrap_or_default();
                src_hash != dst_hash
            } else {
                true
            };
            if needs_copy {
                let bytes = fs::read(&src_path).map_err(|e| {
                    UpdateError::Io(format!("lecture asset {} : {e}", src_path.display()))
                })?;
                write_atomic_bytes(&dst_path, &bytes, enforce_admin_acl)?;
                count += 1;
            }
        }
    }
    Ok(count)
}

pub(crate) fn extract_mgpktail_companions(
    bin_dir: &Path,
    exe_name: &str,
    entries: &[BundleEntry<'_>],
    enforce_admin_acl: bool,
) -> Result<(), UpdateError> {
    for entry in entries {
        if entry.rel_path.eq_ignore_ascii_case(exe_name) {
            continue;
        }
        let mut dst_path = bin_dir.to_path_buf();
        for seg in entry.rel_path.split('/') {
            dst_path.push(seg);
        }
        if let Some(parent) = dst_path.parent() {
            ensure_dir_chain(bin_dir, parent, enforce_admin_acl)?;
        }
        let needs_write = if dst_path.is_file() {
            let new_hash = sha256_bytes_hex(entry.data);
            let old_hash = sha256_file(&dst_path).unwrap_or_default();
            new_hash != old_hash
        } else {
            true
        };
        if needs_write {
            write_atomic_bytes(&dst_path, entry.data, enforce_admin_acl)?;
        }
    }
    Ok(())
}
