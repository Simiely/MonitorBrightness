//! 深色自绘弹出菜单（替代系统 TrackPopupMenu，避免亮色原生菜单破坏深色主题）。

use std::cell::RefCell;
use std::rc::Rc;

use mb_platform::paint::TextAlign;
use mb_platform::ui::{self, Hwnd, MenuEntry, WindowHandler};

use crate::kit::{HitMap, Rect};
use crate::theme::Theme;

const HIT_BASE: u32 = 4000;
const ITEM_H: i32 = 30;
const ITEM_BOX_H: i32 = 28;
const SEP_H: i32 = 9;
const PAD: i32 = 5;

struct Row {
    id: Option<u32>,
    label: String,
}

pub struct MenuDialog {
    rows: Vec<Row>,
    rects: Vec<Rect>,
    w: i32,
    h: i32,
    result: Rc<RefCell<u32>>,
    hover: Option<u32>,
    hits: HitMap,
}

fn estimate_width(px: i32, text: &str) -> i32 {
    let mut w = 0.0f64;
    for ch in text.chars() {
        w += if ch.is_ascii() {
            px as f64 * 0.56
        } else {
            px as f64
        };
    }
    w.ceil() as i32
}

fn cursor_logical(hwnd: Hwnd, lparam: isize) -> (i32, i32) {
    let (px, py) = ui::mouse_xy(lparam);
    let dpi = ui::dpi_of(hwnd).max(96);
    (ui::to_logical(dpi, px), ui::to_logical(dpi, py))
}

impl MenuDialog {
    fn paint(&mut self, hwnd: Hwnd) {
        let Some(c) = crate::begin_paint(hwnd) else {
            return;
        };
        let t = Theme::current();
        c.fill(t.dialog_bg);
        // 1px 细边框，避免亮色系统边框
        c.rect(t.card_border, 0, 0, self.w, 1);
        c.rect(t.card_border, 0, self.h - 1, self.w, 1);
        c.rect(t.card_border, 0, 0, 1, self.h);
        c.rect(t.card_border, self.w - 1, 0, 1, self.h);
        self.hits.clear();
        for i in 0..self.rows.len() {
            let r = self.rects[i];
            match self.rows[i].id {
                Some(_) => {
                    let hit = HIT_BASE + i as u32;
                    if self.hover == Some(hit) {
                        c.round_rect(t.accent_soft, r.x, r.y, r.w, r.h, 5);
                    }
                    c.text_in(
                        t.text,
                        12,
                        false,
                        14,
                        r.y,
                        self.w - 28,
                        r.h,
                        &self.rows[i].label,
                        TextAlign::Left,
                        true,
                    );
                    self.hits.add(r, hit);
                }
                None => {
                    c.rect(t.divider, 10, r.y + 4, self.w - 20, 1);
                }
            }
        }
        c.end();
    }

    fn choose(&mut self, hwnd: Hwnd, hit: Option<u32>) {
        if let Some(h) = hit {
            if let Some(row) = self.rows.get((h - HIT_BASE) as usize) {
                if let Some(id) = row.id {
                    *self.result.borrow_mut() = id;
                }
            }
        }
        ui::destroy_window(hwnd);
    }
}

impl WindowHandler for MenuDialog {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        match msg {
            ui::WM_ERASEBKGND_MSG => Some(1),
            ui::WM_PAINT_MSG => {
                self.paint(hwnd);
                Some(0)
            }
            ui::WM_MOUSEMOVE_MSG => {
                let (x, y) = cursor_logical(hwnd, lparam);
                let h = self.hits.hit(x, y);
                if h != self.hover {
                    self.hover = h;
                    ui::invalidate(hwnd);
                }
                ui::set_cursor_hand(h.is_some());
                Some(0)
            }
            ui::WM_LBUTTONDOWN_MSG => {
                let (x, y) = cursor_logical(hwnd, lparam);
                if self.hits.hit(x, y).is_none() {
                    ui::destroy_window(hwnd);
                }
                Some(0)
            }
            ui::WM_LBUTTONUP_MSG => {
                let (x, y) = cursor_logical(hwnd, lparam);
                let hit = self.hits.hit(x, y);
                self.choose(hwnd, hit);
                Some(0)
            }
            ui::WM_KEYDOWN_MSG => {
                if wparam == ui::VK_ESCAPE {
                    ui::destroy_window(hwnd);
                }
                Some(0)
            }
            ui::WM_CLOSE => {
                ui::destroy_window(hwnd);
                Some(0)
            }
            _ => None,
        }
    }
}

fn build_rows(items: &[MenuEntry]) -> (Vec<Row>, i32, i32) {
    let mut rows: Vec<Row> = Vec::new();
    let mut max_w = 150;
    let mut h = PAD * 2;
    for item in items {
        match item {
            MenuEntry::Item(id, text) => {
                max_w = max_w.max(estimate_width(12, text) + 34);
                h += ITEM_H;
                rows.push(Row {
                    id: Some(*id),
                    label: text.clone(),
                });
            }
            MenuEntry::Separator => {
                h += SEP_H;
                rows.push(Row {
                    id: None,
                    label: String::new(),
                });
            }
        }
    }
    (rows, max_w.min(280), h)
}

fn build_rects(rows: &[Row], w: i32) -> Vec<Rect> {
    let mut rects = Vec::with_capacity(rows.len());
    let mut y = PAD;
    for row in rows {
        if row.id.is_some() {
            rects.push(Rect::new(4, y + 1, w - 8, ITEM_BOX_H));
            y += ITEM_H;
        } else {
            rects.push(Rect::new(10, y, w - 20, SEP_H));
            y += SEP_H;
        }
    }
    rects
}

/// 在光标处弹出深色菜单，返回选中的命令 id（0 表示取消）。
pub fn popup(owner: Hwnd, items: &[MenuEntry]) -> u32 {
    let (rows, w, h) = build_rows(items);
    let rects = build_rects(&rows, w);
    let dpi = ui::dpi_of(owner).max(96);
    let pw = ui::scale(dpi, w);
    let ph = ui::scale(dpi, h);
    let (cx, cy) = ui::cursor_screen_pos();
    let (wl, wt, wr, wb) = ui::work_area();
    let px = cx.min(wr - pw).max(wl);
    let py = (cy + 2).min(wb - ph).max(wt);
    let result = Rc::new(RefCell::new(0u32));
    let dialog = MenuDialog {
        rows,
        rects,
        w,
        h,
        result: Rc::clone(&result),
        hover: None,
        hits: HitMap::new(),
    };
    match ui::create_popup_window(px, py, pw, ph, Box::new(dialog)) {
        Ok(win) => {
            ui::run_popup_loop(win);
            let got = *result.borrow();
            got
        }
        Err(_) => ui::popup_menu(owner, items),
    }
}
