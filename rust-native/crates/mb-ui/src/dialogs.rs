//! 自绘模态对话框：设置、定时计划编辑、主屏交接。
//!
//! 窗口本体全部 GDI 自绘；只有文本输入保留原生 EDIT 子控件（中文输入法需要）。

use std::cell::RefCell;
use std::rc::Rc;

use mb_config::Config;
use mb_domain::model::SnapshotSchedule;
use mb_domain::timeutil::{days_label, normalize_days, normalize_time_input};
use mb_platform::paint::{Canvas, TextAlign};
use mb_platform::ui::{self, Hwnd, WindowHandler};

use crate::kit::{BtnKind, Ctx, HitMap, Rect};
use crate::msgbox::message_box;
use crate::theme::Theme;

// ---- 公共命中 id ------------------------------------------------------------

const HIT_CANCEL: u32 = 901;
const HIT_OK: u32 = 902;

pub fn parse_range(text: &str, lo: i64, hi: i64) -> Option<i64> {
    let v: i64 = text.trim().parse().ok()?;
    if v < lo || v > hi {
        None
    } else {
        Some(v)
    }
}

/// 逻辑像素矩形表，用于 DPI 变化后重排 EDIT 子控件。
#[derive(Default)]
pub struct Sheet {
    rects: Vec<(Hwnd, i32, i32, i32, i32)>,
}

impl Sheet {
    pub fn new() -> Self {
        Self { rects: Vec::new() }
    }

    pub fn add(&mut self, hwnd: Hwnd, x: i32, y: i32, w: i32, h: i32) -> Hwnd {
        if hwnd != 0 {
            self.rects.push((hwnd, x, y, w, h));
        }
        hwnd
    }

    pub fn relayout(&self, dialog: Hwnd) {
        let dpi = ui::dpi_of(dialog).max(96);
        for &(ctrl, x, y, w, h) in &self.rects {
            ui::move_window(
                ctrl,
                ui::scale(dpi, x),
                ui::scale(dpi, y),
                ui::scale(dpi, w),
                ui::scale(dpi, h),
            );
            ui::apply_system_font(ctrl, dpi);
        }
    }
}

/// 在圆角输入框内放一个原生 EDIT（仅文本输入用）。
fn field_edit(parent: Hwnd, sheet: &mut Sheet, id: u32, text: &str, r: Rect) -> Hwnd {
    let e = ui::edit_flat(parent, id, text, r.x + 3, r.y + 2, r.w - 6, r.h - 4).unwrap_or(0);
    sheet.add(e, r.x + 3, r.y + 2, r.w - 6, r.h - 4);
    e
}

fn cursor_logical(hwnd: Hwnd, lparam: isize) -> (i32, i32) {
    let (px, py) = ui::mouse_xy(lparam);
    let dpi = ui::dpi_of(hwnd).max(96);
    (ui::to_logical(dpi, px), ui::to_logical(dpi, py))
}

/// 对话框顶部标题（关闭沿用系统标题栏按钮）。
fn paint_head(c: &Canvas, t: &Theme, w: i32, title: &str) {
    c.text_in(
        t.text,
        13,
        true,
        16,
        0,
        w - 32,
        38,
        title,
        TextAlign::Left,
        true,
    );
}

/// 对话框底部：分隔线 + 右对齐按钮（取消在左、主按钮在右）。
#[allow(clippy::too_many_arguments)]
fn paint_foot(
    c: &Canvas,
    t: &Theme,
    w: i32,
    h: i32,
    ok_label: &str,
    cancel_label: Option<&str>,
    hover: Option<u32>,
    hits: &mut HitMap,
) {
    let div_y = h - 60;
    c.rect(t.divider, 0, div_y, w, 1);
    let ctx = Ctx::new(c, t, t.dialog_bg);
    let ok_r = Rect::new(w - 16 - 82, div_y + 15, 82, 30);
    ctx.button(
        ok_r,
        ok_label,
        None,
        BtnKind::Primary,
        true,
        hover == Some(HIT_OK),
        false,
    );
    hits.add(ok_r, HIT_OK);
    if let Some(label) = cancel_label {
        let cancel_r = Rect::new(ok_r.x - 8 - 82, div_y + 15, 82, 30);
        ctx.button(
            cancel_r,
            label,
            None,
            BtnKind::Normal,
            true,
            hover == Some(HIT_CANCEL),
            false,
        );
        hits.add(cancel_r, HIT_CANCEL);
    }
}

