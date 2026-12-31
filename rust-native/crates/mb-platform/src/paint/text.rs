//! 文字与图标绘制：DirectWrite（与系统桌面标签同一渲染栈：微软雅黑 UI / 常规字重 / ClearType）。
//!
//! DirectWrite 画进 `IDWriteBitmapRenderTarget`（背景从画布对应区域拷入，保证 ClearType 混合正确），
//! 再把文字区域 `BitBlt` 回画布；画布 HDC 的裁剪区对拷回生效。
//! DirectWrite 不可用时回退 GDI `DrawTextW`。

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

use windows::core::{implement, Ref, IUnknown, PCWSTR};
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_GLYPH_RUN, DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_MATRIX, DWRITE_MEASURING_MODE,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_STRIKETHROUGH, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_UNDERLINE, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteBitmapRenderTarget, IDWriteFactory,
    IDWriteGdiInterop, IDWriteInlineObject, IDWritePixelSnapping_Impl, IDWriteRenderingParams,
    IDWriteTextFormat, IDWriteTextLayout, IDWriteTextRenderer, IDWriteTextRenderer_Impl,
};
use windows::Win32::Graphics::Gdi::{BitBlt, HDC, SRCCOPY};

use super::*;

const ELLIPSIS: &str = "…";

/// 一次文字绘制用的 GDI 回绘回调：把 DirectWrite 的字形运行画进位图渲染目标。
#[implement(IDWriteTextRenderer)]
struct GlyphRenderer {
    target: IDWriteBitmapRenderTarget,
    params: IDWriteRenderingParams,
    color: COLORREF,
    ox: f32,
    oy: f32,
}

impl IDWritePixelSnapping_Impl for GlyphRenderer_Impl {
    fn IsPixelSnappingDisabled(&self, _ctx: *const c_void) -> windows::core::Result<windows::core::BOOL> {
        Ok(windows::core::BOOL(0))
    }

    fn GetCurrentTransform(&self, _ctx: *const c_void, transform: *mut DWRITE_MATRIX) -> windows::core::Result<()> {
        unsafe {
            *transform = DWRITE_MATRIX {
                m11: 1.0,
                m12: 0.0,
                m21: 0.0,
                m22: 1.0,
                dx: 0.0,
                dy: 0.0,
            };
        }
        Ok(())
    }

