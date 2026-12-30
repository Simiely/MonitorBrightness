//! 模态对话框：设置、模板编辑、计划编辑、主屏交接选择。

use std::cell::RefCell;
use std::rc::Rc;

use mb_config::Config;
use mb_domain::model::{Align, Side, SnapshotSchedule, SnapshotTemplate};
use mb_domain::timeutil::{days_label, normalize_days, normalize_time_input};
use mb_platform::ui::{self, Hwnd, WindowHandler};

// ---- 通用小控件包装 ---------------------------------------------------------

pub fn lbl(parent: Hwnd, id: u32, text: &str, x: i32, y: i32, w: i32, h: i32) -> Hwnd {
    ui::label(parent, id, text, x, y, w, h).unwrap_or(0)
}

pub fn btn(parent: Hwnd, id: u32, text: &str, x: i32, y: i32, w: i32, h: i32) -> Hwnd {
    ui::button(parent, id, text, x, y, w, h).unwrap_or(0)
}

pub fn chk(parent: Hwnd, id: u32, text: &str, x: i32, y: i32, w: i32, h: i32) -> Hwnd {
    ui::checkbox(parent, id, text, x, y, w, h).unwrap_or(0)
}

pub fn edt(parent: Hwnd, id: u32, text: &str, x: i32, y: i32, w: i32, h: i32) -> Hwnd {
    ui::edit(parent, id, text, x, y, w, h).unwrap_or(0)
}

pub fn grp(parent: Hwnd, id: u32, text: &str, x: i32, y: i32, w: i32, h: i32) -> Hwnd {
    ui::groupbox(parent, id, text, x, y, w, h).unwrap_or(0)
}

pub fn lst(parent: Hwnd, id: u32, x: i32, y: i32, w: i32, h: i32, multi: bool) -> Hwnd {
    ui::listbox(parent, id, x, y, w, h, multi).unwrap_or(0)
}

pub fn cmb(parent: Hwnd, id: u32, x: i32, y: i32, w: i32, h: i32) -> Hwnd {
    ui::combobox(parent, id, x, y, w, h).unwrap_or(0)
}

pub fn parse_range(text: &str, lo: i64, hi: i64) -> Option<i64> {
    let v: i64 = text.trim().parse().ok()?;
    if v < lo || v > hi {
        None
    } else {
        Some(v)
    }
}

/// 逻辑像素矩形表，用于 DPI 变化后重排控件。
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

const S_GROUP_UI: u32 = 0;
const S_CHK_TRAY: u32 = 1;
const S_CHK_DIAG: u32 = 2;
const S_CHK_FOLLOW: u32 = 3;
const S_ED_PRESET0: u32 = 10;
const S_ED_PRESET1: u32 = 11;
const S_ED_PRESET2: u32 = 12;
const S_ED_RESTORE: u32 = 13;
const S_CHK_AUTOSTART: u32 = 20;
const S_BTN_UPDATE: u32 = 30;
const S_BTN_OK: u32 = 40;
const S_BTN_CANCEL: u32 = 41;

struct SettingsControls {
    presets: [Hwnd; 3],
    restore: Hwnd,
    tray: Hwnd,
    diag: Hwnd,
    follow: Hwnd,
    autostart: Hwnd,
}

pub struct SettingsDialog {
    cfg: Config,
    dir: String,
    autostart_initial: bool,
    result: Rc<RefCell<Option<SettingsResult>>>,
    sheet: Sheet,
    ctl: Option<SettingsControls>,
}

impl SettingsDialog {
    pub fn new(
        cfg: Config,
        dir: String,
        autostart_initial: bool,
        result: Rc<RefCell<Option<SettingsResult>>>,
    ) -> Self {
        Self {
            cfg,
            dir,
            autostart_initial,
            result,
            sheet: Sheet::new(),
            ctl: None,
        }
    }

