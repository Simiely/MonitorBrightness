//! 自绘控件工具箱：命中区域表、按钮/复选框/开关/输入框/徽标的统一画法。

use mb_platform::paint::{Canvas, Color, TextAlign};

use crate::theme::{blend, Theme};

/// 逻辑坐标矩形。
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// 一次绘制时收集的命中区域（后画的优先，浮层在最后绘制）。
#[derive(Default)]
pub struct HitMap {
    items: Vec<(Rect, u32)>,
}

impl HitMap {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn add(&mut self, rect: Rect, id: u32) {
        self.items.push((rect, id));
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<u32> {
        self.items
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, id)| *id)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Normal,
    Subtle,
    Danger,
}

/// 绘制上下文：画布 + 主题 + 当前底色（用于半透明 hover）。
pub struct Ctx<'a> {
    pub c: &'a Canvas,
    pub t: &'a Theme,
    pub base: Color,
}

impl<'a> Ctx<'a> {
    pub fn new(c: &'a Canvas, t: &'a Theme, base: Color) -> Self {
        Self { c, t, base }
    }

    pub fn card(&self, r: Rect) {
        self.c.round_rect(self.t.card, r.x, r.y, r.w, r.h, 9);
        self.c
            .round_stroke(self.t.card_border, r.x, r.y, r.w, r.h, 9, 1);
    }

    pub fn divider(&self, x: i32, y: i32, w: i32) {
        self.c.rect(self.t.divider, x, y, w, 1);
    }

    pub fn input_box(&self, r: Rect) {
        self.c.round_rect(self.t.input_bg, r.x, r.y, r.w, r.h, 4);
        self.c
            .round_stroke(self.t.input_border, r.x, r.y, r.w, r.h, 4, 1);
    }

    fn button_colors(
        &self,
        kind: BtnKind,
        enabled: bool,
        hover: bool,
        pressed: bool,
    ) -> (Color, Color, Color) {
        let t = self.t;
        let (mut bg, mut border, mut fg) = match kind {
            BtnKind::Primary => (t.accent, t.accent, t.accent_fg),
            BtnKind::Normal => (t.btn_bg, t.btn_border, t.text),
            BtnKind::Subtle => (self.base, self.base, t.text),
            BtnKind::Danger => (self.base, self.base, t.danger),
        };
        if !enabled {
            fg = blend(fg, self.base, 42);
            match kind {
                BtnKind::Primary => {
                    bg = blend(t.accent, self.base, 42);
                    border = bg;
                }
                _ => {
                    border = blend(border, self.base, 45);
                }
            }
        } else if hover || pressed {
            match kind {
                BtnKind::Primary => {
                    bg = if pressed {
                        blend(t.accent_hover, 0x000000, 88)
                    } else {
                        t.accent_hover
                    };
                    border = bg;
                }
                BtnKind::Normal => {
                    bg = if pressed {
                        blend(t.btn_hover, 0x000000, 92)
                    } else {
                        t.btn_hover
                    };
                }
                BtnKind::Subtle => {
                    bg = if pressed {
                        blend(0x7f7f7f, self.base, 16)
                    } else {
                        blend(0x7f7f7f, self.base, 10)
                    };
                }
                BtnKind::Danger => {
                    bg = blend(t.danger, self.base, if pressed { 14 } else { 8 });
                    border = blend(t.danger, self.base, 30);
                }
            }
        }
        (bg, border, fg)
    }

    fn button_backdrop(&self, r: Rect, radius: i32, kind: BtnKind, bg: Color, border: Color) {
        match kind {
            BtnKind::Subtle | BtnKind::Danger => {
                if bg != self.base || border != self.base {
                    self.c.round_rect(bg, r.x, r.y, r.w, r.h, radius);
                }
                if kind == BtnKind::Danger && border != self.base {
                    self.c.round_stroke(border, r.x, r.y, r.w, r.h, radius, 1);
                }
            }
            _ => {
                self.c.round_rect(bg, r.x, r.y, r.w, r.h, radius);
                self.c.round_stroke(border, r.x, r.y, r.w, r.h, radius, 1);
            }
        }
    }