    fn GetPixelsPerDip(&self, _ctx: *const c_void) -> windows::core::Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for GlyphRenderer_Impl {
    fn DrawGlyphRun(
        &self,
        _ctx: *const c_void,
        bx: f32,
        by: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _desc: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _eff: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        unsafe {
            let mut black = RECT::default();
            let _ = self.target.DrawGlyphRun(
                self.ox + bx,
                self.oy + by,
                mode,
                run,
                &self.params,
                self.color,
                Some(&mut black),
            );
        }
        Ok(())
    }

    fn DrawUnderline(
        &self,
        _ctx: *const c_void,
        _bx: f32,
        _by: f32,
        _underline: *const DWRITE_UNDERLINE,
        _eff: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn DrawStrikethrough(
        &self,
        _ctx: *const c_void,
        _bx: f32,
        _by: f32,
        _strikethrough: *const DWRITE_STRIKETHROUGH,
        _eff: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        _ctx: *const c_void,
        _ox: f32,
        _oy: f32,
        _inline: Ref<IDWriteInlineObject>,
        _sideways: windows::core::BOOL,
        _rtl: windows::core::BOOL,
        _eff: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

/// 文本格式缓存键（字号按物理像素保存为其 f32 位模式）。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FmtKey {
    icon: bool,
    size_bits: u32,
    align: u8,
    vcenter: bool,
    wrap: bool,
}

struct TextEngine {
    factory: IDWriteFactory,
    params: IDWriteRenderingParams,
    rt: IDWriteBitmapRenderTarget,
    w: u32,
    h: u32,
    formats: HashMap<FmtKey, IDWriteTextFormat>,
}

impl TextEngine {
    fn create(hdc: HDC, w: u32, h: u32) -> Option<Self> {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let gdi: IDWriteGdiInterop = factory.GetGdiInterop().ok()?;
            let params: IDWriteRenderingParams = factory.CreateRenderingParams().ok()?;
            let rt: IDWriteBitmapRenderTarget = gdi.CreateBitmapRenderTarget(Some(hdc), w, h).ok()?;
            let _ = rt.SetPixelsPerDip(1.0);
            Some(Self {
                factory,
                params,
                rt,
                w,
                h,
                formats: HashMap::new(),
            })
        }
    }

    fn ensure_size(&mut self, w: u32, h: u32) {
        let (w, h) = (w.max(1), h.max(1));
        if self.w == w && self.h == h {
            return;
        }
        if unsafe { self.rt.Resize(w, h) }.is_ok() {
            self.w = w;
            self.h = h;
        }
    }

    fn format(&mut self, key: FmtKey) -> Option<IDWriteTextFormat> {
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        let family = if key.icon { "Segoe MDL2 Assets" } else { "Microsoft YaHei UI" };
        let fam: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
        let locale: Vec<u16> = "zh-cn".encode_utf16().chain(std::iter::once(0)).collect();
        let size = f32::from_bits(key.size_bits);
        let tf = unsafe {
            self.factory
                .CreateTextFormat(
                    PCWSTR(fam.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
                .ok()?
        };
        let align = match key.align {
            1 => DWRITE_TEXT_ALIGNMENT_CENTER,
            2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
            _ => DWRITE_TEXT_ALIGNMENT_LEADING,
        };
        let valign = if key.vcenter {
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER
        } else {
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR
        };
        let wrap = if key.wrap {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        };
        unsafe {
            let _ = tf.SetTextAlignment(align);
            let _ = tf.SetParagraphAlignment(valign);
            let _ = tf.SetWordWrapping(wrap);
        }
        self.formats.insert(key, tf.clone());
        Some(tf)
    }

    fn layout(&self, text: &str, tf: &IDWriteTextFormat, w: f32, h: f32) -> Option<IDWriteTextLayout> {
        let buf: Vec<u16> = text.encode_utf16().collect();
        unsafe { self.factory.CreateTextLayout(&buf, tf, w, h).ok() }
    }

    /// 单行自然宽度（物理像素）；失败返回负数。
    fn measured_width(&self, tf: &IDWriteTextFormat, text: &str) -> f32 {
        let Some(layout) = self.layout(text, tf, 100_000.0, 10_000.0) else {
            return -1.0;
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            if layout.GetMetrics(&mut m).is_err() {
                return -1.0;
            }
        }
        m.widthIncludingTrailingWhitespace.max(m.width)
    }

    /// 超出宽度时按字符截断并补省略号（与 GDI `DT_END_ELLIPSIS` 语义一致）。
    fn fit_ellipsis(&self, tf: &IDWriteTextFormat, text: &str, max_w: f32) -> String {
        if self.measured_width(tf, text) <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let cand: String = chars[..mid].iter().collect::<String>() + ELLIPSIS;
            if self.measured_width(tf, &cand) <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let prefix: String = chars[..lo].iter().collect();
        format!("{prefix}{ELLIPSIS}")
    }

    /// 把排好的文本画到画布：先拷入目标区域背景 → 字形绘制 → 拷回（画布裁剪区生效）。
    #[allow(clippy::too_many_arguments)]
    fn draw_layout(&self, mem: HDC, layout: &IDWriteTextLayout, x: i32, y: i32, w: i32, h: i32, color: Color) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let rdc = self.rt.GetMemoryDC();
            let _ = BitBlt(rdc, x, y, w, h, Some(mem), x, y, SRCCOPY);
            let renderer = GlyphRenderer {
                target: self.rt.clone(),
                params: self.params.clone(),
                color: colorref(color),
                ox: x as f32,
                oy: y as f32,
            };
            let tr: IDWriteTextRenderer = renderer.into();
            let _ = layout.Draw(None, &tr, 0.0, 0.0);
            let _ = BitBlt(mem, x, y, w, h, Some(rdc), x, y, SRCCOPY);
        }
    }
}

thread_local! {
    static ENGINE: RefCell<Option<TextEngine>> = const { RefCell::new(None) };
}

/// 取出（必要时创建/调整尺寸）当前线程的 DirectWrite 文本引擎再执行 `f`；初始化失败返回 None。
fn with_engine<R>(hdc: HDC, w: u32, h: u32, f: impl FnOnce(&mut TextEngine) -> R) -> Option<R> {
    ENGINE.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.is_none() {
            *guard = TextEngine::create(hdc, w, h);
        }
        let engine = guard.as_mut()?;
        engine.ensure_size(w, h);
        Some(f(engine))
    })
}

impl Canvas {
    /// 逻辑字号 → 物理像素字号。
    fn fpx(&self, px: i32) -> f32 {
        px as f32 * self.dpi as f32 / 96.0
    }

