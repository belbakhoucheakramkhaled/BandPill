use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Gdi::{DrawTextW, DRAW_TEXT_FORMAT, DT_NOPREFIX, HDC};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, ShellExecuteW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn to_wide_chars(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn gdi_draw_text(hdc: HDC, text: &str, rect: &mut RECT, flags: DRAW_TEXT_FORMAT) -> i32 {
    let mut wide = to_wide_chars(text);
    let len = wide.len().saturating_sub(1);
    unsafe { DrawTextW(hdc, &mut wide[..len], rect, flags | DT_NOPREFIX) }
}

pub fn format_speed(bytes_per_sec: f64) -> String {
    if bytes_per_sec < 1024.0 {
        format!("{:.0} B/s", bytes_per_sec)
    } else if bytes_per_sec < 1024.0 * 1024.0 {
        format!("{:.1} KB/s", bytes_per_sec / 1024.0)
    } else {
        format!("{:.1} MB/s", bytes_per_sec / (1024.0 * 1024.0))
    }
}

pub fn format_usage(mb_val: f64, mode: &str) -> (String, String, String) {
    match mode {
        "AUTO" => {
            if mb_val >= 1024.0 {
                let gb_val = mb_val / 1024.0;
                let num = if gb_val < 10.0 {
                    format!("{:.1}", gb_val)
                } else {
                    format!("{:.0}", gb_val)
                };
                let full = format!("{} GB", num);
                (num, "GB".to_string(), full)
            } else {
                let num = format!("{:.0}", mb_val.round());
                let full = format!("{} MB", num);
                (num, "MB".to_string(), full)
            }
        }
        "MB_COMPACT" => {
            let num = format!("{:.0}", mb_val.round());
            let full = format!("{}MB", num);
            (num, "MB".to_string(), full)
        }
        _ => {
            // "MB" default
            let num = format!("{:.0}", mb_val.round());
            let full = format!("{} MB", num);
            (num, "MB".to_string(), full)
        }
    }
}

static IS_ADMIN_CACHE: OnceLock<bool> = OnceLock::new();

pub fn is_admin() -> bool {
    *IS_ADMIN_CACHE.get_or_init(|| unsafe {
        let mut token = HANDLE(ptr::null_mut());
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut std::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    })
}

const B64_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i] as u32;
        let b1 = if i + 1 < data.len() {
            data[i + 1] as u32
        } else {
            0
        };
        let b2 = if i + 2 < data.len() {
            data[i + 2] as u32
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(B64_CHARS[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < data.len() {
            out.push(B64_CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < data.len() {
            out.push(B64_CHARS[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

pub fn encode_powershell_script(script: &str) -> String {
    let utf16_bytes: Vec<u8> = script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    base64_encode(&utf16_bytes)
}

// Use the Windows system copy even when running from a writable download folder.
pub(crate) fn powershell_path() -> Option<std::path::PathBuf> {
    let mut buf = [0; 1024];
    let n =
        unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buf)) }
            as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    Some(
        Path::new(&String::from_utf16_lossy(&buf[..n]))
            .join(r"WindowsPowerShell\v1.0\powershell.exe"),
    )
}

// User-controlled strings must remain data, including typographic quotation
// marks that Windows PowerShell can interpret as string delimiters.
pub fn powershell_string(value: &str) -> String {
    if value.is_ascii() && !value.contains(['\r', '\n', '\0']) {
        return format!("'{}'", value.replace('\'', "''"));
    }
    format!(
        "[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{}'))",
        base64_encode(value.as_bytes())
    )
}

static IS_ELEVATING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn run_elevated_powershell(script: &str) -> bool {
    let Some(shell) = powershell_path() else {
        return false;
    };
    let encoded = encode_powershell_script(script);
    if is_admin() {
        let res = Command::new(shell)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-EncodedCommand",
                &encoded,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        match res {
            Ok(output) => output.status.success(),
            Err(_) => false,
        }
    } else {
        // Prevent concurrent elevation attempts from spamming UAC prompts
        if IS_ELEVATING
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
            )
            .is_err()
        {
            return false;
        }

        struct ElevationGuard;
        impl Drop for ElevationGuard {
            fn drop(&mut self) {
                IS_ELEVATING.store(false, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let _guard = ElevationGuard;

        let verb = to_wide_chars("runas");
        let file = to_wide_chars(&shell.to_string_lossy());
        let params_str = format!(
            "-NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand {}",
            encoded
        );
        let params = to_wide_chars(&params_str);

        unsafe {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS,
                hwnd: HWND(ptr::null_mut()),
                lpVerb: PCWSTR(verb.as_ptr()),
                lpFile: PCWSTR(file.as_ptr()),
                lpParameters: PCWSTR(params.as_ptr()),
                lpDirectory: PCWSTR(ptr::null()),
                nShow: SW_HIDE.0,
                ..Default::default()
            };
            if ShellExecuteExW(&mut info).is_ok() {
                if !info.hProcess.is_invalid() && !info.hProcess.0.is_null() {
                    // The caller runs in a worker. Do not abandon a firewall change mid-flight.
                    let _ = WaitForSingleObject(
                        info.hProcess,
                        windows::Win32::System::Threading::INFINITE,
                    );
                    let mut exit_code = 1u32;
                    let _ = GetExitCodeProcess(info.hProcess, &mut exit_code);
                    let _ = CloseHandle(info.hProcess);
                    exit_code == 0
                } else {
                    // Launch alone does not confirm the requested change.
                    false
                }
            } else {
                false
            }
        }
    }
}

pub fn open_url_or_command(target: &str) {
    let verb = to_wide_chars("open");
    let file = to_wide_chars(target);
    unsafe {
        ShellExecuteW(
            HWND(ptr::null_mut()),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(ptr::null()),
            PCWSTR(ptr::null()),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}

pub fn atomic_write_file(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("data");
    let tmp_path = path.with_file_name(format!("{}.{}.{}.tmp", file_name, std::process::id(), seq));

    {
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(contents.as_bytes())?;
        let _ = f.sync_all();
    }

    let wide_tmp = to_wide_chars(&tmp_path.to_string_lossy());
    let wide_dst = to_wide_chars(&path.to_string_lossy());
    let moved = unsafe {
        MoveFileExW(
            PCWSTR(wide_tmp.as_ptr()),
            PCWSTR(wide_dst.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .is_ok()
    };

    if moved {
        Ok(())
    } else {
        let fallback = fs::rename(&tmp_path, path);
        if fallback.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        fallback
    }
}

pub fn get_system_dpi_scale() -> f32 {
    let dpi = unsafe { GetDpiForSystem() };
    if dpi == 0 {
        1.0
    } else {
        (dpi as f32 / 96.0).clamp(1.0, 4.0)
    }
}

pub fn get_window_dpi_scale(hwnd: HWND) -> f32 {
    let dpi = if !hwnd.is_invalid() && !hwnd.0.is_null() {
        unsafe { GetDpiForWindow(hwnd) }
    } else {
        0
    };
    if dpi == 0 {
        get_system_dpi_scale()
    } else {
        (dpi as f32 / 96.0).clamp(1.0, 4.0)
    }
}

pub fn scale_px(logical: i32, scale: f32) -> i32 {
    ((logical as f32) * scale).round() as i32
}

pub fn unscale_px(physical: i32, scale: f32) -> i32 {
    if scale <= 0.0 {
        physical
    } else {
        ((physical as f32) / scale).round() as i32
    }
}

/// Launches an elevated copy of BandPill without terminating the current process.
/// Caller is responsible for cleanly shutting down (saving state, removing tray icon, etc.).
pub fn restart_as_admin() -> bool {
    let Ok(exe_path) = std::env::current_exe() else {
        return false;
    };
    let wide_file = to_wide_chars(&exe_path.to_string_lossy());
    let wide_params = to_wide_chars("--restarted-as-admin");
    let verb = to_wide_chars("runas");
    unsafe {
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(wide_file.as_ptr()),
            lpParameters: PCWSTR(wide_params.as_ptr()),
            nShow: windows::Win32::UI::WindowsAndMessaging::SW_SHOW.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).is_ok()
    }
}