    fn build(&mut self, hwnd: Hwnd) {
        let s = &mut self.sheet;
        let mut add = |h: Hwnd, x: i32, y: i32, w: i32, hh: i32| -> Hwnd { s.add(h, x, y, w, hh) };
        grp(hwnd, S_GROUP_UI, "界面", 16, 14, 448, 96);
        let tray = add(chk(hwnd, S_CHK_TRAY, "关闭窗口时最小化到托盘", 30, 42, 320, 24), 30, 42, 320, 24);
        ui::checkbox_set_checked(tray, self.cfg.tray_enabled);
        let diag = add(chk(hwnd, S_CHK_DIAG, "写入诊断日志", 30, 72, 190, 24), 30, 72, 190, 24);
        ui::checkbox_set_checked(diag, self.cfg.diag_log);
        let follow = add(chk(hwnd, S_CHK_FOLLOW, "接手主屏时跟随窗口", 240, 72, 210, 24), 240, 72, 210, 24);
        ui::checkbox_set_checked(follow, self.cfg.window_follow);

        grp(hwnd, 4, "亮度与恢复", 16, 122, 448, 122);
        add(lbl(hwnd, 5, "预设值 1 / 2 / 3（0-100）", 30, 148, 250, 20), 30, 148, 250, 20);
        let p0 = ui::edit(hwnd, S_ED_PRESET0, &self.cfg.presets[0].to_string(), 30, 174, 60, 24).unwrap_or(0);
        let p1 = ui::edit(hwnd, S_ED_PRESET1, &self.cfg.presets[1].to_string(), 108, 174, 60, 24).unwrap_or(0);
        let p2 = ui::edit(hwnd, S_ED_PRESET2, &self.cfg.presets[2].to_string(), 186, 174, 60, 24).unwrap_or(0);
        add(p0, 30, 174, 60, 24);
        add(p1, 108, 174, 60, 24);
        add(p2, 186, 174, 60, 24);
        add(lbl(hwnd, 6, "倒计时恢复秒数（0-60）", 270, 148, 190, 20), 270, 148, 190, 20);
        let restore = ui::edit(hwnd, S_ED_RESTORE, &self.cfg.restore_seconds.to_string(), 270, 174, 60, 24).unwrap_or(0);
        add(restore, 270, 174, 60, 24);

        grp(hwnd, 7, "启动", 16, 256, 448, 78);
        let auto = add(chk(hwnd, S_CHK_AUTOSTART, "开机自启动", 30, 284, 160, 24), 30, 284, 160, 24);
        ui::checkbox_set_checked(auto, self.autostart_initial);
        add(
            lbl(hwnd, 8, &format!("配置目录：{}", self.dir), 196, 286, 260, 20),
            196,
            286,
            260,
            20,
        );

        grp(hwnd, 9, "关于", 16, 346, 448, 104);
        add(
            lbl(
                hwnd,
                10,
                &format!("版本 {} · 原生 Win32 界面（无 Python/WebView）", mb_domain::APP_VERSION),
                30,
                372,
                420,
                20,
            ),
            30,
            372,
            420,
            20,
        );
        add(
            lbl(hwnd, 11, "更新入口：发布切换阶段（P5）接入自动下载与替换。", 30, 392, 420, 20),
            30,
            392,
            420,
            20,
        );
        add(btn(hwnd, S_BTN_UPDATE, "检查更新", 30, 414, 96, 26), 30, 414, 96, 26);

        add(btn(hwnd, S_BTN_OK, "确定", 288, 466, 82, 30), 288, 466, 82, 30);
        add(btn(hwnd, S_BTN_CANCEL, "取消", 382, 466, 82, 30), 382, 466, 82, 30);

        self.ctl = Some(SettingsControls {
            presets: [p0, p1, p2],
            restore,
            tray,
            diag,
            follow,
            autostart: auto,
        });
    }