    /// 逻辑矩形 → 物理像素矩形 `(x, y, w, h)`（至少 1×1）。
    fn px_box(&self, x: i32, y: i32, w: i32, h: i32) -> (i32, i32, i32, i32) {
        let (x0, y0) = (self.s(x), self.s(y));
        let (x1, y1) = (self.s(x + w), self.s(y + h));
        (x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
    }

    fn fmt_key(&self, px_phys: f32, icon: bool, align: u8, vcenter: bool, wrap: bool) -> FmtKey {
        FmtKey {
            icon,
            size_bits: px_phys.to_bits(),
            align,
            vcenter,
            wrap,
        }
    }

    /// 单行文字（带对齐/垂直居中/省略号）。
    #[allow(clippy::too_many_arguments)]
    pub fn text_in(
        &self,
        color: Color,
        px: i32,
        bold: bool,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        text: &str,
        align: TextAlign,
        ellipsis: bool,
    ) {
        if text.is_empty() || w <= 0 || h <= 0 {
            return;
        }
        let px_phys = self.fpx(ui_text_px(px));
        let align_code = match align {
            TextAlign::Left => 0u8,
            TextAlign::Center => 1,
            TextAlign::Right => 2,
        };
        let ok = with_engine(self.mem, self.w_px as u32, self.h_px as u32, |eng| {
            let key = self.fmt_key(px_phys, false, align_code, true, false);
            let Some(tf) = eng.format(key) else {
                return false;
            };
            let (bx, by, bw, bh) = self.px_box(x, y, w, h);
            let shown = if ellipsis {
                eng.fit_ellipsis(&tf, text, bw as f32)
            } else {
                text.to_string()
            };
            let Some(layout) = eng.layout(&shown, &tf, bw as f32, bh as f32) else {
                return false;
            };
            eng.draw_layout(self.mem, &layout, bx, by, bw, bh, color);
            true
        })
        .unwrap_or(false);
        if ok {
            return;
        }
        self.gdi_text_in(color, px, bold, x, y, w, h, text, align, ellipsis);
    }

    /// 左上角单行文字（快捷方式，高度不足时以文字自然高度绘制）。
    pub fn text(&self, color: Color, px: i32, bold: bool, x: i32, y: i32, text: &str) {
        if text.is_empty() {
            return;
        }
        let px_phys = self.fpx(ui_text_px(px));
        let w_logical = (self.width() - x + 32).max(32);
        let ok = with_engine(self.mem, self.w_px as u32, self.h_px as u32, |eng| {
            let key = self.fmt_key(px_phys, false, 0, false, false);
            let Some(tf) = eng.format(key) else {
                return false;
            };
            let (bx, by, bw, bh) = self.px_box(x, y, w_logical, px * 2);
            let Some(layout) = eng.layout(text, &tf, bw as f32, bh as f32) else {
                return false;
            };
            eng.draw_layout(self.mem, &layout, bx, by, bw, bh, color);
            true
        })
        .unwrap_or(false);
        if ok {
            return;
        }
        self.gdi_text(color, px, bold, x, y, text);
    }

    /// 多行自动换行文字（左上对齐）。
    #[allow(clippy::too_many_arguments)]
    pub fn text_wrap(
        &self,
        color: Color,
        px: i32,
        bold: bool,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        text: &str,
    ) {
        if text.is_empty() || w <= 0 || h <= 0 {
            return;
        }
        let px_phys = self.fpx(ui_text_px(px));
        let ok = with_engine(self.mem, self.w_px as u32, self.h_px as u32, |eng| {
            let key = self.fmt_key(px_phys, false, 0, false, true);
            let Some(tf) = eng.format(key) else {
                return false;
            };
            let (bx, by, bw, bh) = self.px_box(x, y, w, h);
            let Some(layout) = eng.layout(text, &tf, bw as f32, bh as f32) else {
                return false;
            };
            eng.draw_layout(self.mem, &layout, bx, by, bw, bh, color);
            true
        })
        .unwrap_or(false);
        if ok {
            return;
        }
        self.gdi_text_wrap(color, px, bold, x, y, w, h, text);
    }

    /// 单行文字的逻辑宽度。
    pub fn text_width(&self, px: i32, bold: bool, text: &str) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let px_phys = self.fpx(ui_text_px(px));
        let measured = with_engine(self.mem, self.w_px as u32, self.h_px as u32, |eng| {
            let key = self.fmt_key(px_phys, false, 0, false, false);
            let tf = eng.format(key)?;
            let w = eng.measured_width(&tf, text);
            if w < 0.0 {
                return None;
            }
            Some((w * 96.0 / self.dpi as f32).round() as i32)
        })
        .flatten();
        match measured {
            Some(w) => w,
            None => self.gdi_text_width(px, bold, text),
        }
    }

