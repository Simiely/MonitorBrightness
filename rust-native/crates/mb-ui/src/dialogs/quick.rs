use super::*;

// ============================================================
// 调整当前场景对话框（普通独立弹窗，使用系统原生阴影）
// ============================================================

const QK_W: i32 = 400;
const QK_ROW_Y0: i32 = 126;
const QK_ROW_STEP: i32 = 36;
const QK_ED_NAME: u32 = 700;
const QK_ED_SECONDS: u32 = 701;
const QK_ED_LEVEL_BASE: u32 = 710;
const QK_HIT_ACTIVE_BASE: u32 = 520;

fn quick_row_y(i: usize) -> i32 {
    QK_ROW_Y0 + i as i32 * QK_ROW_STEP
}

fn quick_level_box(i: usize) -> Rect {
    Rect::new(QK_W - 20 - 14 - 2 - 52, quick_row_y(i) + 1, 52, 28)
}

fn quick_sec_label_y(n: usize) -> i32 {
    QK_ROW_Y0 + n as i32 * QK_ROW_STEP + 8
}

pub fn quick_dialog_h(n: usize) -> i32 {
    quick_sec_label_y(n) + 20 + 28 + 16 + 60
}

pub struct QuickResult {
    pub name: String,
    pub restore_seconds: u8,
    pub levels: Vec<u8>,
    pub active: Vec<bool>,
}

pub struct QuickDialog {
    name: String,
    labels: Vec<String>,
    active: Vec<bool>,
    levels: Vec<u8>,
    restore_seconds: u8,
    focus_name: bool,
    result: Rc<RefCell<Option<QuickResult>>>,
    sheet: Sheet,
    name_edit: Hwnd,
    restore_edit: Hwnd,
    level_edits: Vec<Hwnd>,
    hover: Option<u32>,
    hits: HitMap,
}

