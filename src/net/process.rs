use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr;
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6TABLE_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
    MIB_UDP6TABLE_OWNER_PID, MIB_UDPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetProcessIoCounters, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, IO_COUNTERS,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};

use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::utils::to_wide_chars;

pub const CRITICAL_PROCESSES: &[&str] = &[
    "system",
    "system idle process",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "fontdrvhost.exe",
    "dwm.exe",
    "registry",
    "svchost.exe",
    "dashost.exe",
    "bandpill.exe",
];

pub fn is_critical_process_name(name_or_path: &str) -> bool {
    let trimmed = name_or_path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let file_name = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .to_lowercase();
    let lower_full = trimmed.to_lowercase();

    if CRITICAL_PROCESSES.contains(&file_name.as_str())
        || CRITICAL_PROCESSES.contains(&lower_full.as_str())
        || lower_full == "windows system"
        || lower_full == "windows services"
        || lower_full == "bandpill"
        || file_name == "bandpill"
    {
        return true;
    }

    if let Ok(cur_exe) = std::env::current_exe() {
        let cur_str = cur_exe.to_string_lossy().to_lowercase();
        if !cur_str.is_empty() && lower_full == cur_str {
            return true;
        }
    }

    false
}

pub fn escape_ps_single_quoted(s: &str) -> String {
    s.replace('\'', "''")
}

pub fn sanitize_firewall_rule_name(app_name: &str) -> String {
    let sanitized: String = app_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("BandPill_Cut_{}", sanitized)
}

pub fn build_firewall_block_script(
    exe_paths: &[String],
    rule_name: &str,
) -> Result<String, String> {
    let mut valid_paths = Vec::new();
    for path in exe_paths {
        let trimmed = path.trim();
        if trimmed.is_empty() || trimmed.contains(['\0', '\r', '\n', '"']) {
            return Err(format!("Invalid executable path rejected: {:?}", path));
        }
        valid_paths.push(trimmed);
    }
    if valid_paths.is_empty() {
        return Err("No valid executable paths provided.".to_string());
    }

    let safe_rule = escape_ps_single_quoted(rule_name);
    let mut ps_lines = Vec::new();
    ps_lines.push("$ErrorActionPreference = 'SilentlyContinue'".to_string());
    ps_lines.push(format!("$ruleName = '{}'", safe_rule));
    ps_lines.push(
        "& netsh.exe advfirewall firewall delete rule ('name=' + $ruleName) | Out-Null".to_string(),
    );
    ps_lines.push("$success = $true".to_string());

    for path in valid_paths {
        let safe_path = escape_ps_single_quoted(path);
        ps_lines.push(format!("$p = '{}'", safe_path));
        ps_lines.push(
            "& netsh.exe advfirewall firewall add rule ('name=' + $ruleName) dir=out action=block ('program=' + $p) enable=yes profile=any | Out-Null; if ($LASTEXITCODE -ne 0) { $success = $false }".to_string(),
        );
        ps_lines.push(
            "& netsh.exe advfirewall firewall add rule ('name=' + $ruleName) dir=in action=block ('program=' + $p) enable=yes profile=any | Out-Null; if ($LASTEXITCODE -ne 0) { $success = $false }".to_string(),
        );
    }

    ps_lines.push("if ($success) { exit 0 } else { exit 1 }".to_string());
    Ok(ps_lines.join("\n"))
}

pub fn build_firewall_unblock_script(rule_name: &str) -> String {
    let safe_rule = escape_ps_single_quoted(rule_name);
    format!(
        "$ErrorActionPreference = 'SilentlyContinue'\n$ruleName = '{}'\n& netsh.exe advfirewall firewall delete rule ('name=' + $ruleName) | Out-Null\nexit 0",
        safe_rule
    )
}

