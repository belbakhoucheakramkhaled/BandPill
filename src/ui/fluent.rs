use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, SelectObject, HDC,
    SRCCOPY,
};

use crate::ui::app_icons::get_cached_exe_icon;
use crate::ui::theme::{rgb_f, rgba_f, FluentPalette};
use crate::utils::{scale_px, to_wide_chars};

/// Crisp anti-aliased geometric Windows 11 Fluent 2 vector icons drawn on a 20x20 grid
/// with rounded stroke caps and joins (matching E:\excel-finder & WinUI 3 Fluent iconography).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FluentIcon {
    Home,
    HomeFilled,
    Shield,
    ShieldFilled,
    ShieldCheck,
    Settings,
    SettingsFilled,
    Info,
    InfoFilled,
    Power,
    Close,
    Check,
    CheckCircle,
    Warning,
    Wifi,
    Ethernet,
    NetworkOffline,
    Globe,
    Download,
    Upload,
    Reset,
    Lock,
    CloudOff,
    Transfer,
    Scissors,
    ExternalLink,
    TaskbarPill,
    Gauge,
    Bell,
    StopCircle,
    AppDefault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStyle {
    PageTitle,
    HeroNumber,
    KpiNumber,
    SectionTitle,
    Body,
    BodySemi,
    Small,
    SmallSemi,
    Caption,
    CaptionSemi,
    Pill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconSize {
    Sm, // 13 DIP
    Md, // 16 DIP
    Lg, // 19 DIP
    Xl, // 26 DIP
}

impl IconSize {
    #[inline]
    pub const fn dips(self) -> f32 {
        match self {
            IconSize::Sm => 13.0,
            IconSize::Md => 16.0,
            IconSize::Lg => 19.0,
            IconSize::Xl => 26.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Standard,
    Primary,
    Subtle,
    SelectedTint,
    DangerSubtle,
    DangerSolid,
    SuccessSubtle,
    WarningSubtle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticTone {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy)]
pub struct FRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl FRect {
    #[inline]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    #[inline]
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    #[inline]
    pub fn to_win_rect(&self) -> RECT {
        RECT {
            left: self.x.round() as i32,
            top: self.y.round() as i32,
            right: (self.x + self.w).round() as i32,
            bottom: (self.y + self.h).round() as i32,
        }
    }

    #[inline]
    pub fn to_d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }

    #[inline]
    pub fn contains_pt(&self, px: i32, py: i32) -> bool {
        let fx = px as f32;
        let fy = py as f32;
        fx >= self.x && fx <= self.x + self.w && fy >= self.y && fy <= self.y + self.h
    }
}

struct D2dEngine {
    d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    round_stroke: ID2D1StrokeStyle,
    bitmap_cache: HashMap<String, Option<ID2D1Bitmap>>,
    f_page_title: IDWriteTextFormat,
    f_hero_num: IDWriteTextFormat,
    f_kpi_num: IDWriteTextFormat,
    f_section: IDWriteTextFormat,
    f_body: IDWriteTextFormat,
    f_body_semi: IDWriteTextFormat,
    f_small: IDWriteTextFormat,
    f_small_semi: IDWriteTextFormat,
    f_caption: IDWriteTextFormat,
    f_caption_semi: IDWriteTextFormat,
    f_pill: IDWriteTextFormat,
}

impl D2dEngine {
    fn create_dc_rt(factory: &ID2D1Factory) -> windows::core::Result<ID2D1DCRenderTarget> {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        unsafe { factory.CreateDCRenderTarget(&props) }
    }

    fn detect_font_family(dwrite: &IDWriteFactory, candidates: &[&str], fallback: &str) -> String {
        unsafe {
            let mut collection = None;
            if dwrite
                .GetSystemFontCollection(&mut collection, false)
                .is_ok()
            {
                if let Some(col) = collection {
                    for &name in candidates {
                        let wide = to_wide_chars(name);
                        let mut index = 0u32;
                        let mut exists = windows::Win32::Foundation::BOOL(0);
                        if col
                            .FindFamilyName(PCWSTR(wide.as_ptr()), &mut index, &mut exists)
                            .is_ok()
                            && exists.as_bool()
                        {
                            return name.to_string();
                        }
                    }
                }
            }
        }
        fallback.to_string()
    }

    fn make_format(
        dwrite: &IDWriteFactory,
        family: &str,
        weight: DWRITE_FONT_WEIGHT,
        size: f32,
    ) -> windows::core::Result<IDWriteTextFormat> {
        let w_fam = to_wide_chars(family);
        let w_loc = to_wide_chars("en-US");
        unsafe {
            dwrite.CreateTextFormat(
                PCWSTR(w_fam.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(w_loc.as_ptr()),
            )
        }
    }

    fn new() -> windows::core::Result<Self> {
        let d2d_factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let dwrite_factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let rt = Self::create_dc_rt(&d2d_factory)?;

        let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 4.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
        };
        let round_stroke = unsafe { d2d_factory.CreateStrokeStyle(&stroke_props, None)? };

        let ui_display = Self::detect_font_family(
            &dwrite_factory,
            &[
                "Segoe UI Variable Display",
                "Segoe UI Variable Text",
                "Segoe UI",
            ],
            "Segoe UI",
        );
        let ui_text = Self::detect_font_family(
            &dwrite_factory,
            &["Segoe UI Variable Text", "Segoe UI"],
            "Segoe UI",
        );
        let ui_small = Self::detect_font_family(
            &dwrite_factory,
            &[
                "Segoe UI Variable Small",
                "Segoe UI Variable Text",
                "Segoe UI",
            ],
            "Segoe UI",
        );

        Ok(Self {
            f_page_title: Self::make_format(
                &dwrite_factory,
                &ui_display,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                22.0,
            )?,
            f_hero_num: Self::make_format(
                &dwrite_factory,
                &ui_display,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                27.0,
            )?,
            f_kpi_num: Self::make_format(
                &dwrite_factory,
                &ui_display,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                20.0,
            )?,
            f_section: Self::make_format(
                &dwrite_factory,
                &ui_text,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                14.5,
            )?,
            f_body: Self::make_format(&dwrite_factory, &ui_text, DWRITE_FONT_WEIGHT_NORMAL, 13.5)?,
            f_body_semi: Self::make_format(
                &dwrite_factory,
                &ui_text,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                13.5,
            )?,
            f_small: Self::make_format(&dwrite_factory, &ui_text, DWRITE_FONT_WEIGHT_NORMAL, 12.5)?,
            f_small_semi: Self::make_format(
                &dwrite_factory,
                &ui_text,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                12.5,
            )?,
            f_caption: Self::make_format(
                &dwrite_factory,
                &ui_small,
                DWRITE_FONT_WEIGHT_NORMAL,
                11.5,
            )?,
            f_caption_semi: Self::make_format(
                &dwrite_factory,
                &ui_small,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                11.5,
            )?,
            f_pill: Self::make_format(
                &dwrite_factory,
                &ui_text,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                13.0,
            )?,
            d2d_factory,
            dwrite_factory,
            rt,
            round_stroke,
            bitmap_cache: HashMap::new(),
        })
    }

    fn format(&self, style: TextStyle) -> &IDWriteTextFormat {
        match style {
            TextStyle::PageTitle => &self.f_page_title,
            TextStyle::HeroNumber => &self.f_hero_num,
            TextStyle::KpiNumber => &self.f_kpi_num,
            TextStyle::SectionTitle => &self.f_section,
            TextStyle::Body => &self.f_body,
            TextStyle::BodySemi => &self.f_body_semi,
            TextStyle::Small => &self.f_small,
            TextStyle::SmallSemi => &self.f_small_semi,
            TextStyle::Caption => &self.f_caption,
            TextStyle::CaptionSemi => &self.f_caption_semi,
            TextStyle::Pill => &self.f_pill,
        }
    }

    fn get_or_create_exe_bitmap(&mut self, exe_path: &str) -> Option<ID2D1Bitmap> {
        let key = exe_path.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        if let Some(cached) = self.bitmap_cache.get(&key) {
            return cached.clone();
        }
        let bmp = get_cached_exe_icon(exe_path).and_then(|icon| {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U {
                width: icon.width,
                height: icon.height,
            };
            unsafe {
                self.rt
                    .CreateBitmap(
                        size,
                        Some(icon.bgra_premul.as_ptr() as *const _),
                        icon.width * 4,
                        &props,
                    )
                    .ok()
            }
        });
        if self.bitmap_cache.len() >= 160 {
            self.bitmap_cache.clear();
        }
        self.bitmap_cache.insert(key, bmp.clone());
        bmp
    }
}

thread_local! {
    static D2D_ENGINE: RefCell<Option<D2dEngine>> = const { RefCell::new(None) };
}

pub struct FluentCanvas<'a> {
    engine: &'a mut D2dEngine,
    pub palette: FluentPalette,
}

impl<'a> FluentCanvas<'a> {
    pub fn fill_rect(&self, rect: FRect, color: D2D1_COLOR_F) {
        unsafe {
            if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                self.engine.rt.FillRectangle(&rect.to_d2d(), &brush);
            }
        }
    }

    pub fn fill_rounded_rect(&self, rect: FRect, radius: f32, color: D2D1_COLOR_F) {
        unsafe {
            if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: rect.to_d2d(),
                    radiusX: radius,
                    radiusY: radius,
                };
                self.engine.rt.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    pub fn stroke_rounded_rect(
        &self,
        rect: FRect,
        radius: f32,
        stroke_width: f32,
        color: D2D1_COLOR_F,
    ) {
        let inset = stroke_width * 0.5;
        let aligned = D2D_RECT_F {
            left: rect.x + inset,
            top: rect.y + inset,
            right: rect.x + rect.w - inset,
            bottom: rect.y + rect.h - inset,
        };
        unsafe {
            if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: aligned,
                    radiusX: (radius - inset).max(0.0),
                    radiusY: (radius - inset).max(0.0),
                };
                self.engine
                    .rt
                    .DrawRoundedRectangle(&rr, &brush, stroke_width, None);
            }
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: D2D1_COLOR_F) {
        unsafe {
            if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                self.engine.rt.DrawLine(
                    D2D_POINT_2F { x: x1, y: y1 },
                    D2D_POINT_2F { x: x2, y: y2 },
                    &brush,
                    width,
                    None,
                );
            }
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, radius: f32, color: D2D1_COLOR_F) {
        unsafe {
            if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                let ell = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: radius,
                    radiusY: radius,
                };
                self.engine.rt.FillEllipse(&ell, &brush);
            }
        }
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, radius: f32, width: f32, color: D2D1_COLOR_F) {
        unsafe {
            if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                let ell = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: radius,
                    radiusY: radius,
                };
                self.engine.rt.DrawEllipse(&ell, &brush, width, None);
            }
        }
    }

    pub fn push_clip(&self, rect: FRect) {
        unsafe {
            self.engine
                .rt
                .PushAxisAlignedClip(&rect.to_d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.engine.rt.PopAxisAlignedClip();
        }
    }

    fn dw_align(align: TextAlign) -> DWRITE_TEXT_ALIGNMENT {
        match align {
            TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &self,
        text: &str,
        rect: FRect,
        style: TextStyle,
        color: D2D1_COLOR_F,
        align: TextAlign,
        v_center: bool,
        ellipsis: bool,
    ) {
        if rect.w <= 1.0 || rect.h <= 1.0 || text.is_empty() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let fmt = self.engine.format(style);
        unsafe {
            if let Ok(layout) = self
                .engine
                .dwrite_factory
                .CreateTextLayout(&wide, fmt, rect.w, rect.h)
            {
                let _ = layout.SetTextAlignment(Self::dw_align(align));
                let _ = layout.SetParagraphAlignment(if v_center {
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER
                } else {
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR
                });
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                if ellipsis {
                    let sign = self
                        .engine
                        .dwrite_factory
                        .CreateEllipsisTrimmingSign(fmt)
                        .ok();
                    let trim = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = layout.SetTrimming(&trim, sign.as_ref());
                }
                if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                    self.engine.rt.DrawTextLayout(
                        D2D_POINT_2F {
                            x: rect.x,
                            y: rect.y,
                        },
                        &layout,
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                }
            }
        }
    }

    pub fn draw_text_wrapped(
        &self,
        text: &str,
        rect: FRect,
        style: TextStyle,
        color: D2D1_COLOR_F,
        align: TextAlign,
    ) {
        if rect.w <= 1.0 || rect.h <= 1.0 || text.is_empty() {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let fmt = self.engine.format(style);
        unsafe {
            if let Ok(layout) = self
                .engine
                .dwrite_factory
                .CreateTextLayout(&wide, fmt, rect.w, rect.h)
            {
                let _ = layout.SetTextAlignment(Self::dw_align(align));
                let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                    self.engine.rt.DrawTextLayout(
                        D2D_POINT_2F {
                            x: rect.x,
                            y: rect.y,
                        },
                        &layout,
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                }
            }
        }
    }

    pub fn measure_text(&self, text: &str, style: TextStyle) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let fmt = self.engine.format(style);
        unsafe {
            if let Ok(layout) = self
                .engine
                .dwrite_factory
                .CreateTextLayout(&wide, fmt, 4000.0, 200.0)
            {
                let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let mut metrics = Default::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return (metrics.widthIncludingTrailingWhitespace, metrics.height);
                }
            }
        }
        (0.0, 0.0)
    }

    // ------------------------------------------------------------------------
    // Native Windows App Icon Bitmap Rendering (Task Manager style)
    // ------------------------------------------------------------------------

    /// Draws an application's native `.exe` icon inside `rect`, falling back to a crisp Fluent vector icon.
    pub fn draw_app_exe_icon(&mut self, paths: &[String], is_critical: bool, rect: FRect) {
        for path in paths {
            if let Some(bmp) = self.engine.get_or_create_exe_bitmap(path) {
                unsafe {
                    self.engine.rt.DrawBitmap(
                        &bmp,
                        Some(&rect.to_d2d()),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                }
                return;
            }
        }
        // Fallback tile for system/pathless processes
        let p = self.palette;
        self.fill_rounded_rect(rect, 5.0, p.surface);
        self.stroke_rounded_rect(rect, 5.0, 1.0, p.edge);
        let fallback_icon = if is_critical {
            FluentIcon::Shield
        } else {
            FluentIcon::AppDefault
        };
        self.draw_icon(
            fallback_icon,
            rect,
            IconSize::Sm,
            if is_critical { p.muted } else { p.subtle },
        );
    }

    // ------------------------------------------------------------------------
    // Bespoke Anti-Aliased Direct2D Geometric Vector Icon Suite (20x20 grid)
    // ------------------------------------------------------------------------

    fn stroke_polyline(
        &self,
        pts: &[(f32, f32)],
        closed: bool,
        stroke_w: f32,
        color: D2D1_COLOR_F,
        fill: Option<D2D1_COLOR_F>,
    ) {
        if pts.len() < 2 {
            return;
        }
        unsafe {
            if let Ok(geom) = self.engine.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = geom.Open() {
                    let begin = if fill.is_some() {
                        D2D1_FIGURE_BEGIN_FILLED
                    } else {
                        D2D1_FIGURE_BEGIN_HOLLOW
                    };
                    sink.BeginFigure(
                        D2D_POINT_2F {
                            x: pts[0].0,
                            y: pts[0].1,
                        },
                        begin,
                    );
                    for &(px, py) in &pts[1..] {
                        sink.AddLine(D2D_POINT_2F { x: px, y: py });
                    }
                    sink.EndFigure(if closed {
                        D2D1_FIGURE_END_CLOSED
                    } else {
                        D2D1_FIGURE_END_OPEN
                    });
                    if sink.Close().is_ok() {
                        if let Some(fc) = fill {
                            if let Ok(fb) = self.engine.rt.CreateSolidColorBrush(&fc, None) {
                                self.engine.rt.FillGeometry(&geom, &fb, None);
                            }
                        }
                        if stroke_w > 0.0 {
                            if let Ok(sb) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                                self.engine.rt.DrawGeometry(
                                    &geom,
                                    &sb,
                                    stroke_w,
                                    &self.engine.round_stroke,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stroke_arc(
        &self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        start_deg: f32,
        sweep_deg: f32,
        stroke_w: f32,
        color: D2D1_COLOR_F,
    ) {
        let a0 = start_deg * PI / 180.0;
        let a1 = (start_deg + sweep_deg) * PI / 180.0;
        let p0 = D2D_POINT_2F {
            x: cx + rx * a0.cos(),
            y: cy + ry * a0.sin(),
        };
        let p1 = D2D_POINT_2F {
            x: cx + rx * a1.cos(),
            y: cy + ry * a1.sin(),
        };
        unsafe {
            if let Ok(geom) = self.engine.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = geom.Open() {
                    sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
                    let seg = D2D1_ARC_SEGMENT {
                        point: p1,
                        size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                            width: rx,
                            height: ry,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: if sweep_deg >= 0.0 {
                            D2D1_SWEEP_DIRECTION_CLOCKWISE
                        } else {
                            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                        },
                        arcSize: if sweep_deg.abs() > 180.0 {
                            D2D1_ARC_SIZE_LARGE
                        } else {
                            D2D1_ARC_SIZE_SMALL
                        },
                    };
                    sink.AddArc(&seg);
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    if sink.Close().is_ok() {
                        if let Ok(sb) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                            self.engine.rt.DrawGeometry(
                                &geom,
                                &sb,
                                stroke_w,
                                &self.engine.round_stroke,
                            );
                        }
                    }
                }
            }
        }
    }

    fn stroke_round_line(
        &self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke_w: f32,
        color: D2D1_COLOR_F,
    ) {
        unsafe {
            if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                self.engine.rt.DrawLine(
                    D2D_POINT_2F { x: x1, y: y1 },
                    D2D_POINT_2F { x: x2, y: y2 },
                    &brush,
                    stroke_w,
                    &self.engine.round_stroke,
                );
            }
        }
    }

    fn draw_shield_outline(
        &self,
        ox: f32,
        oy: f32,
        s: f32,
        sw: f32,
        color: D2D1_COLOR_F,
        fill: Option<D2D1_COLOR_F>,
    ) {
        let pt = |x: f32, y: f32| D2D_POINT_2F {
            x: ox + x * s,
            y: oy + y * s,
        };
        unsafe {
            if let Ok(geom) = self.engine.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = geom.Open() {
                    let begin = if fill.is_some() {
                        D2D1_FIGURE_BEGIN_FILLED
                    } else {
                        D2D1_FIGURE_BEGIN_HOLLOW
                    };
                    sink.BeginFigure(pt(3.5, 4.8), begin);
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(6.5, 4.1),
                        point2: pt(8.4, 3.0),
                        point3: pt(10.0, 2.2),
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(11.6, 3.0),
                        point2: pt(13.5, 4.1),
                        point3: pt(16.5, 4.8),
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(16.6, 7.6),
                        point2: pt(16.5, 9.4),
                        point3: pt(16.4, 10.6),
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(16.0, 14.3),
                        point2: pt(13.2, 16.5),
                        point3: pt(10.0, 17.8),
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(6.8, 16.5),
                        point2: pt(4.0, 14.3),
                        point3: pt(3.6, 10.6),
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(3.5, 9.4),
                        point2: pt(3.4, 7.6),
                        point3: pt(3.5, 4.8),
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    if sink.Close().is_ok() {
                        if let Some(fc) = fill {
                            if let Ok(fb) = self.engine.rt.CreateSolidColorBrush(&fc, None) {
                                self.engine.rt.FillGeometry(&geom, &fb, None);
                            }
                        }
                        if let Ok(sb) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                            self.engine
                                .rt
                                .DrawGeometry(&geom, &sb, sw, &self.engine.round_stroke);
                        }
                    }
                }
            }
        }
    }

    /// Draws a crisp anti-aliased Windows 11 Fluent 2 geometric vector icon centered in `rect`.
    pub fn draw_icon(&self, icon: FluentIcon, rect: FRect, size: IconSize, color: D2D1_COLOR_F) {
        let d = size.dips().min(rect.w).min(rect.h);
        if d <= 2.0 {
            return;
        }
        let ox = rect.x + (rect.w - d) * 0.5;
        let oy = rect.y + (rect.h - d) * 0.5;
        let s = d / 20.0;
        let sw = (1.55 * s).clamp(1.25, 2.2);
        let p = |x: f32, y: f32| (ox + x * s, oy + y * s);
        let duotone = D2D1_COLOR_F {
            r: color.r,
            g: color.g,
            b: color.b,
            a: color.a * 0.18,
        };

        match icon {
            FluentIcon::Home | FluentIcon::HomeFilled => {
                let filled = matches!(icon, FluentIcon::HomeFilled);
                let body = [
                    p(4.4, 8.8),
                    p(10.0, 3.4),
                    p(15.6, 8.8),
                    p(15.6, 16.5),
                    p(4.4, 16.5),
                ];
                if filled {
                    self.stroke_polyline(&body, true, 0.0, color, Some(duotone));
                }
                // Roof with subtle overhang
                self.stroke_polyline(
                    &[p(2.6, 9.6), p(10.0, 3.0), p(17.4, 9.6)],
                    false,
                    sw,
                    color,
                    None,
                );
                // Walls & floor
                self.stroke_polyline(
                    &[p(4.5, 8.4), p(4.5, 16.6), p(15.5, 16.6), p(15.5, 8.4)],
                    false,
                    sw,
                    color,
                    None,
                );
                // Doorway
                self.stroke_polyline(
                    &[p(8.2, 16.6), p(8.2, 12.1), p(11.8, 12.1), p(11.8, 16.6)],
                    false,
                    sw,
                    color,
                    None,
                );
            }
            FluentIcon::Shield | FluentIcon::ShieldFilled => {
                let fill = if matches!(icon, FluentIcon::ShieldFilled) {
                    Some(duotone)
                } else {
                    None
                };
                self.draw_shield_outline(ox, oy, s, sw, color, fill);
            }
            FluentIcon::ShieldCheck => {
                self.draw_shield_outline(ox, oy, s, sw, color, Some(duotone));
                self.stroke_polyline(
                    &[p(6.8, 10.2), p(9.1, 12.5), p(13.4, 7.6)],
                    false,
                    sw,
                    color,
                    None,
                );
            }
            FluentIcon::Settings | FluentIcon::SettingsFilled => {
                let cx = ox + 10.0 * s;
                let cy = oy + 10.0 * s;
                if matches!(icon, FluentIcon::SettingsFilled) {
                    self.fill_circle(cx, cy, 5.4 * s, duotone);
                }
                // 8 crisp radial gear teeth
                for i in 0..8 {
                    let ang = (i as f32) * (PI / 4.0);
                    let x1 = cx + 5.7 * s * ang.cos();
                    let y1 = cy + 5.7 * s * ang.sin();
                    let x2 = cx + 7.5 * s * ang.cos();
                    let y2 = cy + 7.5 * s * ang.sin();
                    self.stroke_round_line(x1, y1, x2, y2, sw * 1.15, color);
                }
                self.stroke_circle(cx, cy, 5.2 * s, sw, color);
                self.stroke_circle(cx, cy, 2.2 * s, sw, color);
            }
            FluentIcon::Info | FluentIcon::InfoFilled => {
                let cx = ox + 10.0 * s;
                let cy = oy + 10.0 * s;
                if matches!(icon, FluentIcon::InfoFilled) {
                    self.fill_circle(cx, cy, 7.4 * s, duotone);
                }
                self.stroke_circle(cx, cy, 7.4 * s, sw, color);
                self.fill_circle(cx, oy + 6.4 * s, (1.05 * s).max(0.9), color);
                self.stroke_round_line(cx, oy + 9.4 * s, cx, oy + 14.0 * s, sw, color);
            }
            FluentIcon::Power => {
                let cx = ox + 10.0 * s;
                let cy = oy + 10.6 * s;
                self.stroke_arc(cx, cy, 6.4 * s, 6.4 * s, -52.0, 284.0, sw, color);
                self.stroke_round_line(cx, oy + 2.8 * s, cx, oy + 9.4 * s, sw, color);
            }
            FluentIcon::Close => {
                self.stroke_round_line(
                    ox + 5.2 * s,
                    oy + 5.2 * s,
                    ox + 14.8 * s,
                    oy + 14.8 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 14.8 * s,
                    oy + 5.2 * s,
                    ox + 5.2 * s,
                    oy + 14.8 * s,
                    sw,
                    color,
                );
            }
            FluentIcon::Check => {
                self.stroke_polyline(
                    &[p(4.0, 10.4), p(8.2, 14.5), p(16.2, 5.8)],
                    false,
                    sw * 1.08,
                    color,
                    None,
                );
            }
            FluentIcon::CheckCircle => {
                let cx = ox + 10.0 * s;
                let cy = oy + 10.0 * s;
                self.fill_circle(cx, cy, 7.4 * s, duotone);
                self.stroke_circle(cx, cy, 7.4 * s, sw, color);
                self.stroke_polyline(
                    &[p(6.6, 10.3), p(9.0, 12.7), p(13.6, 7.6)],
                    false,
                    sw,
                    color,
                    None,
                );
            }
            FluentIcon::Warning => {
                self.stroke_polyline(
                    &[p(10.0, 3.0), p(17.4, 16.2), p(2.6, 16.2)],
                    true,
                    sw,
                    color,
                    Some(duotone),
                );
                self.stroke_round_line(
                    ox + 10.0 * s,
                    oy + 7.6 * s,
                    ox + 10.0 * s,
                    oy + 11.4 * s,
                    sw,
                    color,
                );
                self.fill_circle(ox + 10.0 * s, oy + 13.8 * s, (1.0 * s).max(0.85), color);
            }
            FluentIcon::Wifi => {
                let cx = ox + 10.0 * s;
                let cy = oy + 15.6 * s;
                self.stroke_arc(cx, cy, 9.6 * s, 9.6 * s, 224.0, 92.0, sw, color);
                self.stroke_arc(cx, cy, 6.4 * s, 6.4 * s, 226.0, 88.0, sw, color);
                self.stroke_arc(cx, cy, 3.3 * s, 3.3 * s, 228.0, 84.0, sw, color);
                self.fill_circle(cx, cy, (1.25 * s).max(1.0), color);
            }
            FluentIcon::Ethernet => {
                // Clean network topology nodes (top switch -> bus -> two endpoints)
                self.stroke_rounded_rect(
                    FRect::new(ox + 7.4 * s, oy + 2.8 * s, 5.2 * s, 4.2 * s),
                    1.2 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 10.0 * s,
                    oy + 7.0 * s,
                    ox + 10.0 * s,
                    oy + 10.6 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 5.2 * s,
                    oy + 10.6 * s,
                    ox + 14.8 * s,
                    oy + 10.6 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 5.2 * s,
                    oy + 10.6 * s,
                    ox + 5.2 * s,
                    oy + 12.8 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 14.8 * s,
                    oy + 10.6 * s,
                    ox + 14.8 * s,
                    oy + 12.8 * s,
                    sw,
                    color,
                );
                self.stroke_rounded_rect(
                    FRect::new(ox + 2.8 * s, oy + 12.8 * s, 4.8 * s, 4.2 * s),
                    1.2 * s,
                    sw,
                    color,
                );
                self.stroke_rounded_rect(
                    FRect::new(ox + 12.4 * s, oy + 12.8 * s, 4.8 * s, 4.2 * s),
                    1.2 * s,
                    sw,
                    color,
                );
            }
            FluentIcon::NetworkOffline => {
                let cx = ox + 10.0 * s;
                let cy = oy + 15.4 * s;
                self.stroke_arc(cx, cy, 8.8 * s, 8.8 * s, 226.0, 88.0, sw, color);
                self.stroke_arc(cx, cy, 5.2 * s, 5.2 * s, 228.0, 84.0, sw, color);
                self.fill_circle(cx, cy, (1.15 * s).max(0.95), color);
                self.stroke_round_line(
                    ox + 3.4 * s,
                    oy + 3.4 * s,
                    ox + 16.6 * s,
                    oy + 16.6 * s,
                    sw,
                    color,
                );
            }
            FluentIcon::Globe => {
                let cx = ox + 10.0 * s;
                let cy = oy + 10.0 * s;
                self.stroke_circle(cx, cy, 7.4 * s, sw, color);
                // Meridian ellipse
                unsafe {
                    if let Ok(brush) = self.engine.rt.CreateSolidColorBrush(&color, None) {
                        let ell = D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 3.4 * s,
                            radiusY: 7.4 * s,
                        };
                        self.engine.rt.DrawEllipse(&ell, &brush, sw * 0.9, None);
                    }
                }
                self.stroke_round_line(ox + 2.8 * s, cy, ox + 17.2 * s, cy, sw * 0.9, color);
                self.stroke_round_line(
                    ox + 4.0 * s,
                    oy + 6.4 * s,
                    ox + 16.0 * s,
                    oy + 6.4 * s,
                    sw * 0.85,
                    color,
                );
                self.stroke_round_line(
                    ox + 4.0 * s,
                    oy + 13.6 * s,
                    ox + 16.0 * s,
                    oy + 13.6 * s,
                    sw * 0.85,
                    color,
                );
            }
            FluentIcon::Download => {
                self.stroke_round_line(
                    ox + 10.0 * s,
                    oy + 3.2 * s,
                    ox + 10.0 * s,
                    oy + 13.0 * s,
                    sw,
                    color,
                );
                self.stroke_polyline(
                    &[p(6.2, 9.6), p(10.0, 13.4), p(13.8, 9.6)],
                    false,
                    sw,
                    color,
                    None,
                );
                self.stroke_round_line(
                    ox + 4.2 * s,
                    oy + 16.5 * s,
                    ox + 15.8 * s,
                    oy + 16.5 * s,
                    sw,
                    color,
                );
            }
            FluentIcon::Upload => {
                self.stroke_round_line(
                    ox + 10.0 * s,
                    oy + 13.6 * s,
                    ox + 10.0 * s,
                    oy + 3.8 * s,
                    sw,
                    color,
                );
                self.stroke_polyline(
                    &[p(6.2, 7.2), p(10.0, 3.4), p(13.8, 7.2)],
                    false,
                    sw,
                    color,
                    None,
                );
                self.stroke_round_line(
                    ox + 4.2 * s,
                    oy + 16.5 * s,
                    ox + 15.8 * s,
                    oy + 16.5 * s,
                    sw,
                    color,
                );
            }
            FluentIcon::Reset => {
                let cx = ox + 10.0 * s;
                let cy = oy + 10.0 * s;
                self.stroke_arc(cx, cy, 6.4 * s, 6.4 * s, -145.0, 295.0, sw, color);
                self.stroke_polyline(
                    &[p(4.2, 3.8), p(4.5, 7.5), p(8.2, 7.1)],
                    false,
                    sw,
                    color,
                    None,
                );
            }
            FluentIcon::Lock => {
                self.stroke_rounded_rect(
                    FRect::new(ox + 4.6 * s, oy + 9.0 * s, 10.8 * s, 8.2 * s),
                    2.0 * s,
                    sw,
                    color,
                );
                self.stroke_arc(
                    ox + 10.0 * s,
                    oy + 6.4 * s,
                    3.1 * s,
                    3.2 * s,
                    180.0,
                    180.0,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 6.9 * s,
                    oy + 6.4 * s,
                    ox + 6.9 * s,
                    oy + 9.0 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 13.1 * s,
                    oy + 6.4 * s,
                    ox + 13.1 * s,
                    oy + 9.0 * s,
                    sw,
                    color,
                );
            }
            FluentIcon::CloudOff => {
                // Clean cloud contour + crisp diagonal block slash
                self.stroke_arc(
                    ox + 6.5 * s,
                    oy + 12.2 * s,
                    3.3 * s,
                    3.1 * s,
                    90.0,
                    170.0,
                    sw,
                    color,
                );
                self.stroke_arc(
                    ox + 10.2 * s,
                    oy + 8.6 * s,
                    4.0 * s,
                    3.8 * s,
                    190.0,
                    160.0,
                    sw,
                    color,
                );
                self.stroke_arc(
                    ox + 14.3 * s,
                    oy + 12.2 * s,
                    2.9 * s,
                    3.1 * s,
                    -70.0,
                    160.0,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 6.4 * s,
                    oy + 15.3 * s,
                    ox + 14.4 * s,
                    oy + 15.3 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 3.2 * s,
                    oy + 3.2 * s,
                    ox + 16.8 * s,
                    oy + 16.8 * s,
                    sw,
                    color,
                );
            }
            FluentIcon::Transfer => {
                // Top arrow right
                self.stroke_round_line(
                    ox + 3.6 * s,
                    oy + 7.0 * s,
                    ox + 16.0 * s,
                    oy + 7.0 * s,
                    sw,
                    color,
                );
                self.stroke_polyline(
                    &[p(12.8, 4.0), p(16.2, 7.0), p(12.8, 10.0)],
                    false,
                    sw,
                    color,
                    None,
                );
                // Bottom arrow left
                self.stroke_round_line(
                    ox + 16.4 * s,
                    oy + 13.0 * s,
                    ox + 4.0 * s,
                    oy + 13.0 * s,
                    sw,
                    color,
                );
                self.stroke_polyline(
                    &[p(7.2, 10.0), p(3.8, 13.0), p(7.2, 16.0)],
                    false,
                    sw,
                    color,
                    None,
                );
            }
            FluentIcon::Scissors => {
                self.stroke_circle(ox + 6.2 * s, oy + 14.4 * s, 2.3 * s, sw, color);
                self.stroke_circle(ox + 13.8 * s, oy + 14.4 * s, 2.3 * s, sw, color);
                self.stroke_round_line(
                    ox + 7.8 * s,
                    oy + 12.4 * s,
                    ox + 14.8 * s,
                    oy + 3.8 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 12.2 * s,
                    oy + 12.4 * s,
                    ox + 5.2 * s,
                    oy + 3.8 * s,
                    sw,
                    color,
                );
            }
            FluentIcon::ExternalLink => {
                self.stroke_polyline(
                    &[
                        p(10.6, 5.2),
                        p(4.2, 5.2),
                        p(4.2, 15.8),
                        p(14.8, 15.8),
                        p(14.8, 9.4),
                    ],
                    false,
                    sw,
                    color,
                    None,
                );
                self.stroke_round_line(
                    ox + 9.6 * s,
                    oy + 10.4 * s,
                    ox + 16.2 * s,
                    oy + 3.8 * s,
                    sw,
                    color,
                );
                self.stroke_polyline(
                    &[p(12.2, 3.6), p(16.4, 3.6), p(16.4, 7.8)],
                    false,
                    sw,
                    color,
                    None,
                );
            }
            FluentIcon::TaskbarPill => {
                // Monitor frame + stand + mini taskbar pill badge inside bottom-right
                self.stroke_rounded_rect(
                    FRect::new(ox + 2.4 * s, oy + 3.2 * s, 15.2 * s, 11.0 * s),
                    2.0 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 7.0 * s,
                    oy + 16.8 * s,
                    ox + 13.0 * s,
                    oy + 16.8 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 10.0 * s,
                    oy + 14.2 * s,
                    ox + 10.0 * s,
                    oy + 16.8 * s,
                    sw,
                    color,
                );
                // Highlighted taskbar pill capsule
                self.fill_rounded_rect(
                    FRect::new(ox + 9.4 * s, oy + 10.2 * s, 6.0 * s, 2.2 * s),
                    1.1 * s,
                    color,
                );
            }
            FluentIcon::Gauge => {
                let cx = ox + 10.0 * s;
                let cy = oy + 11.6 * s;
                self.stroke_arc(cx, cy, 7.2 * s, 7.2 * s, 155.0, 230.0, sw, color);
                self.fill_circle(cx, cy, (1.45 * s).max(1.2), color);
                self.stroke_round_line(cx, cy, ox + 14.0 * s, oy + 7.2 * s, sw, color);
            }
            FluentIcon::Bell => {
                self.stroke_arc(
                    ox + 10.0 * s,
                    oy + 8.4 * s,
                    4.4 * s,
                    4.6 * s,
                    180.0,
                    180.0,
                    sw,
                    color,
                );
                self.stroke_polyline(
                    &[
                        p(5.6, 8.4),
                        p(5.4, 12.2),
                        p(3.8, 14.2),
                        p(16.2, 14.2),
                        p(14.6, 12.2),
                        p(14.4, 8.4),
                    ],
                    false,
                    sw,
                    color,
                    None,
                );
                self.stroke_round_line(
                    ox + 10.0 * s,
                    oy + 2.6 * s,
                    ox + 10.0 * s,
                    oy + 3.8 * s,
                    sw,
                    color,
                );
                self.stroke_arc(
                    ox + 10.0 * s,
                    oy + 15.0 * s,
                    1.9 * s,
                    1.9 * s,
                    15.0,
                    150.0,
                    sw,
                    color,
                );
            }
            FluentIcon::StopCircle => {
                let cx = ox + 10.0 * s;
                let cy = oy + 10.0 * s;
                self.stroke_circle(cx, cy, 7.3 * s, sw, color);
                self.stroke_round_line(
                    ox + 7.2 * s,
                    oy + 7.2 * s,
                    ox + 12.8 * s,
                    oy + 12.8 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 12.8 * s,
                    oy + 7.2 * s,
                    ox + 7.2 * s,
                    oy + 12.8 * s,
                    sw,
                    color,
                );
            }
            FluentIcon::AppDefault => {
                self.stroke_rounded_rect(
                    FRect::new(ox + 3.0 * s, oy + 3.8 * s, 14.0 * s, 12.4 * s),
                    2.2 * s,
                    sw,
                    color,
                );
                self.stroke_round_line(
                    ox + 3.2 * s,
                    oy + 7.6 * s,
                    ox + 16.8 * s,
                    oy + 7.6 * s,
                    sw * 0.9,
                    color,
                );
                self.fill_circle(ox + 5.6 * s, oy + 5.7 * s, (0.75 * s).max(0.7), color);
                self.fill_circle(ox + 8.0 * s, oy + 5.7 * s, (0.75 * s).max(0.7), color);
            }
        }
    }

    /// Draws a subtle Windows 11 rounded Fluent icon badge (for Settings / Data Saver / KPI card leads).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_icon_badge(
        &self,
        rect: FRect,
        icon: FluentIcon,
        size: IconSize,
        bg: D2D1_COLOR_F,
        border: Option<D2D1_COLOR_F>,
        fg: D2D1_COLOR_F,
        radius: f32,
    ) {
        self.fill_rounded_rect(rect, radius, bg);
        if let Some(bd) = border {
            self.stroke_rounded_rect(rect, radius, 1.0, bd);
        }
        self.draw_icon(icon, rect, size, fg);
    }

    // ------------------------------------------------------------------------
    // High-level Windows 11 Fluent 2 Controls
    // ------------------------------------------------------------------------

    /// Windows 11 Layer card (`--panel` fill + crisp 1px `--edge` border).
    pub fn draw_card(&self, rect: FRect, radius: f32) {
        self.fill_rounded_rect(rect, radius, self.palette.panel);
        self.stroke_rounded_rect(rect, radius, 1.0, self.palette.edge);
    }

    /// Windows 11 Fluent Button (matches Excel Finder / WinUI 3 with subtle bevel border).
    pub fn draw_button(
        &self,
        rect: FRect,
        label: &str,
        icon: Option<FluentIcon>,
        variant: ButtonVariant,
        hovered: bool,
        style: TextStyle,
    ) {
        let p = &self.palette;
        let radius = 5.0;

        let (bg, border, bevel, fg) = match variant {
            ButtonVariant::Standard => (
                if hovered { p.control_hover } else { p.control },
                Some(p.control_edge),
                Some(p.control_bevel),
                p.text,
            ),
            ButtonVariant::Primary => (
                if hovered { p.accent_hover } else { p.accent },
                None,
                None,
                p.on_accent,
            ),
            ButtonVariant::Subtle => (
                if hovered {
                    p.hover
                } else {
                    D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }
                },
                None,
                None,
                if hovered { p.text } else { p.muted },
            ),
            ButtonVariant::SelectedTint => (
                p.tint,
                Some(p.accent),
                None,
                if p.is_dark { p.text } else { p.tint_text },
            ),
            ButtonVariant::DangerSubtle => (
                if hovered { p.err_bg } else { p.control },
                Some(if hovered {
                    p.err_border
                } else {
                    p.control_edge
                }),
                if hovered { None } else { Some(p.control_bevel) },
                p.err_fg,
            ),
            ButtonVariant::DangerSolid => (
                if hovered {
                    p.err_solid_hover
                } else {
                    p.err_solid
                },
                None,
                None,
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
            ),
            ButtonVariant::SuccessSubtle => (p.ok_bg, Some(p.ok_border), None, p.ok_fg),
            ButtonVariant::WarningSubtle => (
                if hovered { p.warn_bg } else { p.control },
                Some(if hovered {
                    p.warn_border
                } else {
                    p.control_edge
                }),
                if hovered { None } else { Some(p.control_bevel) },
                if hovered { p.warn_fg } else { p.text },
            ),
        };

        if bg.a > 0.001 {
            self.fill_rounded_rect(rect, radius, bg);
        }
        if let Some(bd) = border {
            self.stroke_rounded_rect(rect, radius, 1.0, bd);
        }
        if let Some(bv) = bevel {
            let y_line = if p.is_dark {
                rect.y + 0.5
            } else {
                rect.bottom() - 0.5
            };
            self.draw_line(rect.x + 4.0, y_line, rect.right() - 4.0, y_line, 1.0, bv);
        }

        match icon {
            Some(ic) if !label.is_empty() => {
                let (tw, _) = self.measure_text(label, style);
                let icon_w = 14.0;
                let gap = 7.0;
                let total_w = (icon_w + gap + tw).min(rect.w - 14.0);
                let start_x = rect.x + ((rect.w - total_w) * 0.5).max(8.0);
                self.draw_icon(
                    ic,
                    FRect::new(start_x, rect.y, icon_w, rect.h),
                    IconSize::Sm,
                    fg,
                );
                self.draw_text(
                    label,
                    FRect::new(
                        start_x + icon_w + gap,
                        rect.y,
                        (rect.right() - (start_x + icon_w + gap) - 6.0).max(1.0),
                        rect.h,
                    ),
                    style,
                    fg,
                    TextAlign::Left,
                    true,
                    true,
                );
            }
            Some(ic) => {
                self.draw_icon(ic, rect, IconSize::Md, fg);
            }
            None => {
                self.draw_text(
                    label,
                    FRect::new(rect.x + 6.0, rect.y, (rect.w - 12.0).max(1.0), rect.h),
                    style,
                    fg,
                    TextAlign::Center,
                    true,
                    true,
                );
            }
        }
    }

    /// Authentic WinUI 3 ToggleSwitch (`40 x 20 DIP`).
    pub fn draw_toggle_switch(&self, x: f32, y: f32, checked: bool, hovered: bool) {
        let p = &self.palette;
        let rect = FRect::new(x, y, 40.0, 20.0);
        let thumb_r = if hovered { 6.5 } else { 6.0 };

        if checked {
            let fill = if hovered { p.accent_hover } else { p.accent };
            self.fill_rounded_rect(rect, 10.0, fill);
            self.fill_circle(x + 30.0, y + 10.0, thumb_r, p.on_accent);
        } else {
            if hovered {
                self.fill_rounded_rect(rect, 10.0, p.hover);
            }
            self.stroke_rounded_rect(rect, 10.0, 1.2, if hovered { p.text } else { p.muted });
            self.fill_circle(
                x + 10.0,
                y + 10.0,
                thumb_r,
                if hovered { p.text } else { p.muted },
            );
        }
    }

    /// Authentic WinUI 3 CheckBox (`18 x 18 DIP`).
    pub fn draw_checkbox(&self, x: f32, y: f32, checked: bool, hovered: bool) {
        let p = &self.palette;
        let rect = FRect::new(x, y, 18.0, 18.0);
        if checked {
            let fill = if hovered { p.accent_hover } else { p.accent };
            self.fill_rounded_rect(rect, 4.0, fill);
            self.draw_icon(FluentIcon::Check, rect, IconSize::Sm, p.on_accent);
        } else {
            self.fill_rounded_rect(rect, 4.0, if hovered { p.control_hover } else { p.control });
            self.stroke_rounded_rect(rect, 4.0, 1.0, if hovered { p.text } else { p.muted });
        }
    }

    /// Refined Windows 11 status pill (dot + concise text). Returns actual rendered width.
    pub fn draw_status_pill(
        &self,
        right_edge: f32,
        y: f32,
        h: f32,
        label: &str,
        tone: SemanticTone,
    ) -> f32 {
        let p = &self.palette;
        let (bg, border, fg) = match tone {
            SemanticTone::Success => (p.ok_bg, p.ok_border, p.ok_fg),
            SemanticTone::Warning => (p.warn_bg, p.warn_border, p.warn_fg),
            SemanticTone::Error => (p.err_bg, p.err_border, p.err_fg),
            SemanticTone::Info => (p.info_bg, p.info_border, p.tint_text),
        };
        let (tw, _) = self.measure_text(label, TextStyle::CaptionSemi);
        let w = (tw + 28.0).clamp(64.0, 180.0);
        let rect = FRect::new(right_edge - w, y, w, h);
        self.fill_rounded_rect(rect, h * 0.5, bg);
        self.stroke_rounded_rect(rect, h * 0.5, 1.0, border);
        self.fill_circle(rect.x + 11.0, rect.y + h * 0.5, 3.0, fg);
        self.draw_text(
            label,
            FRect::new(rect.x + 18.0, rect.y, w - 24.0, h),
            TextStyle::CaptionSemi,
            fg,
            TextAlign::Left,
            true,
            true,
        );
        w
    }

    /// Authentic Windows 11 InfoBar banner (`6px` radius, semantic fill, vector icon, dismiss button).
    pub fn draw_infobar(
        &self,
        rect: FRect,
        tone: SemanticTone,
        message: &str,
        close_hovered: bool,
    ) -> FRect {
        let p = &self.palette;
        let (bg, border, icon, icon_color) = match tone {
            SemanticTone::Info => (
                p.info_bg,
                p.info_border,
                FluentIcon::InfoFilled,
                p.tint_text,
            ),
            SemanticTone::Success => (p.ok_bg, p.ok_border, FluentIcon::CheckCircle, p.ok_fg),
            SemanticTone::Warning => (p.warn_bg, p.warn_border, FluentIcon::Warning, p.warn_fg),
            SemanticTone::Error => (p.err_bg, p.err_border, FluentIcon::StopCircle, p.err_fg),
        };
        self.fill_rounded_rect(rect, 6.0, bg);
        self.stroke_rounded_rect(rect, 6.0, 1.0, border);
        self.draw_icon(
            icon,
            FRect::new(rect.x + 10.0, rect.y, 20.0, rect.h),
            IconSize::Md,
            icon_color,
        );
        let close_rect = FRect::new(
            rect.right() - 32.0,
            rect.y + (rect.h - 26.0) * 0.5,
            26.0,
            26.0,
        );
        self.draw_text(
            message,
            FRect::new(
                rect.x + 36.0,
                rect.y,
                (close_rect.x - rect.x - 42.0).max(1.0),
                rect.h,
            ),
            TextStyle::Small,
            p.text,
            TextAlign::Left,
            true,
            true,
        );
        if close_hovered {
            self.fill_rounded_rect(close_rect, 4.0, p.hover);
        }
        self.draw_icon(
            FluentIcon::Close,
            close_rect,
            IconSize::Sm,
            if close_hovered { p.text } else { p.muted },
        );
        close_rect
    }

    /// Layered Windows 11 Fluent 2 BandPill shield emblem (matches multi-res `app.ico` 1:1):
    /// smooth cubic-Bezier silhouette, 3-stop cobalt-to-sky linear gradient, folded right depth facet,
    /// top sheen rim, and elevated round-cap white checkmark.
    pub fn draw_brand_shield(&self, x: f32, y: f32, size: f32) {
        let s = size / 64.0;
        let pt = |px: f32, py: f32| D2D_POINT_2F {
            x: x + px * s,
            y: y + py * s,
        };

        unsafe {
            // 1. Full smooth Bezier shield geometry
            let Ok(shield) = self.engine.d2d_factory.CreatePathGeometry() else {
                return;
            };
            if let Ok(sink) = shield.Open() {
                sink.BeginFigure(pt(8.0, 11.5), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(19.0, 9.5),
                    point2: pt(26.0, 5.5),
                    point3: pt(32.0, 3.5),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(38.0, 5.5),
                    point2: pt(45.0, 9.5),
                    point3: pt(56.0, 11.5),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(56.5, 18.0),
                    point2: pt(56.2, 25.0),
                    point3: pt(56.0, 31.5),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(55.5, 45.5),
                    point2: pt(44.0, 54.5),
                    point3: pt(32.0, 60.5),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(20.0, 54.5),
                    point2: pt(8.5, 45.5),
                    point3: pt(8.0, 31.5),
                });
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: pt(7.8, 25.0),
                    point2: pt(7.5, 18.0),
                    point3: pt(8.0, 11.5),
                });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_err() {
                    return;
                }
            }

            // 2. 3-stop Cobalt-to-Sky Fluent linear gradient fill
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgb_f(112, 206, 255),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.48,
                    color: rgb_f(18, 138, 232),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgb_f(0, 88, 176),
                },
            ];
            if let Ok(stop_col) = self.engine.rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                let g_props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: pt(10.0, 4.0),
                    endPoint: pt(54.0, 60.0),
                };
                if let Ok(grad_brush) = self
                    .engine
                    .rt
                    .CreateLinearGradientBrush(&g_props, None, &stop_col)
                {
                    self.engine.rt.FillGeometry(&shield, &grad_brush, None);
                }
            }

            // 3. Right-half folded Fluent depth facet
            if let Ok(right_facet) = self.engine.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = right_facet.Open() {
                    sink.BeginFigure(pt(32.0, 3.5), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(38.0, 5.5),
                        point2: pt(45.0, 9.5),
                        point3: pt(56.0, 11.5),
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(56.5, 18.0),
                        point2: pt(56.2, 25.0),
                        point3: pt(56.0, 31.5),
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(55.5, 45.5),
                        point2: pt(44.0, 54.5),
                        point3: pt(32.0, 60.5),
                    });
                    sink.AddLine(pt(32.0, 3.5));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    if sink.Close().is_ok() {
                        let facet_color = rgba_f(0, 28, 72, 0.20);
                        if let Ok(fb) = self.engine.rt.CreateSolidColorBrush(&facet_color, None) {
                            self.engine.rt.FillGeometry(&right_facet, &fb, None);
                        }
                    }
                }
            }

            // 4. Subtle rim light outline
            let rim_color = rgba_f(184, 234, 255, 0.45);
            if let Ok(rim_brush) = self.engine.rt.CreateSolidColorBrush(&rim_color, None) {
                self.engine
                    .rt
                    .DrawGeometry(&shield, &rim_brush, (1.4 * s).max(0.9), None);
            }
        }

        // 5. Elevated crisp white checkmark with soft drop shadow
        let check_sw = (5.4 * s).max(2.0);
        let p_c = |px: f32, py: f32| (x + px * s, y + py * s);
        self.stroke_polyline(
            &[p_c(20.0, 33.2), p_c(28.5, 41.7), p_c(44.5, 23.7)],
            false,
            check_sw,
            rgba_f(0, 35, 85, 0.24),
            None,
        );
        self.stroke_polyline(
            &[p_c(20.0, 31.5), p_c(28.5, 40.0), p_c(44.5, 22.0)],
            false,
            check_sw,
            rgb_f(255, 255, 255),
            None,
        );
    }

    /// Slim Windows 11 pill scrollbar thumb.
    pub fn draw_scrollbar(&self, track: FRect, scroll_y: i32, max_scroll: i32, viewport_h: f32) {
        if max_scroll <= 0 || track.h <= 12.0 {
            return;
        }
        let total_h = viewport_h + max_scroll as f32;
        let thumb_h = ((viewport_h / total_h) * track.h).clamp(28.0, track.h);
        let ratio = (scroll_y as f32 / max_scroll as f32).clamp(0.0, 1.0);
        let thumb_y = track.y + ratio * (track.h - thumb_h);
        self.fill_rounded_rect(
            FRect::new(track.x, thumb_y, track.w, thumb_h),
            track.w * 0.5,
            self.palette.scroll_thumb,
        );
    }
}

