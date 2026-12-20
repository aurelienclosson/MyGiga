//! Native Win32 & COM system integration for `MyGiga-Setup.exe` (`CREATE_NO_WINDOW`, zero popups).
//!
//! Owns `AttachConsole`, `TokenElevation` / `ShellExecuteW("runas")`, HiDPI work-area centering,
//! `IFileOpenDialog` folder picker, `IShellLinkW` `.lnk` shortcuts, path-scoped process termination,
//! and self-deletion scheduling; re-exports registry & Scheduled Task operations from [`registry`].

pub mod registry;
pub use self::registry::*;

use anyhow::{anyhow, bail, Context, Result};
use eframe::egui;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, MAX_PATH, RECT};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Console::{
    AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, TerminateProcess,
    WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_Programs, FileOpenDialog, IFileOpenDialog,
    IShellItem, IShellLinkW, SHCreateItemFromParsingName, SHGetKnownFolderPath, ShellExecuteW,
    ShellLink, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, KF_FLAG_DEFAULT, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETWORKAREA, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

pub const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Constructs an external `Command` with `CREATE_NO_WINDOW` (`0x08000000`) to prevent console flashes.
pub fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW_FLAG);
    cmd
}

/// Attaches to the parent console only when no existing stdout/stderr pipe handle is open.
pub fn attach_parent_console_if_needed() {
    unsafe {
        let stdout_valid = match GetStdHandle(STD_OUTPUT_HANDLE) {
            Ok(h) => !h.is_invalid() && !h.0.is_null(),
            Err(_) => false,
        };
        let stderr_valid = match GetStdHandle(STD_ERROR_HANDLE) {
            Ok(h) => !h.is_invalid() && !h.0.is_null(),
            Err(_) => false,
        };
        if !stdout_valid && !stderr_valid {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Checks whether the current process holds an elevated Administrator token (`TokenElevation`).
pub fn is_elevated_admin() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// Relaunches the current installer executable requesting UAC elevation (`ShellExecuteW("runas")`).
pub fn relaunch_as_admin(extra_args: &[String]) -> Result<bool> {
    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy();
    let verb = to_wide_null("runas");
    let file = to_wide_null(&exe_str);

    let joined_params = extra_args
        .iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let params_wide = to_wide_null(&joined_params);

    let hinst = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            if joined_params.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(params_wide.as_ptr())
            },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    let code = hinst.0 as isize;
    if code > 32 {
        Ok(true)
    } else if code == 5 || code == 1223 {
        Ok(false)
    } else {
        bail!("Échec ShellExecuteW(runas), code Win32={code}");
    }
}

/// Computes a centered viewport inside the primary work area (`SPI_GETWORKAREA`, HiDPI-safe),
/// reserving the outer Win32 titlebar and frame so the window never overlaps the taskbar.
pub fn compute_centered_window(desired_w: f32, desired_h: f32) -> (egui::Pos2, egui::Vec2) {
    const TITLEBAR_PT: f32 = 38.0;
    const FRAME_W_PT: f32 = 16.0;

    unsafe {
        let mut work_rect = RECT::default();
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work_rect as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok();

        let dpi = GetDpiForSystem();
        let scale = if dpi >= 96 { (dpi as f32) / 96.0 } else { 1.0 };

        if ok && work_rect.right > work_rect.left && work_rect.bottom > work_rect.top {
            let left_pt = (work_rect.left as f32) / scale;
            let top_pt = (work_rect.top as f32) / scale;
            let right_pt = (work_rect.right as f32) / scale;
            let bottom_pt = (work_rect.bottom as f32) / scale;

            let avail_w = (right_pt - left_pt - 24.0 - FRAME_W_PT).max(420.0);
            let avail_h = (bottom_pt - top_pt - 24.0 - TITLEBAR_PT).max(380.0);

            let final_w = desired_w.min(avail_w);
            let final_h = desired_h.min(avail_h);

            let total_w = final_w + FRAME_W_PT;
            let total_h = final_h + TITLEBAR_PT;

            let x = (left_pt + ((right_pt - left_pt) - total_w) * 0.5).max(left_pt + 8.0);
            let y = (top_pt + ((bottom_pt - top_pt) - total_h) * 0.5).max(top_pt + 8.0);

            (egui::pos2(x, y), egui::vec2(final_w, final_h))
        } else {
            (egui::pos2(420.0, 180.0), egui::vec2(desired_w, desired_h))
        }
    }
}

struct ComApartmentGuard(bool);

impl ComApartmentGuard {
    fn init() -> Self {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            Self(hr.is_ok())
        }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Opens the native Windows 11 folder picker dialog (`IFileOpenDialog` + `FOS_PICKFOLDERS`).
pub fn pick_folder_dialog(initial_dir: &Path) -> Option<PathBuf> {
    let _com = ComApartmentGuard::init();
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
            .ok()?;

        let title = to_wide_null("Choisir le dossier d'installation de MyGiga");
        let _ = dialog.SetTitle(PCWSTR(title.as_ptr()));

        let start_dir = if initial_dir.is_dir() {
            Some(initial_dir.to_path_buf())
        } else {
            initial_dir
                .parent()
                .filter(|p| p.is_dir())
                .map(Path::to_path_buf)
        };
        if let Some(dir) = start_dir {
            let wide_dir = to_wide_null(&dir.to_string_lossy());
            if let Ok(folder_item) =
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide_dir.as_ptr()), None)
            {
                let _ = dialog.SetFolder(&folder_item);
            }
        }

        if dialog.Show(HWND::default()).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let chosen = pwstr_to_string_and_free(pwstr);
        if chosen.is_empty() {
            None
        } else {
            Some(PathBuf::from(chosen))
        }
    }
}