    fn confirm(&mut self, hwnd: Hwnd) {
        let Some(c) = self.ctl.as_ref() else {
            return;
        };
        let Some(p0) = parse_range(&ui::get_text(c.presets[0]), 0, 100) else {
            ui::message_box(hwnd, "输入不合法", "预设值必须是 0-100 的整数。", true);
            return;
        };
        let Some(p1) = parse_range(&ui::get_text(c.presets[1]), 0, 100) else {
            ui::message_box(hwnd, "输入不合法", "预设值必须是 0-100 的整数。", true);
            return;
        };
        let Some(p2) = parse_range(&ui::get_text(c.presets[2]), 0, 100) else {
            ui::message_box(hwnd, "输入不合法", "预设值必须是 0-100 的整数。", true);
            return;
        };
        let Some(sec) = parse_range(&ui::get_text(c.restore), 0, 60) else {
            ui::message_box(hwnd, "输入不合法", "倒计时恢复秒数必须是 0-60 的整数。", true);
            return;
        };
        *self.result.borrow_mut() = Some(SettingsResult {
            presets: [p0 as u8, p1 as u8, p2 as u8],
            restore_seconds: sec as u8,
            tray_enabled: ui::checkbox_checked(c.tray),
            autostart: ui::checkbox_checked(c.autostart),
            diag_log: ui::checkbox_checked(c.diag),
            window_follow: ui::checkbox_checked(c.follow),
        });
        ui::destroy_window(hwnd);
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
            ui::WM_COMMAND => {
                if ui::ctrl_code(wparam) == ui::BN_CLICKED {
                    match ui::ctrl_id(wparam) {
                        S_BTN_OK => self.confirm(hwnd),
                        S_BTN_CANCEL => ui::destroy_window(hwnd),
                        S_BTN_UPDATE => ui::message_box(
                            hwnd,
                            "检查更新",
                            &format!(
                                "当前版本 {}。\n更新检查与自动替换将在发布切换阶段（P5）接入。",
                                mb_domain::APP_VERSION
                            ),
                            false,
                        ),
                        _ => {}
                    }
                }
                Some(0)
            }
            ui::WM_CLOSE => {
                ui::destroy_window(hwnd);
                Some(0)
            }
            ui::WM_DPICHANGED_MSG => {
                self.sheet.relayout(hwnd);
                let _ = lparam;
                None
            }
            _ => None,
        }
    }
}

// ============================================================
// 模板编辑对话框
// ============================================================

const TE_NAME: u32 = 1;
const TE_LIST: u32 = 2;
const TE_ACTIVE: u32 = 10;
const TE_PRIMARY: u32 = 11;
const TE_LEVEL: u32 = 12;
const TE_SIDE: u32 = 13;
const TE_ALIGN: u32 = 14;
const TE_W: u32 = 15;
const TE_H: u32 = 16;
const TE_HZ: u32 = 17;
const TE_OK: u32 = 20;
const TE_CANCEL: u32 = 21;

struct TemplateControls {
    name: Hwnd,
    list: Hwnd,
    active: Hwnd,
    primary: Hwnd,
    level: Hwnd,
    side: Hwnd,
    align: Hwnd,
    w: Hwnd,
    h: Hwnd,
    hz: Hwnd,
}

pub struct TemplateEditor {
    tpl: SnapshotTemplate,
    selected: Option<usize>,
    result: Rc<RefCell<Option<SnapshotTemplate>>>,
    sheet: Sheet,
    ctl: Option<TemplateControls>,
}

fn screen_item_text(s: &mb_domain::SnapshotScreen) -> String {
    let label = if s.label.is_empty() { &s.anchor } else { &s.label };
    let state = if s.active { "点亮" } else { "熄灭" };
    let mode = if s.w == 0 || s.h == 0 {
        "尺寸未记录".to_string()
    } else {
        format!("{}×{}", s.w, s.h)
    };
    let hz = if s.hz == 0 {
        "刷新率不变".to_string()
    } else {
        format!("{}Hz", s.hz)
    };
    let primary = if s.primary { " · 主屏" } else { "" };
    format!(
        "{label} · {state} · 亮度 {}% · {mode} · {hz}{primary} · {}",
        s.level,
        if s.vdd { "虚拟屏" } else { "物理屏" }
    )
}

