use std::ptr;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{InvalidateRect, HDC};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetSystemMetrics, SetWindowPos, ShowWindow, HWND_TOPMOST,
    SM_CXSCREEN, SM_CYSCREEN, SWP_SHOWWINDOW, SW_SHOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::ui::fluent::{
    render_d2d_frame, ButtonVariant, FRect, FluentIcon, IconSize, TextAlign, TextStyle,
};
use crate::ui::theme::{apply_fluent_window_styling, is_system_dark_theme, FluentPalette};
use crate::utils::{
    get_system_dpi_scale, get_window_dpi_scale, scale_px, to_wide_chars, unscale_px,
};

pub const ADMIN_DIALOG_CLASS_NAME: &str = "BandPillAdminPromptClass";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdminDialogAction {
    None,
    OpenAsAdmin,
    Skip,
    ToggleDontRemind,
    Close,
}

pub struct AdminPromptDialog {
    pub hwnd: HWND,
    pub width: i32,
    pub height: i32,
    pub dpi_scale: f32,
    pub dont_remind: bool,
    pub hover_btn: i32, // 0 = none, 1 = skip, 2 = open as admin, 3 = close, 4 = checkbox
}

impl Drop for AdminPromptDialog {
    fn drop(&mut self) {
        self.close();
    }
}

impl AdminPromptDialog {
    pub fn new(h_instance: windows::Win32::Foundation::HINSTANCE) -> Self {
        let width = 430;
        let height = 216;
        let initial_scale = get_system_dpi_scale();
        let phys_w = scale_px(width, initial_scale);
        let phys_h = scale_px(height, initial_scale);

        let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };

        let x = (sw - phys_w) / 2;
        let y = (sh - phys_h) / 2;

        let wide_class = to_wide_chars(ADMIN_DIALOG_CLASS_NAME);
        let wide_title = to_wide_chars("BandPillAdminPrompt");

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
            let fw = scale_px(width, dpi_scale);
            let fh = scale_px(height, dpi_scale);
            let fx = (sw - fw) / 2;
            let fy = (sh - fh) / 2;
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, fx, fy, fw, fh, SWP_SHOWWINDOW);
            }
        }

        Self {
            hwnd,
            width,
            height,
            dpi_scale,
            dont_remind: false,
            hover_btn: 0,
        }
    }

    fn close_rect(&self) -> FRect {
        FRect::new((self.width - 38) as f32, 14.0, 26.0, 26.0)
    }

    fn checkbox_hit_rect(&self) -> FRect {
        FRect::new(22.0, 106.0, 220.0, 26.0)
    }

    fn skip_rect(&self) -> FRect {
        FRect::new((self.width - 340) as f32, 164.0, 130.0, 34.0)
    }

    fn admin_rect(&self) -> FRect {
        FRect::new((self.width - 202) as f32, 164.0, 180.0, 34.0)
    }

    pub fn close(&mut self) {
        if !self.hwnd.is_invalid() && !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND(ptr::null_mut());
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

        self.hover_btn = if self.close_rect().contains_pt(x, y) {
            3
        } else if self.checkbox_hit_rect().contains_pt(x, y) {
            4
        } else if self.skip_rect().contains_pt(x, y) {
            1
        } else if self.admin_rect().contains_pt(x, y) {
            2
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

    pub fn handle_click(&mut self, phys_x: i32, phys_y: i32) -> AdminDialogAction {
        let x = unscale_px(phys_x, self.dpi_scale);
        let y = unscale_px(phys_y, self.dpi_scale);
        if self.close_rect().contains_pt(x, y) {
            AdminDialogAction::Close
        } else if self.checkbox_hit_rect().contains_pt(x, y) {
            AdminDialogAction::ToggleDontRemind
        } else if self.skip_rect().contains_pt(x, y) {
            AdminDialogAction::Skip
        } else if self.admin_rect().contains_pt(x, y) {
            AdminDialogAction::OpenAsAdmin
        } else {
            AdminDialogAction::None
        }
    }

    pub fn render(&self, hdc: HDC) {
        let is_dark = is_system_dark_theme();
        let palette = FluentPalette::for_theme(is_dark);
        let w = self.width;
        let h = self.height;

        render_d2d_frame(hdc, w, h, self.dpi_scale, palette, palette.panel, |c| {
            let fw = w as f32;
            let fh = h as f32;

            // 1. ContentDialog Header
            c.draw_icon(
                FluentIcon::ShieldCheck,
                FRect::new(20.0, 18.0, 24.0, 24.0),
                IconSize::Lg,
                palette.text,
            );
            c.draw_text(
                "Run as administrator?",
                FRect::new(54.0, 16.0, fw - 100.0, 28.0),
                TextStyle::SectionTitle,
                palette.text,
                TextAlign::Left,
                true,
                true,
            );

            let close_r = self.close_rect();
            if self.hover_btn == 3 {
                c.fill_rounded_rect(close_r, 5.0, palette.hover);
            }
            c.draw_icon(
                FluentIcon::Close,
                close_r,
                IconSize::Sm,
                if self.hover_btn == 3 {
                    palette.text
                } else {
                    palette.muted
                },
            );

            // 2. Body copy
            c.draw_text_wrapped(
                "Tracking works with standard access. Run as administrator to manage app network access and Windows background services.",
                FRect::new(22.0, 52.0, fw - 44.0, 52.0),
                TextStyle::Small,
                palette.muted,
                TextAlign::Left,
            );

            // 3. WinUI 3 CheckBox ("Don't remind me again")
            c.draw_checkbox(22.0, 110.0, self.dont_remind, self.hover_btn == 4);
            c.draw_text(
                "Don't remind me again",
                FRect::new(48.0, 108.0, 200.0, 22.0),
                TextStyle::Small,
                if self.hover_btn == 4 {
                    palette.text
                } else {
                    palette.muted
                },
                TextAlign::Left,
                true,
                true,
            );

            // 4. Authentic Windows 11 ContentDialog Footer Strip (two-tone `#202020` / `#f3f3f3`)
            let footer_y = 148.0;
            c.fill_rect(FRect::new(0.0, footer_y, fw, fh - footer_y), palette.base);
            c.draw_line(0.0, footer_y, fw, footer_y, 1.0, palette.edge);

            c.draw_button(
                self.skip_rect(),
                "Continue",
                None,
                ButtonVariant::Standard,
                self.hover_btn == 1,
                TextStyle::Small,
            );
            c.draw_button(
                self.admin_rect(),
                "Run as administrator",
                None,
                ButtonVariant::Primary,
                self.hover_btn == 2,
                TextStyle::SmallSemi,
            );

            // Crisp outer 1px border
            c.stroke_rounded_rect(FRect::new(0.0, 0.0, fw, fh), 8.0, 1.0, palette.control_edge);
        });
    }
}