impl QuickDialog {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        name: &str,
        labels: Vec<String>,
        active: Vec<bool>,
        levels: Vec<u8>,
        restore_seconds: u8,
        focus_name: bool,
        result: Rc<RefCell<Option<QuickResult>>>,
    ) -> Self {
        Self {
            name: name.to_string(),
            labels,
            active,
            levels,
            restore_seconds,
            focus_name,
            result,
            sheet: Sheet::new(),
            name_edit: 0,
            restore_edit: 0,
            level_edits: Vec::new(),
            hover: None,
            hits: HitMap::new(),
        }
    }

    fn build(&mut self, hwnd: Hwnd) {
        let name_edit = field_edit(
            hwnd,
            &mut self.sheet,
            QK_ED_NAME,
            &self.name,
            Rect::new(20, 64, QK_W - 40, 28),
        );
        let sec_y = quick_sec_label_y(self.labels.len());
        let restore_edit = field_edit(
            hwnd,
            &mut self.sheet,
            QK_ED_SECONDS,
            &self.restore_seconds.to_string(),
            Rect::new(20, sec_y + 20, 64, 28),
        );
        ui::edit_limit(name_edit, 40);
        ui::edit_limit(restore_edit, 2);
        let mut level_edits = Vec::with_capacity(self.labels.len());
        for i in 0..self.labels.len() {
            let r = quick_level_box(i);
            let lv = self.levels.get(i).copied().unwrap_or(0);
            let e = field_edit(
                hwnd,
                &mut self.sheet,
                QK_ED_LEVEL_BASE + i as u32,
                &lv.to_string(),
                r,
            );
            ui::edit_limit(e, 3);
            level_edits.push(e);
        }
        if self.focus_name {
            ui::set_focus(name_edit);
        }
        self.name_edit = name_edit;
        self.restore_edit = restore_edit;
        self.level_edits = level_edits;
    }

    fn confirm(&mut self, hwnd: Hwnd) {
        let name = ui::get_text(self.name_edit).trim().to_string();
        if name.is_empty() {
            message_box(hwnd, "输入不合法", "场景名称不能为空。", true);
            return;
        }
        let name: String = name.chars().take(40).collect();
        let Some(sec) = parse_range(&ui::get_text(self.restore_edit), 0, 60) else {
            message_box(
                hwnd,
                "输入不合法",
                "切换场景倒计时秒数必须是 0-60 的整数。",
                true,
            );
            return;
        };
        let mut levels = Vec::with_capacity(self.level_edits.len());
        for e in &self.level_edits {
            let Some(lv) = parse_range(&ui::get_text(*e), 0, 100) else {
                message_box(hwnd, "输入不合法", "亮度必须是 0-100 的整数。", true);
                return;
            };
            levels.push(lv as u8);
        }
        *self.result.borrow_mut() = Some(QuickResult {
            name,
            restore_seconds: sec as u8,
            levels,
            active: self.active.clone(),
        });
        ui::destroy_window(hwnd);
    }

    fn paint(&mut self, hwnd: Hwnd) {
        let Some(c) = crate::begin_paint(hwnd) else {
            return;
        };
        let t = Theme::current();
        let base = t.dialog_bg;
        c.fill(base);
        self.hits.clear();
        let hover = self.hover;
        let n = self.labels.len();
        let h = quick_dialog_h(n);
        let ctx = Ctx::new(&c, &t, base);
        c.text_in(t.sub, 12, false, 20, 42, QK_W - 40, 18, "名称", TextAlign::Left, true);
        ctx.input_box(Rect::new(20, 64, QK_W - 40, 28));
        let title = "此场景里每块屏的状态";
        c.text_in(t.sub, 12, false, 20, 102, QK_W - 40, 18, title, TextAlign::Left, true);
        self.paint_screen_rows(&c, &t, &ctx, hover, n);
        self.paint_restore_row(&c, &t, &ctx, n);
        paint_foot(&c, &t, QK_W, h, "保存配置", Some("取消"), hover, &mut self.hits);
        c.end();
    }

    /// 每块屏的启用勾选与亮度输入框。
    fn paint_screen_rows(&mut self, c: &Canvas, t: &Theme, ctx: &Ctx, hover: Option<u32>, n: usize) {
        for i in 0..n {
            let ry = quick_row_y(i);
            let on = self.active.get(i).copied().unwrap_or(false);
            let aid = QK_HIT_ACTIVE_BASE + i as u32;
            ctx.checkbox(20, ry, 30, &self.labels[i], on, hover == Some(aid), true);
            self.hits.add(Rect::new(20, ry, 284, 30), aid);
            let lr = quick_level_box(i);
            ctx.input_box(lr);
            c.text_in(t.sub, 12, false, lr.x + 57, lr.y, 14, 28, "%", TextAlign::Left, false);
        }
    }

    /// 切换场景倒计时行。
    fn paint_restore_row(&mut self, c: &Canvas, t: &Theme, ctx: &Ctx, n: usize) {
        let sec_y = quick_sec_label_y(n);
        c.text_in(t.sub, 12, false, 20, sec_y, QK_W - 40, 18, "切换场景倒计时", TextAlign::Left, true);
        let sec_box = Rect::new(20, sec_y + 20, 64, 28);
        ctx.input_box(sec_box);
        let x = sec_box.x + sec_box.w + 7;
        c.text_in(t.sub, 12, false, x, sec_box.y, QK_W - 20 - x, 28, "秒后执行，可随时取消", TextAlign::Left, true);
    }
}

impl WindowHandler for QuickDialog {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        const WM_CREATE_MSG: u32 = 0x0001;
        match msg {
            WM_CREATE_MSG => {
                self.build(hwnd);
                Some(0)
            }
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
            ui::WM_LBUTTONUP_MSG => {
                let (x, y) = cursor_logical(hwnd, lparam);
                match self.hits.hit(x, y) {
                    Some(HIT_CANCEL) => ui::destroy_window(hwnd),
                    Some(HIT_OK) => self.confirm(hwnd),
                    Some(id) if (QK_HIT_ACTIVE_BASE..QK_HIT_ACTIVE_BASE + 64).contains(&id) => {
                        let i = (id - QK_HIT_ACTIVE_BASE) as usize;
                        if let Some(a) = self.active.get_mut(i) {
                            *a = !*a;
                            ui::invalidate(hwnd);
                        }
                    }
                    _ => {}
                }
                Some(0)
            }
            ui::WM_KEYDOWN_MSG => {
                if wparam == ui::VK_RETURN {
                    self.confirm(hwnd);
                } else if wparam == ui::VK_ESCAPE {
                    ui::destroy_window(hwnd);
                }
                Some(0)
            }
            ui::WM_CLOSE => {
                ui::destroy_window(hwnd);
                Some(0)
            }
            ui::WM_DPICHANGED_MSG => {
                let h = quick_dialog_h(self.labels.len());
                ui::fit_client_logical(hwnd, QK_W, h);
                self.sheet.relayout(hwnd);
                None
            }
            _ => None,
        }
    }
}
