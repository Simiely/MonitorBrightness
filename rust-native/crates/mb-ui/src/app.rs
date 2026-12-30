//! 主窗口「场景台」：场景簿 + 合成屏列表 + 亮度与熄屏 + 定时恢复 + 托盘。

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use mb_config::{Config, ConfigStore, RuntimeCache};
use mb_domain::{SnapshotSchedule, SnapshotTemplate, APP_TITLE, APP_VERSION};
use mb_platform::autostart;
use mb_platform::single_instance::SingleInstance;
use mb_platform::task_scheduler::describe_status;
use mb_platform::ui::{self, Hwnd, MenuEntry, NativeTray, WindowHandler};
use mb_service::monitors::{self, LiveScreen, MonitorRow};
use mb_service::snapshot;

use crate::dialogs::{
    HeirDialog, InputDialog, ScheduleEditor, SettingsDialog, Sheet, TemplateEditor,
};
use crate::ops::{self, Op, OpOutcome, RestoreSnapshot};
use crate::present;

// ---- 控件 id ---------------------------------------------------------------

const ID_STATUS: u32 = 100;
const ID_LIST_TPL: u32 = 101;
const ID_BTN_CAPTURE: u32 = 102;
const ID_BTN_TPL_MORE: u32 = 103;
const ID_CANVAS_TITLE: u32 = 104;
const ID_CANVAS_SUB: u32 = 105;
const ID_BTN_QUICK: u32 = 106;
const ID_DIFF_TEXT: u32 = 107;
const ID_BTN_RESTORE_SCENE: u32 = 108;
const ID_BTN_STORE_SCENE: u32 = 109;
const ID_LIST_MON: u32 = 110;
const ID_VERDICT: u32 = 111;
const ID_BTN_REFRESH: u32 = 112;
const ID_SEL_HINT: u32 = 113;
const ID_BRIGHT_VAL: u32 = 114;
const ID_TRACK_BRIGHT: u32 = 115;
const ID_PRESET_BASE: u32 = 120;
const ID_BTN_OFF_SEL: u32 = 130;
const ID_BTN_ON_SEL: u32 = 131;
const ID_BTN_OFF_ALL: u32 = 132;
const ID_BTN_ON_ALL: u32 = 133;
const ID_RESTORE_HINT: u32 = 134;
const ID_BTN_CANCEL_RESTORE: u32 = 135;
const ID_CHK_PLAN: u32 = 140;
const ID_NEXT_LINE: u32 = 141;
const ID_LIST_PLAN: u32 = 142;
const ID_BTN_PLAN_NEW: u32 = 143;
const ID_BTN_PLAN_RUN: u32 = 144;
const ID_BTN_PLAN_EDIT: u32 = 145;
const ID_BTN_PLAN_DEL: u32 = 146;
const ID_BTN_SETTINGS: u32 = 150;
const ID_BTN_HELP: u32 = 151;
const ID_BTN_UPDATE: u32 = 152;
const ID_BRAND: u32 = 153;
const ID_SIDE_TITLE: u32 = 154;
const ID_PLAN_TASK_HINT: u32 = 155;

const TIMER_COUNTDOWN: usize = 1;
/// 窗口就绪后的首次初始化（建托盘、渲染、触发启动自检）。
const WM_APP_INIT: u32 = ui::WM_APP_BASE + 20;
const WM_LBUTTONUP_EVT: usize = 0x0202;

const WINDOW_W: i32 = 980;
const WINDOW_H: i32 = 712;

/// 后台操作完成后要走的收尾分支。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tag {
    Refresh,
    SetLevel,
    ScreenOff,
    ScreenOn,
    ApplyTemplate,
    RestoreLayout,
    RestoreBrightness,
    CaptureNew,
    CaptureStore,
    SyncTasks {
        revert_enabled: Option<bool>,
    },
    StartupSync,
    PlanStatus,
}

struct RestoreState {
    left: u8,
    label: &'static str,
    snap: RestoreSnapshot,
}

#[derive(Default)]
struct Controls {
    status: Hwnd,
    list_tpl: Hwnd,
    canvas_title: Hwnd,
    canvas_sub: Hwnd,
    btn_quick: Hwnd,
    diff_text: Hwnd,
    btn_restore_scene: Hwnd,
    btn_store_scene: Hwnd,
    list_mon: Hwnd,
    verdict: Hwnd,
    sel_hint: Hwnd,
    bright_val: Hwnd,
    track_bright: Hwnd,
    presets: Vec<Hwnd>,
    restore_hint: Hwnd,
    btn_cancel_restore: Hwnd,
    chk_plan: Hwnd,
    next_line: Hwnd,
    list_plan: Hwnd,
    side_title: Hwnd,
}

pub struct App {
    hwnd: Hwnd,
    store: ConfigStore,
    cfg: Config,
    cache: RuntimeCache,
    tray: Option<NativeTray>,
    monitors: Vec<MonitorRow>,
    live: Vec<LiveScreen>,
    verdict: (String, String),
    selected_tpl: Option<usize>,
    selected_plan: Option<usize>,
    plan_status: BTreeMap<String, String>,
    status_loaded: bool,
    statuses_loaded: bool,
    startup_synced: bool,
    busy: bool,
    pending: Option<(Op, Tag)>,
    tag: Option<Tag>,
    slot: Arc<Mutex<Option<OpOutcome>>>,
    restore: Option<RestoreState>,
    ctl: Controls,
    sheet: Sheet,
    started_hidden: bool,
}

fn mk(h: Result<Hwnd, String>) -> Hwnd {
    h.unwrap_or(0)
}

pub fn run() -> i32 {
    let instance = match SingleInstance::acquire_default() {
        Ok(i) => i,
        Err(e) => {
            ui::message_box(0, APP_TITLE, &format!("单实例检查失败：{e}"), true);
            return 1;
        }
    };
    if !instance.is_primary() {
        ui::activate_existing(APP_TITLE);
        return 0;
    }
    let store = ConfigStore::default_store();
    let loaded = store.load();
    if !loaded.warning.is_empty() {
        ui::message_box(0, APP_TITLE, &loaded.warning, true);
    }
    let mut cfg = loaded.config;
    if cfg.presets.is_empty() {
        cfg.presets = vec![0, 75, 100];
    }
    let hidden = std::env::args().any(|a| a == "--minimized");
    let app = App::new(store, cfg, loaded.cache, hidden);
    let hwnd = match ui::create_main_window(APP_TITLE, WINDOW_W, WINDOW_H, Box::new(app)) {
        Ok(h) => h,
        Err(e) => {
            ui::message_box(0, APP_TITLE, &e, true);
            return 1;
        }
    };
    ui::post_message(hwnd, WM_APP_INIT, 0, 0);
    if !hidden {
        ui::show_window(hwnd);
    }
    ui::run_message_loop()
}