pub fn get_common_app_names() -> HashMap<&'static str, &'static str> {
    let mut m = HashMap::new();
    m.insert("chrome", "Google Chrome");
    m.insert("brave", "Brave Browser");
    m.insert("msedge", "Microsoft Edge");
    m.insert("firefox", "Firefox");
    m.insert("opera", "Opera Browser");
    m.insert("discord", "Discord");
    m.insert("spotify", "Spotify");
    m.insert("steam", "Steam");
    m.insert("steamservice", "Steam Service");
    m.insert("telegram", "Telegram");
    m.insert("code", "VS Code");
    m.insert("chatgpt", "ChatGPT");
    m.insert("slack", "Slack");
    m.insert("zoom", "Zoom");
    m.insert("teams", "Microsoft Teams");
    m.insert("python", "Python");
    m.insert("pythonw", "Python");
    m.insert("svchost", "Windows Services");
    m.insert("system", "Windows System");
    m.insert("searchhost", "Windows Search");
    m.insert("startmenuexperiencehost", "Windows Start Menu");
    m.insert("lockapp", "Windows Lockscreen");
    m.insert("runtimebroker", "Runtime Broker");
    m.insert("explorer", "Windows Explorer");
    m.insert("onedrive", "OneDrive");
    m.insert("dropbox", "Dropbox");
    m
}

pub const MIB_TCP_STATE_LISTEN: u32 = 2;

pub fn is_loopback_ipv4(addr_network_order: u32) -> bool {
    // Network byte order stored in little-endian u32 -> lowest byte is first octet
    addr_network_order == 0 || (addr_network_order & 0xFF) == 127
}

pub fn is_loopback_ipv6(addr: &[u8; 16]) -> bool {
    if addr.iter().all(|&b| b == 0) {
        return true;
    }
    if addr[..15].iter().all(|&b| b == 0) && addr[15] == 1 {
        return true;
    }
    if addr[..10].iter().all(|&b| b == 0) && addr[10] == 0xFF && addr[11] == 0xFF && addr[12] == 127
    {
        return true;
    }
    false
}

pub fn is_udp_local_loopback_ipv4(addr_network_order: u32) -> bool {
    (addr_network_order & 0xFF) == 127
}

pub fn is_udp_local_loopback_ipv6(addr: &[u8; 16]) -> bool {
    (addr[..15].iter().all(|&b| b == 0) && addr[15] == 1)
        || (addr[..10].iter().all(|&b| b == 0)
            && addr[10] == 0xFF
            && addr[11] == 0xFF
            && addr[12] == 127)
}

const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