    /// 图标字形（Segoe MDL2 Assets，系统自带，不内嵌字体）。
    #[allow(clippy::too_many_arguments)]
    pub fn icon(&self, color: Color, px: i32, x: i32, y: i32, w: i32, h: i32, glyph: char) {
        if w <= 0 || h <= 0 {
            return;
        }
        let px_phys = self.fpx(px);
        let mut buf = [0u16; 2];
        let text = glyph.encode_utf16(&mut buf);
        let text = String::from_utf16_lossy(text);
        let ok = with_engine(self.mem, self.w_px as u32, self.h_px as u32, |eng| {
            let key = self.fmt_key(px_phys, true, 1, true, false);
            let Some(tf) = eng.format(key) else {
                return false;
            };
            let (bx, by, bw, bh) = self.px_box(x, y, w, h);
            let Some(layout) = eng.layout(&text, &tf, bw as f32, bh as f32) else {
                return false;
            };
            eng.draw_layout(self.mem, &layout, bx, by, bw, bh, color);
            true
        })
        .unwrap_or(false);
        if ok {
            return;
        }
        self.gdi_icon(color, px, x, y, w, h, glyph);
    }

    // ---- GDI 回退（DirectWrite 不可用时） -------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn gdi_text_in(
        &self,
        color: Color,
        px: i32,
        bold: bool,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        text: &str,
        align: TextAlign,
        ellipsis: bool,
    ) {
        let old = self.select_font(px, bold, FACE_TEXT);
        unsafe {
            SetTextColor(self.mem, colorref(color));
            let mut rc = RECT {
                left: self.s(x),
                top: self.s(y),
                right: self.s(x + w),
                bottom: self.s(y + h),
            };
            let mut buf = wide(text);
            let mut flags: u32 = DT_SINGLELINE.0 | DT_VCENTER.0 | DT_NOPREFIX.0;
            flags |= match align {
                TextAlign::Left => DT_LEFT.0,
                TextAlign::Center => DT_CENTER.0,
                TextAlign::Right => DT_RIGHT.0,
            };
            if ellipsis {
                flags |= DT_END_ELLIPSIS.0;
            }
            DrawTextW(self.mem, &mut buf, &mut rc, DRAW_TEXT_FORMAT(flags));
            SelectObject(self.mem, old);
        }
    }

    fn gdi_text(&self, color: Color, px: i32, bold: bool, x: i32, y: i32, text: &str) {
        let old = self.select_font(px, bold, FACE_TEXT);
        unsafe {
            SetTextColor(self.mem, colorref(color));
            let mut rc = RECT {
                left: self.s(x),
                top: self.s(y),
                right: self.s(x) + self.w_px + 32,
                bottom: self.s(y) + self.s(px * 2),
            };
            let mut buf = wide(text);
            let flags = DT_SINGLELINE.0 | DT_TOP.0 | DT_LEFT.0 | DT_NOPREFIX.0;
            DrawTextW(self.mem, &mut buf, &mut rc, DRAW_TEXT_FORMAT(flags));
            SelectObject(self.mem, old);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn gdi_text_wrap(&self, color: Color, px: i32, bold: bool, x: i32, y: i32, w: i32, h: i32, text: &str) {
        let old = self.select_font(px, bold, FACE_TEXT);
        unsafe {
            SetTextColor(self.mem, colorref(color));
            let mut rc = RECT {
                left: self.s(x),
                top: self.s(y),
                right: self.s(x + w),
                bottom: self.s(y + h),
            };
            let mut buf = wide(text);
            let flags = DT_WORDBREAK.0 | DT_TOP.0 | DT_LEFT.0 | DT_NOPREFIX.0;
            DrawTextW(self.mem, &mut buf, &mut rc, DRAW_TEXT_FORMAT(flags));
            SelectObject(self.mem, old);
        }
    }

    fn gdi_text_width(&self, px: i32, bold: bool, text: &str) -> i32 {
        let old = self.select_font(px, bold, FACE_TEXT);
        let mut size = windows::Win32::Foundation::SIZE::default();
        let buf = wide(text);
        unsafe {
            let _ = GetTextExtentPoint32W(self.mem, &buf, &mut size);
            SelectObject(self.mem, old);
        }
        (size.cx as f64 * 96.0 / self.dpi as f64).round() as i32
    }

    #[allow(clippy::too_many_arguments)]
    fn gdi_icon(&self, color: Color, px: i32, x: i32, y: i32, w: i32, h: i32, glyph: char) {
        let old = self.select_font(px, false, FACE_ICON);
        unsafe {
            SetTextColor(self.mem, colorref(color));
            let mut rc = RECT {
                left: self.s(x),
                top: self.s(y),
                right: self.s(x + w),
                bottom: self.s(y + h),
            };
            let mut buf: Vec<u16> = vec![glyph as u16];
            let flags: u32 = DT_SINGLELINE.0 | DT_VCENTER.0 | DT_CENTER.0 | DT_NOPREFIX.0;
            DrawTextW(self.mem, &mut buf, &mut rc, DRAW_TEXT_FORMAT(flags));
            SelectObject(self.mem, old);
        }
    }
}