fn paint_group(c: &Canvas, t: &Theme, r: Rect, title: &str) {
    let bg = t.group_bg();
    c.round_rect(bg, r.x, r.y, r.w, r.h, 8);
    c.round_stroke(t.card_border, r.x, r.y, r.w, r.h, 8, 1);
    c.text_in(
        t.sub,
        12,
        true,
        r.x + 12,
        r.y + 8,
        r.w - 24,
        18,
        title,
        TextAlign::Left,
        false,
    );
}

// ============================================================
// 设置对话框
// ============================================================

pub struct SettingsResult {
    pub presets: [u8; 3],
    pub restore_seconds: u8,
    pub tray_enabled: bool,
    pub autostart: bool,
    pub diag_log: bool,
    pub window_follow: bool,
}

const S_ED_PRESET0: u32 = 10;
const S_ED_PRESET1: u32 = 11;
const S_ED_PRESET2: u32 = 12;
const S_ED_RESTORE: u32 = 13;
const S_HIT_TRAY: u32 = 100;
const S_HIT_FOLLOW: u32 = 101;
const S_HIT_DIAG: u32 = 102;
const S_HIT_AUTO: u32 = 103;
const S_HIT_UPDATE: u32 = 104;

const SETTINGS_W: i32 = 500;
const SETTINGS_H: i32 = 584;

pub struct SettingsDialog {
    cfg: Config,
    dir: String,
    result: Rc<RefCell<Option<SettingsResult>>>,
    sheet: Sheet,
    edits: [Hwnd; 4],
    tray: bool,
    diag: bool,
    follow: bool,
    auto: bool,
    hover: Option<u32>,
    hits: HitMap,
}

impl SettingsDialog {
    pub fn new(
        cfg: Config,
        dir: String,
        autostart_initial: bool,
        result: Rc<RefCell<Option<SettingsResult>>>,
    ) -> Self {
        let tray = cfg.tray_enabled;
        let diag = cfg.diag_log;
        let follow = cfg.window_follow;
        Self {
            cfg,
            dir,
            result,
            sheet: Sheet::new(),
            edits: [0; 4],
            tray,
            diag,
            follow,
            auto: autostart_initial,
            hover: None,
            hits: HitMap::new(),
        }
    }

    fn build(&mut self, hwnd: Hwnd) {
        // 输入框外框位置（EDIT 子控件放在框内）
        let p0 = field_edit(
            hwnd,
            &mut self.sheet,
            S_ED_PRESET0,
            &self.cfg.presets[0].to_string(),
            Rect::new(28, 197, 112, 28),
        );
        let p1 = field_edit(
            hwnd,
            &mut self.sheet,
            S_ED_PRESET1,
            &self.cfg.presets[1].to_string(),
            Rect::new(170, 197, 112, 28),
        );
        let p2 = field_edit(
            hwnd,
            &mut self.sheet,
            S_ED_PRESET2,
            &self.cfg.presets[2].to_string(),
            Rect::new(312, 197, 112, 28),
        );
        let rs = field_edit(
            hwnd,
            &mut self.sheet,
            S_ED_RESTORE,
            &self.cfg.restore_seconds.to_string(),
            Rect::new(28, 263, 112, 28),
        );
        self.edits = [p0, p1, p2, rs];
    }