impl App {
    fn new(store: ConfigStore, cfg: Config, cache: RuntimeCache, started_hidden: bool) -> Self {
        let selected_tpl = if cfg.snapshot_templates.is_empty() {
            None
        } else {
            Some(0)
        };
        let selected_plan = if cfg.snapshot_schedules.is_empty() {
            None
        } else {
            Some(0)
        };
        // 首窗之前不做任何硬件/COM 读取，屏幕状态由后台 Refresh 填充
        let verdict = (String::new(), String::new());
        Self {
            hwnd: 0,
            store,
            cfg,
            cache,
            tray: None,
            monitors: Vec::new(),
            live: Vec::new(),
            verdict,
            selected_tpl,
            selected_plan,
            plan_status: BTreeMap::new(),
            status_loaded: false,
            statuses_loaded: false,
            startup_synced: false,
            busy: false,
            pending: None,
            tag: None,
            slot: Arc::new(Mutex::new(None)),
            restore: None,
            ctl: Controls::default(),
            sheet: Sheet::new(),
            started_hidden,
        }
    }

    // ---- 构建界面 -----------------------------------------------------------

    fn add(&mut self, h: Result<Hwnd, String>, x: i32, y: i32, w: i32, hh: i32) -> Hwnd {
        let hwnd = mk(h);
        self.sheet.add(hwnd, x, y, w, hh);
        hwnd
    }

