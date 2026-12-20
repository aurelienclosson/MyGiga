//! Windows DACL security hardening for Case B (`requireAdministrator`) Zero-Trust updates.
//!
//! Because `MyGiga.exe` runs elevated (`requireAdministrator` UAC manifest + `\MyGiga`
//! `HighestAvailable` Scheduled Task), executing any binary or DLL from `%LOCALAPPDATA%` would
//! introduce a local Elevation-of-Privilege (EoP) vulnerability. This module enforces and verifies
//! a protected Windows DACL (`SE_DACL_PROTECTED`) on `%ProgramData%\Seaow\MyGiga...\bin\` and
//! `staging\` so write access is restricted strictly to `NT AUTHORITY\SYSTEM` and
//! `BUILTIN\Administrators`.

use super::UpdateError;
use crate::platform::win32::to_wide_null;
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{LocalFree, BOOL, ERROR_SUCCESS, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW,
    SetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    AclSizeInformation, GetAce, GetAclInformation, GetSecurityDescriptorControl,
    GetSecurityDescriptorDacl, IsWellKnownSid, WinBuiltinAdministratorsSid, WinLocalSystemSid,
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, DACL_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PRESENT,
    SE_DACL_PROTECTED,
};

/// Protected directory SDDL:
/// - `D:PAI` breaks inheritance from `%ProgramData%` (`SE_DACL_PROTECTED`)
/// - `SY` (`NT AUTHORITY\SYSTEM`): Full Access, Object + Container Inherit
/// - `BA` (`BUILTIN\Administrators`): Full Access, Object + Container Inherit
/// - `BU` (`BUILTIN\Users`): `0x1200a9` (`GENERIC_READ | GENERIC_EXECUTE`) only, zero write bits
pub const ADMIN_ONLY_DIR_SDDL: &str = "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

/// Protected file SDDL (`SYSTEM` & `Administrators` Full Access, `Users` Read + Execute only).
pub const ADMIN_ONLY_FILE_SDDL: &str = "D:PAI(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)";

/// Access mask bits that permit modifying file/directory contents, attributes, extended attributes,
/// child entries, DACLs, or ownership (`FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_EA |
/// FILE_DELETE_CHILD | FILE_WRITE_ATTRIBUTES | DELETE | WRITE_DAC | WRITE_OWNER | GENERIC_WRITE | GENERIC_ALL`).
const FORBIDDEN_NON_ADMIN_WRITE_MASK: u32 = 0x0002
    | 0x0004
    | 0x0010
    | 0x0040
    | 0x0100
    | 0x0001_0000
    | 0x0004_0000
    | 0x0008_0000
    | 0x4000_0000
    | 0x1000_0000;

/// Access Allowed ACE type (`ACCESS_ALLOWED_ACE_TYPE = 0x00`).
const ACCESS_ALLOWED_ACE_TYPE_U8: u8 = 0x00;

struct OwnedSecurityDescriptor(PSECURITY_DESCRIPTOR);

impl Drop for OwnedSecurityDescriptor {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = LocalFree(HLOCAL(self.0 .0));
            }
        }
    }
}

/// Returns `true` if `candidate` lies under a user-writable profile directory (`%LOCALAPPDATA%`,
/// `%APPDATA%`, `%TEMP%`, or `%USERPROFILE%`), which is strictly forbidden for Case B elevated
/// shadow execution in production.
pub fn is_forbidden_user_writable_root(candidate: &Path) -> bool {
    let cand_norm = normalize_path_for_prefix(candidate);
    for env_key in ["LOCALAPPDATA", "APPDATA", "TEMP", "TMP", "USERPROFILE"] {
        if let Some(val) = std::env::var_os(env_key) {
            let root_norm = normalize_path_for_prefix(&PathBuf::from(val));
            if !root_norm.is_empty()
                && (cand_norm == root_norm || cand_norm.starts_with(&format!("{root_norm}\\")))
            {
                return true;
            }
        }
    }
    false
}

