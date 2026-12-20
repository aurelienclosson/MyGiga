//! Resilient `WinHTTP` HTTPS client for `update_check` and streaming in-RAM `update_install`.
//!
//! Enforces:
//! - Strict `is_pinned_update_url` verification (`https://cdn.seaow.com/updates/mygiga/...`, port `None`)
//!   before opening any network connection
//! - Exponential backoff (`300 ms`, `600 ms`, max 3 attempts) strictly on transient network / HTTP `502/503/504` errors
//! - Streaming download into RAM with throttled integer percentage events (`0..=100%`)
//! - Mandatory in-RAM Minisign `ED` verification prior to any disk activation

use super::shadow::{
    activate_verified_shadow_binary_and_restart, launch_verified_silent_setup_and_exit,
    resolve_active_updater_pubkey,
};
use super::{
    is_pinned_update_url, verify_minisign_bytes, AvailableUpdate, ParsedSemVer, PinnedHttpsUrl,
    ReleaseChannel, UpdateError, UpdateManifest, TARGET_PLATFORM_KEY,
};
use crate::i18n::Language;
use crate::platform::win32::to_wide_null;
use serde::Serialize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_FLAG_NUMBER64,
    WINHTTP_QUERY_STATUS_CODE,
};

/// Upper bound (`256 MiB`) on in-RAM update artifact downloads to prevent memory exhaustion.
const MAX_UPDATE_BINARY_BYTES: usize = 256 * 1024 * 1024;

/// Upper bound (`1 MiB`) on `latest.json` manifest responses.
const MAX_MANIFEST_BYTES: usize = 1024 * 1024;

/// Real-time installation lifecycle stage emitted to `UpdateScreen`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallStage {
    Preparing,
    Downloading,
    Installing,
}

impl InstallStage {
    pub fn label(self, lang: Language, percent: u8) -> String {
        match (lang, self) {
            (Language::En, Self::Preparing) => "Preparing…".to_string(),
            (Language::En, Self::Downloading) => format!("Downloading… {percent}%"),
            (Language::En, Self::Installing) => "Installing and restarting…".to_string(),
            (Language::Fr, Self::Preparing) => "Préparation…".to_string(),
            (Language::Fr, Self::Downloading) => format!("Téléchargement… {percent} %"),
            (Language::Fr, Self::Installing) => "Installation et redémarrage…".to_string(),
        }
    }
}

/// Real-time events emitted during `update_install`, matching Seaow Music's event contract:
/// - `{ type: "stage", stage: "preparing" | "downloading" | "installing" }`
/// - `{ type: "progress", got, total, percent }`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum UpdateInstallEvent {
    Stage { stage: InstallStage },
    Progress { got: u64, total: u64, percent: u8 },
}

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

/// Classifies whether an error message or Win32/WinHTTP error represents a transient transport
/// failure eligible for `300 ms` / `600 ms` retry (`timeout`, `connection reset`, `connection closed`,
/// `broken pipe`, WinHTTP `12002` timeout / `12029` cannot connect / `12030` connection aborted /
/// `12031` connection reset / `12152` invalid server response).
pub fn is_transient_transport_message(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("connection reset")
        || lower.contains("connection closed")
        || lower.contains("connection aborted")
        || lower.contains("broken pipe")
        || lower.contains("12002")
        || lower.contains("12029")
        || lower.contains("12030")
        || lower.contains("12031")
        || lower.contains("12152")
        || lower.contains("0x80072ee2")
        || lower.contains("0x80072efd")
        || lower.contains("0x80072efe")
        || lower.contains("0x80072eff")
}

/// Executes `op` up to 3 attempts total with exponential backoff (`300 ms`, then `600 ms`)
/// **exclusively** when `err.is_transient()` is `true`.
pub fn retry_with_backoff<T, F>(mut op: F) -> Result<T, UpdateError>
where
    F: FnMut(usize) -> Result<T, UpdateError>,
{
    const BACKOFFS_MS: [u64; 2] = [300, 600];
    let mut attempt = 0usize;
    loop {
        match op(attempt) {
            Ok(val) => return Ok(val),
            Err(err) => {
                if attempt < BACKOFFS_MS.len() && err.is_transient() {
                    std::thread::sleep(Duration::from_millis(BACKOFFS_MS[attempt]));
                    attempt += 1;
                } else {
                    return Err(err);
                }
            }
        }
    }
}