impl TemplateEditor {
    pub fn new(tpl: SnapshotTemplate, result: Rc<RefCell<Option<SnapshotTemplate>>>) -> Self {
        Self {
            tpl,
            selected: None,
            result,
            sheet: Sheet::new(),
            ctl: None,
        }
    }

    fn build(&mut self, hwnd: Hwnd) {
        let s = &mut self.sheet;
        let mut add = |h: Hwnd, x: i32, y: i32, w: i32, hh: i32| -> Hwnd { s.add(h, x, y, w, hh) };
        add(lbl(hwnd, 30, "名称", 20, 20, 44, 20), 20, 20, 44, 20);
        let name = ui::edit(hwnd, TE_NAME, &self.tpl.name, 68, 16, 320, 26).unwrap_or(0);
        add(name, 68, 16, 320, 26);
        add(lbl(hwnd, 31, "显示器（选中后在右侧调整）", 20, 54, 300, 20), 20, 54, 300, 20);
        let list = ui::listbox(hwnd, TE_LIST, 20, 78, 224, 330, false).unwrap_or(0);
        for sc in &self.tpl.screens {
            ui::listbox_add(list, &screen_item_text(sc));
        }
        add(list, 20, 78, 224, 330);

        grp(hwnd, 32, "选中屏设置", 256, 54, 344, 354);
        let active = chk(hwnd, TE_ACTIVE, "点亮", 270, 88, 110, 24);
        add(active, 270, 88, 110, 24);
        let primary = chk(hwnd, TE_PRIMARY, "主屏", 390, 88, 110, 24);
        add(primary, 390, 88, 110, 24);
        add(lbl(hwnd, 33, "亮度", 270, 126, 52, 20), 270, 126, 52, 20);
        let level = ui::edit(hwnd, TE_LEVEL, "", 330, 122, 60, 24).unwrap_or(0);
        add(level, 330, 122, 60, 24);
        add(lbl(hwnd, 34, "位置", 410, 126, 40, 20), 410, 126, 40, 20);
        let side = ui::combobox(hwnd, TE_SIDE, 454, 122, 90, 120).unwrap_or(0);
        ui::combobox_add(side, "右");
        ui::combobox_add(side, "左");
        add(side, 454, 122, 90, 120);
        add(lbl(hwnd, 35, "对齐", 270, 162, 52, 20), 270, 162, 52, 20);
        let align = ui::combobox(hwnd, TE_ALIGN, 330, 158, 90, 120).unwrap_or(0);
        ui::combobox_add(align, "顶");
        ui::combobox_add(align, "底");
        add(align, 330, 158, 90, 120);
        add(lbl(hwnd, 36, "宽", 270, 198, 52, 20), 270, 198, 52, 20);
        let w = ui::edit(hwnd, TE_W, "", 330, 194, 70, 24).unwrap_or(0);
        add(w, 330, 194, 70, 24);
        add(lbl(hwnd, 37, "高", 410, 198, 40, 20), 410, 198, 40, 20);
        let h = ui::edit(hwnd, TE_H, "", 460, 194, 70, 24).unwrap_or(0);
        add(h, 460, 194, 70, 24);
        add(lbl(hwnd, 38, "刷新率 Hz（0=不变）", 270, 234, 190, 20), 270, 234, 190, 20);
        let hz = ui::edit(hwnd, TE_HZ, "", 460, 230, 70, 24).unwrap_or(0);
        add(hz, 460, 230, 70, 24);
        add(
            lbl(
                hwnd,
                39,
                "物理屏：hz>0 且宽高>0 才写模式；虚拟屏按宽高+刷新率写。",
                270,
                272,
                316,
                20,
            ),
            270,
            272,
            316,
            20,
        );
        add(
            lbl(hwnd, 40, "亮灭/主屏/左右/上下/分辨率+刷新率均按本机当前拓扑执行。", 270, 300, 316, 20),
            270,
            300,
            316,
            20,
        );

        add(btn(hwnd, TE_OK, "确定", 420, 426, 82, 30), 420, 426, 82, 30);
        add(btn(hwnd, TE_CANCEL, "取消", 514, 426, 82, 30), 514, 426, 82, 30);

        self.ctl = Some(TemplateControls {
            name,
            list,
            active,
            primary,
            level,
            side,
            align,
            w,
            h,
            hz,
        });
        if !self.tpl.screens.is_empty() {
            self.selected = Some(0);
            ui::listbox_set_selected(list, 0);
            self.load_fields(0);
        }
    }