    fn build(&mut self, hwnd: Hwnd) {
        self.hwnd = hwnd;
        // 顶栏
        let _ = ui::label(hwnd, ID_BRAND, "场景台 · 原生 Win32 · 选中场景，再调亮度与熄屏", 16, 14, 420, 22).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_SETTINGS, "设置", 748, 10, 68, 28).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_HELP, "说明", 822, 10, 68, 28).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_UPDATE, "更新", 896, 10, 68, 28).unwrap_or(0);

        // 左栏：场景簿
        let side_title = self.add(ui::label(hwnd, ID_SIDE_TITLE, "场景簿", 16, 52, 240, 22), 16, 52, 240, 22);
        let list_tpl = self.add(ui::listbox(hwnd, ID_LIST_TPL, 16, 78, 240, 520, false), 16, 78, 240, 520);
        let _ = ui::button(hwnd, ID_BTN_CAPTURE, "抓取当前", 16, 606, 114, 30).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_TPL_MORE, "更多 ▾", 138, 606, 118, 30).unwrap_or(0);

        // 右栏：场景舞台头部
        let canvas_title = self.add(ui::label(hwnd, ID_CANVAS_TITLE, "未选择场景", 272, 56, 420, 24), 272, 56, 420, 24);
        let canvas_sub = self.add(ui::label(hwnd, ID_CANVAS_SUB, "", 272, 82, 470, 20), 272, 82, 470, 20);
        let btn_quick = self.add(ui::button(hwnd, ID_BTN_QUICK, "调整当前场景", 828, 62, 136, 32), 828, 62, 136, 32);

        // 偏离提示行
        let diff_text = self.add(ui::label(hwnd, ID_DIFF_TEXT, "", 272, 112, 420, 22), 272, 112, 420, 22);
        let btn_restore_scene = self.add(ui::button(hwnd, ID_BTN_RESTORE_SCENE, "还原场景", 700, 106, 112, 28), 700, 106, 112, 28);
        let btn_store_scene = self.add(ui::button(hwnd, ID_BTN_STORE_SCENE, "存入场景", 820, 106, 144, 28), 820, 106, 144, 28);

        // 显示器舞台
        let _ = ui::groupbox(hwnd, 160, "显示器舞台（列表可 Ctrl/Shift 多选，选中后再调亮度或熄屏）", 272, 144, 692, 148).unwrap_or(0);
        let list_mon = self.add(ui::listbox(hwnd, ID_LIST_MON, 286, 168, 430, 100, true), 286, 168, 430, 100);
        let verdict = self.add(ui::label(hwnd, ID_VERDICT, "正在读取显示器状态…", 728, 168, 224, 64), 728, 168, 224, 64);
        let _ = ui::button(hwnd, ID_BTN_REFRESH, "刷新状态", 850, 254, 102, 28).unwrap_or(0);

        // 亮度与熄屏
        let _ = ui::groupbox(hwnd, 161, "亮度与熄屏", 272, 300, 692, 132).unwrap_or(0);
        let sel_hint = self.add(ui::label(hwnd, ID_SEL_HINT, "未选中任何显示器 — 点击上方列表选择", 286, 324, 440, 20), 286, 324, 440, 20);
        let bright_val = self.add(ui::label(hwnd, ID_BRIGHT_VAL, "—", 286, 350, 70, 32), 286, 350, 70, 32);
        let track_bright = self.add(ui::trackbar(hwnd, ID_TRACK_BRIGHT, 360, 350, 330, 32, 0, 100), 360, 350, 330, 32);
        let mut presets = Vec::new();
        for i in 0..3 {
            let x = 734 + (i as i32) * 72;
            let text = format!(
                "{}%",
                self.cfg.presets.get(i).copied().unwrap_or([0, 75, 100][i])
            );
            let b = self.add(ui::button(hwnd, ID_PRESET_BASE + i as u32, &text, x, 352, 68, 28), x, 352, 68, 28);
            presets.push(b);
        }
        let _ = ui::button(hwnd, ID_BTN_OFF_SEL, "熄灭所选", 286, 392, 94, 28).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_ON_SEL, "点亮所选", 386, 392, 94, 28).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_OFF_ALL, "整组熄灭", 492, 392, 90, 28).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_ON_ALL, "整组点亮", 588, 392, 90, 28).unwrap_or(0);
        let restore_hint = self.add(ui::label(hwnd, ID_RESTORE_HINT, "", 688, 398, 198, 20), 688, 398, 198, 20);
        let btn_cancel_restore = self.add(ui::button(hwnd, ID_BTN_CANCEL_RESTORE, "取消", 892, 392, 72, 28), 892, 392, 72, 28);
        ui::enable_window(btn_cancel_restore, false);

        // 定时恢复
        let _ = ui::groupbox(hwnd, 162, "定时恢复（到点由系统计划任务直接执行，程序退出后仍生效）", 272, 440, 692, 224).unwrap_or(0);
        let chk_plan = self.add(ui::checkbox(hwnd, ID_CHK_PLAN, "启用定时恢复", 286, 464, 200, 24), 286, 464, 200, 24);
        ui::checkbox_set_checked(chk_plan, self.cfg.enabled);
        let next_line = self.add(ui::label(hwnd, ID_NEXT_LINE, "", 286, 492, 664, 20), 286, 492, 664, 20);
        let list_plan = self.add(ui::listbox(hwnd, ID_LIST_PLAN, 286, 516, 664, 94, false), 286, 516, 664, 94);
        let _ = ui::button(hwnd, ID_BTN_PLAN_NEW, "新建计划", 286, 620, 90, 28).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_PLAN_RUN, "立即执行", 384, 620, 90, 28).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_PLAN_EDIT, "编辑", 482, 620, 72, 28).unwrap_or(0);
        let _ = ui::button(hwnd, ID_BTN_PLAN_DEL, "删除", 562, 620, 72, 28).unwrap_or(0);
        let _ = ui::label(hwnd, ID_PLAN_TASK_HINT, "任务名：MonitorBrightness_Snapshot_<计划id>", 650, 626, 316, 20).unwrap_or(0);

        // 状态栏
        let status = self.add(ui::label(hwnd, ID_STATUS, "就绪", 16, 678, 620, 20), 16, 678, 620, 20);
        let _ = ui::label(hwnd, 156, &format!("v{APP_VERSION} · 原生 Win32 · 无 Python / WebView"), 644, 678, 320, 20).unwrap_or(0);

        self.ctl = Controls {
            status,
            list_tpl,
            canvas_title,
            canvas_sub,
            btn_quick,
            diff_text,
            btn_restore_scene,
            btn_store_scene,
            list_mon,
            verdict,
            sel_hint,
            bright_val,
            track_bright,
            presets,
            restore_hint,
            btn_cancel_restore,
            chk_plan,
            next_line,
            list_plan,
            side_title,
        };
    }

    // ---- 启动初始化 ---------------------------------------------------------

    fn on_started(&mut self) {
        self.render_templates();
        self.render_canvas();
        self.render_plans();
        self.render_presets();
        self.update_tray();
        self.set_status("就绪 · 正在读取显示器与计划任务…");
        if self.started_hidden && self.tray.is_none() {
            // 没有托盘可驻留时，仍然显示主窗口，避免用户找不到程序
            ui::show_window(self.hwnd);
        }
        self.dispatch(Op::Refresh, Tag::Refresh);
    }

    // ---- 后台派发与收尾 -----------------------------------------------------

    fn dispatch(&mut self, op: Op, tag: Tag) {
        if self.busy {
            // 忙时排队只留最后一次
            self.pending = Some((op, tag));
            return;
        }
        self.busy = true;
        self.tag = Some(tag);
        let cfg = self.cfg.clone();
        let slot = Arc::clone(&self.slot);
        let hwnd = self.hwnd;
        std::thread::spawn(move || {
            let out = ops::run_op(op, &cfg);
            if let Ok(mut g) = slot.lock() {
                *g = Some(out);
            }
            ui::post_message(hwnd, ui::WM_APP_OP_DONE, 0, 0);
        });
    }

    fn on_op_done(&mut self) {
        let out = self.slot.lock().ok().and_then(|mut g| g.take());
        let tag = self.tag.take();
        self.busy = false;
        if let Some(out) = out {
            self.handle_outcome(tag, out);
        }
        if let Some((op, tag)) = self.pending.take() {
            self.dispatch(op, tag);
        }
    }

    fn handle_outcome(&mut self, tag: Option<Tag>, out: OpOutcome) {
        let OpOutcome {
            message,
            errors,
            monitors,
            live,
            verdict,
            captured,
            new_positions,
            restore,
            tasks,
            plan_status,
            needs_refresh,
        } = out;
        if let Some(m) = monitors {
            self.monitors = m;
        }
        if let Some(l) = live {
            self.live = l;
        }
        if let Some(v) = verdict {
            self.verdict = v;
        }
        if let Some(pos) = new_positions {
            self.cfg.monitor_positions = pos;
            self.save_cfg();
        }
        let mut popup_errors = true;
        match tag {
            Some(Tag::Refresh) => {
                self.render_monitors();
                self.render_canvas();
                self.update_tray();
                if !message.is_empty() {
                    self.set_status(&message);
                }
                if !self.startup_synced {
                    self.startup_synced = true;
                    self.dispatch(Op::StartupSync { cfg: self.cfg.clone() }, Tag::StartupSync);
                } else if !self.status_loaded {
                    self.status_loaded = true;
                    self.dispatch(Op::PlanStatus, Tag::PlanStatus);
                }
            }
            Some(Tag::SetLevel) => {
                if !message.is_empty() {
                    self.set_status(&message);
                }
                if errors.is_empty() {
                    if let Some(snap) = restore {
                        self.start_restore(snap);
                    }
                }
            }
            Some(Tag::ScreenOff) | Some(Tag::ScreenOn) => {
                if !message.is_empty() {
                    self.set_status(&message);
                }
                if errors.is_empty() {
                    if let Some(snap) = restore {
                        self.start_restore(snap);
                    }
                }
            }
            Some(Tag::ApplyTemplate) => {
                if !message.is_empty() {
                    self.set_status(&message);
                }
                if errors.is_empty() {
                    if let Some(snap) = restore {
                        self.start_restore(snap);
                    }
                }
            }
            Some(Tag::RestoreLayout) | Some(Tag::RestoreBrightness) => {
                self.set_status(if errors.is_empty() {
                    if tag == Some(Tag::RestoreLayout) {
                        "倒计时结束，已恢复原布局与亮度"
                    } else {
                        "倒计时结束，已恢复原亮度"
                    }
                } else {
                    "恢复完成，但有失败项"
                });
            }
            Some(Tag::CaptureNew) => {
                if let Some(tpl) = captured {
                    let name = unique_template_name(&self.cfg.snapshot_templates, "抓取的布局");
                    let id = snapshot::new_template_id(&self.cfg.snapshot_templates);
                    self.cfg.snapshot_templates.push(SnapshotTemplate {
                        id,
                        name: name.clone(),
                        screens: tpl.screens,
                    });
                    self.selected_tpl = Some(self.cfg.snapshot_templates.len() - 1);
                    self.save_cfg();
                    self.render_templates();
                    self.render_canvas();
                    self.set_status(&format!("已抓取当前布局为场景「{name}」"));
                    self.sync_tasks(false, None);
                } else {
                    self.set_status("抓取布局失败");
                }
            }
            Some(Tag::CaptureStore) => {
                if let Some(tpl) = captured {
                    if let Some(idx) = self.selected_tpl {
                        if let Some(slot) = self.cfg.snapshot_templates.get_mut(idx) {
                            slot.screens = tpl.screens;
                            let name = slot.name.clone();
                            self.save_cfg();
                            self.render_templates();
                            self.render_canvas();
                            self.set_status(&format!("当前画面已存入场景「{name}」"));
                            self.sync_tasks(false, None);
                        }
                    }
                } else {
                    self.set_status("读取当前布局失败");
                }
            }
            Some(Tag::SyncTasks { revert_enabled }) => {
                popup_errors = false;
                let ok = tasks.as_ref().map(|t| t.0).unwrap_or(false);
                if ok {
                    self.set_status(&message);
                    self.render_plans();
                    self.dispatch(Op::PlanStatus, Tag::PlanStatus);
                } else {
                    if let Some(prev) = revert_enabled {
                        self.cfg.enabled = prev;
                        ui::checkbox_set_checked(self.ctl.chk_plan, prev);
                        self.save_cfg();
                    }
                    let detail = if errors.is_empty() {
                        message.clone()
                    } else {
                        errors.join("\n")
                    };
                    self.set_status("计划任务写入失败");
                    ui::message_box(self.hwnd, "计划任务写入失败", &detail, true);
                }
            }
            Some(Tag::StartupSync) => {
                popup_errors = false;
                if !message.is_empty() {
                    let text = message.trim_start_matches("SKIP ").to_string();
                    self.set_status(&format!("启动自检：{text}"));
                }
                self.render_plans();
                self.status_loaded = true;
                self.dispatch(Op::PlanStatus, Tag::PlanStatus);
            }
            Some(Tag::PlanStatus) => {
                popup_errors = false;
                self.statuses_loaded = true;
                if let Some(entries) = plan_status {
                    self.plan_status = present::plan_status_texts(&entries);
                }
                self.render_plans();
            }
            None => {
                if !message.is_empty() {
                    self.set_status(&message);
                }
            }
        }
        if popup_errors && !errors.is_empty() {
            ui::message_box(self.hwnd, "操作提示", &errors.join("\n"), true);
        }
        if needs_refresh {
            self.dispatch(Op::Refresh, Tag::Refresh);
        }
    }

    fn save_cfg(&mut self) {
        if let Err(e) = self.store.save(&self.cfg, &self.cache) {
            ui::message_box(self.hwnd, "保存配置失败", &e, true);
        }
    }

    fn set_status(&self, text: &str) {
        ui::set_text(self.ctl.status, text);
    }

    // ---- 渲染 ---------------------------------------------------------------

    fn render_templates(&mut self) {
        let list = self.ctl.list_tpl;
        ui::listbox_clear(list);
        for tpl in &self.cfg.snapshot_templates {
            ui::listbox_add(list, &present::template_row(tpl));
        }
        if let Some(idx) = self.selected_tpl {
            if idx < self.cfg.snapshot_templates.len() {
                ui::listbox_set_selected(list, idx);
            } else {
                self.selected_tpl = None;
            }
        }
        ui::set_text(
            self.ctl.side_title,
            &format!("场景簿（{} 个）", self.cfg.snapshot_templates.len()),
        );
    }

    fn render_canvas(&mut self) {
        let tpl = self
            .selected_tpl
            .and_then(|i| self.cfg.snapshot_templates.get(i))
            .cloned();
        match tpl {
            None => {
                ui::set_text(self.ctl.canvas_title, "未选择场景");
                ui::set_text(self.ctl.canvas_sub, "点左下角「抓取当前」保存第一份场景");
                ui::set_text(self.ctl.diff_text, "");
                ui::enable_window(self.ctl.btn_quick, false);
                ui::enable_window(self.ctl.btn_restore_scene, false);
                ui::enable_window(self.ctl.btn_store_scene, false);
            }
            Some(t) => {
                ui::set_text(self.ctl.canvas_title, &t.name);
                ui::set_text(self.ctl.canvas_sub, &present::template_summary(&t));
                ui::enable_window(self.ctl.btn_quick, true);
                let matched = if self.live.is_empty() {
                    true
                } else {
                    present::template_matches(&t, &self.live)
                };
                if matched {
                    ui::set_text(
                        self.ctl.diff_text,
                        &format!("当前画面与场景「{}」一致", t.name),
                    );
                    ui::enable_window(self.ctl.btn_restore_scene, false);
                    ui::enable_window(self.ctl.btn_store_scene, false);
                } else {
                    ui::set_text(
                        self.ctl.diff_text,
                        &format!("当前画面与场景「{}」不同 — 可还原画面，或把当前状态存入场景", t.name),
                    );
                    ui::enable_window(self.ctl.btn_restore_scene, true);
                    ui::enable_window(self.ctl.btn_store_scene, true);
                }
            }
        }
    }

    fn render_monitors(&mut self) {
        let prev_sel = ui::listbox_selected_items(self.ctl.list_mon);
        ui::listbox_clear(self.ctl.list_mon);
        for m in &self.monitors {
            ui::listbox_add(self.ctl.list_mon, &present::monitor_row(m));
        }
        let valid: Vec<usize> = prev_sel
            .into_iter()
            .filter(|i| *i < self.monitors.len())
            .collect();
        let sel = if valid.is_empty() && !self.monitors.is_empty() {
            // 默认全选，和「作用于已选 N 台」一致
            (0..self.monitors.len()).collect::<Vec<usize>>()
        } else {
            valid
        };
        if !sel.is_empty() {
            ui::listbox_set_multi_selection(self.ctl.list_mon, &sel);
        }
        let verdict_text = if self.verdict.0.is_empty() {
            "正在读取显示器状态…".to_string()
        } else if self.verdict.1.is_empty() {
            self.verdict.0.clone()
        } else {
            format!("{}\r\n{}", self.verdict.0, self.verdict.1)
        };
        ui::set_text(self.ctl.verdict, &verdict_text);
        self.render_selection();
    }

    fn selected_indices(&self) -> Vec<u32> {
        ui::listbox_selected_items(self.ctl.list_mon)
            .into_iter()
            .filter_map(|i| self.monitors.get(i).map(|m| m.index))
            .collect()
    }

    fn render_selection(&mut self) {
        let selected = ui::listbox_selected_items(self.ctl.list_mon);
        if selected.is_empty() {
            ui::set_text(
                self.ctl.sel_hint,
                "未选中任何显示器 — 点击上方列表选择（Ctrl/Shift 多选）",
            );
            ui::set_text(self.ctl.bright_val, "—");
            return;
        }
        let names: Vec<String> = selected
            .iter()
            .filter_map(|i| self.monitors.get(*i))
            .map(|m| present::monitor_short_name(&m.label))
            .collect();
        ui::set_text(
            self.ctl.sel_hint,
            &format!("作用于已选 {} 台：{}", names.len(), names.join("、")),
        );
        let level = selected
            .iter()
            .filter_map(|i| self.monitors.get(*i))
            .find_map(|m| m.brightness);
        match level {
            Some(lv) => {
                ui::trackbar_set_pos(self.ctl.track_bright, lv as i32);
                ui::set_text(self.ctl.bright_val, &format!("{lv}%"));
            }
            None => {
                ui::set_text(self.ctl.bright_val, "未知");
            }
        }
    }

    fn render_presets(&self) {
        for (i, hwnd) in self.ctl.presets.iter().enumerate() {
            let fallback = [0u8, 75, 100][i];
            let p = self.cfg.presets.get(i).copied().unwrap_or(fallback);
            ui::set_text(*hwnd, &format!("{p}%"));
            ui::enable_window(*hwnd, i < self.cfg.presets.len());
        }
    }

    fn render_plans(&mut self) {
        ui::checkbox_set_checked(self.ctl.chk_plan, self.cfg.enabled);
        let list = self.ctl.list_plan;
        ui::listbox_clear(list);
        for sch in &self.cfg.snapshot_schedules {
            let tpl_name = self
                .cfg
                .snapshot_templates
                .iter()
                .find(|t| t.id == sch.template)
                .map(|t| t.name.as_str());
            let status_text: String = match self.plan_status.get(&sch.id) {
                Some(s) => s.clone(),
                None if self.statuses_loaded => describe_status(None),
                None => "状态读取中".to_string(),
            };
            ui::listbox_add(list, &present::plan_row(sch, tpl_name, Some(&status_text)));
        }
        if let Some(idx) = self.selected_plan {
            if idx < self.cfg.snapshot_schedules.len() {
                ui::listbox_set_selected(list, idx);
            } else {
                self.selected_plan = None;
            }
        }
        let now = mb_platform::local_now().minute_of_day();
        ui::set_text(self.ctl.next_line, &present::next_plan_line(&self.cfg, now));
    }

    // ---- 托盘 ---------------------------------------------------------------

    fn update_tray(&mut self) {
        let tooltip = present::tray_tooltip(&self.verdict.0, &self.monitors);
        if self.cfg.tray_enabled {
            if let Some(t) = self.tray.as_mut() {
                t.update_tooltip(&tooltip);
            } else {
                match NativeTray::add(self.hwnd, &tooltip) {
                    Ok(t) => self.tray = Some(t),
                    Err(e) => self.set_status(&format!("托盘图标创建失败：{e}")),
                }
            }
        } else if let Some(mut t) = self.tray.take() {
            t.remove();
        }
    }

    fn on_tray_callback(&mut self, lparam: isize) {
        let ev = lparam as usize;
        if ev == WM_LBUTTONUP_EVT || ev == ui::WM_LBUTTONDBLCLK_EVT {
            ui::show_window(self.hwnd);
        } else if ev == ui::WM_RBUTTONUP_EVT || ev == ui::WM_CONTEXTMENU_EVT {
            let plan_label = if self.cfg.enabled {
                "停用定时恢复"
            } else {
                "启用定时恢复"
            };
            let items = [
                MenuEntry::Item(1, "显示主窗口".to_string()),
                MenuEntry::Separator,
                MenuEntry::Item(2, "整组熄灭".to_string()),
                MenuEntry::Item(3, "整组点亮".to_string()),
                MenuEntry::Separator,
                MenuEntry::Item(4, plan_label.to_string()),
                MenuEntry::Separator,
                MenuEntry::Item(5, "退出".to_string()),
            ];
            match ui::popup_menu(self.hwnd, &items) {
                1 => ui::show_window(self.hwnd),
                2 => {
                    let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                    self.request_off(all);
                }
                3 => {
                    let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                    self.screen_on(all);
                }
                4 => {
                    let on = !self.cfg.enabled;
                    self.toggle_plan_enabled(on);
                }
                5 => {
                    ui::destroy_window(self.hwnd);
                }
                _ => {}
            }
        }
    }

    // ---- 倒计时恢复 ---------------------------------------------------------

    fn start_restore(&mut self, snap: RestoreSnapshot) {
        if self.cfg.restore_seconds == 0 {
            return;
        }
        self.cancel_restore(false);
        let label = match &snap {
            RestoreSnapshot::Brightness(_) => "亮度",
            RestoreSnapshot::Layout(_) => "布局",
        };
        self.restore = Some(RestoreState {
            left: self.cfg.restore_seconds,
            label,
            snap,
        });
        ui::set_timer(self.hwnd, TIMER_COUNTDOWN, 1000);
        self.render_restore_hint();
    }

    fn render_restore_hint(&self) {
        if let Some(r) = self.restore.as_ref() {
            ui::set_text(
                self.ctl.restore_hint,
                &format!("{} 秒后自动还原原{}", r.left, r.label),
            );
            ui::enable_window(self.ctl.btn_cancel_restore, true);
        } else {
            ui::set_text(self.ctl.restore_hint, "");
            ui::enable_window(self.ctl.btn_cancel_restore, false);
        }
    }

    fn cancel_restore(&mut self, notify: bool) {
        if self.restore.take().is_some() {
            ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
            self.render_restore_hint();
            if notify {
                self.set_status("已取消倒计时恢复，保留当前设置");
            }
        }
    }

    fn on_countdown_tick(&mut self) {
        let Some(r) = self.restore.as_mut() else {
            ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
            return;
        };
        if r.left > 1 {
            r.left -= 1;
            let left = r.left;
            let label = r.label;
            ui::set_text(
                self.ctl.restore_hint,
                &format!("{left} 秒后自动还原原{label}"),
            );
            return;
        }
        let Some(done) = self.restore.take() else {
            return;
        };
        ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
        self.render_restore_hint();
        match done.snap {
            RestoreSnapshot::Brightness(levels) => {
                self.dispatch(Op::RestoreBrightness { levels }, Tag::RestoreBrightness);
            }
            RestoreSnapshot::Layout(tpl) => {
                self.dispatch(Op::RestoreLayout { template: tpl }, Tag::RestoreLayout);
            }
        }
    }

    // ---- 动作 ---------------------------------------------------------------

    fn apply_level(&mut self, level: u8) {
        let indices = self.selected_indices();
        if indices.is_empty() {
            self.set_status("请先在上方列表选中显示器");
            return;
        }
        let level = level.min(100);
        self.dispatch(Op::SetLevel { indices, level }, Tag::SetLevel);
    }

    fn screen_on(&mut self, indices: Vec<u32>) {
        if indices.is_empty() {
            self.set_status("没有可点亮的显示器");
            return;
        }
        self.dispatch(Op::ScreenOn { indices }, Tag::ScreenOn);
    }

    fn request_off(&mut self, indices: Vec<u32>) {
        if indices.is_empty() {
            self.set_status("请先在上方列表选中显示器");
            return;
        }
        let primary_in = indices
            .iter()
            .any(|i| self.monitors.iter().any(|m| m.index == *i && m.primary));
        let mut heir: Option<String> = None;
        if primary_in {
            let off_anchors: Vec<String> = monitors::target_anchors(&indices).into_values().collect();
            let cands = monitors::heir_candidates(&off_anchors);
            if cands.is_empty() {
                // 整组全熄：没有接班候选也允许
                self.dispatch(Op::ScreenOff { indices, heir: None }, Tag::ScreenOff);
                return;
            }
            let result = Rc::new(RefCell::new(None));
            let dlg_handler = HeirDialog::new(cands, Rc::clone(&result));
            if let Ok(dlg) = ui::create_dialog_window(self.hwnd, "选择接任主屏", 400, 272, Box::new(dlg_handler)) {
                ui::run_modal(self.hwnd, dlg);
            }
            let chosen = result.borrow_mut().take();
            let Some(chosen) = chosen else {
                return;
            };
            heir = Some(chosen);
        }
        self.dispatch(Op::ScreenOff { indices, heir }, Tag::ScreenOff);
    }

    fn execute_template(&mut self, idx: usize, with_restore: bool) {
        let Some(tpl) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        self.dispatch(
            Op::ApplyTemplate {
                template: tpl,
                capture_before: with_restore,
            },
            Tag::ApplyTemplate,
        );
    }

    fn sync_tasks(&mut self, allow_disable: bool, revert_enabled: Option<bool>) {
        let cfg = self.cfg.clone();
        let enabled = self.cfg.enabled;
        self.dispatch(
            Op::SyncTasks {
                cfg,
                enabled,
                allow_disable,
            },
            Tag::SyncTasks { revert_enabled },
        );
    }

    fn toggle_plan_enabled(&mut self, on: bool) {
        let prev = self.cfg.enabled;
        self.cfg.enabled = on;
        self.save_cfg();
        self.render_plans();
        self.sync_tasks(!on, if on { Some(prev) } else { None });
    }

    // ---- 场景簿动作 ---------------------------------------------------------

    fn open_template_editor(&mut self) {
        let Some(idx) = self.selected_tpl else {
            self.set_status("先在场景簿里选择一个场景");
            return;
        };
        let Some(tpl) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        let result = Rc::new(RefCell::new(None));
        let handler = TemplateEditor::new(tpl, Rc::clone(&result));
        if let Ok(dlg) = ui::create_dialog_window(self.hwnd, "调整当前场景", 612, 470, Box::new(handler)) {
            ui::run_modal(self.hwnd, dlg);
        }
        let taken = result.borrow_mut().take();
        if let Some(edited) = taken {
            if let Some(slot) = self.cfg.snapshot_templates.get_mut(idx) {
                let id = slot.id.clone();
                *slot = edited;
                slot.id = id;
                let name = slot.name.clone();
                self.save_cfg();
                self.render_templates();
                self.render_canvas();
                self.set_status(&format!("场景「{name}」已保存"));
                self.sync_tasks(false, None);
            }
        }
    }

    fn rename_template(&mut self) {
        let Some(idx) = self.selected_tpl else {
            return;
        };
        let Some(cur) = self.cfg.snapshot_templates.get(idx).map(|t| t.name.clone()) else {
            return;
        };
        let result = Rc::new(RefCell::new(None));
        let handler = InputDialog::new("场景名称（最多 40 字）", &cur, 40, Rc::clone(&result));
        if let Ok(dlg) = ui::create_dialog_window(self.hwnd, "重命名当前场景", 372, 142, Box::new(handler)) {
            ui::run_modal(self.hwnd, dlg);
        }
        let taken = result.borrow_mut().take();
        if let Some(new_name) = taken {
            if let Some(slot) = self.cfg.snapshot_templates.get_mut(idx) {
                slot.name = new_name.clone();
                self.save_cfg();
                self.render_templates();
                self.render_canvas();
                self.set_status(&format!("场景已重命名为「{new_name}」"));
                self.sync_tasks(false, None);
            }
        }
    }

    fn duplicate_template(&mut self) {
        let Some(idx) = self.selected_tpl else {
            return;
        };
        let Some(src) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        let id = snapshot::new_template_id(&self.cfg.snapshot_templates);
        let name = unique_template_name(&self.cfg.snapshot_templates, &format!("{} 副本", src.name));
        self.cfg.snapshot_templates.push(SnapshotTemplate {
            id,
            name: name.clone(),
            screens: src.screens,
        });
        self.selected_tpl = Some(self.cfg.snapshot_templates.len() - 1);
        self.save_cfg();
        self.render_templates();
        self.render_canvas();
        self.set_status(&format!("已复制为新场景「{name}」"));
    }

    fn delete_template(&mut self) {
        let Some(idx) = self.selected_tpl else {
            return;
        };
        let Some(tpl) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        let used: Vec<String> = self
            .cfg
            .snapshot_schedules
            .iter()
            .filter(|s| s.template == tpl.id)
            .map(|s| s.time.clone())
            .collect();
        if !used.is_empty() {
            ui::message_box(
                self.hwnd,
                "模板正在被使用",
                &format!(
                    "「{}」还被 {} 个计划引用（{}）。\n请先把这些计划改成别的模板，或删掉这些计划，再删模板。",
                    tpl.name,
                    used.len(),
                    used.join("、")
                ),
                true,
            );
            return;
        }
        if !ui::confirm(self.hwnd, "删除场景", &format!("删除场景「{}」？", tpl.name)) {
            return;
        }
        self.cfg.snapshot_templates.remove(idx);
        self.selected_tpl = if self.cfg.snapshot_templates.is_empty() {
            None
        } else {
            Some(idx.min(self.cfg.snapshot_templates.len() - 1))
        };
        self.save_cfg();
        self.render_templates();
        self.render_canvas();
        self.set_status(&format!("已删除场景「{}」", tpl.name));
    }

    fn show_tpl_menu(&mut self) {
        if self.selected_tpl.is_none() {
            self.set_status("先在场景簿里选择一个场景");
            return;
        }
        let items = [
            MenuEntry::Item(1, "重命名当前场景".to_string()),
            MenuEntry::Item(2, "复制为新场景".to_string()),
            MenuEntry::Item(3, "为它添加定时计划".to_string()),
            MenuEntry::Separator,
            MenuEntry::Item(4, "删除场景".to_string()),
        ];
        match ui::popup_menu(self.hwnd, &items) {
            1 => self.rename_template(),
            2 => self.duplicate_template(),
            3 => {
                let tpl_id = self
                    .selected_tpl
                    .and_then(|i| self.cfg.snapshot_templates.get(i))
                    .map(|t| t.id.clone());
                self.open_schedule_editor(None, tpl_id);
            }
            4 => self.delete_template(),
            _ => {}
        }
    }

    // ---- 计划动作 -----------------------------------------------------------

    fn open_schedule_editor(&mut self, edit_idx: Option<usize>, preset_tpl: Option<String>) {
        if self.cfg.snapshot_templates.is_empty() {
            ui::message_box(
                self.hwnd,
                "还没有布局模板",
                "先点「抓取当前」保存一份当前布局，再建定时恢复。",
                false,
            );
            return;
        }
        let templates = self.cfg.snapshot_templates.clone();
        let schedule = match edit_idx.and_then(|i| self.cfg.snapshot_schedules.get(i).cloned()) {
            Some(s) => s,
            None => SnapshotSchedule {
                id: String::new(),
                template: preset_tpl.unwrap_or_else(|| templates[0].id.clone()),
                time: "22:00".to_string(),
                days: Vec::new(),
            },
        };
        let title = if edit_idx.is_some() {
            "编辑定时恢复"
        } else {
            "新建定时恢复"
        };
        let result = Rc::new(RefCell::new(None));
        let handler = ScheduleEditor::new(schedule, templates, Rc::clone(&result));
        if let Ok(dlg) = ui::create_dialog_window(self.hwnd, title, 460, 285, Box::new(handler)) {
            ui::run_modal(self.hwnd, dlg);
        }
        let taken = result.borrow_mut().take();
        if let Some(edited) = taken {
            let time = edited.time.clone();
            match edit_idx {
                Some(i) => {
                    if let Some(slot) = self.cfg.snapshot_schedules.get_mut(i) {
                        let id = slot.id.clone();
                        *slot = edited;
                        slot.id = id;
                    }
                    self.selected_plan = Some(i);
                }
                None => {
                    let id = snapshot::new_schedule_id(&self.cfg.snapshot_schedules);
                    let mut s = edited;
                    s.id = id;
                    self.cfg.snapshot_schedules.push(s);
                    self.selected_plan = Some(self.cfg.snapshot_schedules.len() - 1);
                }
            }
            self.save_cfg();
            self.render_plans();
            self.set_status(&format!("定时恢复 {time} 已保存"));
            self.sync_tasks(false, None);
        }
    }

    fn delete_plan(&mut self) {
        let Some(idx) = self.selected_plan else {
            self.set_status("先选择一个定时计划");
            return;
        };
        let Some(sch) = self.cfg.snapshot_schedules.get(idx).cloned() else {
            return;
        };
        if !ui::confirm(
            self.hwnd,
            "删除定时恢复",
            &format!("删除 {} 的计划？对应的系统计划任务会被一并清理。", sch.time),
        ) {
            return;
        }
        self.cfg.snapshot_schedules.remove(idx);
        self.selected_plan = if self.cfg.snapshot_schedules.is_empty() {
            None
        } else {
            Some(idx.min(self.cfg.snapshot_schedules.len() - 1))
        };
        self.save_cfg();
        self.render_plans();
        self.set_status(&format!("已删除定时恢复 {}", sch.time));
        self.sync_tasks(true, None);
    }

    fn run_selected_plan(&mut self) {
        let Some(idx) = self.selected_plan else {
            self.set_status("先选择一个定时计划");
            return;
        };
        let Some(sch) = self.cfg.snapshot_schedules.get(idx).cloned() else {
            return;
        };
        let Some(tidx) = self
            .cfg
            .snapshot_templates
            .iter()
            .position(|t| t.id == sch.template)
        else {
            ui::message_box(self.hwnd, "无法执行", "计划引用的场景已不存在。", true);
            return;
        };
        self.execute_template(tidx, true);
    }

    // ---- 设置 / 说明 / 更新 --------------------------------------------------

    fn open_settings(&mut self) {
        let (auto_now, _) = autostart::get_autostart();
        let result = Rc::new(RefCell::new(None));
        let dir = self.store.dir().display().to_string();
        let handler = SettingsDialog::new(self.cfg.clone(), dir, auto_now, Rc::clone(&result));
        if let Ok(dlg) = ui::create_dialog_window(self.hwnd, "设置", 500, 512, Box::new(handler)) {
            ui::run_modal(self.hwnd, dlg);
        }
        let taken = result.borrow_mut().take();
        if let Some(r) = taken {
            self.cfg.presets = r.presets.to_vec();
            self.cfg.restore_seconds = r.restore_seconds;
            self.cfg.tray_enabled = r.tray_enabled;
            self.cfg.diag_log = r.diag_log;
            self.cfg.window_follow = r.window_follow;
            if r.autostart != auto_now {
                let exe = std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let command = format!("\"{exe}\" --minimized");
                match autostart::set_autostart(r.autostart, &command) {
                    Ok(_) => self.set_status(if r.autostart {
                        "已开启开机自启动"
                    } else {
                        "已关闭开机自启动"
                    }),
                    Err(e) => ui::message_box(
                        self.hwnd,
                        "自启动设置失败",
                        &format!("写入开机自启动失败：{e}"),
                        true,
                    ),
                }
            }
            self.save_cfg();
            self.render_presets();
            self.render_selection();
            self.update_tray();
            self.set_status("设置已保存");
        }
    }

    fn show_help(&self) {
        ui::message_box(
            self.hwnd,
            "使用说明",
            "场景台：左侧是场景簿，右侧显示每块屏的亮灭与亮度；双击场景立即执行，点「调整当前场景」修改。\n\
亮度与熄屏：在上方列表选中若干台（Ctrl/Shift 多选），拖动滑块松手写回；熄灭主屏前会先确认接任主屏。\n\
倒计时恢复：亮度或布局改动后会按设定的秒数自动还原原状态，期间可点「取消」保留当前设置。\n\
定时恢复：按星期与时间设定切换点，到点由系统计划任务直接执行对应场景，不弹窗；程序退出后仍生效。\n\
托盘：启用托盘后点关闭按钮隐藏到通知区域，右键托盘图标可快速整组熄灭/点亮与启停定时恢复。",
            false,
        );
    }

    fn show_update(&self) {
        ui::message_box(
            self.hwnd,
            "检查更新",
            &format!(
                "当前版本 {APP_VERSION}（原生 Win32）。\n更新检查与自动替换将在发布切换阶段（P5）接入。"
            ),
            false,
        );
    }

    // ---- 消息处理 -----------------------------------------------------------

    fn on_command(&mut self, wparam: usize) {
        let id = ui::ctrl_id(wparam);
        let code = ui::ctrl_code(wparam);
        match id {
            ID_LIST_TPL => {
                if code == ui::LBN_SELCHANGE {
                    self.selected_tpl = ui::listbox_selected(self.ctl.list_tpl);
                    self.render_canvas();
                } else if code == ui::LBN_DBLCLK {
                    if let Some(idx) = ui::listbox_selected(self.ctl.list_tpl) {
                        self.selected_tpl = Some(idx);
                        self.render_canvas();
                        self.execute_template(idx, true);
                    }
                }
            }
            ID_LIST_MON => {
                if code == ui::LBN_SELCHANGE {
                    self.render_selection();
                }
            }
            ID_LIST_PLAN => {
                if code == ui::LBN_SELCHANGE {
                    self.selected_plan = ui::listbox_selected(self.ctl.list_plan);
                }
            }
            _ if code == ui::BN_CLICKED => self.on_click(id),
            _ => {}
        }
    }

    fn on_click(&mut self, id: u32) {
        if (ID_PRESET_BASE..ID_PRESET_BASE + 3).contains(&id) {
            let i = (id - ID_PRESET_BASE) as usize;
            if let Some(level) = self.cfg.presets.get(i).copied() {
                self.apply_level(level);
            }
            return;
        }
        match id {
            ID_BTN_CAPTURE => self.dispatch(Op::CaptureTemplate, Tag::CaptureNew),
            ID_BTN_TPL_MORE => self.show_tpl_menu(),
            ID_BTN_QUICK => self.open_template_editor(),
            ID_DIFF_TEXT => {}
            ID_BTN_RESTORE_SCENE => {
                if let Some(idx) = self.selected_tpl {
                    self.execute_template(idx, false);
                }
            }
            ID_BTN_STORE_SCENE => self.dispatch(Op::CaptureTemplate, Tag::CaptureStore),
            ID_BTN_REFRESH => self.dispatch(Op::Refresh, Tag::Refresh),
            ID_BTN_OFF_SEL => {
                let ids = self.selected_indices();
                self.request_off(ids);
            }
            ID_BTN_ON_SEL => {
                let ids = self.selected_indices();
                self.screen_on(ids);
            }
            ID_BTN_OFF_ALL => {
                let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                self.request_off(all);
            }
            ID_BTN_ON_ALL => {
                let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                self.screen_on(all);
            }
            ID_BTN_CANCEL_RESTORE => self.cancel_restore(true),
            ID_CHK_PLAN => {
                let on = ui::checkbox_checked(self.ctl.chk_plan);
                self.toggle_plan_enabled(on);
            }
            ID_BTN_PLAN_NEW => self.open_schedule_editor(None, None),
            ID_BTN_PLAN_RUN => self.run_selected_plan(),
            ID_BTN_PLAN_EDIT => {
                if let Some(i) = self.selected_plan {
                    self.open_schedule_editor(Some(i), None);
                } else {
                    self.set_status("先选择一个定时计划");
                }
            }
            ID_BTN_PLAN_DEL => self.delete_plan(),
            ID_BTN_SETTINGS => self.open_settings(),
            ID_BTN_HELP => self.show_help(),
            ID_BTN_UPDATE => self.show_update(),
            _ => {}
        }
    }

    fn on_hscroll(&mut self, wparam: usize, lparam: isize) {
        if lparam != self.ctl.track_bright {
            return;
        }
        let pos = ui::trackbar_pos(self.ctl.track_bright);
        ui::set_text(self.ctl.bright_val, &format!("{pos}%"));
        if ui::scroll_code(wparam) == ui::TB_ENDTRACK {
            self.apply_level(pos.clamp(0, 100) as u8);
        }
    }

    fn on_close_requested(&mut self) {
        if self.cfg.tray_enabled && self.tray.is_some() {
            ui::hide_window(self.hwnd);
        } else {
            ui::destroy_window(self.hwnd);
        }
    }

    fn on_destroy(&mut self) {
        ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
        if let Some(mut t) = self.tray.take() {
            t.remove();
        }
        ui::quit_post(0);
    }
}