fn normalize_path_for_prefix(p: &Path) -> String {
    let resolved = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let raw = resolved.to_string_lossy();
    raw.strip_prefix(r"\\?\")
        .unwrap_or(&raw)
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn parse_sddl_descriptor(sddl: &str) -> Result<OwnedSecurityDescriptor, UpdateError> {
    let wide = to_wide_null(sddl);
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(wide.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(|e| UpdateError::UntrustedAcl(format!("échec SDDL ({sddl}) : {e}")))?;
    }
    Ok(OwnedSecurityDescriptor(sd))
}

fn apply_sddl_to_path(path: &Path, sddl: &str) -> Result<(), UpdateError> {
    let owned_sd = parse_sddl_descriptor(sddl)?;
    unsafe {
        let mut dacl_present = BOOL::default();
        let mut dacl_defaulted = BOOL::default();
        let mut pdacl: *mut ACL = std::ptr::null_mut();
        GetSecurityDescriptorDacl(
            owned_sd.0,
            &mut dacl_present,
            &mut pdacl,
            &mut dacl_defaulted,
        )
        .map_err(|e| UpdateError::UntrustedAcl(format!("GetSecurityDescriptorDacl : {e}")))?;

        if !dacl_present.as_bool() || pdacl.is_null() {
            return Err(UpdateError::UntrustedAcl(
                "descripteur SDDL dépourvu de DACL".to_string(),
            ));
        }

        let clean = path.to_string_lossy();
        let clean_str = clean.strip_prefix(r"\\?\").unwrap_or(&clean);
        let mut wide_name = to_wide_null(clean_str);

        let status = SetNamedSecurityInfoW(
            PWSTR(wide_name.as_mut_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            PSID::default(),
            PSID::default(),
            Some(pdacl as *const ACL),
            None,
        );
        if status != ERROR_SUCCESS {
            return Err(UpdateError::UntrustedAcl(format!(
                "SetNamedSecurityInfoW({}) a échoué (code Win32 {})",
                path.display(),
                status.0
            )));
        }
    }
    Ok(())
}

/// Creates `dir` (and any `Seaow` parent under `%ProgramData%`) and applies a strict protected
/// `SYSTEM` + `Administrators`-only write DACL (`ADMIN_ONLY_DIR_SDDL`), stripping inherited user
/// write permissions from `%ProgramData%`.
pub fn ensure_admin_protected_dir(dir: &Path) -> Result<(), UpdateError> {
    if is_forbidden_user_writable_root(dir) {
        return Err(UpdateError::UntrustedAcl(format!(
            "répertoire utilisateur interdit pour binaire élevé : {}",
            dir.display()
        )));
    }

    if let Some(parent) = dir.parent() {
        if parent
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case("Seaow") || n.starts_with("MyGiga"))
            .unwrap_or(false)
        {
            if let Some(grand) = parent.parent() {
                if grand
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case("Seaow"))
                    .unwrap_or(false)
                {
                    fs::create_dir_all(grand).map_err(|e| {
                        UpdateError::Io(format!("création {} : {e}", grand.display()))
                    })?;
                    apply_sddl_to_path(grand, ADMIN_ONLY_DIR_SDDL)?;
                }
            }
            fs::create_dir_all(parent)
                .map_err(|e| UpdateError::Io(format!("création {} : {e}", parent.display())))?;
            apply_sddl_to_path(parent, ADMIN_ONLY_DIR_SDDL)?;
        }
    }

    fs::create_dir_all(dir)
        .map_err(|e| UpdateError::Io(format!("création {} : {e}", dir.display())))?;
    apply_sddl_to_path(dir, ADMIN_ONLY_DIR_SDDL)?;
    verify_admin_only_dacl(dir)
}

/// Applies `ADMIN_ONLY_FILE_SDDL` (`SYSTEM` + `Administrators` write-only, `Users` read/execute)
/// to an artifact inside `%ProgramData%\Seaow\...`.
pub fn apply_admin_protected_file_acl(file: &Path) -> Result<(), UpdateError> {
    if is_forbidden_user_writable_root(file) {
        return Err(UpdateError::UntrustedAcl(format!(
            "fichier en espace utilisateur interdit : {}",
            file.display()
        )));
    }
    apply_sddl_to_path(file, ADMIN_ONLY_FILE_SDDL)?;
    verify_admin_only_dacl(file)
}

/// Inspects a raw `PSECURITY_DESCRIPTOR` and verifies:
/// 1. `SE_DACL_PRESENT` and `SE_DACL_PROTECTED` are both set (inheritance broken).
/// 2. The DACL is non-null (a null DACL grants full access to everyone!).
/// 3. Every `ACCESS_ALLOWED_ACE` carrying any write/modify/delete/DAC/owner permission bit
///    is granted exclusively to `NT AUTHORITY\SYSTEM` or `BUILTIN\Administrators`.
pub fn validate_security_descriptor_is_admin_only(
    sd: PSECURITY_DESCRIPTOR,
) -> Result<(), UpdateError> {
    if sd.0.is_null() {
        return Err(UpdateError::UntrustedAcl(
            "descripteur de sécurité nul".to_string(),
        ));
    }
    unsafe {
        let mut control = 0u16;
        let mut revision = 0u32;
        GetSecurityDescriptorControl(sd, &mut control, &mut revision).map_err(|e| {
            UpdateError::UntrustedAcl(format!("GetSecurityDescriptorControl : {e}"))
        })?;

        if (control & SE_DACL_PRESENT.0) == 0 {
            return Err(UpdateError::UntrustedAcl(
                "aucune DACL présente sur la cible".to_string(),
            ));
        }
        if (control & SE_DACL_PROTECTED.0) == 0 {
            return Err(UpdateError::UntrustedAcl(
                "DACL non protégée contre l'héritage parent (SE_DACL_PROTECTED requis)".to_string(),
            ));
        }

        let mut dacl_present = BOOL::default();
        let mut dacl_defaulted = BOOL::default();
        let mut pdacl: *mut ACL = std::ptr::null_mut();
        GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut pdacl, &mut dacl_defaulted)
            .map_err(|e| UpdateError::UntrustedAcl(format!("GetSecurityDescriptorDacl : {e}")))?;

        if !dacl_present.as_bool() || pdacl.is_null() {
            return Err(UpdateError::UntrustedAcl(
                "DACL nulle (accès universel interdit)".to_string(),
            ));
        }

        let mut size_info = ACL_SIZE_INFORMATION::default();
        GetAclInformation(
            pdacl,
            (&mut size_info as *mut ACL_SIZE_INFORMATION).cast(),
            std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
        .map_err(|e| UpdateError::UntrustedAcl(format!("GetAclInformation : {e}")))?;

        for idx in 0..size_info.AceCount {
            let mut ace_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            GetAce(pdacl, idx, &mut ace_ptr)
                .map_err(|e| UpdateError::UntrustedAcl(format!("GetAce({idx}) : {e}")))?;
            if ace_ptr.is_null() {
                continue;
            }
            let header = &*(ace_ptr as *const ACE_HEADER);
            if header.AceType == ACCESS_ALLOWED_ACE_TYPE_U8 {
                let allowed = &*(ace_ptr as *const ACCESS_ALLOWED_ACE);
                if (allowed.Mask & FORBIDDEN_NON_ADMIN_WRITE_MASK) != 0 {
                    let sid_ptr = PSID((&allowed.SidStart as *const u32) as *mut _);
                    let is_system = IsWellKnownSid(sid_ptr, WinLocalSystemSid).as_bool();
                    let is_admins = IsWellKnownSid(sid_ptr, WinBuiltinAdministratorsSid).as_bool();
                    if !is_system && !is_admins {
                        return Err(UpdateError::UntrustedAcl(format!(
                            "ACE d'écriture non-admin détectée (masque 0x{:08X})",
                            allowed.Mask
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Validates an SDDL string directly in memory (used by unit tests without requiring elevation).
#[cfg(test)]
pub fn validate_sddl_is_admin_only(sddl: &str) -> Result<(), UpdateError> {
    let owned = parse_sddl_descriptor(sddl)?;
    validate_security_descriptor_is_admin_only(owned.0)
}

/// Queries the live Windows filesystem DACL of `path` and verifies that it is outside user-profile
/// directories and strictly writable only by `NT AUTHORITY\SYSTEM` and `BUILTIN\Administrators`.
pub fn verify_admin_only_dacl(path: &Path) -> Result<(), UpdateError> {
    if is_forbidden_user_writable_root(path) {
        return Err(UpdateError::UntrustedAcl(format!(
            "chemin en espace utilisateur refusé : {}",
            path.display()
        )));
    }

    let clean = path.to_string_lossy();
    let clean_str = clean.strip_prefix(r"\\?\").unwrap_or(&clean);
    let wide = to_wide_null(clean_str);
    let mut sd = PSECURITY_DESCRIPTOR::default();

    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(wide.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            &mut sd,
        )
    };
    let owned = OwnedSecurityDescriptor(sd);
    if status != ERROR_SUCCESS {
        return Err(UpdateError::UntrustedAcl(format!(
            "GetNamedSecurityInfoW({}) a échoué (code Win32 {})",
            path.display(),
            status.0
        )));
    }
    validate_security_descriptor_is_admin_only(owned.0)
}
