use std::ptr;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{InvalidateRect, HDC};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, KillTimer, SetTimer, SetWindowPos, ShowWindow,
    SystemParametersInfoW, HWND_TOPMOST, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

#[link(name = "user32")]
extern "system" {
    fn MessageBeep(u_type: u32) -> windows::Win32::Foundation::BOOL;
}

use crate::tracker::AlertData;
use crate::ui::fluent::{
    render_d2d_frame, ButtonVariant, FRect, FluentIcon, IconSize, TextAlign, TextStyle,
};
use crate::ui::theme::{apply_fluent_window_styling, is_system_dark_theme, FluentPalette};
use crate::utils::{
    get_system_dpi_scale, get_window_dpi_scale, scale_px, to_wide_chars, unscale_px,
};

pub const TOAST_CLASS_NAME: &str = "BandPillToastClass";
pub const TOAST_DISMISS_TIMER_ID: usize = 99;
const TOAST_AUTO_DISMISS_MS: u32 = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastAction {
    None,
    CutNet(String, u32),
    Kill(u32),
    StopBits,
    Snooze(u32),
    Close,
}

pub struct AlertToastWindow {
    pub hwnd: HWND,
    pub alert: AlertData,
    pub width: i32,  // Logical width (DIPs)
    pub height: i32, // Logical height (DIPs)
    pub dpi_scale: f32,
    pub hover_btn: i32, // 0 = none, 1 = cut/bits, 2 = kill, 3 = continue, 4 = close
}

impl Drop for AlertToastWindow {
    fn drop(&mut self) {
        self.close();
    }
}

impl AlertToastWindow {
    pub fn new(h_instance: windows::Win32::Foundation::HINSTANCE, alert: AlertData) -> Self {
        unsafe {
            let _ = MessageBeep(0x00000030); // MB_ICONEXCLAMATION
        }

        let width = 416;
        let height = 218;
        let initial_scale = get_system_dpi_scale();
        let phys_w = scale_px(width, initial_scale);
        let phys_h = scale_px(height, initial_scale);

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

        let margin = scale_px(16, initial_scale);
        let (x, y) = if got_work && work.right > work.left && work.bottom > work.top {
            (work.right - phys_w - margin, work.bottom - phys_h - margin)
        } else {
            (20, 20)
        };

        let wide_class = to_wide_chars(TOAST_CLASS_NAME);
        let wide_title = to_wide_chars("HighBandwidthAlert");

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
        if !hwnd.is_invalid() {
            apply_fluent_window_styling(hwnd, is_system_dark_theme());
            let final_w = scale_px(width, dpi_scale);
            let final_h = scale_px(height, dpi_scale);
            let fx = if got_work {
                work.right - final_w - scale_px(16, dpi_scale)
            } else {
                x
            };
            let fy = if got_work {
                work.bottom - final_h - scale_px(16, dpi_scale)
            } else {
                y
            };
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    fx,
                    fy,
                    final_w,
                    final_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = SetTimer(hwnd, TOAST_DISMISS_TIMER_ID, TOAST_AUTO_DISMISS_MS, None);
            }
        }