    fn load_fields(&self, idx: usize) {
        let Some(c) = self.ctl.as_ref() else { return };
        let Some(sc) = self.tpl.screens.get(idx) else { return };
        ui::checkbox_set_checked(c.active, sc.active);
        ui::checkbox_set_checked(c.primary, sc.primary);
        ui::set_text(c.level, &sc.level.to_string());
        ui::combobox_set_selected(c.side, if sc.side == Side::Left { 1 } else { 0 });
        ui::combobox_set_selected(c.align, if sc.align == Align::Bottom { 1 } else { 0 });
        ui::set_text(c.w, &sc.w.to_string());
        ui::set_text(c.h, &sc.h.to_string());
        ui::set_text(c.hz, &sc.hz.to_string());
    }

    fn apply_fields(&mut self, idx: usize) -> Result<(), String> {
        let Some(c) = self.ctl.as_ref() else {
            return Ok(());
        };
        let Some(sc) = self.tpl.screens.get_mut(idx) else {
            return Ok(());
        };
        let Some(level) = parse_range(&ui::get_text(c.level), 0, 100) else {
            return Err("亮度必须是 0-100 的整数".to_string());
        };
        let Some(w) = parse_range(&ui::get_text(c.w), 0, 10000) else {
            return Err("宽度必须是 0-10000 的整数".to_string());
        };
        let Some(h) = parse_range(&ui::get_text(c.h), 0, 10000) else {
            return Err("高度必须是 0-10000 的整数".to_string());
        };
        let Some(hz) = parse_range(&ui::get_text(c.hz), 0, 1000) else {
            return Err("刷新率必须是 0-1000 的整数（0 表示不变）".to_string());
        };
        sc.active = ui::checkbox_checked(c.active);
        sc.primary = ui::checkbox_checked(c.primary) && sc.active;
        sc.level = level as u8;
        sc.side = if ui::combobox_selected(c.side) == Some(1) {
            Side::Left
        } else {
            Side::Right
        };
        sc.align = if ui::combobox_selected(c.align) == Some(1) {
            Align::Bottom
        } else {
            Align::Top
        };
        sc.w = w as u32;
        sc.h = h as u32;
        sc.hz = hz as u32;
        Ok(())
    }

    fn on_select(&mut self, hwnd: Hwnd) {
        let Some(list) = self.ctl.as_ref().map(|c| c.list) else {
            return;
        };
        let Some(new_idx) = ui::listbox_selected(list) else {
            return;
        };
        if new_idx == self.selected.unwrap_or(usize::MAX) {
            return;
        }
        if let Some(old) = self.selected {
            if let Err(e) = self.apply_fields(old) {
                ui::message_box(hwnd, "输入不合法", &e, true);
                ui::listbox_set_selected(list, old);
                return;
            }
        }
        self.selected = Some(new_idx);
        self.load_fields(new_idx);
    }