unsafe fn pwstr_to_string_and_free(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.0.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr.0, len);
    let s = String::from_utf16_lossy(slice);
    CoTaskMemFree(Some(ptr.0.cast()));
    s
}

fn query_known_folder(rfid: &GUID) -> Option<PathBuf> {
    unsafe {
        let pwstr = SHGetKnownFolderPath(rfid, KF_FLAG_DEFAULT, HANDLE::default()).ok()?;
        let s = pwstr_to_string_and_free(pwstr);
        if s.is_empty() {
            None
        } else {
            Some(PathBuf::from(s))
        }
    }
}

pub fn known_folder_desktop() -> Option<PathBuf> {
    query_known_folder(&FOLDERID_Desktop).or_else(dirs::desktop_dir)
}

pub fn known_folder_start_menu_programs(is_admin: bool) -> Option<PathBuf> {
    if is_admin {
        query_known_folder(&FOLDERID_CommonPrograms)
            .or_else(|| query_known_folder(&FOLDERID_Programs))
    } else {
        query_known_folder(&FOLDERID_Programs)
    }
}

/// Creates a real Windows `.lnk` shortcut via Win32 COM (`IShellLinkW` + `IPersistFile`), zero PowerShell.
pub fn create_shortcut_lnk(
    lnk_path: &Path,
    target_exe: &Path,
    working_dir: &Path,
    description: &str,
) -> Result<()> {
    if let Some(parent) = lnk_path.parent() {
        fs::create_dir_all(parent).with_context(|| {
            format!(
                "Impossible de créer le dossier parent du raccourci {}",
                parent.display()
            )
        })?;
    }

    let _com = ComApartmentGuard::init();
    unsafe {
        let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| anyhow!("CoCreateInstance(ShellLink) a échoué : {e}"))?;

        let target_w = to_wide_null(&target_exe.to_string_lossy());
        let work_w = to_wide_null(&working_dir.to_string_lossy());
        let desc_w = to_wide_null(description);
        let lnk_w = to_wide_null(&lnk_path.to_string_lossy());

        shell_link
            .SetPath(PCWSTR(target_w.as_ptr()))
            .map_err(|e| anyhow!("IShellLinkW::SetPath a échoué : {e}"))?;
        shell_link
            .SetWorkingDirectory(PCWSTR(work_w.as_ptr()))
            .map_err(|e| anyhow!("IShellLinkW::SetWorkingDirectory a échoué : {e}"))?;
        shell_link
            .SetDescription(PCWSTR(desc_w.as_ptr()))
            .map_err(|e| anyhow!("IShellLinkW::SetDescription a échoué : {e}"))?;
        shell_link
            .SetIconLocation(PCWSTR(target_w.as_ptr()), 0)
            .map_err(|e| anyhow!("IShellLinkW::SetIconLocation a échoué : {e}"))?;

        let persist: IPersistFile = shell_link
            .cast()
            .map_err(|e| anyhow!("Cast IShellLinkW -> IPersistFile échoué : {e}"))?;
        persist
            .Save(PCWSTR(lnk_w.as_ptr()), true)
            .map_err(|e| anyhow!("IPersistFile::Save({}) a échoué : {e}", lnk_path.display()))?;
    }
    Ok(())
}

/// Reads the target executable path of an existing `.lnk` file via Win32 COM (`IShellLinkW::GetPath`).
pub fn read_shortcut_target(lnk_path: &Path) -> Option<PathBuf> {
    if !lnk_path.is_file() {
        return None;
    }
    let _com = ComApartmentGuard::init();
    unsafe {
        let shell_link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = shell_link.cast().ok()?;
        let lnk_w = to_wide_null(&lnk_path.to_string_lossy());
        persist.Load(PCWSTR(lnk_w.as_ptr()), STGM_READ).ok()?;

        let mut buf = [0u16; MAX_PATH as usize];
        shell_link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if len == 0 {
            None
        } else {
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
        }
    }
}

