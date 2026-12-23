use std::collections::HashMap;
use std::ptr;
use std::sync::{Mutex, OnceLock};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

use crate::utils::to_wide_chars;

/// Premultiplied 32-bit BGRA icon pixel buffer extracted from a Windows executable.
#[derive(Clone)]
pub struct ExtractedIcon {
    pub width: u32,
    pub height: u32,
    pub bgra_premul: Vec<u8>,
}

static EXE_ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<ExtractedIcon>>>> = OnceLock::new();
const MAX_CACHED_ICONS: usize = 160;

/// Extracts and caches the native Windows application icon for an executable path.
/// Returns `None` if the path has no embedded icon or cannot be accessed.
pub fn get_cached_exe_icon(exe_path: &str) -> Option<ExtractedIcon> {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key = trimmed.to_lowercase();
    let cache = EXE_ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));

    if let Ok(guard) = cache.lock() {
        if let Some(entry) = guard.get(&key) {
            return entry.clone();
        }
    }

    let extracted = extract_icon_bgra(trimmed);

    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= MAX_CACHED_ICONS {
            guard.clear();
        }
        guard.insert(key, extracted.clone());
    }

    extracted
}

fn extract_icon_bgra(exe_path: &str) -> Option<ExtractedIcon> {
    let wide = to_wide_chars(exe_path);
    unsafe {
        let mut h_large = HICON(ptr::null_mut());
        let mut h_small = HICON(ptr::null_mut());
        // Extract both 32x32 and 16x16; prefer 32x32 so 20 DIP icons look razor sharp at 100%-200% DPI.
        let count = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            0,
            Some(&mut h_large),
            Some(&mut h_small),
            1,
        );
        if count == 0 || count == u32::MAX {
            return None;
        }

        let chosen = if !h_large.is_invalid() && !h_large.0.is_null() {
            h_large
        } else {
            h_small
        };

        let result = if !chosen.is_invalid() && !chosen.0.is_null() {
            hicon_to_bgra(chosen)
        } else {
            None
        };

        if !h_large.is_invalid() && !h_large.0.is_null() {
            let _ = DestroyIcon(h_large);
        }
        if !h_small.is_invalid() && !h_small.0.is_null() {
            let _ = DestroyIcon(h_small);
        }

        result
    }
}

unsafe fn hicon_to_bgra(hicon: HICON) -> Option<ExtractedIcon> {
    let mut info = ICONINFO::default();
    if GetIconInfo(hicon, &mut info).is_err() {
        return None;
    }

    let cleanup = |ii: &ICONINFO| {
        if !ii.hbmColor.is_invalid() && !ii.hbmColor.0.is_null() {
            let _ = DeleteObject(ii.hbmColor);
        }
        if !ii.hbmMask.is_invalid() && !ii.hbmMask.0.is_null() {
            let _ = DeleteObject(ii.hbmMask);
        }
    };

    if info.hbmColor.is_invalid() || info.hbmColor.0.is_null() {
        cleanup(&info);
        return None;
    }

    let mut bm = BITMAP::default();
    let got_obj = GetObjectW(
        info.hbmColor,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut BITMAP as *mut _),
    );
    if got_obj == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 || bm.bmWidth > 256 || bm.bmHeight > 256
    {
        cleanup(&info);
        return None;
    }

    let w = bm.bmWidth as u32;
    let h = bm.bmHeight as u32;
    let pixel_count = (w * h) as usize;
    let mut color_pixels = vec![0u8; pixel_count * 4];

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // Top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let dc = CreateCompatibleDC(None);
    if dc.is_invalid() {
        cleanup(&info);
        return None;
    }

    let lines = GetDIBits(
        dc,
        info.hbmColor,
        0,
        h,
        Some(color_pixels.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    if lines == 0 {
        let _ = DeleteDC(dc);
        cleanup(&info);
        return None;
    }

    // Check if the 32bpp icon already provides valid alpha bytes
    let has_alpha = color_pixels.chunks_exact(4).any(|px| px[3] != 0);

    if !has_alpha && !info.hbmMask.is_invalid() && !info.hbmMask.0.is_null() {
        let mut mask_pixels = vec![0u8; pixel_count * 4];
        let mut mask_bmi = bmi;
        let mask_lines = GetDIBits(
            dc,
            info.hbmMask,
            0,
            h,
            Some(mask_pixels.as_mut_ptr() as *mut _),
            &mut mask_bmi,
            DIB_RGB_COLORS,
        );
        if mask_lines > 0 {
            for (cpx, mpx) in color_pixels
                .chunks_exact_mut(4)
                .zip(mask_pixels.chunks_exact(4))
            {
                // AND mask: 0 = opaque, 255 = transparent
                cpx[3] = if mpx[0] == 0 { 255 } else { 0 };
            }
        } else {
            for cpx in color_pixels.chunks_exact_mut(4) {
                cpx[3] = 255;
            }
        }
    }

    let _ = DeleteDC(dc);
    cleanup(&info);

    // Premultiply RGB by Alpha for Direct2D D2D1_ALPHA_MODE_PREMULTIPLIED
    for px in color_pixels.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }

    Some(ExtractedIcon {
        width: w,
        height: h,
        bgra_premul: color_pixels,
    })
}