pub fn get_active_network_pids() -> HashSet<u32> {
    let mut pids = HashSet::new();

    // 1. Extended TCP Table (IPv4) - retry with headroom on ERROR_INSUFFICIENT_BUFFER
    unsafe {
        let mut size = 0u32;
        let _ = GetExtendedTcpTable(
            None,
            &mut size,
            true,
            AF_INET.0 as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        );
        for _ in 0..3 {
            if size == 0 {
                break;
            }
            let alloc_size = size.saturating_add(4096);
            let mut buffer = vec![0u8; alloc_size as usize];
            size = alloc_size;
            let rc = GetExtendedTcpTable(
                Some(buffer.as_mut_ptr() as *mut c_void),
                &mut size,
                true,
                AF_INET.0 as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            );
            if rc == 0 {
                let table = &*(buffer.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
                let num_entries = table.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(table.table.as_ptr(), num_entries);
                for row in rows {
                    if row.dwOwningPid > 0
                        && row.dwState != MIB_TCP_STATE_LISTEN
                        && !is_loopback_ipv4(row.dwRemoteAddr)
                    {
                        pids.insert(row.dwOwningPid);
                    }
                }
                break;
            } else if rc != ERROR_INSUFFICIENT_BUFFER {
                break;
            }
        }
    }

    // 2. Extended UDP Table (IPv4) - retry with headroom on ERROR_INSUFFICIENT_BUFFER
    unsafe {
        let mut size = 0u32;
        let _ = GetExtendedUdpTable(
            None,
            &mut size,
            true,
            AF_INET.0 as u32,
            UDP_TABLE_OWNER_PID,
            0,
        );
        for _ in 0..3 {
            if size == 0 {
                break;
            }
            let alloc_size = size.saturating_add(4096);
            let mut buffer = vec![0u8; alloc_size as usize];
            size = alloc_size;
            let rc = GetExtendedUdpTable(
                Some(buffer.as_mut_ptr() as *mut c_void),
                &mut size,
                true,
                AF_INET.0 as u32,
                UDP_TABLE_OWNER_PID,
                0,
            );
            if rc == 0 {
                let table = &*(buffer.as_ptr() as *const MIB_UDPTABLE_OWNER_PID);
                let num_entries = table.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(table.table.as_ptr(), num_entries);
                for row in rows {
                    if row.dwOwningPid > 0 && !is_udp_local_loopback_ipv4(row.dwLocalAddr) {
                        pids.insert(row.dwOwningPid);
                    }
                }
                break;
            } else if rc != ERROR_INSUFFICIENT_BUFFER {
                break;
            }
        }
    }

    // 3. Extended TCP Table (IPv6) - retry with headroom on ERROR_INSUFFICIENT_BUFFER
    unsafe {
        let mut size = 0u32;
        let _ = GetExtendedTcpTable(
            None,
            &mut size,
            true,
            AF_INET6.0 as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        );
        for _ in 0..3 {
            if size == 0 {
                break;
            }
            let alloc_size = size.saturating_add(4096);
            let mut buffer = vec![0u8; alloc_size as usize];
            size = alloc_size;
            let rc = GetExtendedTcpTable(
                Some(buffer.as_mut_ptr() as *mut c_void),
                &mut size,
                true,
                AF_INET6.0 as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            );
            if rc == 0 {
                let table = &*(buffer.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
                let num_entries = table.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(table.table.as_ptr(), num_entries);
                for row in rows {
                    if row.dwOwningPid > 0
                        && row.dwState != MIB_TCP_STATE_LISTEN
                        && !is_loopback_ipv6(&row.ucRemoteAddr)
                    {
                        pids.insert(row.dwOwningPid);
                    }
                }
                break;
            } else if rc != ERROR_INSUFFICIENT_BUFFER {
                break;
            }
        }
    }

    // 4. Extended UDP Table (IPv6) - retry with headroom on ERROR_INSUFFICIENT_BUFFER
    unsafe {
        let mut size = 0u32;
        let _ = GetExtendedUdpTable(
            None,
            &mut size,
            true,
            AF_INET6.0 as u32,
            UDP_TABLE_OWNER_PID,
            0,
        );
        for _ in 0..3 {
            if size == 0 {
                break;
            }
            let alloc_size = size.saturating_add(4096);
            let mut buffer = vec![0u8; alloc_size as usize];
            size = alloc_size;
            let rc = GetExtendedUdpTable(
                Some(buffer.as_mut_ptr() as *mut c_void),
                &mut size,
                true,
                AF_INET6.0 as u32,
                UDP_TABLE_OWNER_PID,
                0,
            );
            if rc == 0 {
                let table = &*(buffer.as_ptr() as *const MIB_UDP6TABLE_OWNER_PID);
                let num_entries = table.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(table.table.as_ptr(), num_entries);
                for row in rows {
                    if row.dwOwningPid > 0 && !is_udp_local_loopback_ipv6(&row.ucLocalAddr) {
                        pids.insert(row.dwOwningPid);
                    }
                }
                break;
            } else if rc != ERROR_INSUFFICIENT_BUFFER {
                break;
            }
        }
    }

    pids
}

pub fn get_process_io(pid: u32) -> Option<(u64, u64)> {
    unsafe {
        // PROCESS_QUERY_LIMITED_INFORMATION is sufficient for GetProcessIoCounters on Vista+
        // and avoids ACCESS_DENIED on protected/elevated processes when running non-elevated.
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if let Ok(h) = handle {
            if !h.is_invalid() {
                let mut io = IO_COUNTERS::default();
                let res = GetProcessIoCounters(h, &mut io);
                let _ = CloseHandle(h);
                if res.is_ok() {
                    return Some((io.ReadTransferCount, io.WriteTransferCount));
                }
            }
        }
    }
    None
}

fn process_image_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(String::from_utf16_lossy(&buf[..size as usize]))
    }
}

