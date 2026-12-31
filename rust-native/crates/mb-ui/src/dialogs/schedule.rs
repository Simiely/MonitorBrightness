use super::*;

// ============================================================
// 定时计划编辑对话框
// ============================================================

const SE_ED_TIME: u32 = 2;
const SE_HIT_PREV: u32 = 100;
const SE_HIT_NEXT: u32 = 101;
const SE_HIT_DAY_BASE: u32 = 200; // 200..206 周一..周日

const SCHEDULE_W: i32 = 460;
const SCHEDULE_H: i32 = 320;

pub struct ScheduleEditor {
    schedule: SnapshotSchedule,
    templates: Vec<mb_domain::SnapshotTemplate>,
    tpl_idx: usize,
    days: [bool; 7],
    result: Rc<RefCell<Option<SnapshotSchedule>>>,
    sheet: Sheet,
    time_edit: Hwnd,
    hover: Option<u32>,
    hits: HitMap,
}

impl ScheduleEditor {
    pub fn new(
        schedule: SnapshotSchedule,
        templates: Vec<mb_domain::SnapshotTemplate>,
        result: Rc<RefCell<Option<SnapshotSchedule>>>,
    ) -> Self {
        let mut tpl_idx = 0usize;
        for (i, t) in templates.iter().enumerate() {
            if t.id == schedule.template {
                tpl_idx = i;
            }
        }
        let mut days = [false; 7];
        for d in &schedule.days {
            if (1..=7).contains(d) {
                days[(*d - 1) as usize] = true;
            }
        }
        Self {
            schedule,
            templates,
            tpl_idx,
            days,
            result,
            sheet: Sheet::new(),
            time_edit: 0,
            hover: None,
            hits: HitMap::new(),
        }
    }

    fn build(&mut self, hwnd: Hwnd) {
        let e = field_edit(
            hwnd,
            &mut self.sheet,
            SE_ED_TIME,
            &self.schedule.time,
            Rect::new(16, 128, 96, 30),
        );
        self.time_edit = e;
        ui::set_focus(e);
    }