    fn confirm(&mut self, hwnd: Hwnd) {
        if let Some(old) = self.selected {
            if let Err(e) = self.apply_fields(old) {
                ui::message_box(hwnd, "输入不合法", &e, true);
                return;
            }
        }
        let Some(c) = self.ctl.as_ref() else { return };
        let name = ui::get_text(c.name).trim().to_string();
        self.tpl.name = if name.is_empty() {
            "布局模板".to_string()
        } else {
            name.chars().take(40).collect()
        };
        if self.tpl.screens.is_empty() {
            ui::message_box(hwnd, "保存失败", "模板里没有显示器记录。", true);
            return;
        }
        mb_config::ensure_one_primary(&mut self.tpl.screens);
        *self.result.borrow_mut() = Some(self.tpl.clone());
        ui::destroy_window(hwnd);
    }
}

impl WindowHandler for TemplateEditor {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        const WM_CREATE_MSG: u32 = 0x0001;
        match msg {
            WM_CREATE_MSG => {
                self.build(hwnd);
                Some(0)
            }
            ui::WM_COMMAND => {
                let id = ui::ctrl_id(wparam);
                let code = ui::ctrl_code(wparam);
                if code == ui::BN_CLICKED && id == TE_OK {
                    self.confirm(hwnd);
                } else if code == ui::BN_CLICKED && id == TE_CANCEL {
                    ui::destroy_window(hwnd);
                } else if code == ui::LBN_SELCHANGE && id == TE_LIST {
                    self.on_select(hwnd);
                }
                Some(0)
            }
            ui::WM_CLOSE => {
                ui::destroy_window(hwnd);
                Some(0)
            }
            ui::WM_DPICHANGED_MSG => {
                self.sheet.relayout(hwnd);
                let _ = lparam;
                None
            }
            _ => None,
        }
    }
}

// ============================================================
// 定时计划编辑对话框
// ============================================================

const SE_TPL: u32 = 1;
const SE_TIME: u32 = 2;
const SE_DAY_BASE: u32 = 10; // 10..16 → 周一..周日
const SE_OK: u32 = 20;
const SE_CANCEL: u32 = 21;

struct ScheduleControls {
    tpl: Hwnd,
    time: Hwnd,
    days: [Hwnd; 7],
}

pub struct ScheduleEditor {
    schedule: SnapshotSchedule,
    templates: Vec<SnapshotTemplate>,
    result: Rc<RefCell<Option<SnapshotSchedule>>>,
    sheet: Sheet,
    ctl: Option<ScheduleControls>,
}

impl ScheduleEditor {
    pub fn new(
        schedule: SnapshotSchedule,
        templates: Vec<SnapshotTemplate>,
        result: Rc<RefCell<Option<SnapshotSchedule>>>,
    ) -> Self {
        Self {
            schedule,
            templates,
            result,
            sheet: Sheet::new(),
            ctl: None,
        }
    }

    fn build(&mut self, hwnd: Hwnd) {
        let s = &mut self.sheet;
        let mut add = |h: Hwnd, x: i32, y: i32, w: i32, hh: i32| -> Hwnd { s.add(h, x, y, w, hh) };
        grp(hwnd, 3, "定时恢复内容", 16, 14, 428, 196);
        add(lbl(hwnd, 4, "布局模板", 30, 46, 70, 20), 30, 46, 70, 20);
        let tpl = ui::combobox(hwnd, SE_TPL, 104, 42, 300, 200).unwrap_or(0);
        let mut selected = 0usize;
        for (i, t) in self.templates.iter().enumerate() {
            ui::combobox_add(tpl, &t.name);
            if t.id == self.schedule.template {
                selected = i;
            }
        }
        if !self.templates.is_empty() {
            ui::combobox_set_selected(tpl, selected);
        }
        add(tpl, 104, 42, 300, 200);
        add(lbl(hwnd, 5, "时间（HH:MM）", 30, 92, 110, 20), 30, 92, 110, 20);
        let time = ui::edit(hwnd, SE_TIME, &self.schedule.time, 150, 88, 80, 26).unwrap_or(0);
        add(time, 150, 88, 80, 26);
        let days_note = format!("星期（不选=每天，当前：{}）", days_label(&self.schedule.days));
        add(lbl(hwnd, 6, &days_note, 30, 136, 380, 20), 30, 136, 380, 20);
        let labels = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
        let mut days = [0 as Hwnd; 7];
        for (i, label) in labels.iter().enumerate() {
            let x = 30 + (i as i32) * 56;
            let h = chk(hwnd, SE_DAY_BASE + i as u32, label, x, 164, 52, 24);
            ui::checkbox_set_checked(h, self.schedule.days.contains(&((i + 1) as u8)));
            add(h, x, 164, 52, 24);
            days[i] = h;
        }
        add(btn(hwnd, SE_OK, "确定", 264, 234, 82, 30), 264, 234, 82, 30);
        add(btn(hwnd, SE_CANCEL, "取消", 358, 234, 82, 30), 358, 234, 82, 30);
        self.ctl = Some(ScheduleControls { tpl, time, days });
    }

