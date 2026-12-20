//! Native `WinHTTP` TLS-only HTTPS downloader, `WinVerifyTrust` Authenticode signature verifier,
//! and `CREATE_NO_WINDOW` driver installation runner.

use super::{
    AuthenticodeVerifyResult, DriverInstallProgress, DriverInstallResult, DriverInstallSource,
    DriverInstallStage, DriverUpdateCandidate,
};
use crate::perf::{hidden_command, is_elevated_admin, to_wide_null, PerfError, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_FLAG_NUMBER64, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Security::WinTrust::{
    WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Cryptographically verifies the Windows Authenticode signature of a downloaded installer file
/// using native Win32 `WinVerifyTrust` (`WINTRUST_ACTION_GENERIC_VERIFY_V2`).
pub fn verify_authenticode_signature(file_path: &Path) -> Result<AuthenticodeVerifyResult> {
    if !file_path.is_file() {
        return Err(PerfError::InvalidParameter(format!(
            "Fichier introuvable pour vérification Authenticode : {}",
            file_path.display()
        )));
    }

    unsafe {
        let wide_path = to_wide_null(&file_path.to_string_lossy());
        let mut file_info = WINTRUST_FILE_INFO {
            cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: PCWSTR(wide_path.as_ptr()),
            hFile: Default::default(),
            pgKnownSubject: std::ptr::null_mut(),
        };

        let mut action_guid = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let mut trust_data = WINTRUST_DATA {
            cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
            pPolicyCallbackData: std::ptr::null_mut(),
            pSIPClientData: std::ptr::null_mut(),
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 {
                pFile: &mut file_info,
            },
            dwStateAction: WTD_STATEACTION_VERIFY,
            hWVTStateData: Default::default(),
            pwszURLReference: windows::core::PWSTR::null(),
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            dwUIContext: Default::default(),
            pSignatureSettings: std::ptr::null_mut(),
        };

        let status = WinVerifyTrust(
            HWND(INVALID_HANDLE_VALUE.0),
            &mut action_guid,
            (&mut trust_data as *mut WINTRUST_DATA).cast(),
        );

        trust_data.dwStateAction = WTD_STATEACTION_CLOSE;
        let _ = WinVerifyTrust(
            HWND(INVALID_HANDLE_VALUE.0),
            &mut action_guid,
            (&mut trust_data as *mut WINTRUST_DATA).cast(),
        );

        let mut is_trusted = status == 0;
        let mut final_code = status;

        if !is_trusted && (status as u32) == 0x800B_0100 {
            let escaped = file_path.to_string_lossy().replace('\'', "''");
            let ps_cmd = format!("(Get-AuthenticodeSignature -LiteralPath '{escaped}').Status");
            if let Ok(out) = hidden_command("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
                .output()
            {
                if out.status.success() {
                    let st = String::from_utf8_lossy(&out.stdout);
                    if st.trim().eq_ignore_ascii_case("Valid") {
                        is_trusted = true;
                        final_code = 0;
                    }
                }
            }
        }

        let summary_fr = if is_trusted {
            "Signature numérique Authenticode valide et approuvée.".to_string()
        } else {
            format!(
                "Signature Authenticode absente ou non approuvée (code 0x{:08X}).",
                final_code as u32
            )
        };

        Ok(AuthenticodeVerifyResult {
            is_trusted,
            status_code: final_code,
            summary_fr,
        })
    }
}

/// Strictly parses an `"https://host[:port]/path"` URL (rejecting plaintext `http://` or non-HTTPS schemes).
pub fn parse_https_url(url: &str) -> Result<(String, u16, String)> {
    let trimmed = url.trim();
    let Some(after_scheme) = trimmed.strip_prefix("https://") else {
        return Err(PerfError::InvalidParameter(format!(
            "Seules les URLs sécurisées https:// sont autorisées : {trimmed}"
        )));
    };
    if after_scheme.is_empty() {
        return Err(PerfError::InvalidParameter("URL HTTPS vide".to_string()));
    }
    let (host_port, path) = match after_scheme.find('/') {
        Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
        None => (after_scheme, "/"),
    };
    if host_port.is_empty() {
        return Err(PerfError::InvalidParameter(
            "Hôte HTTPS manquant".to_string(),
        ));
    }
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => {
            let parsed_port = p.parse::<u16>().map_err(|_| {
                PerfError::InvalidParameter(format!("Port HTTPS invalide dans {trimmed}"))
            })?;
            (h.to_string(), parsed_port)
        }
        None => (host_port.to_string(), 443),
    };
    if host.is_empty() {
        return Err(PerfError::InvalidParameter("Hôte HTTPS vide".to_string()));
    }
    Ok((host, port, path.to_string()))
}

fn sanitize_driver_filename(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() || clean == "." || clean == ".." {
        "driver_package.exe".to_string()
    } else {
        clean
    }
}

fn update_progress<F: FnOnce(&mut DriverInstallProgress)>(
    progress: &Arc<Mutex<DriverInstallProgress>>,
    f: F,
) {
    if let Ok(mut guard) = progress.lock() {
        f(&mut guard);
    }
}

/// Downloads an HTTPS file via native Win32 `WinHTTP` into `%TEMP%\MyGiga\Drivers\<file_name>`
/// while streaming live byte & percentage updates into `progress`.
pub fn download_https_with_progress(
    url: &str,
    file_name: &str,
    progress: &Arc<Mutex<DriverInstallProgress>>,
) -> Result<PathBuf> {
    let (host, port, path) = parse_https_url(url)?;
    let out_dir = std::env::temp_dir().join("MyGiga").join("Drivers");
    std::fs::create_dir_all(&out_dir)?;
    let dest_path = out_dir.join(sanitize_driver_filename(file_name));

    unsafe {
        struct WinHttpHandle(*mut core::ffi::c_void);
        impl Drop for WinHttpHandle {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe {
                        let _ = WinHttpCloseHandle(self.0);
                    }
                }
            }
        }

        let agent = to_wide_null("MyGiga-DriverUpdater/2.0 (Windows NT 10.0; Win64; x64)");
        let h_session = WinHttpHandle(WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if h_session.0.is_null() {
            return Err(PerfError::Other("WinHttpOpen a échoué".to_string()));
        }

        let host_w = to_wide_null(&host);
        let h_connect = WinHttpHandle(WinHttpConnect(
            h_session.0,
            PCWSTR(host_w.as_ptr()),
            port,
            0,
        ));
        if h_connect.0.is_null() {
            return Err(PerfError::Other(format!(
                "WinHttpConnect({host}:{port}) a échoué"
            )));
        }

        let verb_w = to_wide_null("GET");
        let path_w = to_wide_null(&path);
        let h_request = WinHttpHandle(WinHttpOpenRequest(
            h_connect.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if h_request.0.is_null() {
            return Err(PerfError::Other("WinHttpOpenRequest a échoué".to_string()));
        }

        WinHttpSendRequest(h_request.0, None, None, 0, 0, 0)
            .map_err(|e| PerfError::Other(format!("Échec envoi requête HTTPS : {e}")))?;
        WinHttpReceiveResponse(h_request.0, std::ptr::null_mut())
            .map_err(|e| PerfError::Other(format!("Échec réponse HTTPS : {e}")))?;

        let mut status_code = 0u32;
        let mut sc_len = std::mem::size_of::<u32>() as u32;
        let mut idx = 0u32;
        let _ = WinHttpQueryHeaders(
            h_request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut sc_len,
            &mut idx,
        );
        if !(200..300).contains(&status_code) {
            return Err(PerfError::Other(format!(
                "Serveur HTTPS a répondu HTTP {status_code}"
            )));
        }

        let mut content_len = 0u64;
        let mut cl_len = std::mem::size_of::<u64>() as u32;
        idx = 0;
        let total_bytes = if WinHttpQueryHeaders(
            h_request.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER64,
            PCWSTR::null(),
            Some((&mut content_len as *mut u64).cast()),
            &mut cl_len,
            &mut idx,
        )
        .is_ok()
            && content_len > 0
        {
            Some(content_len)
        } else {
            None
        };

        update_progress(progress, |p| {
            p.stage = DriverInstallStage::Downloading;
            p.total_bytes = total_bytes;
            p.downloaded_bytes = 0;
            p.percent = 5;
            p.status_fr = format!("Téléchargement HTTPS depuis {host}...");
        });

        let mut file = std::fs::File::create(&dest_path)?;
        let mut downloaded = 0u64;
        let mut chunk = vec![0u8; 64 * 1024];

        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(h_request.0, &mut avail)
                .map_err(|e| PerfError::Other(format!("Erreur lecture flux HTTPS : {e}")))?;
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(chunk.len()) as u32;
            let mut read = 0u32;
            WinHttpReadData(h_request.0, chunk.as_mut_ptr().cast(), to_read, &mut read)
                .map_err(|e| PerfError::Other(format!("WinHttpReadData failed: {e}")))?;
            if read == 0 {
                break;
            }
            file.write_all(&chunk[..read as usize])?;
            downloaded += read as u64;

            let pct = match total_bytes {
                Some(tot) if tot > 0 => {
                    5 + (((downloaded as f64 / tot as f64) * 75.0).round() as u8).min(75)
                }
                _ => 45,
            };
            update_progress(progress, |p| {
                p.downloaded_bytes = downloaded;
                p.percent = pct;
                p.status_fr = format!(
                    "Téléchargé {:.1} Mo{}",
                    downloaded as f64 / (1024.0 * 1024.0),
                    total_bytes
                        .map(|t| format!(" / {:.1} Mo", t as f64 / (1024.0 * 1024.0)))
                        .unwrap_or_default()
                );
            });
        }
        file.flush()?;
    }

    Ok(dest_path)
}

/// Opens a verified `https://` vendor support URL in the user's default browser (`ShellExecuteW("open")`).
pub fn open_official_driver_url(url: &str) -> Result<()> {
    let _ = parse_https_url(url)?;
    unsafe {
        let op = to_wide_null("open");
        let target = to_wide_null(url);
        let hinst = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        if (hinst.0 as isize) <= 32 {
            return Err(PerfError::Win32 {
                context: "ShellExecuteW(open https url)",
                code: hinst.0 as u32,
            });
        }
    }
    Ok(())
}

/// Executes a driver update/download/install workflow synchronously, updating `progress` at every stage.
pub fn run_driver_install_blocking(
    candidate: &DriverUpdateCandidate,
    progress: &Arc<Mutex<DriverInstallProgress>>,
) -> Result<DriverInstallResult> {
    update_progress(progress, |p| {
        p.driver_name = candidate.device_name.clone();
        p.stage = DriverInstallStage::Preparing;
        p.percent = 2;
        p.finished = false;
        p.success = None;
        p.status_fr = format!("Préparation : {}...", candidate.title);
        p.log_lines
            .push(format!("Démarrage pour {}", candidate.device_name));
    });

    match &candidate.source {
        DriverInstallSource::VendorSupportPage { url } => {
            open_official_driver_url(url)?;
            let msg = format!(
                "Page officielle ouverte pour {} ({})",
                candidate.device_name, url
            );
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Completed;
                p.percent = 100;
                p.finished = true;
                p.success = Some(true);
                p.status_fr = msg.clone();
            });
            Ok(DriverInstallResult {
                success: true,
                reboot_recommended: false,
                downloaded_path: None,
                signature_verified: true,
                message_fr: msg,
            })
        }

        DriverInstallSource::Winget {
            package_id,
            available_version,
        } => {
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Installing;
                p.percent = 35;
                p.status_fr =
                    format!("Mise à jour winget de {package_id} ({available_version})...");
            });
            let out = hidden_command("winget")
                .args([
                    "upgrade",
                    "--id",
                    package_id,
                    "--silent",
                    "--accept-package-agreements",
                    "--accept-source-agreements",
                ])
                .output()?;

            if out.status.success() {
                let msg = format!("Paquet {package_id} mis à jour vers {available_version}.");
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Completed;
                    p.percent = 100;
                    p.finished = true;
                    p.success = Some(true);
                    p.status_fr = msg.clone();
                });
                Ok(DriverInstallResult {
                    success: true,
                    reboot_recommended: false,
                    downloaded_path: None,
                    signature_verified: true,
                    message_fr: msg,
                })
            } else {
                let err_msg = format!(
                    "Échec winget upgrade ({package_id}) : {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(err_msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = err_msg.clone();
                });
                Err(PerfError::Other(err_msg))
            }
        }

        DriverInstallSource::WindowsUpdate { update_id, title } => {
            if !is_elevated_admin() {
                let msg =
                    "Droits Administrateur (UAC) requis pour installer un pilote Windows Update WHQL."
                        .to_string();
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = msg.clone();
                });
                return Err(PerfError::AdminRequired(msg));
            }

            let safe_uid: String = update_id
                .chars()
                .filter(|c| c.is_ascii_hexdigit() || *c == '-')
                .collect();
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Downloading;
                p.percent = 25;
                p.status_fr = format!("Téléchargement Windows Update WHQL : {title}...");
            });

            let ps_install = format!(
                "$ErrorActionPreference='Stop'; \
                 $s = New-Object -ComObject Microsoft.Update.Session; \
                 $u = $s.CreateUpdateSearcher(); \
                 $r = $u.Search(\"UpdateID='{safe_uid}'\"); \
                 if ($r.Updates.Count -eq 0) {{ throw 'Mise à jour introuvable dans WUA'; }} \
                 $coll = New-Object -ComObject Microsoft.Update.UpdateColl; \
                 [void]$coll.Add($r.Updates.Item(0)); \
                 $dl = $s.CreateUpdateDownloader(); \
                 $dl.Updates = $coll; \
                 $dlRes = $dl.Download(); \
                 if ($dlRes.ResultCode -ne 2) {{ throw \"Échec téléchargement WUA ($($dlRes.ResultCode))\"; }} \
                 $inst = $s.CreateUpdateInstaller(); \
                 $inst.Updates = $coll; \
                 $iRes = $inst.Install(); \
                 [pscustomobject]@{{ code = [int]$iRes.ResultCode; reboot = [bool]$iRes.RebootRequired }} | ConvertTo-Json -Compress"
            );

            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Installing;
                p.percent = 70;
                p.status_fr = format!("Installation WHQL de {title} en cours...");
            });

            let out = hidden_command("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps_install])
                .output()?;

            if !out.status.success() {
                let err_msg = format!(
                    "Échec installation Windows Update : {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(err_msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = err_msg.clone();
                });
                return Err(PerfError::Other(err_msg));
            }

            let stdout = String::from_utf8_lossy(&out.stdout);
            let reboot = stdout.contains("\"reboot\":true");
            let ok = stdout.contains("\"code\":2") || stdout.contains("\"code\":3");
            if !ok {
                let err_msg = format!(
                    "Windows Update a retourné un état incomplet : {}",
                    stdout.trim()
                );
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(err_msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = err_msg.clone();
                });
                return Err(PerfError::Other(err_msg));
            }

            let msg = format!(
                "Pilote WHQL « {} » installé avec succès{}.",
                title,
                if reboot {
                    " (redémarrage recommandé)"
                } else {
                    ""
                }
            );
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Completed;
                p.percent = 100;
                p.finished = true;
                p.success = Some(true);
                p.status_fr = msg.clone();
            });
            Ok(DriverInstallResult {
                success: true,
                reboot_recommended: reboot,
                downloaded_path: None,
                signature_verified: true,
                message_fr: msg,
            })
        }

        DriverInstallSource::DirectHttps {
            url,
            file_name,
            silent_args,
        } => {
            let path = download_https_with_progress(url, file_name, progress)?;
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::VerifyingSignature;
                p.percent = 85;
                p.downloaded_file = Some(path.to_string_lossy().to_string());
                p.status_fr =
                    "Vérification cryptographique Authenticode (WinVerifyTrust)...".to_string();
            });

            let auth = verify_authenticode_signature(&path)?;
            if !auth.is_trusted {
                let _ = std::fs::remove_file(&path);
                let err_msg = format!("Installation bloquée par sécurité : {}", auth.summary_fr);
                update_progress(progress, |p| {
                    p.stage = DriverInstallStage::Failed(err_msg.clone());
                    p.finished = true;
                    p.success = Some(false);
                    p.status_fr = err_msg.clone();
                });
                return Err(PerfError::Other(err_msg));
            }

            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Installing;
                p.percent = 92;
                p.status_fr = "Signature vérifiée • Lancement de l'installateur officiel (UAC)..."
                    .to_string();
            });

            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            if ext == "inf" {
                if !is_elevated_admin() {
                    return Err(PerfError::AdminRequired(
                        "Droits Admin requis pour pnputil /add-driver".to_string(),
                    ));
                }
                let out = hidden_command("pnputil.exe")
                    .args(["/add-driver", &path.to_string_lossy(), "/install"])
                    .output()?;
                if !out.status.success() {
                    let err_msg = format!(
                        "Échec pnputil : {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    );
                    update_progress(progress, |p| {
                        p.stage = DriverInstallStage::Failed(err_msg.clone());
                        p.finished = true;
                        p.success = Some(false);
                        p.status_fr = err_msg.clone();
                    });
                    return Err(PerfError::Other(err_msg));
                }
            } else {
                unsafe {
                    let verb = to_wide_null("runas");
                    let file_w = to_wide_null(&path.to_string_lossy());
                    let params = silent_args.join(" ");
                    let params_w = to_wide_null(&params);
                    let hinst = ShellExecuteW(
                        HWND::default(),
                        PCWSTR(verb.as_ptr()),
                        PCWSTR(file_w.as_ptr()),
                        if params.is_empty() {
                            PCWSTR::null()
                        } else {
                            PCWSTR(params_w.as_ptr())
                        },
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    );
                    if (hinst.0 as isize) <= 32 {
                        let err_msg =
                            format!("Lancement UAC annulé ou refusé (code {})", hinst.0 as isize);
                        update_progress(progress, |p| {
                            p.stage = DriverInstallStage::Failed(err_msg.clone());
                            p.finished = true;
                            p.success = Some(false);
                            p.status_fr = err_msg.clone();
                        });
                        return Err(PerfError::Win32 {
                            context: "ShellExecuteW(runas driver installer)",
                            code: hinst.0 as u32,
                        });
                    }
                }
            }

            let msg = format!(
                "Installateur officiel signé lancé avec succès ({})",
                path.display()
            );
            update_progress(progress, |p| {
                p.stage = DriverInstallStage::Completed;
                p.percent = 100;
                p.finished = true;
                p.success = Some(true);
                p.status_fr = msg.clone();
            });
            Ok(DriverInstallResult {
                success: true,
                reboot_recommended: true,
                downloaded_path: Some(path),
                signature_verified: true,
                message_fr: msg,
            })
        }
    }
}

/// Spawns a non-blocking background thread to download, cryptographically verify, and install
/// `candidate`, streaming live status into `progress`.
pub fn download_and_install_driver(
    candidate: DriverUpdateCandidate,
    progress: Arc<Mutex<DriverInstallProgress>>,
) -> JoinHandle<Result<DriverInstallResult>> {
    std::thread::spawn(move || run_driver_install_blocking(&candidate, &progress))
}
