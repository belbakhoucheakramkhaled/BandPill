use std::ptr;
use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

use crate::ui::theme::{is_taskbar_dark_theme, rgb_f, rgba_f};
use crate::utils::{format_usage, to_wide_chars};

/// Creates a crisp, alpha-transparent, Direct2D anti-aliased Windows 11 rounded tray icon
/// showing today's usage figure and unit.
pub fn create_tray_icon(mb_val: f64, unit_mode: &str) -> Option<HICON> {
    let is_dark = is_taskbar_dark_theme();
    let (num_str, unit_str, _) = format_usage(mb_val, unit_mode);
    let size: i32 = 64;

    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }

        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            ReleaseDC(None, screen_dc);
            return None;
        }

        // 32-bit top-down ARGB DIB so rounded corners are genuinely transparent in Windows 11 tray
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits_ptr: *mut std::ffi::c_void = ptr::null_mut();
        let Ok(color_bmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
        else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return None;
        };

        if !bits_ptr.is_null() {
            ptr::write_bytes(bits_ptr as *mut u8, 0, (size * size * 4) as usize);
        }

        let old_bmp = SelectObject(mem_dc, color_bmp);

        // Render crisp rounded Fluent tile via Direct2D + DirectWrite with true premultiplied alpha
        if let (Ok(d2d), Ok(dwrite)) = (
            D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None),
            DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED),
        ) {
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            if let Ok(rt) = d2d.CreateDCRenderTarget(&rt_props) {
                let sub = RECT {
                    left: 0,
                    top: 0,
                    right: size,
                    bottom: size,
                };
                if rt.BindDC(mem_dc, &sub).is_ok() {
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                    rt.BeginDraw();
                    rt.Clear(Some(&D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }));

                    let tile_bg = if is_dark {
                        rgba_f(0x2b, 0x2b, 0x2b, 0.96)
                    } else {
                        rgba_f(0xfc, 0xfc, 0xfc, 0.96)
                    };
                    let tile_bd = if is_dark {
                        rgba_f(0x52, 0x52, 0x52, 0.95)
                    } else {
                        rgba_f(0xc4, 0xc4, 0xc4, 0.95)
                    };
                    let accent = if is_dark {
                        rgb_f(0x70, 0xc6, 0xff)
                    } else {
                        rgb_f(0x00, 0x67, 0xb1)
                    };
                    let num_fg = if is_dark {
                        rgb_f(0xff, 0xff, 0xff)
                    } else {
                        rgb_f(0x14, 0x14, 0x14)
                    };

                    // Rounded Fluent tile
                    let tile_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 2.0,
                            top: 2.0,
                            right: 62.0,
                            bottom: 62.0,
                        },
                        radiusX: 13.0,
                        radiusY: 13.0,
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&tile_bg, None) {
                        rt.FillRoundedRectangle(&tile_rr, &br);
                    }
                    if let Ok(br) = rt.CreateSolidColorBrush(&tile_bd, None) {
                        rt.DrawRoundedRectangle(&tile_rr, &br, 2.0, None);
                    }

                    // Subtle accent indicator bar along bottom edge
                    let bar_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 16.0,
                            top: 56.0,
                            right: 48.0,
                            bottom: 60.0,
                        },
                        radiusX: 2.0,
                        radiusY: 2.0,
                    };
                    if let Ok(br) = rt.CreateSolidColorBrush(&accent, None) {
                        rt.FillRoundedRectangle(&bar_rr, &br);
                    }

                    // Crisp DirectWrite number + unit
                    let fam = to_wide_chars("Segoe UI Variable Display");
                    let loc = to_wide_chars("en-US");
                    let num_sz = match num_str.len() {
                        0..=2 => 29.0,
                        3 => 24.0,
                        _ => 19.5,
                    };
                    if let Ok(fmt_num) = dwrite.CreateTextFormat(
                        PCWSTR(fam.as_ptr()),
                        None,
                        DWRITE_FONT_WEIGHT_BOLD,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        num_sz,
                        PCWSTR(loc.as_ptr()),
                    ) {
                        let w_num: Vec<u16> = num_str.encode_utf16().collect();
                        if let Ok(lay) = dwrite.CreateTextLayout(&w_num, &fmt_num, 60.0, 34.0) {
                            let _ = lay.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                            let _ = lay.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                            let _ = lay.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                            if let Ok(br) = rt.CreateSolidColorBrush(&num_fg, None) {
                                rt.DrawTextLayout(
                                    D2D_POINT_2F { x: 2.0, y: 5.0 },
                                    &lay,
                                    &br,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                );
                            }
                        }
                    }

                    if let Ok(fmt_unit) = dwrite.CreateTextFormat(
                        PCWSTR(fam.as_ptr()),
                        None,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        14.5,
                        PCWSTR(loc.as_ptr()),
                    ) {
                        let w_unit: Vec<u16> = unit_str.encode_utf16().collect();
                        if let Ok(lay) = dwrite.CreateTextLayout(&w_unit, &fmt_unit, 60.0, 18.0) {
                            let _ = lay.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                            let _ = lay.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                            let _ = lay.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                            if let Ok(br) = rt.CreateSolidColorBrush(&accent, None) {
                                rt.DrawTextLayout(
                                    D2D_POINT_2F { x: 2.0, y: 36.0 },
                                    &lay,
                                    &br,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                );
                            }
                        }
                    }

                    let _ = rt.EndDraw(None, None);
                }
            }
        }

        let _ = SelectObject(mem_dc, old_bmp);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);

        // Zeroed 1bpp AND-mask (Windows honors the 32bpp per-pixel alpha channel in hbmColor)
        let mask_bytes = vec![0u8; ((size * size) / 8) as usize];
        let mask_bmp = CreateBitmap(size, size, 1, 1, Some(mask_bytes.as_ptr() as *const _));

        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };

        let icon = CreateIconIndirect(&icon_info);

        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);

        icon.ok()
    }
}
