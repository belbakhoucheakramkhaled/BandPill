use std::ptr;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ,
};

use crate::utils::to_wide_chars;

pub const DWMWCP_ROUND: u32 = 2;
pub const DWMWA_BORDER_COLOR: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE =
    windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(34);
pub const DWMWA_CAPTION_COLOR: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE =
    windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(35);
pub const DWMWA_TEXT_COLOR: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE =
    windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(36);
pub const DWMWA_SYSTEMBACKDROP_TYPE: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE =
    windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(38);
pub const DWMSBT_MAINWINDOW: u32 = 2; // Mica backdrop
pub const DWMSBT_TRANSIENTWINDOW: u32 = 3; // Acrylic backdrop

pub fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

#[inline]
pub const fn rgba_f(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (r as f32) / 255.0,
        g: (g as f32) / 255.0,
        b: (b as f32) / 255.0,
        a,
    }
}

#[inline]
pub const fn rgb_f(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    rgba_f(r, g, b, 1.0)
}

/// Complete Windows 11 Fluent 2 neutral color system matching native WinUI 3 / Settings / Excel Finder.
#[derive(Debug, Clone, Copy)]
pub struct FluentPalette {
    pub is_dark: bool,
    /// Window base canvas and seamless titlebar / navigation pane (`#202020` / `#f3f3f3`)
    pub base: D2D1_COLOR_F,
    /// Primary card / table container fill (`#2b2b2b` / `#ffffff`)
    pub panel: D2D1_COLOR_F,
    /// Table headers, footer bars, elevated surfaces (`#303030` / `#fafafa`)
    pub surface: D2D1_COLOR_F,
    /// Standard button / control fill (`#363636` / `#fdfdfd`)
    pub control: D2D1_COLOR_F,
    /// Standard button hover fill (`#3d3d3d` / `#f5f5f5`)
    pub control_hover: D2D1_COLOR_F,
    /// Subtle hover fill over base/panel (`rgba(255,255,255,0.06)` / `rgba(0,0,0,0.04)`)
    pub hover: D2D1_COLOR_F,
    /// Active navigation item pill (`#2d2d2d` / `#e8e8e8`)
    pub nav_selected: D2D1_COLOR_F,
    /// Card and container outer border (`#3b3b3b` / `#e1e1e1`)
    pub edge: D2D1_COLOR_F,
    /// Control border (`#454545` / `#d6d6d6`)
    pub control_edge: D2D1_COLOR_F,
    /// Signature Windows 11 subtle control bevel (top highlight in dark, bottom shadow in light)
    pub control_bevel: D2D1_COLOR_F,
    /// Hairline divider inside cards & table rows (`#383838` / `#ededed`)
    pub line: D2D1_COLOR_F,
    /// Primary text (`#f2f2f2` / `#1b1b1b`)
    pub text: D2D1_COLOR_F,
    /// Secondary muted text (`#b8b8b8` / `#616161`)
    pub muted: D2D1_COLOR_F,
    /// Tertiary subtle text (`#8c8c8c` / `#8a8a8a`)
    pub subtle: D2D1_COLOR_F,
    /// Windows 11 primary accent (`#70c6ff` dark / `#0067b1` light)
    pub accent: D2D1_COLOR_F,
    /// Accent hover (`#84ceff` dark / `#1675bd` light)
    pub accent_hover: D2D1_COLOR_F,
    /// Foreground text/icon on accent button (`#121212` dark / `#ffffff` light)
    pub on_accent: D2D1_COLOR_F,
    /// Subtle accent selection tint (`#1e455e` dark / `#e6f2fb` light)
    pub tint: D2D1_COLOR_F,
    /// Text/icon accent color for highlighted values (`#70c6ff` dark / `#005a9e` light)
    pub tint_text: D2D1_COLOR_F,
    /// Semantic InfoBar / Status tokens
    pub info_bg: D2D1_COLOR_F,
    pub info_border: D2D1_COLOR_F,
    pub ok_bg: D2D1_COLOR_F,
    pub ok_border: D2D1_COLOR_F,
    pub ok_fg: D2D1_COLOR_F,
    pub warn_bg: D2D1_COLOR_F,
    pub warn_border: D2D1_COLOR_F,
    pub warn_fg: D2D1_COLOR_F,
    pub err_bg: D2D1_COLOR_F,
    pub err_border: D2D1_COLOR_F,
    pub err_fg: D2D1_COLOR_F,
    pub err_solid: D2D1_COLOR_F,
    pub err_solid_hover: D2D1_COLOR_F,
    /// Progress track background
    pub track: D2D1_COLOR_F,
    /// Scrollbar thumb
    pub scroll_thumb: D2D1_COLOR_F,
}

