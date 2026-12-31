//! GDI 自绘原语：窗口内临时双缓冲画布，坐标/字号全部按「逻辑像素 @96DPI」传入，
//! 内部按窗口 DPI 缩放；画完即释放位图，不常驻大块显存/内存。
//!
//! 这是平台层的一部分（唯一允许 unsafe 的边界），业务层只调用安全方法。

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect,
    GetStockObject, GetTextExtentPoint32W, IntersectClipRect, LineTo, MoveToEx, RestoreDC,
    RoundRect, SaveDC, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DRAW_TEXT_FORMAT, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_TOP, DT_VCENTER,
    DT_WORDBREAK, FF_DONTCARE, FW_NORMAL, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, HPEN,
    NULL_BRUSH, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::ui::{self, Hwnd};

/// 0xRRGGBB 颜色。
pub type Color = u32;

/// 文字水平对齐。
#[derive(Clone, Copy)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

fn colorref(rgb: Color) -> COLORREF {
    COLORREF(((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

const FACE_TEXT: u8 = 0;
const FACE_ICON: u8 = 1;

thread_local! {
    static BRUSHES: RefCell<HashMap<Color, HBRUSH>> = RefCell::new(HashMap::new());
    static PENS: RefCell<HashMap<(Color, i32), HPEN>> = RefCell::new(HashMap::new());
    static FONTS: RefCell<HashMap<(u32, i32, bool, u8), HFONT>> = RefCell::new(HashMap::new());
}

fn brush(color: Color) -> HBRUSH {
    if let Some(b) = BRUSHES.with(|m| m.borrow().get(&color).copied()) {
        return b;
    }
    let b = unsafe { CreateSolidBrush(colorref(color)) };
    BRUSHES.with(|m| m.borrow_mut().insert(color, b));
    b
}

fn pen(color: Color, width_px: i32) -> HPEN {
    let key = (color, width_px);
    if let Some(p) = PENS.with(|m| m.borrow().get(&key).copied()) {
        return p;
    }
    let p = unsafe { CreatePen(PS_SOLID, width_px.max(1), colorref(color)) };
    PENS.with(|m| m.borrow_mut().insert(key, p));
    p
}

/// 界面字阶：把调用方写的逻辑字号归一化到统一的 UI 标准档位（96 DPI 下）：
/// 12 次要 / 13 正文 / 14 小标题 / 15 强调 / 18 标题 / 36 大数值，
/// 避免各处 10–14px 参差不齐、整体偏小。
fn ui_text_px(px: i32) -> i32 {
    match px {
        0..=10 => 12,
        11 | 12 => 13,
        13 => 14,
        14 | 15 => 15,
        16..=24 => 18,
        25..=34 => 36,
        _ => px + 4,
    }
}

fn font(dpi: u32, px: i32, _bold: bool, face: u8) -> HFONT {
    // 文字走统一字阶（图标字体保持原尺寸）
    let px = if face == FACE_ICON { px } else { ui_text_px(px) };
    // 中文小字加粗在 GDI ClearType 下笔画粘连发虚，系统又无中文 Semibold 可用；
    // 全部文字统一走常规字重，层级只靠字号与字色区分
    let bold = false;
    let key = (dpi, px, bold, face);
    if let Some(f) = FONTS.with(|m| m.borrow().get(&key).copied()) {
        return f;
    }
    let name = if face == FACE_ICON {
        "Segoe MDL2 Assets"
    } else {
        // 与 Python/Tk 版一致的字体名（系统自带微软雅黑 UI 变体）；
        // 句柄按 (dpi, px, bold) 缓存，不影响运行性能
        "Microsoft YaHei UI"
    };
    let name_w = wide(name);
    // 同名多一个 0 结尾，CreateFontW 需要以 NUL 结尾的名字
    let mut name_z = name_w;
    name_z.push(0);
    let height = -((px as f64) * (dpi as f64) / 96.0).round() as i32;
    let weight: i32 = FW_NORMAL.0 as i32;
    let f = unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            // 与 Tk 版一致用 ClearType（亚像素）：小字号下边缘对比更高、笔画更实；
            // 灰度抗锯齿（ANTIALIASED_QUALITY）在小字号深底下反而发糊
            CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 as u32) | (FF_DONTCARE.0 as u32),
            PCWSTR(name_z.as_ptr()),
        )
    };
    FONTS.with(|m| m.borrow_mut().insert(key, f));
    f
}

/// 窗口自绘画布（双缓冲）。`WM_PAINT` 里 `begin_paint`，画完调用 [`Canvas::end`]。
pub struct Canvas {
    hwnd: HWND,
    ps: PAINTSTRUCT,
    target: HDC,
    mem: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    dpi: u32,
    w_px: i32,
    h_px: i32,
}

impl Canvas {
    fn s(&self, v: i32) -> i32 {
        ((v as f64) * (self.dpi as f64) / 96.0).round() as i32
    }

    /// 逻辑宽度。
    pub fn width(&self) -> i32 {
        (self.w_px as f64 * 96.0 / self.dpi as f64).round() as i32
    }

    /// 逻辑高度。
    pub fn height(&self) -> i32 {
        (self.h_px as f64 * 96.0 / self.dpi as f64).round() as i32
    }

    pub fn dpi(&self) -> u32 {
        self.dpi
    }

    /// 用纯色铺满整个客户区。
    pub fn fill(&self, color: Color) {
        self.rect(color, 0, 0, self.width() + 1, self.height() + 1);
    }

    /// 实心矩形（逻辑坐标）。
    pub fn rect(&self, color: Color, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let rc = RECT {
            left: self.s(x),
            top: self.s(y),
            right: self.s(x + w),
            bottom: self.s(y + h),
        };
        unsafe {
            let b = brush(color);
            FillRect(self.mem, &rc, b);
        }
    }

    /// 实心圆角矩形。
    pub fn round_rect(&self, color: Color, x: i32, y: i32, w: i32, h: i32, r: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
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

    /// 圆角描边（不填充）。
    #[allow(clippy::too_many_arguments)]
    pub fn round_stroke(&self, color: Color, x: i32, y: i32, w: i32, h: i32, r: i32, width: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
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

    /// 实心椭圆（外接矩形）。
    pub fn ellipse(&self, color: Color, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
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

    /// 空心圆环（外接矩形 + 线宽）。
    pub fn ring(&self, color: Color, x: i32, y: i32, w: i32, h: i32, thickness: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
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

    /// 直线。
    pub fn line(&self, color: Color, x1: i32, y1: i32, x2: i32, y2: i32, width: i32) {
        unsafe {
            let hp = pen(color, self.s(width).max(1));
            let old = SelectObject(self.mem, HGDIOBJ(hp.0));
            let _ = MoveToEx(self.mem, self.s(x1), self.s(y1), None);
            let _ = LineTo(self.mem, self.s(x2), self.s(y2));
            SelectObject(self.mem, old);
        }
    }

    fn select_font(&self, px: i32, bold: bool, face: u8) -> HGDIOBJ {
        let f = font(self.dpi, px, bold, face);
        unsafe {
            SetBkMode(self.mem, TRANSPARENT);
            SelectObject(self.mem, HGDIOBJ(f.0))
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

    /// 左上角单行文字（快捷方式，高度不足时以文字自然高度绘制）。
    pub fn text(&self, color: Color, px: i32, bold: bool, x: i32, y: i32, text: &str) {
        if text.is_empty() {
            return;
        }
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

    /// 单行文字的逻辑宽度。
    pub fn text_width(&self, px: i32, bold: bool, text: &str) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let old = self.select_font(px, bold, FACE_TEXT);
        let mut size = windows::Win32::Foundation::SIZE::default();
        let buf = wide(text);
        unsafe {
            let _ = GetTextExtentPoint32W(self.mem, &buf, &mut size);
            SelectObject(self.mem, old);
        }
        (size.cx as f64 * 96.0 / self.dpi as f64).round() as i32
    }

    /// 图标字形（Segoe MDL2 Assets，系统自带，不内嵌字体）。
    #[allow(clippy::too_many_arguments)]
    pub fn icon(&self, color: Color, px: i32, x: i32, y: i32, w: i32, h: i32, glyph: char) {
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

    /// 保存当前裁剪状态；配合 [`Canvas::clip_rect`] 与 [`Canvas::restore_dc`]。
    pub fn save_dc(&self) -> i32 {
        unsafe { SaveDC(self.mem) }
    }

    /// 与矩形求交裁剪。
    pub fn clip_rect(&self, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            let _ = IntersectClipRect(self.mem, self.s(x), self.s(y), self.s(x + w), self.s(y + h));
        }
    }

    pub fn restore_dc(&self, saved: i32) {
        if saved != 0 {
            unsafe {
                let _ = RestoreDC(self.mem, saved);
            }
        }
    }

    /// 把离屏内容拷回窗口并释放双缓冲资源（必须调用）。
    pub fn end(self) {
        unsafe {
            let _ = BitBlt(
                self.target,
                0,
                0,
                self.w_px,
                self.h_px,
                Some(self.mem),
                0,
                0,
                SRCCOPY,
            );
            SelectObject(self.mem, self.old_bmp);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.mem);
            let _ = EndPaint(self.hwnd, &self.ps);
        }
    }
}

/// 开始一次自绘（`WM_PAINT` 内调用）；失败返回 None。
pub fn begin_paint(hwnd: Hwnd) -> Option<Canvas> {
    ui::init_ui();
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let target = BeginPaint(h, &mut ps);
        if target.0.is_null() {
            return None;
        }
        let mut rc = RECT::default();
        let _ = GetClientRect(h, &mut rc);
        let w_px = (rc.right - rc.left).max(1);
        let h_px = (rc.bottom - rc.top).max(1);
        let mem = CreateCompatibleDC(Some(target));
        if mem.0.is_null() {
            let _ = EndPaint(h, &ps);
            return None;
        }
        let bmp = CreateCompatibleBitmap(target, w_px, h_px);
        if bmp.0.is_null() {
            let _ = DeleteDC(mem);
            let _ = EndPaint(h, &ps);
            return None;
        }
        let old_bmp = SelectObject(mem, HGDIOBJ(bmp.0));
        let dpi = GetDpiForWindow(h).max(96);
        Some(Canvas {
            hwnd: h,
            ps,
            target,
            mem,
            bmp,
            old_bmp,
            dpi,
            w_px,
            h_px,
        })
    }
}
