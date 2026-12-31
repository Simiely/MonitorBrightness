//! 形状原语：圆角矩形 / 描边 / 椭圆 / 圆环 / 直线。
//!
//! 统一走 GDI+ 浮点抗锯齿（`SmoothingModeAntiAlias` + `PixelOffsetModeHighQuality`），
//! 坐标/半径/线宽按 DPI 浮点缩放、不取整，避免高 DPI 下粗细不均；
//! GDI+ 不可用时回退原 GDI 实现。

use std::sync::OnceLock;

use windows::Win32::Graphics::GdiPlus::{
    FillModeWinding, GdipAddPathArc, GdipAddPathLine, GdipClosePathFigure, GdipCreateFromHDC,
    GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics,
    GdipDeletePath, GdipDeletePen, GdipDrawEllipse, GdipDrawLine, GdipDrawPath, GdipFillEllipse,
    GdipFillPath, GdipSetPixelOffsetMode, GdipSetSmoothingMode, GdiplusStartup, GdiplusStartupInput,
    GpBrush, GpGraphics, GpPath, GpPen, GpSolidFill, Ok as GpOk, PixelOffsetModeHighQuality,
    SmoothingModeAntiAlias, UnitPixel,
};

use super::*;

/// GDI+ 颜色格式为 0xAARRGGBB。
fn argb(rgb: Color) -> u32 {
    0xFF00_0000 | (rgb & 0x00FF_FFFF)
}

static GDIPLUS_OK: OnceLock<bool> = OnceLock::new();

/// 进程内只初始化一次 GDI+；失败时各形状原语自动回退 GDI。
fn gdiplus_ready() -> bool {
    *GDIPLUS_OK.get_or_init(|| unsafe {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let mut token = 0usize;
        GdiplusStartup(&mut token, &input, std::ptr::null_mut()) == GpOk
    })
}

/// 单次形状绘制用的 GDI+ 上下文（画完即销毁，不与 GDI 调用长期共用同一个 DC）。
struct GpCtx(*mut GpGraphics);

impl GpCtx {
    fn new(mem: HDC) -> Option<Self> {
        if !gdiplus_ready() {
            return None;
        }
        unsafe {
            let mut g: *mut GpGraphics = std::ptr::null_mut();
            if GdipCreateFromHDC(mem, &mut g) != GpOk || g.is_null() {
                return None;
            }
            let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            let _ = GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
            Some(Self(g))
        }
    }
}

impl Drop for GpCtx {
    fn drop(&mut self) {
        unsafe {
            let _ = GdipDeleteGraphics(self.0);
        }
    }
}

/// 圆角矩形路径（物理像素；半径夹到短边一半，r≤0 退化为直角矩形）。
fn round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<*mut GpPath> {
    unsafe {
        let mut p: *mut GpPath = std::ptr::null_mut();
        if GdipCreatePath(FillModeWinding, &mut p) != GpOk {
            return None;
        }
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        if r <= 0.0 {
            let _ = GdipAddPathLine(p, x, y, x + w, y);
            let _ = GdipAddPathLine(p, x + w, y, x + w, y + h);
            let _ = GdipAddPathLine(p, x + w, y + h, x, y + h);
            let _ = GdipAddPathLine(p, x, y + h, x, y);
        } else {
            let d = r * 2.0;
            let _ = GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
            let _ = GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
            let _ = GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
            let _ = GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
        }
        let _ = GdipClosePathFigure(p);
        Some(p)
    }
}

/// 创建 GDI+ 画笔并在返回时自动释放。
struct GpPenGuard(*mut GpPen);

impl GpPenGuard {
    fn new(color: Color, width: f32) -> Option<Self> {
        unsafe {
            let mut pen: *mut GpPen = std::ptr::null_mut();
            if GdipCreatePen1(argb(color), width, UnitPixel, &mut pen) != GpOk || pen.is_null() {
                return None;
            }
            Some(Self(pen))
        }
    }
}

impl Drop for GpPenGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = GdipDeletePen(self.0);
        }
    }
}

impl Canvas {
    /// 逻辑坐标 → 物理像素（浮点，保留亚像素定位，避免高 DPI 取整造成粗细不均）。
    fn f(&self, v: i32) -> f32 {
        v as f32 * self.dpi as f32 / 96.0
    }