impl FluentPalette {
    pub fn for_theme(is_dark: bool) -> Self {
        if is_dark {
            Self {
                is_dark: true,
                base: rgb_f(0x20, 0x20, 0x20),
                panel: rgb_f(0x2b, 0x2b, 0x2b),
                surface: rgb_f(0x30, 0x30, 0x30),
                control: rgb_f(0x36, 0x36, 0x36),
                control_hover: rgb_f(0x3e, 0x3e, 0x3e),
                hover: rgba_f(255, 255, 255, 0.06),
                nav_selected: rgba_f(255, 255, 255, 0.075),
                edge: rgb_f(0x3b, 0x3b, 0x3b),
                control_edge: rgb_f(0x45, 0x45, 0x45),
                control_bevel: rgb_f(0x55, 0x55, 0x55),
                line: rgb_f(0x37, 0x37, 0x37),
                text: rgb_f(0xf2, 0xf2, 0xf2),
                muted: rgb_f(0xb8, 0xb8, 0xb8),
                subtle: rgb_f(0x8a, 0x8a, 0x8a),
                accent: rgb_f(0x70, 0xc6, 0xff),
                accent_hover: rgb_f(0x84, 0xce, 0xff),
                on_accent: rgb_f(0x12, 0x12, 0x12),
                tint: rgb_f(0x1e, 0x45, 0x5e),
                tint_text: rgb_f(0x70, 0xc6, 0xff),
                info_bg: rgb_f(0x27, 0x27, 0x27),
                info_border: rgb_f(0x3d, 0x3d, 0x3d),
                ok_bg: rgb_f(0x23, 0x35, 0x26),
                ok_border: rgb_f(0x37, 0x59, 0x3c),
                ok_fg: rgb_f(0x6c, 0xcb, 0x5f),
                warn_bg: rgb_f(0x49, 0x3e, 0x21),
                warn_border: rgb_f(0x6e, 0x5d, 0x2e),
                warn_fg: rgb_f(0xfc, 0xe1, 0x00),
                err_bg: rgb_f(0x44, 0x27, 0x26),
                err_border: rgb_f(0x6e, 0x3b, 0x3a),
                err_fg: rgb_f(0xff, 0x99, 0xa4),
                err_solid: rgb_f(0xc4, 0x2b, 0x1c),
                err_solid_hover: rgb_f(0xd6, 0x3a, 0x2b),
                track: rgb_f(0x3e, 0x3e, 0x3e),
                scroll_thumb: rgba_f(255, 255, 255, 0.24),
            }
        } else {
            Self {
                is_dark: false,
                base: rgb_f(0xf3, 0xf3, 0xf3),
                panel: rgb_f(0xff, 0xff, 0xff),
                surface: rgb_f(0xfa, 0xfa, 0xfa),
                control: rgb_f(0xfd, 0xfd, 0xfd),
                control_hover: rgb_f(0xf5, 0xf5, 0xf5),
                hover: rgba_f(0, 0, 0, 0.04),
                nav_selected: rgba_f(0, 0, 0, 0.055),
                edge: rgb_f(0xe1, 0xe1, 0xe1),
                control_edge: rgb_f(0xd8, 0xd8, 0xd8),
                control_bevel: rgb_f(0xc2, 0xc2, 0xc2),
                line: rgb_f(0xed, 0xed, 0xed),
                text: rgb_f(0x1b, 0x1b, 0x1b),
                muted: rgb_f(0x61, 0x61, 0x61),
                subtle: rgb_f(0x88, 0x88, 0x88),
                accent: rgb_f(0x00, 0x67, 0xb1),
                accent_hover: rgb_f(0x16, 0x75, 0xbd),
                on_accent: rgb_f(0xff, 0xff, 0xff),
                tint: rgb_f(0xe6, 0xf2, 0xfb),
                tint_text: rgb_f(0x00, 0x5a, 0x9e),
                info_bg: rgb_f(0xf4, 0xf4, 0xf4),
                info_border: rgb_f(0xe1, 0xe1, 0xe1),
                ok_bg: rgb_f(0xdf, 0xf6, 0xdd),
                ok_border: rgb_f(0xb4, 0xdf, 0xb0),
                ok_fg: rgb_f(0x0f, 0x7b, 0x0f),
                warn_bg: rgb_f(0xff, 0xf4, 0xce),
                warn_border: rgb_f(0xe6, 0xd2, 0x8e),
                warn_fg: rgb_f(0x9d, 0x5d, 0x00),
                err_bg: rgb_f(0xfd, 0xe7, 0xe9),
                err_border: rgb_f(0xed, 0xbc, 0xc1),
                err_fg: rgb_f(0xc4, 0x2b, 0x1c),
                err_solid: rgb_f(0xc4, 0x2b, 0x1c),
                err_solid_hover: rgb_f(0xb0, 0x23, 0x16),
                track: rgb_f(0xe5, 0xe5, 0xe5),
                scroll_thumb: rgba_f(0, 0, 0, 0.24),
            }
        }
    }
}

