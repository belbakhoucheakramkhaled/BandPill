use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_USER};

use crate::utils::to_wide_chars;

pub const IPC_PORT: u16 = 49281;
pub const WM_IPC_NOTIFY: u32 = WM_USER + 103;
pub const WM_WAKE_FALLBACK: u32 = WM_USER + 104;
const SINGLE_INSTANCE_MUTEX_NAME: &str = "Local\\BandPill_SingleInstance_Mutex";

pub fn active_ipc_port() -> u16 {
    std::env::var("BANDPILL_IPC_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(IPC_PORT)
}

fn active_mutex_name() -> String {
    match std::env::var("BANDPILL_INSTANCE_ID") {
        Ok(id) if !id.trim().is_empty() => format!("{}_{}", SINGLE_INSTANCE_MUTEX_NAME, id.trim()),
        _ => SINGLE_INSTANCE_MUTEX_NAME.to_string(),
    }
}

#[derive(Debug, Clone)]
pub enum IpcCommand {
    Wake,
    Show,
    ShowTab(String),
    TestAlert,
    Reset,
    Exit,
}

/// Holds the Windows Named Mutex enforcing single-instance execution regardless of TCP port availability.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() && !self.handle.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

/// Attempts to acquire a named Windows Mutex enforcing single-instance execution.
pub fn try_acquire_named_mutex(name: &str) -> Option<SingleInstanceGuard> {
    let wide_name = to_wide_chars(name);
    unsafe {
        let Ok(handle) = CreateMutexW(None, false, PCWSTR(wide_name.as_ptr())) else {
            return None;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(SingleInstanceGuard { handle })
    }
}

/// Attempts to acquire the global single-instance Named Mutex.
/// Returns `Some(guard)` if this process owns the lock, or `None` if another instance already holds it.
pub fn try_acquire_single_instance() -> Option<SingleInstanceGuard> {
    try_acquire_named_mutex(&active_mutex_name())
}

/// Sends an IPC message to an existing BandPill instance on localhost and returns its response.
pub fn send_ipc_message(msg: &str) -> Option<String> {
    let addr: SocketAddr = format!("127.0.0.1:{}", active_ipc_port()).parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    stream.write_all(msg.as_bytes()).ok()?;
    let mut buf = [0u8; 32];
    let n = stream.read(&mut buf).ok()?;
    if n > 0 {
        Some(String::from_utf8_lossy(&buf[..n]).trim().to_string())
    } else {
        None
    }
}

/// Checks if an existing BandPill instance is running and wakes it (TCP first, then Win32 message fallback).
pub fn check_or_wake_instance() -> bool {
    if let Some(resp) = send_ipc_message("WAKE_AND_PING") {
        if resp.len() >= 4 && &resp.as_bytes()[..4] == b"PONG" {
            return true;
        }
    }
    // Fallback if TCP port 49281 is occupied by another process/Hyper-V excluded range
    let wide_cls = to_wide_chars("BandPillMsgClass");
    let hwnd = unsafe { FindWindowW(PCWSTR(wide_cls.as_ptr()), PCWSTR::null()) };
    if let Ok(h) = hwnd {
        if !h.is_invalid() && !h.0.is_null() {
            unsafe {
                let _ = PostMessageW(h, WM_WAKE_FALLBACK, WPARAM(0), LPARAM(0));
            }
            return true;
        }
    }
    false
}

/// Requests an existing non-elevated BandPill instance to exit so an elevated instance can take over.
pub fn request_existing_exit_if_standard() -> bool {
    if let Some(resp) = send_ipc_message("PING_ROLE") {
        if resp == "PONG:STD" {
            let _ = send_ipc_message("EXIT");
            return true;
        }
    }
    false
}

pub fn start_ipc_server(sender: Sender<IpcCommand>, notify_hwnd: Arc<AtomicUsize>) {
    thread::spawn(move || {
        let addr = format!("127.0.0.1:{}", active_ipc_port());
        if let Ok(listener) = TcpListener::bind(&addr) {
            for mut sock in listener.incoming().flatten() {
                let _ = sock.set_read_timeout(Some(Duration::from_millis(1500)));
                let mut buf = [0u8; 64];
                if let Ok(n) = sock.read(&mut buf) {
                    let msg = String::from_utf8_lossy(&buf[..n]).trim().to_string();
                    let mut should_notify = true;
                    if msg == "WAKE_AND_PING" {
                        let _ = sock.write_all(b"PONG");
                        let _ = sender.send(IpcCommand::Wake);
                    } else if msg == "PING_ROLE" {
                        let reply = if crate::utils::is_admin() {
                            b"PONG:ADMIN".as_slice()
                        } else {
                            b"PONG:STD".as_slice()
                        };
                        let _ = sock.write_all(reply);
                        should_notify = false;
                    } else if msg == "SHOW:datasaver" {
                        let _ = sock.write_all(b"OK");
                        let _ = sender.send(IpcCommand::ShowTab("datasaver".to_string()));
                    } else if msg == "TEST_ALERT" {
                        let _ = sock.write_all(b"OK");
                        let _ = sender.send(IpcCommand::TestAlert);
                    } else if msg == "RESET" {
                        let _ = sock.write_all(b"OK");
                        let _ = sender.send(IpcCommand::Reset);
                    } else if msg == "EXIT" {
                        let _ = sock.write_all(b"OK");
                        let _ = sender.send(IpcCommand::Exit);
                    } else if msg.starts_with("SHOW") {
                        let _ = sock.write_all(b"OK");
                        let _ = sender.send(IpcCommand::Show);
                    } else {
                        should_notify = false;
                    }

                    if should_notify {
                        let raw = notify_hwnd.load(Ordering::SeqCst);
                        if raw != 0 {
                            let hwnd = HWND(raw as *mut std::ffi::c_void);
                            unsafe {
                                let _ = PostMessageW(hwnd, WM_IPC_NOTIFY, WPARAM(0), LPARAM(0));
                            }
                        }
                    }
                }
            }
        }
    });
}
