use std::ptr;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, NOTIFY_ICON_INFOTIP_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, PostMessageW,
    SetForegroundWindow, TrackPopupMenuEx, HICON, HMENU, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_NULL, WM_USER,
};

use crate::datasaver::DataSaverManager;
use crate::tracker::NetworkStats;
use crate::ui::icon::create_tray_icon;
use crate::ui::theme::is_taskbar_dark_theme;
use crate::utils::{format_usage, to_wide_chars};

pub const WM_TRAY_ICON: u32 = WM_USER + 101;

// Menu Command IDs
pub const CMD_OPEN_DASHBOARD: u32 = 1001;
pub const CMD_OPEN_DATASAVER: u32 = 1002;
pub const CMD_APPLY_ALL_PROTECTIONS: u32 = 1003;
pub const CMD_STOP_UPDATE_UPLOADS: u32 = 1004;
pub const CMD_TOGGLE_METERED: u32 = 1005;
pub const CMD_KILL_BITS: u32 = 1006;
pub const CMD_RESET_TODAY: u32 = 1007;
pub const CMD_TOGGLE_PILL: u32 = 1008;
pub const CMD_EXIT: u32 = 1009;

pub(super) fn append_protections_menu(menu: HMENU, commands: [u32; 4]) {
    unsafe {
        let Ok(submenu) = CreatePopupMenu() else {
            return;
        };
        let labels = [
            "Apply all protections",
            "Stop update sharing",
            "Toggle metered connection",
            "Restrict BITS",
        ];
        for (index, (label, command)) in labels.iter().zip(commands).enumerate() {
            if index == 1 {
                let _ = AppendMenuW(submenu, MF_SEPARATOR, 0, None);
            }
            let wide = to_wide_chars(label);
            let _ = AppendMenuW(submenu, MF_STRING, command as usize, PCWSTR(wide.as_ptr()));
        }
        if AppendMenuW(
            menu,
            MF_POPUP,
            submenu.0 as usize,
            windows::core::w!("Quick actions"),
        )
        .is_err()
        {
            let _ = DestroyMenu(submenu);
        }
    }
}

pub struct TrayManager {
    hwnd: HWND,
    current_icon: Option<HICON>,
    last_rendered_label: String,
    last_is_dark: Option<bool>,
}

impl TrayManager {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            current_icon: None,
            last_rendered_label: String::new(),
            last_is_dark: None,
        }
    }

    pub fn init(&mut self, unit_mode: &str) {
        if let Some(old_hicon) = self.current_icon.take() {
            unsafe {
                let _ = DestroyIcon(old_hicon);
            }
        }
        let icon = create_tray_icon(0.0, unit_mode);
        self.current_icon = icon;
        let (_, _, full_usage) = format_usage(0.0, unit_mode);
        self.last_rendered_label = full_usage;
        self.last_is_dark = Some(is_taskbar_dark_theme());

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
            uCallbackMessage: WM_TRAY_ICON,
            hIcon: icon.unwrap_or_default(),
            ..Default::default()
        };

        let tip = to_wide_chars("BandPill - Loading...");
        let copy_len = tip.len().min(nid.szTip.len());
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);

        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }

    /// Re-registers the notification icon after explorer.exe restarts (`TaskbarCreated`).
    pub fn reinit(&mut self, stats: &NetworkStats, unit_mode: &str) {
        self.last_rendered_label.clear();
        self.last_is_dark = None;
        self.init(unit_mode);
        self.update(stats, unit_mode);
    }

    pub fn update(&mut self, stats: &NetworkStats, unit_mode: &str) {
        let (_, _, full_usage) = format_usage(stats.mb_total, unit_mode);
        let is_dark = is_taskbar_dark_theme();
        let mut flags = NIF_TIP;

        if full_usage != self.last_rendered_label || self.last_is_dark != Some(is_dark) {
            self.last_rendered_label = full_usage.clone();
            self.last_is_dark = Some(is_dark);

            if let Some(old_hicon) = self.current_icon.take() {
                unsafe {
                    let _ = DestroyIcon(old_hicon);
                }
            }

            let new_icon = create_tray_icon(stats.mb_total, unit_mode);
            self.current_icon = new_icon;
            flags |= NIF_ICON;
        }

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: flags,
            hIcon: self.current_icon.unwrap_or_default(),
            ..Default::default()
        };

        let net_name = DataSaverManager::get_display_network_name(&stats.active_adapter);
        let tip_text = format!(
            "BandPill · Today: {}\nDown: {:.1} MB | Up: {:.1} MB\nSpeed: {} down, {} up\nNetwork: {}",
            full_usage,
            stats.mb_recv,
            stats.mb_sent,
            stats.speed_down_str,
            stats.speed_up_str,
            net_name
        );

        let wide_tip = to_wide_chars(&tip_text);
        let copy_len = wide_tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..copy_len].copy_from_slice(&wide_tip[..copy_len]);

        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn show_notification(&self, title: &str, message: &str) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NOTIFY_ICON_INFOTIP_FLAGS(1), // NIIF_INFO
            ..Default::default()
        };

        let wide_title = to_wide_chars(title);
        let t_len = wide_title.len().min(nid.szInfoTitle.len() - 1);
        nid.szInfoTitle[..t_len].copy_from_slice(&wide_title[..t_len]);

        let wide_msg = to_wide_chars(message);
        let m_len = wide_msg.len().min(nid.szInfo.len() - 1);
        nid.szInfo[..m_len].copy_from_slice(&wide_msg[..m_len]);

        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn show_menu(&self, pill_visible: bool) -> u32 {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_err() {
                return 0;
            }
            let hmenu = menu.unwrap();

            let t_dash = to_wide_chars("Open BandPill");
            let t_ds = to_wide_chars("Data Saver");
            let t_reset = to_wide_chars("Reset today");
            let t_pill = to_wide_chars("Show taskbar pill");
            let t_exit = to_wide_chars("Quit BandPill");

            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CMD_OPEN_DASHBOARD as usize,
                PCWSTR(t_dash.as_ptr()),
            );
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CMD_OPEN_DATASAVER as usize,
                PCWSTR(t_ds.as_ptr()),
            );
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR(ptr::null()));

            append_protections_menu(
                hmenu,
                [
                    CMD_APPLY_ALL_PROTECTIONS,
                    CMD_STOP_UPDATE_UPLOADS,
                    CMD_TOGGLE_METERED,
                    CMD_KILL_BITS,
                ],
            );
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR(ptr::null()));

            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                CMD_RESET_TODAY as usize,
                PCWSTR(t_reset.as_ptr()),
            );

            let pill_check = if pill_visible {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
            let _ = AppendMenuW(
                hmenu,
                MF_STRING | pill_check,
                CMD_TOGGLE_PILL as usize,
                PCWSTR(t_pill.as_ptr()),
            );
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR(ptr::null()));

            let _ = AppendMenuW(hmenu, MF_STRING, CMD_EXIT as usize, PCWSTR(t_exit.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);

            let cmd = TrackPopupMenuEx(
                hmenu,
                (TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD).0,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            );
            // KB135788: ensure popup menu dismisses reliably on subsequent invocations
            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));

            let _ = DestroyMenu(hmenu);
            cmd.0 as u32
        }
    }

    pub fn cleanup(&mut self) {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if let Some(hicon) = self.current_icon.take() {
                let _ = DestroyIcon(hicon);
            }
        }
    }
}