    /// GDI+ 实心圆角矩形（失败返回 false，由调用方回退 GDI）。
    fn gp_fill_round(&self, color: Color, x: i32, y: i32, w: i32, h: i32, r: i32) -> bool {
        let Some(g) = GpCtx::new(self.mem) else {
            return false;
        };
        let Some(path) = round_rect_path(self.f(x), self.f(y), self.f(w), self.f(h), self.f(r)) else {
            return false;
        };
        unsafe {
            let mut b: *mut GpSolidFill = std::ptr::null_mut();
            let ok = GdipCreateSolidFill(argb(color), &mut b) == GpOk && !b.is_null();
            if ok {
                let _ = GdipFillPath(g.0, b as *mut GpBrush, path);
                let _ = GdipDeleteBrush(b as *mut GpBrush);
            }
            let _ = GdipDeletePath(path);
            ok
        }
    }

    /// GDI+ 圆角描边（路径按线宽内缩一半，使外缘贴给定边界，与 GDI `RoundRect` 几何一致）。
    #[allow(clippy::too_many_arguments)]
    fn gp_stroke_round(
        &self,
        color: Color,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        r: i32,
        width: i32,
    ) -> bool {
        let wf = self.f(width).max(1.0);
        let (fw, fh) = (self.f(w), self.f(h));
        if fw <= wf || fh <= wf {
            return true;
        }
        let Some(g) = GpCtx::new(self.mem) else {
            return false;
        };
        let half = wf / 2.0;
        let fr = (self.f(r) - half).max(0.0);
        let Some(path) =
            round_rect_path(self.f(x) + half, self.f(y) + half, fw - wf, fh - wf, fr)
        else {
            return false;
        };
        let Some(pen) = GpPenGuard::new(color, wf) else {
            unsafe {
                let _ = GdipDeletePath(path);
            }
            return false;
        };
        unsafe {
            let _ = GdipDrawPath(g.0, pen.0, path);
            let _ = GdipDeletePath(path);
        }
        true
    }

    /// GDI+ 实心椭圆。
    fn gp_fill_ellipse(&self, color: Color, x: i32, y: i32, w: i32, h: i32) -> bool {
        let Some(g) = GpCtx::new(self.mem) else {
            return false;
        };
        unsafe {
            let mut b: *mut GpSolidFill = std::ptr::null_mut();
            if GdipCreateSolidFill(argb(color), &mut b) != GpOk || b.is_null() {
                return false;
            }
            let _ = GdipFillEllipse(
                g.0,
                b as *mut GpBrush,
                self.f(x),
                self.f(y),
                self.f(w),
                self.f(h),
            );
            let _ = GdipDeleteBrush(b as *mut GpBrush);
            true
        }
    }

    /// GDI+ 圆环（外接矩形向内缩线宽一半）。
    fn gp_ring(&self, color: Color, x: i32, y: i32, w: i32, h: i32, thickness: i32) -> bool {
        let t = self.f(thickness).max(1.0);
        let (fw, fh) = (self.f(w), self.f(h));
        if fw <= t || fh <= t {
            return true;
        }
        let Some(g) = GpCtx::new(self.mem) else {
            return false;
        };
        let Some(pen) = GpPenGuard::new(color, t) else {
            return false;
        };
        unsafe {
            let _ = GdipDrawEllipse(
                g.0,
                pen.0,
                self.f(x) + t / 2.0,
                self.f(y) + t / 2.0,
                fw - t,
                fh - t,
            );
        }
        true
    }

    /// GDI+ 直线。
    fn gp_line(&self, color: Color, x1: i32, y1: i32, x2: i32, y2: i32, width: i32) -> bool {
        let Some(g) = GpCtx::new(self.mem) else {
            return false;
        };
        let Some(pen) = GpPenGuard::new(color, self.f(width).max(1.0)) else {
            return false;
        };
        unsafe {
            let _ = GdipDrawLine(g.0, pen.0, self.f(x1), self.f(y1), self.f(x2), self.f(y2));
        }
        true
    }

    /// 实心圆角矩形（GDI+ 抗锯齿）。
    pub fn round_rect(&self, color: Color, x: i32, y: i32, w: i32, h: i32, r: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        if self.gp_fill_round(color, x, y, w, h, r) {
            return;
        }
        self.gdi_round_rect(color, x, y, w, h, r);
    }

