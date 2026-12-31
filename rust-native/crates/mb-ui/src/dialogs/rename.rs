use super::*;

// ============================================================
// 显示器重命名对话框
// ============================================================

const RD_W: i32 = 360;
const RD_H: i32 = 150;
const RD_EDIT: u32 = 921;

pub struct RenameDialog {
    initial: String,
    edit: Hwnd,
    sheet: Sheet,
    result: Rc<RefCell<Option<String>>>,
    hover: Option<u32>,
    hits: HitMap,
}

impl RenameDialog {
    fn build(&mut self, hwnd: Hwnd) {
        let e = field_edit(
            hwnd,
            &mut self.sheet,
            RD_EDIT,
            &self.initial,
            Rect::new(16, 48, RD_W - 32, 32),
        );
        self.edit = e;
        ui::edit_limit(e, 24);
        ui::set_focus(e);
    }

    fn save(&mut self, hwnd: Hwnd) {
        *self.result.borrow_mut() = Some(ui::get_text(self.edit));
        ui::destroy_window(hwnd);
    }

    fn paint(&mut self, hwnd: Hwnd) {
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
            RD_W - 32,
            38,
            "重命名显示器",
            TextAlign::Left,
            true,
        );
        let div_y = RD_H - 60;
        c.rect(t.divider, 0, div_y, RD_W, 1);
        let ctx = Ctx::new(&c, &t, t.dialog_bg);
        let ok_r = Rect::new(RD_W - 16 - 76, div_y + 15, 76, 30);
        ctx.button(
            ok_r,
            "保存",
            None,
            BtnKind::Primary,
            true,
            hover == Some(HIT_OK),
            false,
        );
        self.hits.add(ok_r, HIT_OK);
        let ca_r = Rect::new(ok_r.x - 8 - 76, div_y + 15, 76, 30);
        ctx.button(
            ca_r,
            "取消",
            None,
            BtnKind::Normal,
            true,
            hover == Some(HIT_CANCEL),
            false,
        );
        self.hits.add(ca_r, HIT_CANCEL);
        c.end();
    }
}

impl WindowHandler for RenameDialog {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        match msg {
            ui::WM_ERASEBKGND_MSG => Some(1),
            ui::WM_PAINT_MSG => {
                if self.edit == 0 {
                    self.build(hwnd);
                }
                self.paint(hwnd);
                Some(0)
            }
            ui::WM_DPICHANGED_MSG => {
                ui::fit_client_logical(hwnd, RD_W, RD_H);
                self.sheet.relayout(hwnd);
                ui::invalidate(hwnd);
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
                    Some(HIT_OK) => self.save(hwnd),
                    Some(HIT_CANCEL) => ui::destroy_window(hwnd),
                    _ => {}
                }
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

/// 弹出重命名对话框：保存返回 Some(输入内容，空串表示恢复默认)，取消返回 None。
pub fn rename_monitor(owner: Hwnd, title: &str, initial: &str) -> Option<String> {
    let result = Rc::new(RefCell::new(None));
    let dialog = RenameDialog {
        initial: initial.to_string(),
        edit: 0,
        sheet: Sheet::new(),
        result: Rc::clone(&result),
        hover: None,
        hits: HitMap::new(),
    };
    if let Ok(win) = ui::create_dialog_window(owner, title, RD_W, RD_H, Box::new(dialog)) {
        ui::run_modal(owner, win);
        return result.borrow_mut().take();
    }
    None
}
