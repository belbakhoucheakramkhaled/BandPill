use std::ptr;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, InvalidateRect, SetWindowRgn, HDC};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyMenu, GetCursorPos, GetSystemMetrics,
    PostMessageW, SetWindowPos, ShowWindow, SystemParametersInfoW, TrackPopupMenuEx, HWND_TOPMOST,
    MF_SEPARATOR, MF_STRING, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_NULL, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use crate::config::Config;
use crate::ui::fluent::{render_d2d_frame, FRect, TextAlign, TextStyle};
use crate::ui::theme::{is_taskbar_dark_theme, FluentPalette};
use crate::utils::{
    format_usage, get_system_dpi_scale, get_window_dpi_scale, scale_px, to_wide_chars,
};

pub const PILL_CLASS_NAME: &str = "BandPillWidgetClass";

pub const PILL_CMD_LOCK: u32 = 2001;
pub const PILL_CMD_DASHBOARD: u32 = 2002;
pub const PILL_CMD_DATASAVER: u32 = 2003;
pub const PILL_CMD_APPLY_ALL: u32 = 2004;
pub const PILL_CMD_STOP_UPDATE: u32 = 2005;
pub const PILL_CMD_METERED: u32 = 2006;
pub const PILL_CMD_BITS: u32 = 2007;
pub const PILL_CMD_RESET: u32 = 2008;
pub const PILL_CMD_HIDE: u32 = 2009;
pub const PILL_CMD_EXIT: u32 = 2010;

pub struct TaskbarPillWidget {
    pub hwnd: HWND,
    pub width: i32,  // Logical width (DIPs)
    pub height: i32, // Logical height (DIPs)
    pub dpi_scale: f32,
    pub current_x: i32,
    pub current_y: i32,
    pub is_mouse_down: bool,
    pub is_dragging: bool,
    pub is_hovered: bool,
    pub locked: bool,
    pub current_text: String,
    pub drag_start_cursor: POINT,
    pub drag_start_win: POINT,
}

impl TaskbarPillWidget {
    pub fn phys_width(&self) -> i32 {
        scale_px(self.width, self.dpi_scale).max(1)
    }

    pub fn phys_height(&self) -> i32 {
        scale_px(self.height, self.dpi_scale).max(1)
    }

    pub fn new(h_instance: windows::Win32::Foundation::HINSTANCE, config: &Config) -> Self {
        let width = 98;
        let height = 34;
        let initial_scale = get_system_dpi_scale();
        let phys_w = scale_px(width, initial_scale);
        let phys_h = scale_px(height, initial_scale);

        let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
        let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
        let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };

        let mut work = RECT::default();
        let got_work = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work as *mut RECT as *mut std::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok()
        };

        // Dock cleanly on the bottom taskbar beside system tray icons
        let default_x = (sw - scale_px(280, initial_scale)).max(vx);
        let default_y = if got_work && sh > work.bottom && (sh - work.bottom) >= phys_h {
            work.bottom + ((sh - work.bottom - phys_h) / 2)
        } else {
            (sh - phys_h - scale_px(7, initial_scale)).max(vy)
        };

        let max_valid_x = (vx + vw - phys_w).max(vx);
        let max_valid_y = (vy + vh - phys_h).max(vy);

        let x = if config.pill_x != -1 && config.pill_x >= vx && config.pill_x <= max_valid_x {
            config.pill_x
        } else {
            default_x.clamp(vx, max_valid_x)
        };

        let y = if config.pill_y != -1 && config.pill_y >= vy && config.pill_y <= max_valid_y {
            config.pill_y
        } else {
            default_y.clamp(vy, max_valid_y)
        };

        let wide_class = to_wide_chars(PILL_CLASS_NAME);
        let wide_title = to_wide_chars("BandPill");

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                PCWSTR(wide_class.as_ptr()),
                PCWSTR(wide_title.as_ptr()),
                WS_POPUP,
                x,
                y,
                phys_w,
                phys_h,
                None,
                None,
                h_instance,
                None,
            )
            .unwrap_or(HWND(ptr::null_mut()))
        };

        let dpi_scale = get_window_dpi_scale(hwnd);

        let widget = Self {
            hwnd,
            width,
            height,
            dpi_scale,
            current_x: x,
            current_y: y,
            is_mouse_down: false,
            is_dragging: false,
            is_hovered: false,
            locked: config.pill_locked,
            current_text: "0 MB".to_string(),
            drag_start_cursor: POINT::default(),
            drag_start_win: POINT::default(),
        };

        if !hwnd.is_invalid() {
            let fw = widget.phys_width();
            let fh = widget.phys_height();
            unsafe {
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, fw, fh, SWP_NOACTIVATE);
            }
            widget.update_region();
        }

        if config.show_taskbar_pill && !hwnd.is_invalid() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    widget.phys_width(),
                    widget.phys_height(),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }

        widget
    }

    pub fn update_dpi(&mut self) {
        let new_scale = get_window_dpi_scale(self.hwnd);
        if (new_scale - self.dpi_scale).abs() > 0.01 {
            self.dpi_scale = new_scale;
            if !self.hwnd.is_invalid() {
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        self.phys_width(),
                        self.phys_height(),
                        SWP_NOACTIVATE | SWP_NOMOVE,
                    );
                }
                self.update_region();
                self.repaint();
            }
        }
    }

    pub fn keep_above_taskbar(&self) {
        if !self.hwnd.is_invalid() && !self.is_dragging {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }

    pub fn update_region(&self) {
        if !self.hwnd.is_invalid() {
            let pw = self.phys_width();
            let ph = self.phys_height();
            let rad = scale_px(14, self.dpi_scale);
            unsafe {
                // CreateRoundRectRgn excludes right/bottom coordinates, so +1 keeps symmetric borders intact.
                let rgn = CreateRoundRectRgn(0, 0, pw + 1, ph + 1, rad, rad);
                let _ = SetWindowRgn(self.hwnd, rgn, true);
            }
        }
    }

    pub fn set_visible(&self, visible: bool) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    pub fn update_usage(&mut self, mb_val: f64, unit_mode: &str) {
        let (_, _, full) = format_usage(mb_val, unit_mode);
        if full != self.current_text {
            self.current_text = full;

            let required_width = if self.current_text.len() >= 8 {
                118
            } else if self.current_text.len() >= 6 {
                106
            } else {
                96
            };

            if required_width != self.width {
                self.width = required_width;
                if !self.hwnd.is_invalid() {
                    unsafe {
                        let _ = SetWindowPos(
                            self.hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            self.phys_width(),
                            self.phys_height(),
                            SWP_NOACTIVATE | SWP_NOMOVE,
                        );
                    }
                    self.update_region();
                }
            }

            self.repaint();
        }
    }

    pub fn repaint(&self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn render_pill(&self, hdc: HDC, style: &str) {
        let is_dark = is_taskbar_dark_theme();
        let palette = FluentPalette::for_theme(is_dark);

        let bg = if self.is_hovered {
            palette.control
        } else {
            palette.panel
        };
        let border = if self.is_hovered {
            palette.control_bevel
        } else {
            palette.control_edge
        };

        let w = self.width;
        let h = self.height;

        render_d2d_frame(hdc, w, h, self.dpi_scale, palette, bg, |c| {
            let fw = w as f32;
            let fh = h as f32;

            // Anti-aliased Windows 11 rounded capsule border inset cleanly inside window region
            if style != "text_only" || self.is_hovered {
                c.stroke_rounded_rect(FRect::new(0.5, 0.5, fw - 1.0, fh - 1.0), 6.5, 1.0, border);
            }

            // Crisp anti-aliased Windows 11 accent status dot
            let text_left = if style == "text_only" {
                6.0
            } else {
                c.fill_circle(13.0, fh * 0.5, 3.0, palette.accent);
                21.0
            };

            c.draw_text(
                &self.current_text,
                FRect::new(text_left, 0.0, (fw - text_left - 6.0).max(1.0), fh),
                TextStyle::Pill,
                palette.text,
                TextAlign::Center,
                true,
                true,
            );
        });
    }

    pub fn show_menu(&mut self) -> u32 {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_err() {
                return 0;
            }
            let hmenu = menu.unwrap();

            let lock_text = if self.locked {
                "Unlock position"
            } else {
                "Lock position"
            };
            let w_lock = to_wide_chars(lock_text);
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                PILL_CMD_LOCK as usize,
                PCWSTR(w_lock.as_ptr()),
            );

            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);

            let w_dash = to_wide_chars("Open BandPill");
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                PILL_CMD_DASHBOARD as usize,
                PCWSTR(w_dash.as_ptr()),
            );

            let w_ds = to_wide_chars("Data Saver");
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                PILL_CMD_DATASAVER as usize,
                PCWSTR(w_ds.as_ptr()),
            );

            crate::ui::tray::append_protections_menu(
                hmenu,
                [
                    PILL_CMD_APPLY_ALL,
                    PILL_CMD_STOP_UPDATE,
                    PILL_CMD_METERED,
                    PILL_CMD_BITS,
                ],
            );

            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);

            let w_res = to_wide_chars("Reset today");
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                PILL_CMD_RESET as usize,
                PCWSTR(w_res.as_ptr()),
            );

            let w_hide = to_wide_chars("Hide taskbar pill");
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                PILL_CMD_HIDE as usize,
                PCWSTR(w_hide.as_ptr()),
            );

            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);

            let w_exit = to_wide_chars("Quit BandPill");
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                PILL_CMD_EXIT as usize,
                PCWSTR(w_exit.as_ptr()),
            );

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);

            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenuEx(
                hmenu,
                (TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD).0,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            );
            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(hmenu);

            cmd.0 as u32
        }
    }
}