    /// 圆角描边（不填充）。
    #[allow(clippy::too_many_arguments)]
    pub fn round_stroke(&self, color: Color, x: i32, y: i32, w: i32, h: i32, r: i32, width: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        if self.gp_stroke_round(color, x, y, w, h, r, width) {
            return;
        }
        self.gdi_round_stroke(color, x, y, w, h, r, width);
    }

    /// 实心椭圆（外接矩形）。
    pub fn ellipse(&self, color: Color, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        if self.gp_fill_ellipse(color, x, y, w, h) {
            return;
        }
        self.gdi_ellipse(color, x, y, w, h);
    }

    /// 空心圆环（外接矩形 + 线宽）。
    pub fn ring(&self, color: Color, x: i32, y: i32, w: i32, h: i32, thickness: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        if self.gp_ring(color, x, y, w, h, thickness) {
            return;
        }
        self.gdi_ring(color, x, y, w, h, thickness);
    }

    /// 直线。
    pub fn line(&self, color: Color, x1: i32, y1: i32, x2: i32, y2: i32, width: i32) {
        if self.gp_line(color, x1, y1, x2, y2, width) {
            return;
        }
        self.gdi_line(color, x1, y1, x2, y2, width);
    }

    // ---- GDI 回退（无 GDI+ 时保持原有绘制） ------------------------------------

    fn gdi_round_rect(&self, color: Color, x: i32, y: i32, w: i32, h: i32, r: i32) {
        let rr = self.s(r).min(self.s(w) / 2).min(self.s(h) / 2).max(0) * 2;
        unsafe {
            let hb = brush(color);
            let hp = pen(color, 1);
            let old_b = SelectObject(self.mem, HGDIOBJ(hb.0));
            let old_p = SelectObject(self.mem, HGDIOBJ(hp.0));
            let _ = RoundRect(
                self.mem,
                self.s(x),
                self.s(y),
                self.s(x + w),
                self.s(y + h),
                rr,
                rr,
            );
            SelectObject(self.mem, old_b);
            SelectObject(self.mem, old_p);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn gdi_round_stroke(&self, color: Color, x: i32, y: i32, w: i32, h: i32, r: i32, width: i32) {
        let rr = self.s(r).min(self.s(w) / 2).min(self.s(h) / 2).max(0) * 2;
        unsafe {
            let hb = GetStockObject(NULL_BRUSH);
            let hp = pen(color, self.s(width).max(1));
            let old_b = SelectObject(self.mem, hb);
            let old_p = SelectObject(self.mem, HGDIOBJ(hp.0));
            let _ = RoundRect(
                self.mem,
                self.s(x),
                self.s(y),
                self.s(x + w),
                self.s(y + h),
                rr,
                rr,
            );
            SelectObject(self.mem, old_b);
            SelectObject(self.mem, old_p);
        }
    }

    fn gdi_ellipse(&self, color: Color, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            let hb = brush(color);
            let hp = pen(color, 1);
            let old_b = SelectObject(self.mem, HGDIOBJ(hb.0));
            let old_p = SelectObject(self.mem, HGDIOBJ(hp.0));
            let _ = Ellipse(self.mem, self.s(x), self.s(y), self.s(x + w), self.s(y + h));
            SelectObject(self.mem, old_b);
            SelectObject(self.mem, old_p);
        }
    }

    fn gdi_ring(&self, color: Color, x: i32, y: i32, w: i32, h: i32, thickness: i32) {
        unsafe {
            let hb = GetStockObject(NULL_BRUSH);
            let hp = pen(color, self.s(thickness).max(1));
            let old_b = SelectObject(self.mem, hb);
            let old_p = SelectObject(self.mem, HGDIOBJ(hp.0));
            let _ = Ellipse(self.mem, self.s(x), self.s(y), self.s(x + w), self.s(y + h));
            SelectObject(self.mem, old_b);
            SelectObject(self.mem, old_p);
        }
    }

    fn gdi_line(&self, color: Color, x1: i32, y1: i32, x2: i32, y2: i32, width: i32) {
        unsafe {
            let hp = pen(color, self.s(width).max(1));
            let old = SelectObject(self.mem, HGDIOBJ(hp.0));
            let _ = MoveToEx(self.mem, self.s(x1), self.s(y1), None);
            let _ = LineTo(self.mem, self.s(x2), self.s(y2));
            SelectObject(self.mem, old);
        }
    }
}