impl WindowHandler for App {
    fn on_message(&mut self, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        const WM_CREATE_MSG: u32 = 0x0001;
        match msg {
            WM_CREATE_MSG => {
                self.build(hwnd);
                Some(0)
            }
            WM_APP_INIT => {
                self.on_started();
                Some(0)
            }
            ui::WM_COMMAND => {
                self.on_command(wparam);
                Some(0)
            }
            ui::WM_HSCROLL => {
                self.on_hscroll(wparam, lparam);
                Some(0)
            }
            ui::WM_TIMER => {
                if wparam == TIMER_COUNTDOWN {
                    self.on_countdown_tick();
                }
                Some(0)
            }
            ui::WM_APP_OP_DONE => {
                self.on_op_done();
                Some(0)
            }
            ui::WM_TRAY_CALLBACK => {
                self.on_tray_callback(lparam);
                Some(0)
            }
            ui::WM_CLOSE => {
                self.on_close_requested();
                Some(0)
            }
            ui::WM_DESTROY_MSG => {
                self.on_destroy();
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

fn unique_template_name(existing: &[SnapshotTemplate], base: &str) -> String {
    let base = base.trim();
    let candidate = |n: usize| -> String {
        let raw = if n <= 1 {
            base.to_string()
        } else {
            format!("{base} {n}")
        };
        raw.chars().take(40).collect()
    };
    let mut n = 1usize;
    loop {
        let name = candidate(n);
        if !existing.iter().any(|t| t.name == name) {
            return name;
        }
        n += 1;
        if n > 999 {
            return name;
        }
    }
}