    fn button_content(&self, r: Rect, label: &str, icon: Option<char>, fg: Color, bold: bool) {
        let fs = 12;
        match icon {
            Some(g) => {
                let tw = self.c.text_width(fs, bold, label);
                let gap = if label.is_empty() { 0 } else { 5 };
                let iw = 14;
                let total = iw + gap + tw;
                let mut x = r.x + (r.w - total) / 2;
                if total > r.w - 4 {
                    x = r.x + 4;
                }
                self.c.icon(fg, 13, x, r.y, iw, r.h, g);
                x += iw + gap;
                self.c.text_in(
                    fg,
                    fs,
                    bold,
                    x,
                    r.y,
                    r.w - (x - r.x) - 4,
                    r.h,
                    label,
                    TextAlign::Left,
                    true,
                );
            }
            None => {
                self.c.text_in(
                    fg,
                    fs,
                    bold,
                    r.x + 2,
                    r.y,
                    r.w - 4,
                    r.h,
                    label,
                    TextAlign::Center,
                    true,
                );
            }
        }
    }

    /// 通用按钮（可选左侧图标字形）。
    #[allow(clippy::too_many_arguments)]
    pub fn button(
        &self,
        r: Rect,
        label: &str,
        icon: Option<char>,
        kind: BtnKind,
        enabled: bool,
        hover: bool,
        pressed: bool,
    ) {
        let radius = if r.h <= 26 { 4 } else { 5 };
        let (bg, border, fg) = self.button_colors(kind, enabled, hover, pressed);
        self.button_backdrop(r, radius, kind, bg, border);
        let bold = kind == BtnKind::Primary;
        self.button_content(r, label, icon, fg, bold);
    }

    /// 复选框（15px 方框 + 文字），垂直居中于 `y..y+h`。
    #[allow(clippy::too_many_arguments)]
    pub fn checkbox(
        &self,
        x: i32,
        y: i32,
        h: i32,
        label: &str,
        checked: bool,
        hover: bool,
        enabled: bool,
    ) {
        let t = self.t;
        let box_size = 15;
        let by = y + (h - box_size) / 2;
        let fg = if enabled {
            t.text
        } else {
            blend(t.text, self.base, 45)
        };
        let border = if checked || (hover && enabled) {
            t.accent
        } else {
            t.input_border
        };
        if checked {
            let fill = if enabled {
                t.accent
            } else {
                blend(t.accent, self.base, 45)
            };
            self.c.round_rect(fill, x, by, box_size, box_size, 3);
        } else {
            self.c.round_rect(t.input_bg, x, by, box_size, box_size, 3);
        }
        self.c.round_stroke(border, x, by, box_size, box_size, 3, 1);
        if checked {
            self.c
                .icon(t.accent_fg, 10, x, by, box_size, box_size, '\u{E73E}');
        }
        let lx = x + box_size + 7;
        let avail = (self.c.width() - lx - 4).max(20);
        self.c.text_in(
            fg,
            12,
            false,
            lx,
            y,
            avail,
            h,
            label,
            TextAlign::Left,
            false,
        );
    }

    /// 开关（32x17）。
    pub fn switch(&self, x: i32, y: i32, on: bool) {
        let t = self.t;
        let (w, h) = (32, 17);
        let track = if on {
            t.accent
        } else {
            blend(0x7f7f7f, self.base, 38)
        };
        self.c.round_rect(track, x, y, w, h, 9);
        let kx = if on { x + 18 } else { x + 3 };
        self.c.ellipse(t.card, kx, y + 3, 11, 11);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hitmap_prefers_last_added_overlay() {
        let mut m = HitMap::new();
        m.add(Rect::new(0, 0, 100, 100), 1);
        m.add(Rect::new(50, 50, 100, 100), 2);
        assert_eq!(m.hit(10, 10), Some(1));
        assert_eq!(m.hit(60, 60), Some(2));
        assert_eq!(m.hit(200, 200), None);
    }
}