    fn confirm(&mut self, hwnd: Hwnd) {
        let Some(c) = self.ctl.as_ref() else { return };
        let Some(idx) = ui::combobox_selected(c.tpl) else {
            ui::message_box(hwnd, "保存失败", "请先选择布局模板。", true);
            return;
        };
        let Some(tpl) = self.templates.get(idx) else {
            ui::message_box(hwnd, "保存失败", "布局模板已失效。", true);
            return;
        };
        let Some(time) = normalize_time_input(&ui::get_text(c.time)) else {
            ui::message_box(hwnd, "输入不合法", "时间格式应为 HH:MM（例如 08:30）。", true);
            return;
        };
        let mut raw_days: Vec<i64> = Vec::new();
        for (i, h) in c.days.iter().enumerate() {
            if ui::checkbox_checked(*h) {
                raw_days.push((i + 1) as i64);
            }
        }
        let days = normalize_days(raw_days);
        self.schedule.template = tpl.id.clone();
        self.schedule.time = time;
        self.schedule.days = days;
        *self.result.borrow_mut() = Some(self.schedule.clone());
        ui::destroy_window(hwnd);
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
            ui::WM_COMMAND => {
                let id = ui::ctrl_id(wparam);
                if ui::ctrl_code(wparam) == ui::BN_CLICKED && id == SE_OK {
                    self.confirm(hwnd);
                } else if ui::ctrl_code(wparam) == ui::BN_CLICKED && id == SE_CANCEL {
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
                let _ = lparam;
                None
            }
            _ => None,
        }
    }
}

// ============================================================
// 主屏交接选择框
// ============================================================

const HD_LIST: u32 = 1;
const HD_OK: u32 = 2;
const HD_CANCEL: u32 = 3;

pub struct HeirDialog {
    candidates: Vec<mb_service::monitors::HeirCandidate>,
    result: Rc<RefCell<Option<String>>>,
    sheet: Sheet,
    list: Hwnd,
}

impl HeirDialog {
    pub fn new(
        candidates: Vec<mb_service::monitors::HeirCandidate>,
        result: Rc<RefCell<Option<String>>>,
    ) -> Self {
        Self {
            candidates,
            result,
            sheet: Sheet::new(),
            list: 0,
        }
    }

    fn build(&mut self, hwnd: Hwnd) {
        let s = &mut self.sheet;
        let mut add = |h: Hwnd, x: i32, y: i32, w: i32, hh: i32| -> Hwnd { s.add(h, x, y, w, hh) };
        add(
            lbl(hwnd, 10, "断开主显示器前，请选择接任主屏的显示器：", 20, 18, 350, 22),
            20,
            18,
            350,
            22,
        );
        let list = ui::listbox(hwnd, HD_LIST, 20, 52, 360, 150, false).unwrap_or(0);
        for c in &self.candidates {
            let mut text = c.label.clone();
            if c.vdd {
                text.push_str("（虚拟屏）");
            }
            if !c.active {
                text.push_str("（未点亮）");
            }
            ui::listbox_add(list, &text);
        }
        if !self.candidates.is_empty() {
            ui::listbox_set_selected(list, 0);
        }
        add(list, 20, 52, 360, 150);
        add(btn(hwnd, HD_OK, "确定", 200, 222, 82, 30), 200, 222, 82, 30);
        add(btn(hwnd, HD_CANCEL, "取消", 294, 222, 82, 30), 294, 222, 82, 30);
        self.list = list;
    }
}