        Self {
            hwnd,
            alert,
            width,
            height,
            dpi_scale,
            hover_btn: 0,
        }
    }

    fn close_btn_rect(&self) -> FRect {
        FRect::new((self.width - 36) as f32, 8.0, 28.0, 28.0)
    }

    fn action_rects(&self) -> (FRect, Option<FRect>, FRect) {
        let by = 170.0;
        let bh = 34.0;
        let w = self.width as f32;
        if self.alert.is_critical {
            (
                FRect::new(16.0, by, 236.0, bh),
                None,
                FRect::new(260.0, by, w - 276.0, bh),
            )
        } else {
            let bw = ((w - 32.0 - 16.0) / 3.0).floor();
            (
                FRect::new(16.0, by, bw, bh),
                Some(FRect::new(16.0 + bw + 8.0, by, bw, bh)),
                FRect::new(
                    16.0 + (bw + 8.0) * 2.0,
                    by,
                    w - 16.0 - (16.0 + (bw + 8.0) * 2.0),
                    bh,
                ),
            )
        }
    }

    pub fn repaint(&self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn update_hover(&mut self, phys_x: i32, phys_y: i32) {
        let x = unscale_px(phys_x, self.dpi_scale);
        let y = unscale_px(phys_y, self.dpi_scale);
        let prev = self.hover_btn;

        let close_r = self.close_btn_rect();
        let (r1, r2, r3) = self.action_rects();

        self.hover_btn = if close_r.contains_pt(x, y) {
            4
        } else if r1.contains_pt(x, y) {
            1
        } else if r2.is_some_and(|r| r.contains_pt(x, y)) {
            2
        } else if r3.contains_pt(x, y) {
            3
        } else {
            0
        };

        if self.hover_btn != prev {
            self.repaint();
        }
    }

    pub fn clear_hover(&mut self) {
        if self.hover_btn != 0 {
            self.hover_btn = 0;
            self.repaint();
        }
    }

    pub fn handle_click(&self, phys_x: i32, phys_y: i32) -> ToastAction {
        let x = unscale_px(phys_x, self.dpi_scale);
        let y = unscale_px(phys_y, self.dpi_scale);

        let close_r = self.close_btn_rect();
        if close_r.contains_pt(x, y) {
            return ToastAction::Close;
        }
        let (r1, r2, r3) = self.action_rects();
        if r1.contains_pt(x, y) {
            if self.alert.is_critical {
                return ToastAction::StopBits;
            }
            return ToastAction::CutNet(self.alert.name.clone(), self.alert.pid);
        }
        if r2.is_some_and(|r| r.contains_pt(x, y)) {
            return ToastAction::Kill(self.alert.pid);
        }
        if r3.contains_pt(x, y) {
            return ToastAction::Snooze(self.alert.pid);
        }
        ToastAction::None
    }

    pub fn render(&self, hdc: HDC) {
        let is_dark = is_system_dark_theme();
        let palette = FluentPalette::for_theme(is_dark);
        let w = self.width;
        let h = self.height;

        render_d2d_frame(hdc, w, h, self.dpi_scale, palette, palette.panel, |c| {
            let fw = w as f32;
            let fh = h as f32;

            c.draw_icon(
                FluentIcon::Download,
                FRect::new(14.0, 9.0, 24.0, 24.0),
                IconSize::Md,
                palette.accent,
            );
            c.draw_text(
                "Large download",
                FRect::new(46.0, 10.0, fw - 90.0, 22.0),
                TextStyle::BodySemi,
                palette.text,
                TextAlign::Left,
                true,
                true,
            );

            // Top-right close icon button (hover_btn == 4)
            let close_r = self.close_btn_rect();
            if self.hover_btn == 4 {
                c.fill_rounded_rect(close_r, 5.0, palette.hover);
            }
            c.draw_icon(
                FluentIcon::Close,
                close_r,
                IconSize::Sm,
                if self.hover_btn == 4 {
                    palette.text
                } else {
                    palette.muted
                },
            );

            c.draw_line(0.0, 42.0, fw, 42.0, 1.0, palette.line);

            // 2. Process Identity
            c.draw_text(
                &self.alert.name,
                FRect::new(16.0, 52.0, fw - 32.0, 22.0),
                TextStyle::SectionTitle,
                palette.text,
                TextAlign::Left,
                true,
                true,
            );
            let sub_info = format!("PID {} · {}", self.alert.pid, self.alert.exe);
            c.draw_text(
                &sub_info,
                FRect::new(16.0, 74.0, fw - 32.0, 18.0),
                TextStyle::Caption,
                palette.muted,
                TextAlign::Left,
                true,
                true,
            );

            let stats_line = format!(
                "{:.1} MB in {}s (alert at {} MB) · {}",
                self.alert.mb_downloaded,
                self.alert.duration_sec,
                self.alert.threshold_mb,
                self.alert.speed_str
            );
            c.draw_text(
                &stats_line,
                FRect::new(16.0, 98.0, fw - 32.0, 21.0),
                TextStyle::SmallSemi,
                palette.text,
                TextAlign::Left,
                true,
                true,
            );

            // 4. Contextual Hint (svchost prioritized over generic critical)
            let hint = if self.alert.is_svchost {
                "Restrict BITS to pause background transfers by Windows services."
            } else if self.alert.is_critical {
                "This Windows process is protected."
            } else {
                "Cut network access to keep the app open, or end the task."
            };
            c.draw_text_wrapped(
                hint,
                FRect::new(16.0, 119.0, fw - 32.0, 36.0),
                TextStyle::Caption,
                palette.muted,
                TextAlign::Left,
            );

            // 5. Windows 11 two-tone Action Footer Bar
            let footer_y = 158.0;
            c.fill_rect(FRect::new(0.0, footer_y, fw, fh - footer_y), palette.base);
            c.draw_line(0.0, footer_y, fw, footer_y, 1.0, palette.edge);

            let (r1, r2, r3) = self.action_rects();
            if self.alert.is_critical {
                c.draw_button(
                    r1,
                    "Restrict BITS",
                    None,
                    ButtonVariant::Standard,
                    self.hover_btn == 1,
                    TextStyle::SmallSemi,
                );
                c.draw_button(
                    r3,
                    "Snooze 15 min",
                    None,
                    ButtonVariant::Primary,
                    self.hover_btn == 3,
                    TextStyle::Small,
                );
            } else {
                c.draw_button(
                    r1,
                    "Cut network",
                    None,
                    ButtonVariant::Standard,
                    self.hover_btn == 1,
                    TextStyle::SmallSemi,
                );
                if let Some(kill_r) = r2 {
                    c.draw_button(
                        kill_r,
                        "End task",
                        None,
                        ButtonVariant::Standard,
                        self.hover_btn == 2,
                        TextStyle::SmallSemi,
                    );
                }
                c.draw_button(
                    r3,
                    "Snooze 15 min",
                    None,
                    ButtonVariant::Primary,
                    self.hover_btn == 3,
                    TextStyle::Small,
                );
            }

            // Crisp outer 1px Fluent border
            c.stroke_rounded_rect(FRect::new(0.0, 0.0, fw, fh), 8.0, 1.0, palette.control_edge);
        });
    }

    pub fn close(&mut self) {
        if !self.hwnd.is_invalid() && !self.hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.hwnd, TOAST_DISMISS_TIMER_ID);
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND(ptr::null_mut());
        }
    }
}