pub fn get_process_info(
    pid: u32,
    name_cache: &mut HashMap<String, String>,
    path_cache: &mut HashMap<String, String>,
) -> (String, String, String) {
    if pid == 0 {
        return (
            "System Idle Process".to_string(),
            "System Idle Process".to_string(),
            String::new(),
        );
    }
    if pid == 4 {
        return ("System".to_string(), "System".to_string(), String::new());
    }

    let mut exe_path = process_image_path(pid).unwrap_or_default();
    let mut exe_name = exe_path.rsplit('\\').next().unwrap_or_default().to_owned();

    // Fallback using Toolhelp snapshot if QueryFullProcessImageName failed
    if exe_name.is_empty() {
        unsafe {
            if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                let mut entry = PROCESSENTRY32W {
                    dwSize: size_of::<PROCESSENTRY32W>() as u32,
                    ..Default::default()
                };
                if Process32FirstW(snap, &mut entry).is_ok() {
                    loop {
                        if entry.th32ProcessID == pid {
                            let len = entry
                                .szExeFile
                                .iter()
                                .position(|&c| c == 0)
                                .unwrap_or(entry.szExeFile.len());
                            exe_name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                            break;
                        }
                        if Process32NextW(snap, &mut entry).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
        }
    }

    if exe_name.is_empty() {
        exe_name = format!("pid-{}", pid);
    }

    if !exe_path.is_empty() {
        path_cache.insert(exe_name.clone(), exe_path.clone());
    } else if let Some(cached_path) = path_cache.get(&exe_name) {
        exe_path = cached_path.clone();
    }

    if let Some(cached) = name_cache.get(&exe_name) {
        return (cached.clone(), exe_name, exe_path);
    }

    let friendly = display_name(&exe_name, &exe_path);
    name_cache.insert(exe_name.clone(), friendly.clone());
    (friendly, exe_name, exe_path)
}

fn display_name(exe_name: &str, exe_path: &str) -> String {
    let mut friendly = String::new();

    // Try reading FileDescription from FileVersionInfo
    if !exe_path.is_empty() {
        let wide_path = to_wide_chars(exe_path);
        unsafe {
            let mut handle = 0u32;
            let size = GetFileVersionInfoSizeW(PCWSTR(wide_path.as_ptr()), Some(&mut handle));
            if size > 0 {
                let mut buffer = vec![0u8; size as usize];
                if GetFileVersionInfoW(
                    PCWSTR(wide_path.as_ptr()),
                    0,
                    size,
                    buffer.as_mut_ptr() as *mut c_void,
                )
                .is_ok()
                {
                    // Query \VarFileInfo\Translation first so non-US-English and neutral binaries resolve properly
                    let mut sub_blocks: Vec<String> = Vec::new();
                    let trans_query = to_wide_chars(r"\VarFileInfo\Translation");
                    let mut trans_ptr: *mut c_void = ptr::null_mut();
                    let mut trans_len = 0u32;
                    if VerQueryValueW(
                        buffer.as_ptr() as *const c_void,
                        PCWSTR(trans_query.as_ptr()),
                        &mut trans_ptr,
                        &mut trans_len,
                    )
                    .as_bool()
                        && !trans_ptr.is_null()
                        && trans_len >= 4
                    {
                        let pair_count = (trans_len as usize) / 4;
                        let pairs =
                            std::slice::from_raw_parts(trans_ptr as *const [u16; 2], pair_count);
                        for &[lang, codepage] in pairs {
                            sub_blocks.push(format!(
                                r"\StringFileInfo\{:04x}{:04x}\FileDescription",
                                lang, codepage
                            ));
                        }
                    }
                    sub_blocks.push(r"\StringFileInfo\040904b0\FileDescription".to_string());
                    sub_blocks.push(r"\StringFileInfo\000004b0\FileDescription".to_string());

                    for block in sub_blocks {
                        let sub_block = to_wide_chars(&block);
                        let mut lp_buffer: *mut c_void = ptr::null_mut();
                        let mut len = 0u32;
                        if VerQueryValueW(
                            buffer.as_ptr() as *const c_void,
                            PCWSTR(sub_block.as_ptr()),
                            &mut lp_buffer,
                            &mut len,
                        )
                        .as_bool()
                            && !lp_buffer.is_null()
                            && len > 0
                        {
                            let slice =
                                std::slice::from_raw_parts(lp_buffer as *const u16, len as usize);
                            let s = String::from_utf16_lossy(slice)
                                .trim_matches('\0')
                                .trim()
                                .to_string();
                            if !s.is_empty() {
                                friendly = s;
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    if friendly.is_empty() {
        let lower = exe_name.to_lowercase().replace(".exe", "");
        let common = get_common_app_names();
        if let Some(&name) = common.get(lower.as_str()) {
            friendly = name.to_string();
        } else {
            // Capitalize first letter
            let mut chars = lower.chars();
            friendly = match chars.next() {
                None => exe_name.to_owned(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            };
        }
    }

    friendly
}

pub fn block_program_network(exe_paths: &[String], app_name: &str) -> (bool, String) {
    if exe_paths.is_empty() {
        return (
            false,
            format!(
                "Cannot cut network for {}: No executable path identified.",
                app_name
            ),
        );
    }
    if is_critical_process_name(app_name) {
        return (
            false,
            format!(
                "Cannot block network for {}: Protected system/BandPill process.",
                app_name
            ),
        );
    }
    for path in exe_paths {
        if is_critical_process_name(path) {
            return (
                false,
                format!(
                    "Cannot block network for {}: Protected system/BandPill process.",
                    app_name
                ),
            );
        }
    }

    let rule_name = sanitize_firewall_rule_name(app_name);
    let script = match build_firewall_block_script(exe_paths, &rule_name) {
        Ok(s) => s,
        Err(err) => return (false, err),
    };

    let ok = crate::utils::run_elevated_powershell(&script);
    if ok {
        (
            true,
            format!(
                "Cut internet connection for {}. Process remains running.",
                app_name
            ),
        )
    } else {
        (
            false,
            "Failed to apply firewall rule (Admin prompt required).".to_string(),
        )
    }
}

pub fn unblock_program_network(app_name: &str) -> (bool, String) {
    let rule_name = sanitize_firewall_rule_name(app_name);
    let script = build_firewall_unblock_script(&rule_name);
    let ok = crate::utils::run_elevated_powershell(&script);
    if ok {
        (
            true,
            format!("Restored internet connection for {}.", app_name),
        )
    } else {
        (false, "Failed to remove firewall rule.".to_string())
    }
}

pub fn kill_process_by_pid(pid: u32, exe_name: &str) -> (bool, String) {
    if pid == 0 || pid == 4 {
        return (
            false,
            "Cannot terminate Windows System process.".to_string(),
        );
    }
    if pid == std::process::id() {
        return (false, "Cannot terminate BandPill itself.".to_string());
    }

    let resolved_exe = if exe_name.trim().is_empty() {
        let mut nc = HashMap::new();
        let mut pc = HashMap::new();
        let (_, exe, _) = get_process_info(pid, &mut nc, &mut pc);
        exe
    } else {
        exe_name.to_string()
    };

    if is_critical_process_name(&resolved_exe) {
        return (
            false,
            format!(
                "Cannot terminate {}: Critical Windows/BandPill process.",
                resolved_exe
            ),
        );
    }

    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, false, pid);
        if let Ok(h) = handle {
            if !h.is_invalid() {
                let res = TerminateProcess(h, 1);
                let _ = CloseHandle(h);
                if res.is_ok() {
                    return (true, format!("Successfully stopped PID {}.", pid));
                }
            }
        }
    }

    // Fallback: taskkill /F /PID
    let output = Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .creation_flags(0x08000000)
        .output();

    match output {
        Ok(out) => {
            if out.status.success() {
                (true, format!("Force-killed PID {}.", pid))
            } else {
                (
                    false,
                    "Access denied. Try running as Administrator.".to_string(),
                )
            }
        }
        Err(e) => (false, format!("Failed to execute taskkill: {}", e)),
    }
}

pub fn resolve_known_exes_for_app_name(app_name: &str) -> Vec<String> {
    // A running-app refresh compares many display names against the saved selections.
    static ALIASES: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    let aliases = ALIASES.get_or_init(|| {
        let mut index = HashMap::<String, Vec<String>>::new();
        let mut add = |alias: String, exe: String| {
            let entries = index.entry(alias).or_default();
            if !entries.contains(&exe) {
                entries.push(exe);
            }
        };
        for (stem, display) in get_common_app_names() {
            let exe = format!("{stem}.exe");
            for alias in [stem.to_owned(), display.to_lowercase(), exe.clone()] {
                add(alias, exe.clone());
            }
        }
        add("edge".into(), "msedge.exe".into());
        add("vscode".into(), "code.exe".into());
        index
    });
    aliases
        .get(&app_name.trim().to_lowercase())
        .cloned()
        .unwrap_or_default()
}

pub fn matches_process_target(
    exe_name: &str,
    target_names: &[String],
    target_exes: &[String],
) -> bool {
    let lower_exe = exe_name.trim().to_lowercase();
    if lower_exe.is_empty() || is_critical_process_name(&lower_exe) {
        return false;
    }

    if target_exes
        .iter()
        .any(|e| e.trim().to_lowercase() == lower_exe)
    {
        return true;
    }

    let exe_stem = lower_exe.strip_suffix(".exe").unwrap_or(&lower_exe);

    for target in target_names {
        let t = target.trim().to_lowercase();
        if t.is_empty() {
            continue;
        }
        if t == lower_exe || t == exe_stem {
            return true;
        }
        let known = resolve_known_exes_for_app_name(&t);
        if known.iter().any(|k| k == &lower_exe) {
            return true;
        }
    }

    false
}

fn for_each_process(mut visit: impl FnMut(u32, String)) {
    let self_pid = std::process::id();

    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    let pid = entry.th32ProcessID;
                    if pid > 4 && pid != self_pid {
                        let len = entry
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(entry.szExeFile.len());
                        let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);

                        visit(pid, exe);
                    }

                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
    }
}

pub fn list_all_pids_for_names(
    target_names: &[String],
    target_exes: &[String],
) -> Vec<(u32, String)> {
    let mut matches = Vec::new();
    for_each_process(|pid, exe| {
        if matches_process_target(&exe, target_names, target_exes) {
            matches.push((pid, exe));
        }
    });
    matches
}

/// Live executable paths and display names for the interactive Windows session.
/// Reuse version metadata for known paths, but always rebuild membership from live PIDs.
pub fn running_app_names(previous: &HashMap<String, String>) -> HashMap<String, String> {
    let mut apps = HashMap::new();
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) }.is_err() {
        return apps;
    }
    for_each_process(|pid, exe| {
        let mut id = 0;
        if unsafe { ProcessIdToSessionId(pid, &mut id) }.is_err()
            || id != session
            || is_critical_process_name(&exe)
        {
            return;
        }
        if let Some(path) = process_image_path(pid) {
            if !path.is_empty() && !is_critical_process_name(&path) {
                apps.entry(path).or_insert_with_key(|path| {
                    previous
                        .get(path)
                        .cloned()
                        .unwrap_or_else(|| display_name(&exe, path))
                });
            }
        }
    });
    apps
}

pub fn get_foreground_process_info(
    name_cache: &mut HashMap<String, String>,
    path_cache: &mut HashMap<String, String>,
) -> Option<(u32, String, String)> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() || hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let (friendly, exe, _) = get_process_info(pid, name_cache, path_cache);
        Some((pid, friendly, exe))
    }
}