impl WindowHandler for HeirDialog {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        const WM_CREATE_MSG: u32 = 0x0001;
        match msg {
            WM_CREATE_MSG => {
                self.build(hwnd);
                Some(0)
            }
            ui::WM_COMMAND => {
                let id = ui::ctrl_id(wparam);
                if ui::ctrl_code(wparam) == ui::BN_CLICKED && id == HD_OK {
                    if let Some(idx) = ui::listbox_selected(self.list) {
                        if let Some(c) = self.candidates.get(idx) {
                            *self.result.borrow_mut() = Some(c.anchor.clone());
                        }
                    }
                    ui::destroy_window(hwnd);
                } else if ui::ctrl_code(wparam) == ui::BN_CLICKED && id == HD_CANCEL {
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
                let _ = lparam;
                None
            }
            _ => None,
        }
    }
}

// ============================================================
// 单行输入对话框（场景重命名）
// ============================================================

const IN_EDIT: u32 = 1;
const IN_OK: u32 = 2;
const IN_CANCEL: u32 = 3;

pub struct InputDialog {
    heading: String,
    initial: String,
    max_len: usize,
    result: Rc<RefCell<Option<String>>>,
    sheet: Sheet,
    edit: Hwnd,
}

impl InputDialog {
    pub fn new(
        heading: &str,
        initial: &str,
        max_len: usize,
        result: Rc<RefCell<Option<String>>>,
    ) -> Self {
        Self {
            heading: heading.to_string(),
            initial: initial.to_string(),
            max_len,
            result,
            sheet: Sheet::new(),
            edit: 0,
        }
    }

    fn build(&mut self, hwnd: Hwnd) {
        let s = &mut self.sheet;
        let mut add = |h: Hwnd, x: i32, y: i32, w: i32, hh: i32| -> Hwnd { s.add(h, x, y, w, hh) };
        add(lbl(hwnd, 10, &self.heading, 20, 18, 320, 20), 20, 18, 320, 20);
        let edit = ui::edit(hwnd, IN_EDIT, &self.initial, 20, 44, 320, 26).unwrap_or(0);
        ui::set_focus(edit);
        add(edit, 20, 44, 320, 26);
        add(btn(hwnd, IN_OK, "确定", 166, 90, 82, 30), 166, 90, 82, 30);
        add(btn(hwnd, IN_CANCEL, "取消", 258, 90, 82, 30), 258, 90, 82, 30);
        self.edit = edit;
    }

    fn confirm(&mut self, hwnd: Hwnd) {
        let text = ui::get_text(self.edit).trim().to_string();
        if text.is_empty() {
            ui::message_box(hwnd, "输入不合法", "名称不能为空。", true);
            return;
        }
        let limited: String = text.chars().take(self.max_len).collect();
        *self.result.borrow_mut() = Some(limited);
        ui::destroy_window(hwnd);
    }
}

impl WindowHandler for InputDialog {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        const WM_CREATE_MSG: u32 = 0x0001;
        match msg {
            WM_CREATE_MSG => {
                self.build(hwnd);
                Some(0)
            }
            ui::WM_COMMAND => {
                let id = ui::ctrl_id(wparam);
                if ui::ctrl_code(wparam) == ui::BN_CLICKED && id == IN_OK {
                    self.confirm(hwnd);
                } else if ui::ctrl_code(wparam) == ui::BN_CLICKED && id == IN_CANCEL {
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
                let _ = lparam;
                None
            }
            _ => None,
        }
    }
}