pub fn is_system_dark_theme() -> bool {
    let subkey = to_wide_chars(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    // AppsUseLightTheme controls Windows app windows (like Settings / Excel Finder);
    // fall back to SystemUsesLightTheme if unavailable.
    for value_name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
        let val_name = to_wide_chars(value_name);
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY(ptr::null_mut());
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_ok()
            {
                let mut val = 0u32;
                let mut len = std::mem::size_of::<u32>() as u32;

                let res = RegQueryValueExW(
                    hkey,
                    PCWSTR(val_name.as_ptr()),
                    None,
                    None,
                    Some(&mut val as *mut u32 as *mut u8),
                    Some(&mut len),
                );
                let _ = RegCloseKey(hkey);

                if res.is_ok() {
                    return val == 0;
                }
            }
        }
    }

    true
}

/// System/Taskbar theme (used by the taskbar pill and tray icon so they match the Windows taskbar).
pub fn is_taskbar_dark_theme() -> bool {
    let subkey = to_wide_chars(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let val_name = to_wide_chars("SystemUsesLightTheme");
    unsafe {
        let mut hkey = windows::Win32::System::Registry::HKEY(ptr::null_mut());
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let mut val = 0u32;
            let mut len = std::mem::size_of::<u32>() as u32;
            let res = RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                None,
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut len),
            );
            let _ = RegCloseKey(hkey);
            if res.is_ok() {
                return val == 0;
            }
        }
    }
    is_system_dark_theme()
}

/// Applies authentic Windows 11 native titlebar styling (seamless dark/light caption matching
/// `#202020` / `#f3f3f3` canvas, native rounded corners, and subtle border).
pub fn apply_window_titlebar_styling(hwnd: HWND, is_dark: bool) {
    unsafe {
        let dark_val: i32 = if is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        let corner_val: u32 = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_val as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        let caption_color = if is_dark {
            rgb(0x20, 0x20, 0x20)
        } else {
            rgb(0xf3, 0xf3, 0xf3)
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &caption_color.0 as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        let text_color = if is_dark {
            rgb(0xf2, 0xf2, 0xf2)
        } else {
            rgb(0x1b, 0x1b, 0x1b)
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR,
            &text_color.0 as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        let border_color = if is_dark {
            rgb(0x3b, 0x3b, 0x3b)
        } else {
            rgb(0xd4, 0xd4, 0xd4)
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_color.0 as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        let backdrop_val: u32 = DWMSBT_MAINWINDOW;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop_val as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// Applies Windows 11 Fluent popup styling (rounded corners, dark mode, subtle border) for Toast & Dialogs.
pub fn apply_fluent_window_styling(hwnd: HWND, is_dark: bool) {
    unsafe {
        let dark_val: i32 = if is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        let corner_val: u32 = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_val as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        let backdrop_val: u32 = DWMSBT_TRANSIENTWINDOW;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop_val as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );

        let border_color = if is_dark {
            rgb(0x44, 0x44, 0x44)
        } else {
            rgb(0xd4, 0xd4, 0xd4)
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_color.0 as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}