/// Renders a flicker-free, Per-Monitor DPI-aware, fully anti-aliased Direct2D + DirectWrite frame
/// into `target_hdc` via an offscreen compatible bitmap.
pub fn render_d2d_frame<F>(
    target_hdc: HDC,
    logical_w: i32,
    logical_h: i32,
    dpi_scale: f32,
    palette: FluentPalette,
    clear_color: D2D1_COLOR_F,
    draw_fn: F,
) where
    F: FnOnce(&mut FluentCanvas<'_>),
{
    let scale = if dpi_scale > 0.25 { dpi_scale } else { 1.0 };
    let phys_w = scale_px(logical_w, scale).max(1);
    let phys_h = scale_px(logical_h, scale).max(1);

    unsafe {
        let mem_dc = CreateCompatibleDC(target_hdc);
        if mem_dc.is_invalid() {
            return;
        }
        let mem_bmp = CreateCompatibleBitmap(target_hdc, phys_w, phys_h);
        if mem_bmp.is_invalid() {
            let _ = DeleteDC(mem_dc);
            return;
        }
        let old_bmp = SelectObject(mem_dc, mem_bmp);

        D2D_ENGINE.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_none() {
                *slot = D2dEngine::new().ok();
            }
            if let Some(engine) = slot.as_mut() {
                let sub_rect = RECT {
                    left: 0,
                    top: 0,
                    right: phys_w,
                    bottom: phys_h,
                };
                if engine.rt.BindDC(mem_dc, &sub_rect).is_ok() {
                    engine.rt.SetDpi(96.0 * scale, 96.0 * scale);
                    engine
                        .rt
                        .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    engine
                        .rt
                        .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
                    engine.rt.BeginDraw();
                    engine.rt.Clear(Some(&clear_color));
                    let mut canvas = FluentCanvas { engine, palette };
                    draw_fn(&mut canvas);
                    let res = engine.rt.EndDraw(None, None);
                    if res.is_err() {
                        if let Ok(new_rt) = D2dEngine::create_dc_rt(&engine.d2d_factory) {
                            engine.rt = new_rt;
                            engine.bitmap_cache.clear();
                        }
                    }
                }
            }
        });

        let _ = BitBlt(target_hdc, 0, 0, phys_w, phys_h, mem_dc, 0, 0, SRCCOPY);
        let _ = SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(mem_bmp);
        let _ = DeleteDC(mem_dc);
    }
}