    fn confirm(&mut self, hwnd: Hwnd) {
        let Some(p0) = parse_range(&ui::get_text(self.edits[0]), 0, 100) else {
            message_box(hwnd, "输入不合法", "预设值必须是 0-100 的整数。", true);
            return;
        };
        let Some(p1) = parse_range(&ui::get_text(self.edits[1]), 0, 100) else {
            message_box(hwnd, "输入不合法", "预设值必须是 0-100 的整数。", true);
            return;
        };
        let Some(p2) = parse_range(&ui::get_text(self.edits[2]), 0, 100) else {
            message_box(hwnd, "输入不合法", "预设值必须是 0-100 的整数。", true);
            return;
        };
        let Some(sec) = parse_range(&ui::get_text(self.edits[3]), 0, 60) else {
            message_box(
                hwnd,
                "输入不合法",
                "切换场景倒计时秒数必须是 0-60 的整数。",
                true,
            );
            return;
        };
        *self.result.borrow_mut() = Some(SettingsResult {
            presets: [p0 as u8, p1 as u8, p2 as u8],
            restore_seconds: sec as u8,
            tray_enabled: self.tray,
            autostart: self.auto,
            diag_log: self.diag,
            window_follow: self.follow,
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
        paint_head(&c, &t, SETTINGS_W, "设置");
        let ctx = Ctx::new(&c, &t, base);

        // 界面与托盘
        paint_group(&c, &t, Rect::new(16, 42, 468, 92), "界面与托盘");
        let label1 = "关闭窗口时最小化到托盘";
        ctx.checkbox(
            28,
            72,
            24,
            label1,
            self.tray,
            hover == Some(S_HIT_TRAY),
            true,
        );
        let w1 = 28 + 22 + c.text_width(12, false, label1) + 6;
        self.hits.add(Rect::new(28, 72, w1, 24), S_HIT_TRAY);
        let label2 = "主屏交接时跟随窗口";
        ctx.checkbox(
            28,
            100,
            24,
            label2,
            self.follow,
            hover == Some(S_HIT_FOLLOW),
            true,
        );
        let w2 = 28 + 22 + c.text_width(12, false, label2) + 6;
        self.hits.add(Rect::new(28, 100, w2, 24), S_HIT_FOLLOW);
        let label3 = "写入诊断日志";
        ctx.checkbox(
            250,
            100,
            24,
            label3,
            self.diag,
            hover == Some(S_HIT_DIAG),
            true,
        );
        let w3 = 250 + 22 + c.text_width(12, false, label3) + 6;
        self.hits.add(Rect::new(250, 100, w3, 24), S_HIT_DIAG);

        // 亮度与恢复
        paint_group(&c, &t, Rect::new(16, 142, 468, 162), "亮度与恢复");
        let labels = ["预设值 1", "预设值 2", "预设值 3"];
        let xs = [28, 170, 312];
        for i in 0..3 {
            c.text_in(
                t.sub,
                12,
                false,
                xs[i],
                176,
                112,
                18,
                labels[i],
                TextAlign::Left,
                false,
            );
            ctx.input_box(Rect::new(xs[i], 196, 112, 28));
            c.text_in(
                t.sub,
                12,
                false,
                xs[i] + 118,
                196,
                14,
                28,
                "%",
                TextAlign::Left,
                false,
            );
        }
        c.text_in(
            t.sub,
            12,
            false,
            28,
            242,
            420,
            18,
            "切换场景倒计时秒数（0–60，默认 3）",
            TextAlign::Left,
            false,
        );
        ctx.input_box(Rect::new(28, 262, 112, 28));
        c.text_in(
            t.sub,
            12,
            false,
            146,
            262,
            14,
            28,
            "秒",
            TextAlign::Left,
            false,
        );

        // 启动
        paint_group(&c, &t, Rect::new(16, 312, 468, 104), "启动");
        let label4 = "开机自启动（登录后最小化到托盘，仅修正任务配置，不改亮度/熄屏）";
        ctx.checkbox(
            28,
            338,
            24,
            label4,
            self.auto,
            hover == Some(S_HIT_AUTO),
            true,
        );
        let w4 = (28 + 22 + c.text_width(12, false, label4) + 6).min(456);
        self.hits.add(Rect::new(28, 338, w4, 24), S_HIT_AUTO);
        c.text_wrap(
            t.muted,
            11,
            false,
            28,
            368,
            440,
            36,
            &format!("配置目录：{}", self.dir),
        );

        // 关于
        paint_group(&c, &t, Rect::new(16, 424, 468, 98), "关于");
        c.text_in(
            t.sub,
            12,
            false,
            28,
            450,
            440,
            18,
            &format!(
                "版本 {} · 原生 Win32 界面（无 Python/WebView）",
                mb_domain::APP_VERSION
            ),
            TextAlign::Left,
            true,
        );
        c.text_in(
            t.sub,
            11,
            false,
            28,
            468,
            440,
            18,
            "内置原生替换器，在线检查/下载待接入。",
            TextAlign::Left,
            true,
        );
        let upd_r = Rect::new(28, 486, 92, 26);
        ctx.button(
            upd_r,
            "检查更新",
            None,
            BtnKind::Normal,
            true,
            hover == Some(S_HIT_UPDATE),
            false,
        );
        self.hits.add(upd_r, S_HIT_UPDATE);

        paint_foot(
            &c,
            &t,
            SETTINGS_W,
            SETTINGS_H,
            "确定",
            Some("取消"),
            hover,
            &mut self.hits,
        );
        c.end();
    }
}

impl WindowHandler for SettingsDialog {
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
                    Some(S_HIT_TRAY) => {
                        self.tray = !self.tray;
                        ui::invalidate(hwnd);
                    }
                    Some(S_HIT_FOLLOW) => {
                        self.follow = !self.follow;
                        ui::invalidate(hwnd);
                    }
                    Some(S_HIT_DIAG) => {
                        self.diag = !self.diag;
                        ui::invalidate(hwnd);
                    }
                    Some(S_HIT_AUTO) => {
                        self.auto = !self.auto;
                        ui::invalidate(hwnd);
                    }
                    Some(S_HIT_UPDATE) => {
                        message_box(
                            hwnd,
                            "检查更新",
                            &format!(
                                "当前版本 {}。\n原生替换器与就绪握手已内置；在线检查/下载尚未接入，当前请手动下载新版。",
                                mb_domain::APP_VERSION
                            ),
                            false,
                        );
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
                self.sheet.relayout(hwnd);
                None
            }
            _ => None,
        }
    }
}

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
        let title = if self.schedule.id.is_empty() {
            "新建定时恢复"
        } else {
            "编辑定时恢复"
        };
        paint_head(&c, &t, SCHEDULE_W, title);
        let ctx = Ctx::new(&c, &t, base);

        // 布局模板（点击左右箭头或框体循环切换）
        c.text_in(
            t.sub,
            12,
            false,
            16,
            44,
            200,
            18,
            "布局模板",
            TextAlign::Left,
            false,
        );
        let sel_r = Rect::new(16, 64, 428, 30);
        ctx.button(
            sel_r,
            "",
            None,
            BtnKind::Normal,
            true,
            hover == Some(SE_HIT_NEXT) || hover == Some(SE_HIT_PREV),
            false,
        );
        c.icon(t.sub, 11, 22, 64, 20, 30, '\u{E76B}');
        c.icon(t.sub, 11, 418, 64, 20, 30, '\u{E76C}');
        let name = self
            .templates
            .get(self.tpl_idx)
            .map(|x| x.name.as_str())
            .unwrap_or("（没有可用场景）");
        c.text_in(
            t.text,
            12,
            false,
            46,
            64,
            368,
            30,
            name,
            TextAlign::Center,
            true,
        );
        self.hits.add(Rect::new(16, 64, 28, 30), SE_HIT_PREV);
        self.hits.add(Rect::new(416, 64, 28, 30), SE_HIT_NEXT);
        self.hits.add(Rect::new(44, 64, 372, 30), SE_HIT_NEXT);

        // 时间
        c.text_in(
            t.sub,
            12,
            false,
            16,
            106,
            200,
            18,
            "时间（HH:MM）",
            TextAlign::Left,
            false,
        );
        ctx.input_box(Rect::new(16, 128, 96, 30));
        c.text_in(
            t.muted,
            11,
            false,
            126,
            128,
            180,
            30,
            "例：08:30（24 小时制）",
            TextAlign::Left,
            false,
        );

        // 星期
        let day_list = self.selected_days();
        let day_note = days_label(&day_list);
        c.text_in(
            t.sub,
            12,
            false,
            16,
            168,
            428,
            18,
            &format!("星期（不选 = 每天；当前：{day_note}）"),
            TextAlign::Left,
            true,
        );
        let labels = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
        for (i, label) in labels.iter().enumerate() {
            let r = Rect::new(16 + (i as i32) * 58, 196, 53, 30);
            let on = self.days[i];
            let hot = hover == Some(SE_HIT_DAY_BASE + i as u32);
            if on {
                c.round_rect(t.accent_soft, r.x, r.y, r.w, r.h, 6);
                c.round_stroke(t.accent, r.x, r.y, r.w, r.h, 6, 1);
                c.text_in(
                    t.accent,
                    12,
                    true,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    label,
                    TextAlign::Center,
                    false,
                );
            } else {
                let bg = if hot { t.btn_hover } else { t.btn_bg };
                c.round_rect(bg, r.x, r.y, r.w, r.h, 6);
                c.round_stroke(t.btn_border, r.x, r.y, r.w, r.h, 6, 1);
                c.text_in(
                    t.text,
                    12,
                    false,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    label,
                    TextAlign::Center,
                    false,
                );
            }
            self.hits.add(r, SE_HIT_DAY_BASE + i as u32);
        }
        c.text_wrap(
            t.muted,
            11,
            false,
            16,
            240,
            428,
            18,
            "启用定时恢复后才会创建系统任务。",
        );

        paint_foot(
            &c,
            &t,
            SCHEDULE_W,
            SCHEDULE_H,
            "确定",
            Some("取消"),
            hover,
            &mut self.hits,
        );
        c.end();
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
                self.sheet.relayout(hwnd);
                None
            }
            _ => None,
        }
    }
}

