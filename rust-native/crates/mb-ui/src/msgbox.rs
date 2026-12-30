//! 深色自绘消息框 / 确认框（替代系统 MessageBoxW，避免白色弹窗破坏深色主题）。

use std::cell::RefCell;
use std::rc::Rc;

use mb_platform::paint::TextAlign;
use mb_platform::ui::{self, Hwnd, WindowHandler};

use crate::kit::{BtnKind, Ctx, HitMap, Rect};
use crate::theme::Theme;

const MD_W: i32 = 430;
const HIT_OK: u32 = 901;
const HIT_CANCEL: u32 = 902;

fn cursor_logical(hwnd: Hwnd, lparam: isize) -> (i32, i32) {
    let (px, py) = ui::mouse_xy(lparam);
    let dpi = ui::dpi_of(hwnd).max(96);
    (ui::to_logical(dpi, px), ui::to_logical(dpi, py))
}

/// 估算自动换行后的行数（用于按内容决定对话框高度）。
fn estimate_lines(text: &str, width: i32, px: i32) -> i32 {
    let max = width as f64;
    let mut lines = 0;
    for para in text.split('\n') {
        let mut acc = 0.0f64;
        let mut n = 1;
        for ch in para.chars() {
            let w = if ch.is_ascii() {
                px as f64 * 0.56
            } else {
                px as f64
            };
            if acc > 0.0 && acc + w > max {
                n += 1;
                acc = 0.0;
            }
            acc += w;
        }
        lines += n;
    }
    lines.max(1)
}

pub struct MessageDialog {
    title: String,
    text: String,
    error: bool,
    confirm: bool,
    result: Rc<RefCell<Option<bool>>>,
    hover: Option<u32>,
    hits: HitMap,
}

/// 正文实际渲染字号（与 paint.rs 的统一字阶一致：传入 12 会映射到 13px）
const BODY_PX: i32 = 13;
const BODY_LINE_H: i32 = 21;

impl MessageDialog {
    fn dialog_height(&self) -> i32 {
        let body_w = MD_W - if self.error { 60 } else { 36 };
        // 多留 1 行余量，避免长文（如使用说明）底部被裁切
        let lines = estimate_lines(&self.text, body_w, BODY_PX) + 1;
        50 + lines * BODY_LINE_H + 10 + 60
    }

    fn close(&mut self, hwnd: Hwnd, value: bool) {
        *self.result.borrow_mut() = Some(value);
        ui::destroy_window(hwnd);
    }

    fn paint(&mut self, hwnd: Hwnd, h: i32) {
        let Some(c) = crate::begin_paint(hwnd) else {
            return;
        };
        let t = Theme::current();
        c.fill(t.dialog_bg);
        self.hits.clear();
        let hover = self.hover;
        c.text_in(
            t.text,
            13,
            true,
            16,
            0,
            MD_W - 32,
            38,
            &self.title,
            TextAlign::Left,
            true,
        );
        let (tx, tw) = if self.error {
            c.icon(t.warn, 14, 20, 50, 16, 16, '\u{E7BA}');
            (46, MD_W - 46 - 16)
        } else {
            (18, MD_W - 36)
        };
        c.text_wrap(t.text, 12, false, tx, 50, tw, h - 50 - 60 - 8, &self.text);

        let div_y = h - 60;
        c.rect(t.divider, 0, div_y, MD_W, 1);
        let ctx = Ctx::new(&c, &t, t.dialog_bg);
        let ok_r = Rect::new(MD_W - 16 - 82, div_y + 15, 82, 30);
        ctx.button(
            ok_r,
            "确定",
            None,
            BtnKind::Primary,
            true,
            hover == Some(HIT_OK),
            false,
        );
        self.hits.add(ok_r, HIT_OK);
        if self.confirm {
            let cancel_r = Rect::new(ok_r.x - 8 - 82, div_y + 15, 82, 30);
            ctx.button(
                cancel_r,
                "取消",
                None,
                BtnKind::Normal,
                true,
                hover == Some(HIT_CANCEL),
                false,
            );
            self.hits.add(cancel_r, HIT_CANCEL);
        }
        c.end();
    }
}

impl WindowHandler for MessageDialog {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        match msg {
            ui::WM_ERASEBKGND_MSG => Some(1),
            ui::WM_PAINT_MSG => {
                let h = self.dialog_height();
                self.paint(hwnd, h);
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
            ui::WM_LBUTTONUP_MSG => {
                let (x, y) = cursor_logical(hwnd, lparam);
                match self.hits.hit(x, y) {
                    Some(HIT_OK) => self.close(hwnd, true),
                    Some(HIT_CANCEL) => self.close(hwnd, false),
                    _ => {}
                }
                Some(0)
            }
            ui::WM_KEYDOWN_MSG => {
                if wparam == ui::VK_RETURN {
                    self.close(hwnd, true);
                } else if wparam == ui::VK_ESCAPE {
                    self.close(hwnd, false);
                }
                Some(0)
            }
            ui::WM_CLOSE => {
                *self.result.borrow_mut() = Some(false);
                ui::destroy_window(hwnd);
                Some(0)
            }
            _ => None,
        }
    }
}

fn open(owner: Hwnd, title: &str, text: &str, error: bool, confirm: bool) -> bool {
    let result = Rc::new(RefCell::new(None));
    let dialog = MessageDialog {
        title: title.to_string(),
        text: text.to_string(),
        error,
        confirm,
        result: Rc::clone(&result),
        hover: None,
        hits: HitMap::new(),
    };
    let h = dialog.dialog_height();
    if let Ok(win) = ui::create_dialog_window(owner, title, MD_W, h, Box::new(dialog)) {
        ui::run_modal(owner, win);
        return result.borrow().unwrap_or(false);
    }
    false
}

/// 深色提示消息框（同步模态，等价于 `ui::message_box`）。
pub fn message_box(owner: Hwnd, title: &str, text: &str, error: bool) {
    let _ = open(owner, title, text, error, false);
}

/// 深色确认框（确定返回 true，取消/关闭返回 false）。
pub fn confirm(owner: Hwnd, title: &str, text: &str) -> bool {
    open(owner, title, text, false, true)
}