    fn selected_days(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, on) in self.days.iter().enumerate() {
            if *on {
                out.push((i + 1) as u8);
            }
        }
        out
    }

    fn confirm(&mut self, hwnd: Hwnd) {
        let Some(tpl) = self.templates.get(self.tpl_idx) else {
            message_box(hwnd, "保存失败", "请先选择布局模板。", true);
            return;
        };
        let Some(time) = normalize_time_input(&ui::get_text(self.time_edit)) else {
            message_box(
                hwnd,
                "输入不合法",
                "时间格式应为 HH:MM（例如 08:30）。",
                true,
            );
            return;
        };
        let raw: Vec<i64> = self.selected_days().into_iter().map(|d| d as i64).collect();
        let days = normalize_days(raw);
        self.schedule.template = tpl.id.clone();
        self.schedule.time = time;
        self.schedule.days = days;
        *self.result.borrow_mut() = Some(self.schedule.clone());
        ui::destroy_window(hwnd);
    }

    fn cycle_tpl(&mut self, delta: i32) {
        if self.templates.is_empty() {
            return;
        }
        let n = self.templates.len() as i32;
        self.tpl_idx = (((self.tpl_idx as i32 + delta) % n + n) % n) as usize;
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
        let ctx = Ctx::new(&c, &t, base);
        self.paint_tpl_picker(&c, &t, &ctx, hover);
        self.paint_time_row(&c, &t, &ctx);
        self.paint_day_row(&c, &t, hover);
        let note = "启用定时恢复后才会创建系统任务。";
        c.text_wrap(t.muted, 11, false, 16, 240, 428, 18, note);
        paint_foot(&c, &t, SCHEDULE_W, SCHEDULE_H, "确定", Some("取消"), hover, &mut self.hits);
        c.end();
    }

    /// 布局模板（点击左右箭头或框体循环切换）。
    fn paint_tpl_picker(&mut self, c: &Canvas, t: &Theme, ctx: &Ctx, hover: Option<u32>) {
        c.text_in(t.sub, 12, false, 16, 44, 200, 18, "布局模板", TextAlign::Left, false);
        let sel_r = Rect::new(16, 64, 428, 30);
        let hot = hover == Some(SE_HIT_NEXT) || hover == Some(SE_HIT_PREV);
        ctx.button(sel_r, "", None, BtnKind::Normal, true, hot, false);
        c.icon(t.sub, 11, 22, 64, 20, 30, '\u{E76B}');
        c.icon(t.sub, 11, 418, 64, 20, 30, '\u{E76C}');
        let name = self
            .templates
            .get(self.tpl_idx)
            .map(|x| x.name.as_str())
            .unwrap_or("（没有可用场景）");
        c.text_in(t.text, 12, false, 46, 64, 368, 30, name, TextAlign::Center, true);
        self.hits.add(Rect::new(16, 64, 28, 30), SE_HIT_PREV);
        self.hits.add(Rect::new(416, 64, 28, 30), SE_HIT_NEXT);
        self.hits.add(Rect::new(44, 64, 372, 30), SE_HIT_NEXT);
    }

    /// 时间输入行。
    fn paint_time_row(&mut self, c: &Canvas, t: &Theme, ctx: &Ctx) {
        c.text_in(t.sub, 12, false, 16, 106, 200, 18, "时间（HH:MM）", TextAlign::Left, false);
        ctx.input_box(Rect::new(16, 128, 96, 30));
        c.text_in(t.muted, 11, false, 126, 128, 180, 30, "例：08:30（24 小时制）", TextAlign::Left, false);
    }

    /// 星期多选行。
    fn paint_day_row(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let day_list = self.selected_days();
        let day_note = days_label(&day_list);
        let title = format!("星期（不选 = 每天；当前：{day_note}）");
        c.text_in(t.sub, 12, false, 16, 168, 428, 18, &title, TextAlign::Left, true);
        let labels = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
        for (i, label) in labels.iter().enumerate() {
            let r = Rect::new(16 + (i as i32) * 58, 196, 53, 30);
            let hot = hover == Some(SE_HIT_DAY_BASE + i as u32);
            Self::paint_day_chip(c, t, r, label, self.days[i], hot);
            self.hits.add(r, SE_HIT_DAY_BASE + i as u32);
        }
    }

    fn paint_day_chip(c: &Canvas, t: &Theme, r: Rect, label: &str, on: bool, hot: bool) {
        if on {
            c.round_rect(t.accent_soft, r.x, r.y, r.w, r.h, 6);
            c.round_stroke(t.accent, r.x, r.y, r.w, r.h, 6, 1);
            c.text_in(t.accent, 12, true, r.x, r.y, r.w, r.h, label, TextAlign::Center, false);
        } else {
            let bg = if hot { t.btn_hover } else { t.btn_bg };
            c.round_rect(bg, r.x, r.y, r.w, r.h, 6);
            c.round_stroke(t.btn_border, r.x, r.y, r.w, r.h, 6, 1);
            c.text_in(t.text, 12, false, r.x, r.y, r.w, r.h, label, TextAlign::Center, false);
        }
    }

    fn on_click(&mut self, hwnd: Hwnd, lparam: isize) {
        let (x, y) = cursor_logical(hwnd, lparam);
        match self.hits.hit(x, y) {
            Some(HIT_CANCEL) => ui::destroy_window(hwnd),
            Some(HIT_OK) => self.confirm(hwnd),
            Some(SE_HIT_PREV) => {
                self.cycle_tpl(-1);
                ui::invalidate(hwnd);
            }
            Some(SE_HIT_NEXT) => {
                self.cycle_tpl(1);
                ui::invalidate(hwnd);
            }
            Some(id) if (SE_HIT_DAY_BASE..SE_HIT_DAY_BASE + 7).contains(&id) => {
                let i = (id - SE_HIT_DAY_BASE) as usize;
                self.days[i] = !self.days[i];
                ui::invalidate(hwnd);
            }
            _ => {}
        }
    }
}

impl WindowHandler for ScheduleEditor {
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
                self.on_click(hwnd, lparam);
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
                ui::fit_client_logical(hwnd, SCHEDULE_W, SCHEDULE_H);
                self.sheet.relayout(hwnd);
                None
            }
            _ => None,
        }
    }
}