// ============================================================
// 主屏交接选择框
// ============================================================

const HD_HIT_ROW_BASE: u32 = 300;

const HD_W: i32 = 400;

pub struct HeirDialog {
    candidates: Vec<mb_service::monitors::HeirCandidate>,
    selected: usize,
    result: Rc<RefCell<Option<String>>>,
    hover: Option<u32>,
    hits: HitMap,
}

impl HeirDialog {
    pub fn dialog_height(candidates: &[mb_service::monitors::HeirCandidate]) -> i32 {
        174 + 62 * candidates.len().max(1) as i32
    }

    pub fn new(
        candidates: Vec<mb_service::monitors::HeirCandidate>,
        result: Rc<RefCell<Option<String>>>,
    ) -> Self {
        Self {
            candidates,
            selected: 0,
            result,
            hover: None,
            hits: HitMap::new(),
        }
    }

    fn confirm(&self, hwnd: Hwnd) {
        if let Some(c) = self.candidates.get(self.selected) {
            *self.result.borrow_mut() = Some(c.anchor.clone());
        }
        ui::destroy_window(hwnd);
    }

    fn paint(&mut self, hwnd: Hwnd, h: i32) {
        let Some(c) = crate::begin_paint(hwnd) else {
            return;
        };
        let t = Theme::current();
        let base = t.dialog_bg;
        c.fill(base);
        self.hits.clear();
        let hover = self.hover;
        paint_head(&c, &t, HD_W, "选择接任主屏");

        // 警示条
        let warn_bg = crate::theme::blend(t.warn, t.dialog_bg, 12);
        c.round_rect(warn_bg, 16, 44, 368, 54, 6);
        c.icon(t.warn, 14, 24, 52, 16, 16, '\u{E7BA}');
        c.text_wrap(
            t.text,
            12,
            false,
            46,
            50,
            330,
            44,
            "即将熄灭当前主显示器。请选择接管主屏的显示器，桌面与窗口会转移到所选屏幕。",
        );

        // 候选列表
        let mut y = 106;
        for (i, cand) in self.candidates.iter().enumerate() {
            let r = Rect::new(16, y, 368, 56);
            let sel = i == self.selected;
            let hot = hover == Some(HD_HIT_ROW_BASE + i as u32);
            if sel {
                c.round_rect(t.accent_soft, r.x, r.y, r.w, r.h, 6);
                c.round_stroke(t.accent, r.x, r.y, r.w, r.h, 6, 1);
            } else {
                let bg = if hot { t.btn_hover } else { t.card };
                c.round_rect(bg, r.x, r.y, r.w, r.h, 6);
                c.round_stroke(t.card_border, r.x, r.y, r.w, r.h, 6, 1);
            }
            let cx = 28;
            let cy = y + 20;
            c.ring(t.accent, cx, cy, 16, 16, 1);
            if sel {
                c.ellipse(t.accent, cx + 4, cy + 4, 8, 8);
            }
            c.text_in(
                t.text,
                13,
                true,
                52,
                y + 9,
                320,
                20,
                &crate::present::monitor_short_name(&cand.label),
                TextAlign::Left,
                true,
            );
            let sub = format!(
                "{} · 当前{}",
                if cand.vdd { "虚拟屏" } else { "物理屏" },
                if cand.active {
                    "已点亮"
                } else {
                    "已熄灭 · 接任后将点亮"
                }
            );
            c.text_in(
                t.sub,
                12,
                false,
                52,
                y + 30,
                320,
                18,
                &sub,
                TextAlign::Left,
                true,
            );
            self.hits.add(r, HD_HIT_ROW_BASE + i as u32);
            y += 62;
        }

        paint_foot(
            &c,
            &t,
            HD_W,
            h,
            "熄灭并继续",
            Some("取消"),
            hover,
            &mut self.hits,
        );
        c.end();
    }
}