/// Terminates any running `MyGiga.exe` or legacy `giga-helper-a16.exe` process by image name
/// via native Win32 `CreateToolhelp32Snapshot` + `OpenProcess(PROCESS_TERMINATE)` + `TerminateProcess`
/// (never invoking `taskkill.exe`, which fails on windowless tray processes).
pub fn stop_running_instances_by_names(exe_names_lower: &[&str]) -> usize {
    let self_pid = std::process::id();
    let mut terminated = 0usize;

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return 0;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid != 0 && pid != self_pid {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe_name = String::from_utf16_lossy(&entry.szExeFile[..len])
                        .trim()
                        .to_ascii_lowercase();

                    if exe_names_lower.iter().any(|&wanted| wanted == exe_name) {
                        if let Ok(proc_handle) =
                            OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid)
                        {
                            if TerminateProcess(proc_handle, 0).is_ok() {
                                let _ = WaitForSingleObject(proc_handle, 1500);
                                terminated += 1;
                            }
                            let _ = CloseHandle(proc_handle);
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    terminated
}

/// Terminates running processes ONLY when their full image path matches `target_exe`.
pub fn stop_running_exe_at_path(target_exe: &Path) -> usize {
    if !target_exe.exists() {
        return 0;
    }
    let target_norm = normalize_path_for_compare(target_exe);
    let self_pid = std::process::id();
    let mut terminated = 0usize;

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return 0;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid != 0 && pid != self_pid {
                    if let Ok(proc_handle) = OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                        false,
                        pid,
                    ) {
                        let mut path_buf = [0u16; 1024];
                        let mut size = path_buf.len() as u32;
                        if QueryFullProcessImageNameW(
                            proc_handle,
                            PROCESS_NAME_WIN32,
                            PWSTR(path_buf.as_mut_ptr()),
                            &mut size,
                        )
                        .is_ok()
                            && size > 0
                        {
                            let proc_path =
                                PathBuf::from(String::from_utf16_lossy(&path_buf[..size as usize]));
                            if normalize_path_for_compare(&proc_path) == target_norm
                                && TerminateProcess(proc_handle, 0).is_ok()
                            {
                                let _ = WaitForSingleObject(proc_handle, 1500);
                                terminated += 1;
                            }
                        }
                        let _ = CloseHandle(proc_handle);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    terminated
}

/// Schedules hidden (`CREATE_NO_WINDOW`) removal of `Uninstall.exe` and the empty install folder on exit.
pub fn schedule_self_delete_on_exit(self_exe: &Path, install_dir: &Path) {
    let exe_s = normalize_win32_path_string(self_exe);
    let dir_s = normalize_win32_path_string(install_dir);
    let cmd_arg = format!(
        "ping 127.0.0.1 -n 2 > nul & del /f /q \"{exe_s}\" > nul 2>&1 & rmdir \"{dir_s}\" > nul 2>&1"
    );
    let _ = hidden_command("cmd.exe").args(["/C", &cmd_arg]).spawn();
}

pub fn normalize_win32_path_string(p: &Path) -> String {
    let raw = p.to_string_lossy();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

pub fn normalize_path_for_compare(p: &Path) -> String {
    let canonical = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    normalize_win32_path_string(&canonical)
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_window_stays_inside_positive_workarea() {
        let (pos, size) = compute_centered_window(576.0, 648.0);
        assert!(size.x >= 420.0 && size.x <= 576.0);
        assert!(size.y >= 380.0 && size.y <= 648.0);
        assert!(pos.x >= 0.0 && pos.y >= 0.0);
    }

    #[test]
    fn com_shortcut_lnk_creation_and_readback_in_temp_dir() {
        let tmp = std::env::temp_dir().join(format!("mygiga_lnk_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let fake_exe = tmp.join("MyGiga.exe");
        fs::write(&fake_exe, b"MZ_TEST").unwrap();
        let lnk = tmp.join("MyGiga.lnk");

        create_shortcut_lnk(&lnk, &fake_exe, &tmp, "MyGiga Test Shortcut")
            .expect("Création .lnk via COM IShellLinkW réussie");
        assert!(lnk.is_file());

        let target = read_shortcut_target(&lnk).expect("Lecture de la cible .lnk réussie");
        assert_eq!(
            normalize_path_for_compare(&target),
            normalize_path_for_compare(&fake_exe)
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