fn fetch_pinned_https_streaming<F>(
    pinned: &PinnedHttpsUrl,
    max_bytes: usize,
    mut on_chunk: F,
) -> Result<Vec<u8>, UpdateError>
where
    F: FnMut(u64, u64),
{
    unsafe {
        let ua = to_wide_null(concat!(
            "MyGiga-Updater/",
            env!("CARGO_PKG_VERSION"),
            " (Windows NT 10.0; Win64; x64)"
        ));
        let session = WinHttpHandle(WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(UpdateError::TransientNetwork(
                "WinHttpOpen a échoué".to_string(),
            ));
        }

        let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 20_000);

        let host_w = to_wide_null(&pinned.host);
        let connect = WinHttpHandle(WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), 443, 0));
        if connect.0.is_null() {
            return Err(UpdateError::TransientNetwork(
                "WinHttpConnect(cdn.seaow.com:443) a échoué".to_string(),
            ));
        }

        let verb_w = to_wide_null("GET");
        let path_w = to_wide_null(&pinned.path_and_query);
        let request = WinHttpHandle(WinHttpOpenRequest(
            connect.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err(UpdateError::TransientNetwork(
                "WinHttpOpenRequest a échoué".to_string(),
            ));
        }

        let no_cache_hdr = to_wide_null(
            "Cache-Control: no-cache, no-store, must-revalidate\r\nPragma: no-cache\r\n",
        );
        let _ = WinHttpAddRequestHeaders(
            request.0,
            &no_cache_hdr[..no_cache_hdr.len().saturating_sub(1)],
            WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
        );

        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(|e| {
            let msg = format!("WinHttpSendRequest : {e}");
            if is_transient_transport_message(&msg) {
                UpdateError::TransientNetwork(msg)
            } else {
                UpdateError::Io(msg)
            }
        })?;

        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|e| {
            let msg = format!("WinHttpReceiveResponse : {e}");
            if is_transient_transport_message(&msg) {
                UpdateError::TransientNetwork(msg)
            } else {
                UpdateError::Io(msg)
            }
        })?;

        let mut status_code = 0u32;
        let mut sc_len = std::mem::size_of::<u32>() as u32;
        let mut idx = 0u32;
        let _ = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut sc_len,
            &mut idx,
        );

        if !(200..300).contains(&status_code) {
            return Err(UpdateError::HttpStatus {
                code: status_code,
                message: format!("GET {}", pinned.path_and_query),
            });
        }

        let mut content_len = 0u64;
        let mut cl_len = std::mem::size_of::<u64>() as u32;
        idx = 0;
        let total_bytes = if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER64,
            PCWSTR::null(),
            Some((&mut content_len as *mut u64).cast()),
            &mut cl_len,
            &mut idx,
        )
        .is_ok()
        {
            content_len
        } else {
            0
        };

        if total_bytes as usize > max_bytes {
            return Err(UpdateError::InvalidManifest(format!(
                "taille de réponse excessive ({total_bytes} octets)"
            )));
        }

        let cap = if total_bytes > 0 {
            (total_bytes as usize).min(max_bytes)
        } else {
            64 * 1024
        };
        let mut body = Vec::with_capacity(cap);
        let mut chunk = vec![0u8; 64 * 1024];
        on_chunk(0, total_bytes);

        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut avail).map_err(|e| {
                let msg = format!("WinHttpQueryDataAvailable : {e}");
                if is_transient_transport_message(&msg) {
                    UpdateError::TransientNetwork(msg)
                } else {
                    UpdateError::Io(msg)
                }
            })?;
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(chunk.len()) as u32;
            let mut read = 0u32;
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), to_read, &mut read).map_err(
                |e| {
                    let msg = format!("WinHttpReadData : {e}");
                    if is_transient_transport_message(&msg) {
                        UpdateError::TransientNetwork(msg)
                    } else {
                        UpdateError::Io(msg)
                    }
                },
            )?;
            if read == 0 {
                break;
            }
            if body.len() + (read as usize) > max_bytes {
                return Err(UpdateError::InvalidManifest(
                    "limite maximale de téléchargement dépassée".to_string(),
                ));
            }
            body.extend_from_slice(&chunk[..read as usize]);
            on_chunk(body.len() as u64, total_bytes);
        }

        if total_bytes > 0 && (body.len() as u64) != total_bytes {
            return Err(UpdateError::TransientNetwork(format!(
                "connection closed avant la fin ({} / {total_bytes} octets)",
                body.len()
            )));
        }

        Ok(body)
    }
}