impl WindowHandler for HeirDialog {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        match msg {
            ui::WM_ERASEBKGND_MSG => Some(1),
            ui::WM_PAINT_MSG => {
                let h = Self::dialog_height(&self.candidates);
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
                    Some(HIT_CANCEL) => ui::destroy_window(hwnd),
                    Some(HIT_OK) => self.confirm(hwnd),
                    Some(id) if (HD_HIT_ROW_BASE..HD_HIT_ROW_BASE + 64).contains(&id) => {
                        let i = (id - HD_HIT_ROW_BASE) as usize;
                        if i < self.candidates.len() {
                            self.selected = i;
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
            _ => None,
        }
    }
}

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
        paint_head(&c, &t, QK_W, "调整当前场景");
        let ctx = Ctx::new(&c, &t, base);

        c.text_in(t.sub, 12, false, 20, 42, QK_W - 40, 18, "名称", TextAlign::Left, true);
        ctx.input_box(Rect::new(20, 64, QK_W - 40, 28));

        c.text_in(
            t.sub,
            12,
            false,
            20,
            102,
            QK_W - 40,
            18,
            "此场景里每块屏的状态",
            TextAlign::Left,
            true,
        );
        for i in 0..n {
            let ry = quick_row_y(i);
            let on = self.active.get(i).copied().unwrap_or(false);
            let aid = QK_HIT_ACTIVE_BASE + i as u32;
            ctx.checkbox(
                20,
                ry,
                30,
                &self.labels[i],
                on,
                hover == Some(aid),
                true,
            );
            self.hits.add(Rect::new(20, ry, 284, 30), aid);
            let lr = quick_level_box(i);
            ctx.input_box(lr);
            c.text_in(
                t.sub,
                12,
                false,
                lr.x + 57,
                lr.y,
                14,
                28,
                "%",
                TextAlign::Left,
                false,
            );
        }
        let sec_y = quick_sec_label_y(n);
        c.text_in(
            t.sub,
            12,
            false,
            20,
            sec_y,
            QK_W - 40,
            18,
            "切换场景倒计时",
            TextAlign::Left,
            true,
        );
        let sec_box = Rect::new(20, sec_y + 20, 64, 28);
        ctx.input_box(sec_box);
        c.text_in(
            t.sub,
            12,
            false,
            sec_box.x + sec_box.w + 7,
            sec_box.y,
            QK_W - 20 - (sec_box.x + sec_box.w + 7),
            28,
            "秒后执行，可随时取消",
            TextAlign::Left,
            true,
        );
        paint_foot(
            &c,
            &t,
            QK_W,
            h,
            "保存配置",
            Some("取消"),
            hover,
            &mut self.hits,
        );
        c.end();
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
                self.sheet.relayout(hwnd);
                None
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