/// Validates a parsed `UpdateManifest` against `current_ver` and returns `Some(AvailableUpdate)`
/// when a strictly newer SemVer exists for `windows-x86_64` with a pinned `cdn.seaow.com` URL.
pub fn evaluate_manifest_for_current(
    manifest: UpdateManifest,
    current_ver: ParsedSemVer,
) -> Result<Option<AvailableUpdate>, UpdateError> {
    let remote_ver = ParsedSemVer::parse(&manifest.version).ok_or_else(|| {
        UpdateError::InvalidManifest(format!("version SemVer invalide '{}'", manifest.version))
    })?;

    let Some(target) = manifest.platforms.get(TARGET_PLATFORM_KEY) else {
        return Ok(None);
    };

    let _ = is_pinned_update_url(&target.url)?;

    if target.signature.trim().is_empty() {
        return Err(UpdateError::InvalidManifest(
            "signature Minisign manquante dans platforms.windows-x86_64".to_string(),
        ));
    }

    if remote_ver <= current_ver {
        return Ok(None);
    }

    Ok(Some(AvailableUpdate {
        version: remote_ver.to_string(),
        notes: manifest.notes.trim().to_string(),
        pub_date: manifest.pub_date,
        url: target.url.clone(),
        signature: target.signature.trim().to_string(),
    }))
}

/// Checks `https://cdn.seaow.com/updates/mygiga/<channel>/latest.json` with up to 3 attempts
/// (`300 ms`, `600 ms` exponential backoff on transient failures) and strict URL pinning.
pub fn update_check(channel: ReleaseChannel) -> Result<Option<AvailableUpdate>, UpdateError> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let url = format!("{}?ts={ts}", channel.manifest_url());
    let pinned = is_pinned_update_url(&url)?;

    let raw_bytes = retry_with_backoff(|_| {
        fetch_pinned_https_streaming(&pinned, MAX_MANIFEST_BYTES, |_, _| {})
    })?;

    let manifest: UpdateManifest = serde_json::from_slice(&raw_bytes)
        .map_err(|e| UpdateError::InvalidManifest(format!("JSON malformé : {e}")))?;

    evaluate_manifest_for_current(manifest, ParsedSemVer::current_compiled())
}

/// Downloads `update.url` into RAM with throttled `0..=100%` progress events, verifies its
/// Minisign `ED` signature in RAM before touching disk, stops background hardware watchers,
/// emits `{ stage: "installing" }` (+ `650 ms` UI settle pause), and performs atomic activation.
pub fn update_install<S, E>(
    update: &AvailableUpdate,
    channel: ReleaseChannel,
    stop_watchers: S,
    mut emit: E,
) -> Result<(), UpdateError>
where
    S: FnOnce(),
    E: FnMut(UpdateInstallEvent),
{
    emit(UpdateInstallEvent::Stage {
        stage: InstallStage::Preparing,
    });

    let pinned_bin = is_pinned_update_url(&update.url)?;
    let pubkey = resolve_active_updater_pubkey(channel);

    emit(UpdateInstallEvent::Stage {
        stage: InstallStage::Downloading,
    });

    let verified_buffer = retry_with_backoff(|_| {
        let mut last_emitted_pct: Option<u8> = None;
        fetch_pinned_https_streaming(&pinned_bin, MAX_UPDATE_BINARY_BYTES, |got, total| {
            let pct = match got.saturating_mul(100).checked_div(total) {
                Some(p) => p.min(100) as u8,
                None if got == 0 => 0,
                None => 50,
            };
            if last_emitted_pct != Some(pct) {
                last_emitted_pct = Some(pct);
                emit(UpdateInstallEvent::Progress {
                    got,
                    total,
                    percent: pct,
                });
            }
        })
    })?;

    let total_len = verified_buffer.len() as u64;
    emit(UpdateInstallEvent::Progress {
        got: total_len,
        total: total_len,
        percent: 100,
    });

    // CRITICAL Zero-Trust Invariant: verify Ed25519 + Blake2b-512 Minisign signature in RAM
    // BEFORE stopping watchers or writing a single byte to disk!
    let normalized_sig_box = verify_minisign_bytes(&verified_buffer, &update.signature, &pubkey)?;

    emit(UpdateInstallEvent::Stage {
        stage: InstallStage::Installing,
    });

    stop_watchers();

    // Let the fullscreen UpdateScreen render 100% + "Installation et redémarrage…" cleanly.
    std::thread::sleep(Duration::from_millis(650));

    if update.url.to_ascii_lowercase().ends_with("-setup.exe") {
        launch_verified_silent_setup_and_exit(channel, &verified_buffer, &update.version)
    } else {
        activate_verified_shadow_binary_and_restart(
            channel,
            &verified_buffer,
            &normalized_sig_box,
            &update.version,
        )
    }
}
