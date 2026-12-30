//! 主窗口「场景台」：全自绘 GDI 界面（场景簿 + 合成屏舞台 + 亮度控制坞 + 定时恢复坞 + 调整场景浮层）。

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use mb_config::{Config, ConfigStore, RuntimeCache};
use mb_domain::{SnapshotSchedule, SnapshotTemplate, APP_TITLE, APP_VERSION};
use mb_platform::autostart;
use mb_platform::paint::{Canvas, TextAlign};
use mb_platform::single_instance::SingleInstance;
use mb_platform::task_scheduler::describe_status;
use mb_platform::ui::{self, Hwnd, MenuEntry, NativeTray, WindowHandler};
use mb_service::monitors::{self, LiveScreen, MonitorRow};
use mb_service::snapshot;

use crate::dialogs::{
    quick_dialog_h, HeirDialog, QuickDialog, ScheduleEditor, SettingsDialog,
};
use crate::kit::{BtnKind, Ctx, HitMap, Rect};
use crate::menu;
use crate::msgbox;
use crate::ops::{self, Op, OpOutcome};
use crate::present;
use crate::theme::{blend, Theme};

// ---- 命中区域 id ------------------------------------------------------------

const HIT_SETTINGS: u32 = 10;
const HIT_HELP: u32 = 11;
const HIT_UPDATE: u32 = 12;
const HIT_KEEP_AWAKE: u32 = 13;

const HIT_CAPTURE: u32 = 20;
const HIT_TPL_MORE: u32 = 21;

const HIT_QUICK: u32 = 30;
const HIT_RESTORE_SCENE: u32 = 31;
const HIT_STORE_SCENE: u32 = 32;

const HIT_TPL_BASE: u32 = 100; // 100..164 场景卡片
const HIT_MON_BASE: u32 = 200; // 200..232 显示器本体
const HIT_MON_TAG_BASE: u32 = 240; // 240..272 显示器下方标签（双击重命名）
const HIT_PRESET_BASE: u32 = 300; // 300..302 预设
const HIT_SLIDER: u32 = 310;
const HIT_OFF_SEL: u32 = 320;
const HIT_ON_SEL: u32 = 321;
const HIT_OFF_ALL: u32 = 322;
const HIT_ON_ALL: u32 = 323;
const HIT_CANCEL_SWITCH: u32 = 324;
const HIT_PLAN_SWITCH: u32 = 400;
const HIT_PLAN_NEW: u32 = 401;
const HIT_PLAN_RUN: u32 = 402;
const HIT_PLAN_EDIT: u32 = 403;
const HIT_PLAN_DEL: u32 = 404;
const HIT_PLAN_BASE: u32 = 410; // 410..474 计划行

const TIMER_COUNTDOWN: usize = 1;
const TIMER_UPDATE_CHECK: usize = 2;
/// 启动后静默检查更新的延迟（合同 §5：8s 后检查，不阻塞 UI）。
const SILENT_UPDATE_DELAY_MS: u32 = 8_000;
/// 拉起替换器后留一帧把「正在更新…」画出来再退出。
const UPDATE_EXIT_DELAY_MS: u64 = 600;
/// 窗口就绪后的首次初始化（建托盘、渲染、触发启动自检）。
const WM_APP_INIT: u32 = ui::WM_APP_BASE + 20;
/// 后台更新检查/下载完成。
const WM_APP_UPDATE_DONE: u32 = ui::WM_APP_BASE + 21;
/// 更新前强制退出主窗口（不走「关闭到托盘」）。
const WM_APP_UPDATE_EXIT: u32 = ui::WM_APP_BASE + 22;
const WM_LBUTTONDBLCLK_MSG: u32 = 0x0203;
const WM_LBUTTONUP_EVT: usize = 0x0202;

const WINDOW_W: i32 = 900;
const WINDOW_H: i32 = 714;

const TOPBAR_H: i32 = 44;
const SIDEBAR_W: i32 = 196;
const STATUS_Y: i32 = 680;
const CANVAS_X: i32 = 212;
const CANVAS_W: i32 = 672;

// 亮度滑块几何（逻辑坐标，与绘制保持一致）
const TRACK_X: i32 = 324;
const TRACK_W: i32 = 470;

// 侧栏/计划列表滚动参数
const TPL_LIST_Y: i32 = 76;
const TPL_LIST_H: i32 = 556;
const TPL_ITEM_STEP: i32 = 46;
const PLAN_LIST_Y: i32 = 520;
const PLAN_LIST_H: i32 = 84;
const PLAN_ROW_STEP: i32 = 28;

// 字体图标（Segoe MDL2 Assets，系统自带）
const ICON_SETTINGS: char = '\u{E713}';
const ICON_HELP: char = '\u{E897}';
const ICON_UPDATE: char = '\u{E72C}';
const ICON_ADD: char = '\u{E710}';
const ICON_MORE: char = '\u{E712}';
const ICON_PLAY: char = '\u{E768}';
const ICON_DELETE: char = '\u{E74D}';
const ICON_MONITOR: char = '\u{E7F4}';
const ICON_FOLDER: char = '\u{E8B7}';
const ICON_CHECK: char = '\u{E73E}';
const ICON_WARN: char = '\u{E7BA}';
const ICON_TUNE: char = '\u{E9E9}';
const ICON_POWER: char = '\u{E7E8}';

/// 配置中与 Windows 快照计划任务直接对应的字段，用于失败回滚与对账。
#[derive(Clone, PartialEq, Eq)]
struct PlanState {
    enabled: bool,
    snapshot_templates: Vec<SnapshotTemplate>,
    snapshot_schedules: Vec<SnapshotSchedule>,
}

impl PlanState {
    fn capture(cfg: &Config) -> Self {
        Self {
            enabled: cfg.enabled,
            snapshot_templates: cfg.snapshot_templates.clone(),
            snapshot_schedules: cfg.snapshot_schedules.clone(),
        }
    }

    fn apply(&self, cfg: &mut Config) {
        cfg.enabled = self.enabled;
        cfg.snapshot_templates = self.snapshot_templates.clone();
        cfg.snapshot_schedules = self.snapshot_schedules.clone();
    }
}

/// 后台操作完成后要走的收尾分支。
#[derive(Clone)]
enum Tag {
    Refresh,
    SetLevel,
    ScreenOff,
    ScreenOn,
    ApplyTemplate,
    CaptureNew,
    CaptureStore,
    SyncTasks { plan: PlanState, success: String },
    StartupSync,
    PlanStatus,
}

/// 待执行的场景切换：倒计时结束后按 id 取当前配置里的最新模板。
struct SwitchState {
    left: u8,
    template_id: String,
    name: String,
}

/// 已下载并解压好的暂存目录，等待替换器接管。
struct UpdateReady {
    version: String,
    staging: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UpdatePhase {
    Idle,
    Checking,
    Downloading,
}

/// 后台更新线程回传的结果。
enum UpdateResult {
    Checked(Result<mb_update::manifest::Manifest, String>),
    Downloaded(Result<UpdateReady, String>),
}

fn slider_rect() -> Rect {
    Rect::new(316, 344, 486, 46)
}

fn monitor_hit_rects(
    bezel: Rect,
    tag_x: i32,
    tag_y: i32,
    tag_w: i32,
    tag_h: i32,
) -> (Rect, Rect) {
    let left = bezel.x.min(tag_x);
    let right = (bezel.x + bezel.w).max(tag_x + tag_w);
    let body = Rect::new(left, bezel.y, right - left, tag_y - bezel.y);
    let tag = Rect::new(tag_x, tag_y, tag_w, tag_h);
    (body, tag)
}

fn is_read_tag(tag: &Tag) -> bool {
    matches!(tag, Tag::Refresh | Tag::PlanStatus)
}

fn same_read_tag(a: &Tag, b: &Tag) -> bool {
    matches!(
        (a, b),
        (Tag::Refresh, Tag::Refresh) | (Tag::PlanStatus, Tag::PlanStatus)
    )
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
    sel_mon: Vec<usize>,
    mon_anchor: usize,
    plan_status: BTreeMap<String, String>,
    plan_next: BTreeMap<String, String>,
    status_loaded: bool,
    statuses_loaded: bool,
    startup_synced: bool,
    busy: bool,
    pending: VecDeque<(Op, Tag)>,
    tag: Option<Tag>,
    slot: Arc<Mutex<Option<OpOutcome>>>,
    last_synced_plan: PlanState,
    switch_countdown: Option<SwitchState>,
    started_hidden: bool,
    // 自绘界面状态
    status_text: String,
    hover: Option<u32>,
    hits: HitMap,
    drag_level: Option<u8>,
    tpl_scroll: i32,
    plan_scroll: i32,
    // 在线更新
    update_slot: Arc<Mutex<Option<UpdateResult>>>,
    update_phase: UpdatePhase,
    update_manual_requested: bool,
}

pub fn run(ready_file: &str) -> i32 {
    let instance = match SingleInstance::acquire_default() {
        Ok(i) => i,
        Err(e) => {
            msgbox::message_box(0, APP_TITLE, &format!("单实例检查失败：{e}"), true);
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
        msgbox::message_box(0, APP_TITLE, &loaded.warning, true);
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
            msgbox::message_box(0, APP_TITLE, &e, true);
            return 1;
        }
    };
    ui::post_message(hwnd, WM_APP_INIT, 0, 0);
    if !hidden {
        ui::show_window(hwnd);
    }
    // 更新握手：界面装配完成 → 写就绪信号；替换器以它（而非固定观察时间）判定换版成功
    let _ = mb_update::ready::signal_update_ready(ready_file, APP_VERSION);
    let code = ui::run_message_loop();
    // 退出前显式恢复系统默认电源策略（正常路径下线程退出也会清除，这里做兜底）
    mb_platform::power::set_keep_awake(false);
    code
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
        let last_synced_plan = PlanState::capture(&cfg);
        Self {
            hwnd: 0,
            store,
            cfg,
            cache,
            tray: None,
            monitors: Vec::new(),
            live: Vec::new(),
            verdict: (String::new(), String::new()),
            selected_tpl,
            selected_plan,
            sel_mon: Vec::new(),
            mon_anchor: 0,
            plan_status: BTreeMap::new(),
            plan_next: BTreeMap::new(),
            status_loaded: false,
            statuses_loaded: false,
            startup_synced: false,
            busy: false,
            pending: VecDeque::new(),
            tag: None,
            slot: Arc::new(Mutex::new(None)),
            last_synced_plan,
            switch_countdown: None,
            started_hidden,
            status_text: "就绪".to_string(),
            hover: None,
            hits: HitMap::new(),
            drag_level: None,
            tpl_scroll: 0,
            plan_scroll: 0,
            update_slot: Arc::new(Mutex::new(None)),
            update_phase: UpdatePhase::Idle,
            update_manual_requested: false,
        }
    }

    // ---- 启动初始化 ---------------------------------------------------------

    fn on_started(&mut self) {
        self.render_templates();
        self.render_plans();
        self.update_tray();
        if self.cfg.keep_awake {
            mb_platform::power::set_keep_awake(true);
        }
        self.set_status("就绪 · 正在读取显示器与计划任务…");
        if self.started_hidden && self.tray.is_none() {
            ui::show_window(self.hwnd);
        }
        self.dispatch(Op::Refresh, Tag::Refresh);
        // 启动 8s 后静默查一次更新：失败不打扰，有新版只在状态栏提示
        ui::set_timer(self.hwnd, TIMER_UPDATE_CHECK, SILENT_UPDATE_DELAY_MS);
    }

    // ---- 后台派发与收尾 -----------------------------------------------------

    fn dispatch(&mut self, op: Op, tag: Tag) {
        // 只读刷新类操作合并为一次，避免排队重复；用户操作保持 FIFO，不静默丢弃。
        if is_read_tag(&tag)
            && (self.tag.as_ref().is_some_and(|t| same_read_tag(t, &tag))
                || self.pending.iter().any(|(_, t)| same_read_tag(t, &tag)))
        {
            return;
        }
        self.pending.push_back((op, tag));
        self.pump();
    }

    fn pump(&mut self) {
        if self.busy {
            return;
        }
        let Some((op, tag)) = self.pending.pop_front() else {
            return;
        };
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
        if let Some(out) = out {
            // handle_outcome 期间保持 busy，内部派发都排到现有队列之后，处理完再 pump。
            self.handle_outcome(tag, out);
        }
        self.busy = false;
        self.pump();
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
                self.redraw();
                self.update_tray();
                if !message.is_empty() {
                    self.set_status(&message);
                }
                if !self.startup_synced {
                    self.startup_synced = true;
                    self.dispatch(
                        Op::StartupSync {
                            cfg: self.cfg.clone(),
                        },
                        Tag::StartupSync,
                    );
                } else if !self.status_loaded {
                    self.status_loaded = true;
                    self.dispatch(Op::PlanStatus, Tag::PlanStatus);
                }
            }
            Some(Tag::SetLevel) | Some(Tag::ScreenOff) | Some(Tag::ScreenOn) => {
                if !message.is_empty() {
                    self.set_status(&message);
                }
            }
            Some(Tag::ApplyTemplate) => {
                if !message.is_empty() {
                    self.set_status(&message);
                }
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
                    self.render_templates();
                    self.sync_tasks_commit(false, format!("已抓取当前布局为场景「{name}」"));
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
                            self.render_templates();
                            self.sync_tasks_commit(false, format!("当前配置已保存到「{name}」"));
                        }
                    }
                } else {
                    self.set_status("读取当前布局失败");
                }
            }
            Some(Tag::SyncTasks { plan, success }) => {
                popup_errors = false;
                let ok = tasks.as_ref().map(|t| t.0).unwrap_or(false);
                let current = PlanState::capture(&self.cfg);
                if ok {
                    self.last_synced_plan = plan.clone();
                    if current == plan {
                        self.save_cfg();
                        self.set_status(&success);
                        self.render_templates();
                        self.render_plans();
                        self.redraw();
                        self.dispatch(Op::PlanStatus, Tag::PlanStatus);
                    }
                } else {
                    let detail = if errors.is_empty() {
                        message.clone()
                    } else {
                        errors.join("\n")
                    };
                    if current == plan {
                        self.last_synced_plan.apply(&mut self.cfg);
                        self.save_cfg();
                        self.render_templates();
                        self.render_plans();
                        self.redraw();
                        self.set_status("计划任务写入失败，已恢复原配置");
                        msgbox::message_box(self.hwnd, "计划任务写入失败", &detail, true);
                        self.dispatch(Op::PlanStatus, Tag::PlanStatus);
                    } else {
                        // 已有更新的计划修改排队，等它按最新配置重新对账，不覆盖较新的意图。
                        self.set_status("计划任务同步失败，正在按最新配置重试…");
                    }
                }
            }
            Some(Tag::StartupSync) => {
                popup_errors = false;
                let ok = tasks.as_ref().map(|t| t.0).unwrap_or(true);
                if ok {
                    if !message.is_empty() {
                        let text = message.trim_start_matches("SKIP ").to_string();
                        self.set_status(&text);
                    }
                } else {
                    popup_errors = true;
                    self.set_status("计划任务自检失败，可重新保存或开关定时计划重试");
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
                    self.plan_next = present::plan_next_runs(&entries);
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
            msgbox::message_box(self.hwnd, "操作提示", &errors.join("\n"), true);
        }
        if needs_refresh {
            self.dispatch(Op::Refresh, Tag::Refresh);
        }
    }

    fn save_cfg(&mut self) {
        if let Err(e) = self.store.save(&self.cfg, &self.cache) {
            msgbox::message_box(self.hwnd, "保存配置失败", &e, true);
        }
    }

    fn set_status(&mut self, text: &str) {
        self.status_text = text.to_string();
        ui::invalidate(self.hwnd);
    }

    fn redraw(&self) {
        ui::invalidate(self.hwnd);
    }

    // ---- 状态整理（视图全部由 paint 现场读取状态） ---------------------------

    fn render_templates(&mut self) {
        if let Some(idx) = self.selected_tpl {
            if idx >= self.cfg.snapshot_templates.len() {
                self.selected_tpl = if self.cfg.snapshot_templates.is_empty() {
                    None
                } else {
                    Some(self.cfg.snapshot_templates.len() - 1)
                };
            }
        }
        let n = self.cfg.snapshot_templates.len() as i32;
        let max_scroll = (n * TPL_ITEM_STEP - 2 - TPL_LIST_H).max(0);
        self.tpl_scroll = self.tpl_scroll.clamp(0, max_scroll);
        self.redraw();
    }

    fn render_monitors(&mut self) {
        let n = self.monitors.len();
        self.sel_mon.retain(|i| *i < n);
        if self.sel_mon.is_empty() && n > 0 {
            // 默认全选，和「作用于已选 N 台」一致
            self.sel_mon = (0..n).collect();
        }
        self.mon_anchor = self.mon_anchor.min(n.saturating_sub(1));
        self.redraw();
    }

    fn render_plans(&mut self) {
        if let Some(idx) = self.selected_plan {
            if idx >= self.cfg.snapshot_schedules.len() {
                self.selected_plan = if self.cfg.snapshot_schedules.is_empty() {
                    None
                } else {
                    Some(self.cfg.snapshot_schedules.len() - 1)
                };
            }
        }
        let n = self.cfg.snapshot_schedules.len() as i32;
        let max_scroll = (n * PLAN_ROW_STEP - 2 - PLAN_LIST_H).max(0);
        self.plan_scroll = self.plan_scroll.clamp(0, max_scroll);
        self.redraw();
    }

    fn selected_indices(&self) -> Vec<u32> {
        self.sel_mon
            .iter()
            .filter_map(|i| self.monitors.get(*i).map(|m| m.index))
            .collect()
    }

    fn selected_level(&self) -> Option<u8> {
        self.sel_mon
            .iter()
            .filter_map(|i| self.monitors.get(*i))
            .find_map(|m| m.brightness)
            .map(|b| b.min(100) as u8)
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

    fn plan_switch_on(&self) -> bool {
        self.cfg.enabled && !self.cfg.snapshot_schedules.is_empty()
    }

    fn on_tray_callback(&mut self, lparam: isize) {
        let ev = lparam as usize;
        if ev == WM_LBUTTONUP_EVT || ev == ui::WM_LBUTTONDBLCLK_EVT {
            ui::show_window(self.hwnd);
        } else if ev == ui::WM_RBUTTONUP_EVT || ev == ui::WM_CONTEXTMENU_EVT {
            let plan_label = if self.plan_switch_on() {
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
            match menu::popup(self.hwnd, &items) {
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
                    let on = !self.plan_switch_on();
                    self.toggle_plan_enabled(on);
                }
                5 => {
                    ui::destroy_window(self.hwnd);
                }
                _ => {}
            }
        }
    }

    // ---- 切换场景倒计时 -----------------------------------------------------

    /// 切换场景：倒计时秒数 > 0 时延迟执行（期间可取消），= 0 立即执行。
    fn switch_scene(&mut self, idx: usize, countdown: bool) {
        let Some(tpl) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        self.cancel_switch(false);
        if !countdown || self.cfg.restore_seconds == 0 {
            self.dispatch(Op::ApplyTemplate { template: tpl }, Tag::ApplyTemplate);
            return;
        }
        let secs = self.cfg.restore_seconds;
        let template_id = tpl.id.clone();
        let name = tpl.name.clone();
        self.set_status(&format!("{secs} 秒后切换到「{name}」，可随时取消"));
        self.switch_countdown = Some(SwitchState {
            left: secs,
            template_id,
            name,
        });
        ui::set_timer(self.hwnd, TIMER_COUNTDOWN, 1000);
        self.redraw();
    }

    fn cancel_switch(&mut self, notify: bool) {
        if let Some(s) = self.switch_countdown.take() {
            ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
            self.redraw();
            if notify {
                self.set_status(&format!("已取消切换到「{}」", s.name));
            }
        }
    }

    fn cancel_switch_for_template(&mut self, template_id: &str) -> bool {
        let matched = self
            .switch_countdown
            .as_ref()
            .is_some_and(|s| s.template_id == template_id);
        if matched {
            self.cancel_switch(false);
        }
        matched
    }

    fn current_template_name(&self, template_id: &str, fallback: &str) -> String {
        self.cfg
            .snapshot_templates
            .iter()
            .find(|t| t.id == template_id)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| fallback.to_string())
    }

    fn on_countdown_tick(&mut self) {
        let Some((left, template_id, fallback_name)) = self
            .switch_countdown
            .as_ref()
            .map(|s| (s.left, s.template_id.clone(), s.name.clone()))
        else {
            ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
            return;
        };
        let name = self.current_template_name(&template_id, &fallback_name);
        if left > 1 {
            if let Some(s) = self.switch_countdown.as_mut() {
                s.left -= 1;
                s.name = name.clone();
            }
            self.set_status(&format!("{} 秒后切换到「{name}」，可随时取消", left - 1));
            self.redraw();
            return;
        }
        let Some(_) = self.switch_countdown.take() else {
            return;
        };
        ui::kill_timer(self.hwnd, TIMER_COUNTDOWN);
        self.redraw();
        let Some(template) = self
            .cfg
            .snapshot_templates
            .iter()
            .find(|t| t.id == template_id)
            .cloned()
        else {
            self.set_status(&format!("场景「{name}」已不存在，已取消切换"));
            return;
        };
        self.dispatch(Op::ApplyTemplate { template }, Tag::ApplyTemplate);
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
            let off_anchors: Vec<String> =
                monitors::target_anchors(&indices).into_values().collect();
            let cands = monitors::heir_candidates(&off_anchors);
            if cands.is_empty() {
                // 整组全熄：没有接班候选也允许
                self.dispatch(
                    Op::ScreenOff {
                        indices,
                        heir: None,
                    },
                    Tag::ScreenOff,
                );
                return;
            }
            let h = HeirDialog::dialog_height(&cands);
            let result = Rc::new(RefCell::new(None));
            let dlg_handler = HeirDialog::new(&self.cfg, cands, Rc::clone(&result));
            if let Ok(dlg) =
                ui::create_dialog_window(self.hwnd, "选择接任主屏", 400, h, Box::new(dlg_handler))
            {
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

    /// 计划相关修改统一提交：先乐观更新界面，系统任务同步成功后再落盘；失败恢复上次已同步配置。
    fn sync_tasks_commit(&mut self, allow_disable: bool, success: String) {
        let candidate = self.cfg.clone();
        let plan = PlanState::capture(&candidate);
        self.set_status("正在同步计划任务…");
        self.dispatch(
            Op::SyncTasks {
                cfg: candidate,
                enabled: plan.enabled,
                allow_disable,
            },
            Tag::SyncTasks { plan, success },
        );
    }

    fn toggle_plan_enabled(&mut self, on: bool) {
        if on && self.cfg.snapshot_schedules.is_empty() {
            self.set_status("请先创建定时计划，再开启定时恢复");
            self.redraw();
            return;
        }
        self.cfg.enabled = on;
        self.render_plans();
        let success = if on {
            "定时恢复已开启".to_string()
        } else {
            "定时恢复已停用".to_string()
        };
        self.sync_tasks_commit(!on, success);
    }

    // ---- 场景簿动作 ---------------------------------------------------------

    fn open_quick(&mut self, focus_name: bool) {
        let Some(idx) = self.selected_tpl else {
            self.set_status("先在场景簿里选择一个场景，或点「抓取当前」");
            return;
        };
        let Some(tpl) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        let labels: Vec<String> = tpl
            .screens
            .iter()
            .map(|sc| {
                let raw = if sc.label.is_empty() {
                    &sc.anchor
                } else {
                    &sc.label
                };
                present::monitor_name(&self.cfg, &sc.anchor, raw)
            })
            .collect();
        let active: Vec<bool> = tpl.screens.iter().map(|sc| sc.active).collect();
        let levels: Vec<u8> = tpl.screens.iter().map(|sc| sc.level).collect();
        let result = Rc::new(RefCell::new(None));
        let dialog = QuickDialog::new(
            &tpl.name,
            labels,
            active,
            levels,
            self.cfg.restore_seconds,
            focus_name,
            Rc::clone(&result),
        );
        let h = quick_dialog_h(tpl.screens.len());
        if let Ok(win) =
            ui::create_dialog_window(self.hwnd, "调整当前场景", 400, h, Box::new(dialog))
        {
            ui::run_modal(self.hwnd, win);
        }
        let taken = result.borrow_mut().take();
        if let Some(r) = taken {
            if let Some(slot) = self.cfg.snapshot_templates.get_mut(idx) {
                slot.name = r.name.clone();
                for (i, sc) in slot.screens.iter_mut().enumerate() {
                    if let Some(a) = r.active.get(i) {
                        sc.active = *a;
                    }
                    if let Some(l) = r.levels.get(i) {
                        sc.level = *l;
                    }
                }
                mb_config::ensure_one_primary(&mut slot.screens);
            }
            self.cfg.restore_seconds = r.restore_seconds;
            self.render_templates();
            self.redraw();
            self.sync_tasks_commit(false, format!("场景「{}」已保存", r.name));
        }
        ui::invalidate(self.hwnd);
    }

    fn duplicate_template(&mut self) {
        let Some(idx) = self.selected_tpl else {
            return;
        };
        let Some(src) = self.cfg.snapshot_templates.get(idx).cloned() else {
            return;
        };
        let id = snapshot::new_template_id(&self.cfg.snapshot_templates);
        let name =
            unique_template_name(&self.cfg.snapshot_templates, &format!("{} 副本", src.name));
        self.cfg.snapshot_templates.push(SnapshotTemplate {
            id,
            name: name.clone(),
            screens: src.screens,
        });
        self.selected_tpl = Some(self.cfg.snapshot_templates.len() - 1);
        self.save_cfg();
        self.render_templates();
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
            msgbox::message_box(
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
        if !msgbox::confirm(
            self.hwnd,
            "删除场景",
            &format!("删除场景「{}」？", tpl.name),
        ) {
            return;
        }
        let canceled_switch = self.cancel_switch_for_template(&tpl.id);
        self.cfg.snapshot_templates.remove(idx);
        self.selected_tpl = if self.cfg.snapshot_templates.is_empty() {
            None
        } else {
            Some(idx.min(self.cfg.snapshot_templates.len() - 1))
        };
        self.save_cfg();
        self.render_templates();
        if canceled_switch {
            self.set_status(&format!("已删除场景「{}」，并取消切换倒计时", tpl.name));
        } else {
            self.set_status(&format!("已删除场景「{}」", tpl.name));
        }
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
        match menu::popup(self.hwnd, &items) {
            1 => self.open_quick(true),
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
            msgbox::message_box(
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
        if let Ok(dlg) = ui::create_dialog_window(self.hwnd, title, 460, 320, Box::new(handler)) {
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
            self.render_plans();
            self.sync_tasks_commit(false, format!("定时恢复 {time} 已保存"));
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
        if !msgbox::confirm(
            self.hwnd,
            "删除定时恢复",
            &format!("删除 {} 的计划？对应的系统计划任务会被一并清理。", sch.time),
        ) {
            return;
        }
        self.cfg.snapshot_schedules.remove(idx);
        let auto_disabled = self.cfg.snapshot_schedules.is_empty() && self.cfg.enabled;
        if self.cfg.snapshot_schedules.is_empty() {
            self.cfg.enabled = false;
        }
        self.selected_plan = if self.cfg.snapshot_schedules.is_empty() {
            None
        } else {
            Some(idx.min(self.cfg.snapshot_schedules.len() - 1))
        };
        self.render_plans();
        let success = if auto_disabled {
            format!("已删除定时恢复 {}，已无计划并自动停用", sch.time)
        } else {
            format!("已删除定时恢复 {}", sch.time)
        };
        self.sync_tasks_commit(true, success);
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
            msgbox::message_box(self.hwnd, "无法执行", "计划引用的场景已不存在。", true);
            return;
        };
        self.switch_scene(tidx, false);
    }

    // ---- 设置 / 说明 / 更新 --------------------------------------------------

    /// 顶部「不息屏」开关：切换并立即生效，状态写入配置，下次启动自动恢复。
    fn toggle_keep_awake(&mut self) {
        let next = !self.cfg.keep_awake;
        let accepted = mb_platform::power::set_keep_awake(next);
        if next && !accepted {
            self.cfg.keep_awake = false;
            self.set_status("不息屏开启失败：系统未接受电源请求");
        } else {
            self.cfg.keep_awake = next;
            self.set_status(if next {
                "不息屏已开启：阻止系统空闲休眠与显示器关闭"
            } else {
                "不息屏已关闭：恢复系统默认电源策略"
            });
        }
        self.save_cfg();
        ui::invalidate(self.hwnd);
    }

    fn open_settings(&mut self) {
        let (auto_now, _) = autostart::get_autostart();
        let result = Rc::new(RefCell::new(None));
        let update_request = Rc::new(RefCell::new(false));
        let dir = self.store.dir().display().to_string();
        let handler = SettingsDialog::new(
            self.cfg.clone(),
            dir,
            auto_now,
            Rc::clone(&result),
            Rc::clone(&update_request),
        );
        if let Ok(dlg) = ui::create_dialog_window(self.hwnd, "设置", 500, 584, Box::new(handler))
        {
            ui::run_modal(self.hwnd, dlg);
        }
        let taken = result.borrow_mut().take();
        if let Some(r) = taken {
            self.cfg.presets = r.presets.to_vec();
            self.cfg.restore_seconds = r.restore_seconds;
            self.cfg.tray_enabled = r.tray_enabled;
            self.cfg.window_follow = r.window_follow;
            let mut status = "设置已保存".to_string();
            if r.autostart != auto_now {
                let exe = std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let command = format!("\"{exe}\" --minimized");
                match autostart::set_autostart(r.autostart, &command) {
                    Ok(_) => {
                        status = if r.autostart {
                            "已开启开机自启动".to_string()
                        } else {
                            "已关闭开机自启动".to_string()
                        };
                    }
                    Err(e) => {
                        status = "设置已保存，但开机自启动设置失败".to_string();
                        msgbox::message_box(
                            self.hwnd,
                            "自启动设置失败",
                            &format!("写入开机自启动失败：{e}"),
                            true,
                        );
                    }
                }
            }
            self.save_cfg();
            self.redraw();
            self.update_tray();
            self.set_status(&status);
        }
        if *update_request.borrow() {
            self.show_update();
        }
    }

    fn show_help(&mut self) {
        msgbox::message_box(
            self.hwnd,
            "使用说明",
            "场景台：左侧是场景簿，右侧舞台实时显示每块屏的亮灭与亮度；点场景卡预览，双击卡片或点「应用场景」切换场景，点「调整当前场景」修改名称、亮灭与亮度。\n\
亮度与熄屏：点击屏幕或标签选中（Ctrl/Shift 多选），拖动滑块松手写回；熄灭主屏前会先确认接任主屏。\n\
切换场景倒计时：切换场景前按设定秒数倒计时，期间可点「取消」；设为 0 则立即切换。\n\
定时恢复：按星期与时间设定切换点，到点由系统计划任务直接执行对应场景，不弹窗；程序退出后仍生效。\n\
托盘：启用托盘后点关闭按钮隐藏到通知区域，右键托盘图标可快速整组熄灭/点亮与启停定时恢复。",
            false,
        );
    }

    fn show_update(&mut self) {
        match self.update_phase {
            UpdatePhase::Downloading => {
                self.set_status("正在下载更新，请稍候…");
                return;
            }
            UpdatePhase::Checking => {
                // 静默检查在途时用户主动点更新：把这次结果按手动检查处理，不另开线程抢写槽。
                self.update_manual_requested = true;
                self.set_status("正在检查更新…");
                return;
            }
            UpdatePhase::Idle => {}
        }
        self.start_update_check(true);
    }

    fn start_update_check(&mut self, manual: bool) {
        self.update_phase = UpdatePhase::Checking;
        self.update_manual_requested = manual;
        if manual {
            self.set_status("正在检查更新…");
        }
        let slot = Arc::clone(&self.update_slot);
        let hwnd = self.hwnd;
        let url = mb_update::online::manifest_url();
        std::thread::spawn(move || {
            let res =
                mb_update::online::fetch_manifest(&url, mb_update::online::MANIFEST_TIMEOUT_MS);
            if let Ok(mut g) = slot.lock() {
                *g = Some(UpdateResult::Checked(res));
            }
            ui::post_message(hwnd, WM_APP_UPDATE_DONE, 0, 0);
        });
    }

    /// 启动 8s 后的静默检查：失败不打扰；有新版只在状态栏提示。
    fn start_silent_update_check(&mut self) {
        if self.update_phase != UpdatePhase::Idle {
            return;
        }
        self.start_update_check(false);
    }

    fn on_update_result(&mut self) {
        let Some(res) = self.update_slot.lock().ok().and_then(|mut g| g.take()) else {
            return;
        };
        match res {
            UpdateResult::Checked(result) => {
                self.update_phase = UpdatePhase::Idle;
                let manual = std::mem::take(&mut self.update_manual_requested);
                if !manual {
                    if let Ok(info) = result {
                        if mb_update::manifest::is_newer(&info.version, APP_VERSION) {
                            self.set_status(&format!(
                                "发现新版本 v{}，点右上角「更新」即可升级",
                                info.version
                            ));
                        }
                    }
                    return;
                }
                match result {
                    Err(e) => {
                        self.set_status("检查更新失败");
                        msgbox::message_box(
                            self.hwnd,
                            "检查更新失败",
                            &format!(
                                "{e}\n\n可手动下载：\n{}",
                                mb_update::online::RELEASES_URL
                            ),
                            true,
                        );
                    }
                    Ok(info) => {
                        if !mb_update::manifest::is_newer(&info.version, APP_VERSION) {
                            self.set_status(&format!("已是最新版本 v{APP_VERSION}"));
                            msgbox::message_box(
                                self.hwnd,
                                "检查更新",
                                &format!("已是最新版本 v{APP_VERSION}。"),
                                false,
                            );
                        } else {
                            let prompt = update_prompt(&info);
                            if msgbox::confirm(self.hwnd, "发现新版本", &prompt) {
                                self.start_update_download(info);
                            } else {
                                self.set_status("已取消更新");
                            }
                        }
                    }
                }
            }
            UpdateResult::Downloaded(result) => {
                self.update_phase = UpdatePhase::Idle;
                self.update_manual_requested = false;
                match result {
                    Err(e) => {
                        self.set_status("更新失败");
                        msgbox::message_box(
                            self.hwnd,
                            "更新失败",
                            &format!(
                                "{e}\n\n可手动下载：\n{}",
                                mb_update::online::RELEASES_URL
                            ),
                            true,
                        );
                    }
                    Ok(ready) => self.launch_update(ready),
                }
            }
        }
    }

    fn start_update_download(&mut self, info: mb_update::manifest::Manifest) {
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                self.set_status("更新失败");
                msgbox::message_box(self.hwnd, "更新失败", &format!("获取程序路径失败：{e}"), true);
                return;
            }
        };
        let Some(app_dir) = exe.parent().map(|p| p.to_path_buf()) else {
            self.set_status("更新失败");
            msgbox::message_box(self.hwnd, "更新失败", "无法确定程序所在目录", true);
            return;
        };
        let workdir = match mb_update::online::ensure_update_dir(&app_dir) {
            Ok(w) => w,
            Err(e) => {
                self.set_status("无法在线更新");
                msgbox::message_box(
                    self.hwnd,
                    "无法在线更新",
                    &format!(
                        "{e}\n\n可手动下载：\n{}",
                        mb_update::online::RELEASES_URL
                    ),
                    true,
                );
                return;
            }
        };
        self.update_phase = UpdatePhase::Downloading;
        self.update_manual_requested = false;
        self.set_status(&format!("正在下载更新 v{}…", info.version));
        let slot = Arc::clone(&self.update_slot);
        let hwnd = self.hwnd;
        let version = info.version.clone();
        std::thread::spawn(move || {
            let dest = workdir.join("update.zip");
            let res = (|| -> Result<UpdateReady, String> {
                mb_update::online::download(
                    &info,
                    &dest,
                    mb_update::online::DOWNLOAD_TIMEOUT_MS,
                    None,
                )?;
                let staging = match mb_update::online::prepare_staging(&dest, &workdir) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = std::fs::remove_file(&dest);
                        return Err(e);
                    }
                };
                Ok(UpdateReady { version, staging })
            })();
            if let Ok(mut g) = slot.lock() {
                *g = Some(UpdateResult::Downloaded(res));
            }
            ui::post_message(hwnd, WM_APP_UPDATE_DONE, 0, 0);
        });
    }

    fn launch_update(&mut self, ready: UpdateReady) {
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                self.set_status("更新失败");
                msgbox::message_box(
                    self.hwnd,
                    "更新失败",
                    &format!("获取程序路径失败：{e}\n\n可手动下载：\n{}", mb_update::online::RELEASES_URL),
                    true,
                );
                return;
            }
        };
        let Some(app_dir) = exe.parent().map(|p| p.to_path_buf()) else {
            self.set_status("更新失败");
            msgbox::message_box(self.hwnd, "更新失败", "无法确定程序所在目录", true);
            return;
        };
        match mb_update::apply::launch(
            &app_dir,
            &ready.staging,
            std::process::id(),
            &ready.version,
            &exe,
        ) {
            Ok(_) => {
                self.set_status(&format!(
                    "正在更新到 v{}，程序会自动重启…",
                    ready.version
                ));
                let hwnd = self.hwnd;
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(UPDATE_EXIT_DELAY_MS));
                    ui::post_message(hwnd, WM_APP_UPDATE_EXIT, 0, 0);
                });
            }
            Err(e) => {
                self.set_status("更新失败");
                msgbox::message_box(
                    self.hwnd,
                    "更新失败",
                    &format!(
                        "无法启动替换器：{e}\n\n可手动下载：\n{}",
                        mb_update::online::RELEASES_URL
                    ),
                    true,
                );
            }
        }
    }

    // ---- 自绘绘制 -----------------------------------------------------------

    fn paint(&mut self, hwnd: Hwnd) {
        let Some(c) = crate::begin_paint(hwnd) else {
            return;
        };
        let t = Theme::current();
        c.fill(t.window_bg);
        self.hits.clear();
        let hover = self.hover;
        self.paint_topbar(&c, &t, hover);
        self.paint_sidebar(&c, &t, hover);
        self.paint_canvas(&c, &t, hover);
        self.paint_statusbar(&c, &t);
        c.end();
    }

    fn paint_topbar(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let ctx = Ctx::new(c, t, t.window_bg);
        c.round_rect(t.accent, 16, 9, 26, 26, 6);
        c.icon(t.accent_fg, 14, 16, 9, 26, 26, ICON_MONITOR);
        c.text_in(
            t.text,
            14,
            true,
            51,
            9,
            44,
            26,
            "场景台",
            TextAlign::Left,
            false,
        );
        let title_w = c.text_width(14, true, "场景台");
        let sub = format!("v{APP_VERSION}");
        c.text_in(
            t.muted,
            11,
            false,
            51 + title_w + 8,
            9,
            500,
            26,
            &sub,
            TextAlign::Left,
            true,
        );

        let specs: [(u32, &str, char); 3] = [
            (HIT_SETTINGS, "设置", ICON_SETTINGS),
            (HIT_HELP, "说明", ICON_HELP),
            (HIT_UPDATE, "更新", ICON_UPDATE),
        ];
        let bw = 66;
        let gap = 4;
        let start = WINDOW_W - 16 - (bw * 3 + gap * 2);
        // 「不息屏」滑块开关：紧挨「设置」左侧（文字 + 32×17 拨动开关）
        let ka_text = "不息屏";
        let ka_tw = c.text_width(11, true, ka_text);
        let ka_switch_x = start - 12 - 32;
        let ka_text_x = ka_switch_x - 6 - ka_tw;
        if hover == Some(HIT_KEEP_AWAKE) {
            c.round_rect(t.hover_on(t.window_bg), ka_text_x - 6, 7, 32 + 6 + ka_tw + 12, 30, 6);
        }
        ctx.switch(ka_switch_x, 13, self.cfg.keep_awake);
        c.text_in(
            if self.cfg.keep_awake { t.accent } else { t.sub },
            11,
            self.cfg.keep_awake,
            ka_text_x,
            9,
            ka_tw + 2,
            26,
            ka_text,
            TextAlign::Left,
            true,
        );
        self.hits.add(
            Rect::new(ka_text_x - 6, 6, 32 + 6 + ka_tw + 14, 32),
            HIT_KEEP_AWAKE,
        );
        for (i, (id, label, icon)) in specs.iter().enumerate() {
            let r = Rect::new(start + i as i32 * (bw + gap), 9, bw, 26);
            ctx.button(
                r,
                label,
                Some(*icon),
                BtnKind::Subtle,
                true,
                hover == Some(*id),
                false,
            );
            self.hits.add(r, *id);
        }
    }

    fn paint_sidebar(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let sb = t.sidebar_bg();
        c.rect(sb, 0, TOPBAR_H, SIDEBAR_W, STATUS_Y - TOPBAR_H);
        c.rect(t.divider, SIDEBAR_W, TOPBAR_H, 1, STATUS_Y - TOPBAR_H);
        let ctx = Ctx::new(c, t, sb);
        c.text_in(
            t.sub,
            11,
            true,
            16,
            54,
            100,
            16,
            "场景簿",
            TextAlign::Left,
            false,
        );
        c.text_in(
            t.muted,
            11,
            false,
            120,
            54,
            60,
            16,
            &format!("{} 个", self.cfg.snapshot_templates.len()),
            TextAlign::Right,
            false,
        );

        // 场景卡片列表（裁剪 + 滚轮滚动）
        let save = c.save_dc();
        c.clip_rect(0, TPL_LIST_Y, SIDEBAR_W, TPL_LIST_H);
        for (i, tpl) in self.cfg.snapshot_templates.iter().enumerate() {
            let y = TPL_LIST_Y + i as i32 * TPL_ITEM_STEP - self.tpl_scroll;
            if y + 44 < TPL_LIST_Y || y > TPL_LIST_Y + TPL_LIST_H {
                continue;
            }
            let id = HIT_TPL_BASE + i as u32;
            let selected = self.selected_tpl == Some(i);
            let hot = hover == Some(id);
            let r = Rect::new(10, y, 176, 44);
            if selected {
                c.round_rect(t.card, r.x, r.y, r.w, r.h, 7);
                c.round_stroke(t.card_border, r.x, r.y, r.w, r.h, 7, 1);
            } else if hot {
                c.round_rect(blend(0x7f7f7f, sb, 10), r.x, r.y, r.w, r.h, 7);
            }
            let ico_bg = if selected {
                t.accent_soft
            } else {
                blend(0x7f7f7f, sb, 12)
            };
            c.round_rect(ico_bg, 18, y + 9, 26, 26, 6);
            c.icon(
                if selected { t.accent } else { t.sub },
                13,
                18,
                y + 9,
                26,
                26,
                ICON_FOLDER,
            );
            c.text_in(
                t.text,
                12,
                true,
                52,
                y + 5,
                122,
                18,
                &tpl.name,
                TextAlign::Left,
                true,
            );
            c.text_in(
                t.sub,
                11,
                false,
                52,
                y + 22,
                122,
                16,
                &present::template_short_summary(tpl),
                TextAlign::Left,
                true,
            );
            if selected {
                c.ellipse(t.accent, 172, y + 19, 6, 6);
            }
            self.hits.add(r, id);
        }
        c.restore_dc(save);

        // 底部按钮
        let cap_r = Rect::new(10, STATUS_Y - 40, 116, 30);
        ctx.button(
            cap_r,
            "抓取当前",
            Some(ICON_ADD),
            BtnKind::Normal,
            true,
            hover == Some(HIT_CAPTURE),
            false,
        );
        self.hits.add(cap_r, HIT_CAPTURE);
        let more_r = Rect::new(132, STATUS_Y - 40, 54, 30);
        ctx.button(
            more_r,
            "",
            Some(ICON_MORE),
            BtnKind::Subtle,
            true,
            hover == Some(HIT_TPL_MORE),
            false,
        );
        self.hits.add(more_r, HIT_TPL_MORE);
    }

    fn paint_canvas(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let tpl = self
            .selected_tpl
            .and_then(|i| self.cfg.snapshot_templates.get(i))
            .cloned();
        let ctx = Ctx::new(c, t, t.window_bg);

        // 头部
        match &tpl {
            None => {
                c.text_in(
                    t.text,
                    16,
                    true,
                    CANVAS_X,
                    46,
                    500,
                    24,
                    "未选择场景",
                    TextAlign::Left,
                    true,
                );
                c.text_in(
                    t.sub,
                    11,
                    false,
                    CANVAS_X,
                    71,
                    520,
                    18,
                    "点「抓取当前」保存当前布局",
                    TextAlign::Left,
                    true,
                );
            }
            Some(tp) => {
                c.text_in(
                    t.text,
                    16,
                    true,
                    CANVAS_X,
                    46,
                    500,
                    24,
                    &tp.name,
                    TextAlign::Left,
                    true,
                );
                c.text_in(
                    t.sub,
                    11,
                    false,
                    CANVAS_X,
                    71,
                    520,
                    18,
                    &present::template_summary(tp),
                    TextAlign::Left,
                    true,
                );
            }
        }
        let quick_r = Rect::new(748, 52, 136, 30);
        ctx.button(
            quick_r,
            "调整当前场景",
            Some(ICON_TUNE),
            BtnKind::Primary,
            tpl.is_some(),
            hover == Some(HIT_QUICK),
            false,
        );
        if tpl.is_some() {
            self.hits.add(quick_r, HIT_QUICK);
        }

        // 偏离提示条
        if let Some(tp) = &tpl {
            let matched = if self.live.is_empty() {
                true
            } else {
                present::template_matches(tp, &self.live)
            };
            let strip = Rect::new(CANVAS_X, 96, CANVAS_W, 30);
            if matched {
                let bg = blend(t.ok, t.window_bg, 10);
                c.round_rect(bg, strip.x, strip.y, strip.w, strip.h, 6);
                c.round_stroke(
                    blend(t.ok, t.window_bg, 30),
                    strip.x,
                    strip.y,
                    strip.w,
                    strip.h,
                    6,
                    1,
                );
                c.icon(t.ok, 12, strip.x + 8, strip.y, 16, strip.h, ICON_CHECK);
                c.text_in(
                    t.text,
                    11,
                    false,
                    strip.x + 28,
                    strip.y,
                    strip.w - 36,
                    strip.h,
                    &format!("当前画面与「{}」一致", tp.name),
                    TextAlign::Left,
                    true,
                );
            } else {
                let bg = blend(t.warn, t.window_bg, 11);
                c.round_rect(bg, strip.x, strip.y, strip.w, strip.h, 6);
                c.round_stroke(
                    blend(t.warn, t.window_bg, 35),
                    strip.x,
                    strip.y,
                    strip.w,
                    strip.h,
                    6,
                    1,
                );
                c.icon(t.warn, 12, strip.x + 8, strip.y, 16, strip.h, ICON_WARN);
                let store_r = Rect::new(strip.x + strip.w - 8 - 84, strip.y + 3, 84, 24);
                let restore_r = Rect::new(store_r.x - 6 - 78, strip.y + 3, 78, 24);
                c.text_in(
                    t.text,
                    11,
                    false,
                    strip.x + 28,
                    strip.y,
                    restore_r.x - (strip.x + 28) - 8,
                    strip.h,
                    &format!(
                        "当前画面与「{}」不一致",
                        tp.name
                    ),
                    TextAlign::Left,
                    true,
                );
                ctx.button(
                    restore_r,
                    "应用场景",
                    None,
                    BtnKind::Normal,
                    true,
                    hover == Some(HIT_RESTORE_SCENE),
                    false,
                );
                self.hits.add(restore_r, HIT_RESTORE_SCENE);
                ctx.button(
                    store_r,
                    "保存配置",
                    None,
                    BtnKind::Primary,
                    true,
                    hover == Some(HIT_STORE_SCENE),
                    false,
                );
                self.hits.add(store_r, HIT_STORE_SCENE);
            }
        }

        self.paint_stage(c, t, hover);
        self.paint_stage_status(c, t);
        self.paint_dock_bright(c, t, hover, &tpl);
        self.paint_dock_plan(c, t, hover);
    }

    fn paint_stage(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let area = Rect::new(CANVAS_X, 134, CANVAS_W, 150);
        if self.monitors.is_empty() {
            c.text_in(
                t.muted,
                12,
                false,
                area.x,
                area.y + 60,
                area.w,
                20,
                "正在读取显示器状态…",
                TextAlign::Center,
                false,
            );
            return;
        }
        let n = self.monitors.len().min(4);
        let mut sizes: Vec<(i32, i32)> = Vec::new();
        for m in self.monitors.iter().take(n) {
            if m.primary {
                sizes.push((164, 92));
            } else if m.brightness.is_some() {
                sizes.push((128, 72));
            } else {
                sizes.push((104, 60));
            }
        }
        let gap = 18;
        let total: i32 = sizes.iter().map(|s| s.0).sum::<i32>() + gap * (n as i32 - 1);
        let mut x = area.x + (area.w - total).max(0) / 2;
        if total > area.w {
            x = area.x;
        }
        let save = c.save_dc();
        // 选中描边比屏幕外框再外扩 1px，裁剪区域需向上留出余量，否则顶边会被裁掉
        c.clip_rect(area.x, area.y - 4, area.w, area.h + 4);
        for i in 0..n {
            let (w, h) = sizes[i];
            let m = &self.monitors[i];
            let has_level = m.brightness.is_some();
            let selected = self.sel_mon.contains(&i);
            let id = HIT_MON_BASE + i as u32;
            let hot = hover == Some(id) || hover == Some(HIT_MON_TAG_BASE + i as u32);
            let display_y = area.y + 4 + (92 - h) / 2;
            let bezel = Rect::new(x - 5, display_y - 5, w + 10, h + 10);
            c.round_rect(t.bezel, bezel.x, bezel.y, bezel.w, bezel.h, 8);
            // 枚举到的显示器按「点亮」呈现；亮度读不到时数值显示 —（不伪造熄灭）
            c.round_rect(t.screen_on, x, display_y, w, h, 4);
            let mw = ((w as f64) * 0.46) as i32;
            let mh = ((h as f64) * 0.56) as i32;
            let wx = x + (w - mw) / 2;
            let wy = display_y + (h - mh) / 2;
            let win_bg = if t.dark { 0x3a4049 } else { 0xf7fafd };
            c.round_rect(win_bg, wx, wy, mw, mh, 3);
            let bar = if t.dark { 0x9fb3c8 } else { 0x9bb4cc };
            c.rect(bar, wx + 4, wy + 4, mw - 8, 2);
            for k in 0..3 {
                let lw = (mw - 8) / 4;
                c.rect(
                    blend(bar, win_bg, 55),
                    wx + 4 + k * ((mw - 8) / 3),
                    wy + 9,
                    lw,
                    2,
                );
            }
            if selected {
                c.round_stroke(
                    t.accent,
                    bezel.x - 1,
                    bezel.y - 1,
                    bezel.w + 2,
                    bezel.h + 2,
                    9,
                    2,
                );
            } else if hot {
                c.round_stroke(
                    blend(t.accent, t.window_bg, 45),
                    bezel.x - 1,
                    bezel.y - 1,
                    bezel.w + 2,
                    bezel.h + 2,
                    9,
                    1,
                );
            }
            // 支架与底座
            let stand_w = (w / 4).max(26);
            let stand_x = x + (w - stand_w) / 2;
            let stand_y = bezel.y + bezel.h;
            let stand_c = if t.dark { 0x2e3136 } else { 0x3a3d42 };
            let base_c = if t.dark { 0x2a2c30 } else { 0x33363b };
            c.rect(stand_c, stand_x, stand_y, stand_w, 7);
            let base_w = ((w as f64) * 0.42) as i32;
            c.round_rect(base_c, x + (w - base_w) / 2, stand_y + 7, base_w, 4, 2);

            // 标签
            let short = present::monitor_name(&self.cfg, &m.anchor, &m.label);
            let lv_text = match m.brightness {
                Some(b) => format!("{b}%"),
                None => "—".to_string(),
            };
            let name_w = c.text_width(11, true, &short).min(112);
            let pr_w = if m.primary {
                c.text_width(10, false, "主屏") + 10
            } else {
                0
            };
            let lv_w = c.text_width(11, true, &lv_text);
            let tag_w =
                8 + 6 + 5 + name_w + if m.primary { 4 + pr_w + 4 } else { 0 } + 6 + lv_w + 8;
            let tag_h = 22;
            let tag_x = x + (w - tag_w) / 2;
            let tag_y = stand_y + 7 + 4 + 7;
            let tag_bg = if selected {
                t.accent_soft
            } else {
                blend(0x7f7f7f, t.window_bg, 10)
            };
            c.round_rect(tag_bg, tag_x, tag_y, tag_w, tag_h, 11);
            let dotc = if has_level { t.ok } else { t.muted };
            c.ellipse(dotc, tag_x + 8, tag_y + (tag_h - 6) / 2, 6, 6);
            let mut tx = tag_x + 8 + 6 + 5;
            c.text_in(
                t.text,
                11,
                true,
                tx,
                tag_y,
                name_w,
                tag_h,
                &short,
                TextAlign::Left,
                true,
            );
            tx += name_w;
            if m.primary {
                tx += 4;
                c.round_rect(blend(0x7f7f7f, tag_bg, 13), tx, tag_y + 3, pr_w, 16, 3);
                c.text_in(
                    t.sub,
                    10,
                    false,
                    tx,
                    tag_y + 3,
                    pr_w,
                    16,
                    "主屏",
                    TextAlign::Center,
                    false,
                );
                tx += pr_w + 4;
            }
            tx += 2;
            c.text_in(
                if has_level { t.accent } else { t.muted },
                11,
                true,
                tx,
                tag_y,
                lv_w + 6,
                tag_h,
                &lv_text,
                TextAlign::Left,
                false,
            );

            let (body_hr, tag_hr) = monitor_hit_rects(bezel, tag_x, tag_y, tag_w, tag_h);
            self.hits.add(body_hr, id);
            // 标签后加，命中优先于本体：仅标签双击触发重命名
            self.hits.add(tag_hr, HIT_MON_TAG_BASE + i as u32);
            x += w + gap;
        }
        c.restore_dc(save);
    }

    fn paint_stage_status(&self, c: &Canvas, t: &Theme) {
        let y = 288;
        let v0 = self.verdict.0.as_str();
        let v1 = self.verdict.1.as_str();
        let dot_c = if v0.is_empty() {
            t.muted
        } else if v0.contains("点亮") || v0.contains("活动") || v0.contains("已读取") {
            t.ok
        } else {
            t.warn
        };
        c.ellipse(dot_c, 214, y + 5, 8, 8);
        let text0 = if v0.is_empty() {
            "正在读取显示器状态…"
        } else {
            v0
        };
        let w0 = c.text_width(11, true, text0).min(300);
        c.text_in(
            t.text,
            11,
            true,
            228,
            y,
            w0 + 8,
            18,
            text0,
            TextAlign::Left,
            true,
        );
        let selected_n = self.sel_mon.len();
        let right_text = format!("亮度写回：已选 {selected_n} 台");
        let rw = c.text_width(11, false, &right_text);
        // 右缘与画布右边界 884 对齐（x + w = 884，多出的 2px 只做防抖不改变右缘）
        c.text_in(
            t.sub,
            11,
            false,
            882 - rw,
            y,
            rw + 2,
            18,
            &right_text,
            TextAlign::Right,
            true,
        );
        let d_x = 228 + w0 + 12;
        let d_w = 884 - rw - 10 - d_x;
        if d_w > 20 {
            // 状态行的依据文案只保留结论部分（去掉「依据：」前缀与长免责声明），避免主界面说明文字过长
            let short = if v1.is_empty() {
                "当场读取"
            } else {
                v1.split('｜').next().unwrap_or(v1).trim_start_matches("依据：")
            };
            c.text_in(
                t.sub,
                11,
                false,
                d_x,
                y,
                d_w,
                18,
                &format!("· {short}"),
                TextAlign::Left,
                true,
            );
        }
    }

    fn paint_dock_bright(
        &mut self,
        c: &Canvas,
        t: &Theme,
        hover: Option<u32>,
        _tpl: &Option<SnapshotTemplate>,
    ) {
        let card = Rect::new(CANVAS_X, 310, CANVAS_W, 140);
        let ctx = Ctx::new(c, t, t.card);
        ctx.card(card);
        let ix = card.x + 12;
        let ir = card.x + card.w - 12;
        let ty = card.y + 10;

        c.text_in(
            t.text,
            12,
            true,
            ix,
            ty,
            80,
            22,
            "亮度与熄屏",
            TextAlign::Left,
            false,
        );
        let hint = if self.sel_mon.is_empty() {
            "未选中任何显示器 — 点击屏幕选择（Ctrl/Shift 多选）".to_string()
        } else {
            let names: Vec<String> = self
                .sel_mon
                .iter()
                .filter_map(|i| self.monitors.get(*i))
                .map(|m| present::monitor_name(&self.cfg, &m.anchor, &m.label))
                .collect();
            format!("作用于已选 {} 台：{}", names.len(), names.join("、"))
        };
        let chip_w = 46;
        let chip_gap = 6;
        let chips_total = chip_w * 3 + chip_gap * 2;
        let chips_x = ir - chips_total;
        c.text_in(
            t.sub,
            11,
            false,
            ix + 78,
            ty,
            chips_x - (ix + 78) - 8,
            22,
            &hint,
            TextAlign::Left,
            true,
        );
        for i in 0..3 {
            let p = self
                .cfg
                .presets
                .get(i)
                .copied()
                .unwrap_or([0u8, 75, 100][i]);
            let r = Rect::new(
                chips_x + i as i32 * (chip_w + chip_gap),
                card.y + 9,
                chip_w,
                24,
            );
            let enabled = i < self.cfg.presets.len();
            ctx.button(
                r,
                &format!("{p}%"),
                None,
                BtnKind::Normal,
                enabled,
                hover == Some(HIT_PRESET_BASE + i as u32),
                false,
            );
            if enabled {
                self.hits.add(r, HIT_PRESET_BASE + i as u32);
            }
        }

        // 大数值 + 滑块
        let row_y = card.y + 34;
        let sel_level = self.drag_level.or_else(|| self.selected_level());
        match sel_level {
            Some(lv) => {
                let s = lv.to_string();
                let nw = c.text_width(32, true, &s).max(24);
                c.text_in(
                    t.text,
                    32,
                    true,
                    ix,
                    row_y,
                    nw + 2,
                    46,
                    &s,
                    TextAlign::Right,
                    false,
                );
                c.text_in(
                    t.sub,
                    13,
                    true,
                    ix + nw + 5,
                    row_y + 10,
                    18,
                    30,
                    "%",
                    TextAlign::Left,
                    false,
                );
            }
            None => {
                // 读不到亮度 / 没选屏时不再画大号「—」（28px 粗破折号会被看成残留的滑块），
                // 改为与提示同色的小字说明当前状态
                let label = if self.sel_mon.is_empty() {
                    "未选屏"
                } else {
                    "亮度不可读"
                };
                c.text_in(
                    t.muted,
                    13,
                    false,
                    ix,
                    row_y,
                    120,
                    46,
                    label,
                    TextAlign::Left,
                    true,
                );
            }
        }
        let cy = row_y + 23;
        let track_bg = blend(t.accent, blend(0x7f7f7f, t.card, 28), 35);
        c.round_rect(track_bg, TRACK_X, cy - 2, TRACK_W, 4, 2);
        if let Some(lv) = sel_level {
            let fill_w = (TRACK_W as f64 * lv as f64 / 100.0).round() as i32;
            if fill_w > 0 {
                c.round_rect(t.accent, TRACK_X, cy - 2, fill_w.max(4), 4, 2);
            }
            let cx = TRACK_X + fill_w;
            // 滑块圆点：4px 轨道上只用 8px 实心点，去掉原先 18px 的粗外环
            c.ellipse(t.accent, cx - 4, cy - 4, 8, 8);
        }
        self.hits.add(slider_rect(), HIT_SLIDER);
        c.text_in(
            t.muted,
            11,
            false,
            TRACK_X + TRACK_W + 10,
            row_y,
            60,
            46,
            "松手写回",
            TextAlign::Right,
            false,
        );

        ctx.divider(ix, card.y + 88, card.w - 24);

        // 亮灭按钮行
        let py = card.y + 96;
        let off_sel = Rect::new(ix, py, 92, 28);
        let on_sel = Rect::new(ix + 98, py, 92, 28);
        let sep_x = ix + 200;
        let off_all = Rect::new(ix + 212, py, 84, 28);
        let on_all = Rect::new(ix + 304, py, 84, 28);
        ctx.button(
            off_sel,
            "熄灭所选",
            Some(ICON_POWER),
            BtnKind::Normal,
            true,
            hover == Some(HIT_OFF_SEL),
            false,
        );
        self.hits.add(off_sel, HIT_OFF_SEL);
        ctx.button(
            on_sel,
            "点亮所选",
            Some(ICON_MONITOR),
            BtnKind::Normal,
            true,
            hover == Some(HIT_ON_SEL),
            false,
        );
        self.hits.add(on_sel, HIT_ON_SEL);
        c.rect(t.divider, sep_x, py + 5, 1, 18);
        ctx.button(
            off_all,
            "整组熄灭",
            None,
            BtnKind::Normal,
            true,
            hover == Some(HIT_OFF_ALL),
            false,
        );
        self.hits.add(off_all, HIT_OFF_ALL);
        ctx.button(
            on_all,
            "整组点亮",
            None,
            BtnKind::Normal,
            true,
            hover == Some(HIT_ON_ALL),
            false,
        );
        self.hits.add(on_all, HIT_ON_ALL);

        if let Some(s) = &self.switch_countdown {
            let text = format!("{} 秒后切换到「{}」", s.left, s.name);
            let cancel_r = Rect::new(ir - 56, py, 56, 28);
            ctx.button(
                cancel_r,
                "取消",
                None,
                BtnKind::Normal,
                true,
                hover == Some(HIT_CANCEL_SWITCH),
                false,
            );
            self.hits.add(cancel_r, HIT_CANCEL_SWITCH);
            let text_x = ix + 304 + 84 + 8;
            c.text_in(
                t.warn,
                11,
                false,
                text_x,
                py,
                cancel_r.x - text_x - 8,
                28,
                &text,
                TextAlign::Right,
                true,
            );
        }
    }

    fn paint_dock_plan(&mut self, c: &Canvas, t: &Theme, hover: Option<u32>) {
        let card = Rect::new(CANVAS_X, 458, CANVAS_W, 212);
        let ctx = Ctx::new(c, t, t.card);
        ctx.card(card);
        let ix = card.x + 12;
        let ir = card.x + card.w - 12;
        let inner_w = card.w - 24;
        let ty = card.y + 12;

        c.text_in(
            t.text,
            12,
            true,
            ix,
            ty,
            80,
            22,
            "定时恢复",
            TextAlign::Left,
            false,
        );
        let plan_on = self.plan_switch_on();
        let state_text = if plan_on { "已启用" } else { "已停用" };
        let tw = c.text_width(11, false, state_text);
        let switch_x = ir - tw - 7 - 32;
        ctx.switch(switch_x, ty + 2, plan_on);
        c.text_in(
            t.sub,
            11,
            false,
            switch_x + 39,
            ty,
            tw + 6,
            22,
            state_text,
            TextAlign::Left,
            false,
        );
        self.hits.add(
            Rect::new(switch_x - 4, ty, ir - switch_x + 4, 22),
            HIT_PLAN_SWITCH,
        );

        // 下一次提示：与计划行同源，直接使用系统任务返回的 NextRunTime
        let ny = card.y + 38;
        let line = present::next_plan_line(&self.cfg, &self.plan_next, self.statuses_loaded);
        c.ellipse(t.accent, ix + 2, ny + 6, 6, 6);
        c.text_in(
            t.sub,
            11,
            false,
            ix + 14,
            ny,
            inner_w - 14,
            18,
            &line,
            TextAlign::Left,
            true,
        );

        // 计划表
        let list_y = card.y + 62;
        let save = c.save_dc();
        c.clip_rect(ix, list_y, inner_w, PLAN_LIST_H);
        if self.cfg.snapshot_schedules.is_empty() {
            c.text_in(
                t.muted,
                11,
                false,
                ix,
                list_y + 28,
                inner_w,
                20,
                "还没有定时计划",
                TextAlign::Center,
                false,
            );
        }
        for (i, sch) in self.cfg.snapshot_schedules.iter().enumerate() {
            let y = list_y + i as i32 * PLAN_ROW_STEP - self.plan_scroll;
            if y + 26 < list_y || y > list_y + PLAN_LIST_H {
                continue;
            }
            let id = HIT_PLAN_BASE + i as u32;
            let selected = self.selected_plan == Some(i);
            let hot = hover == Some(id);
            if selected {
                c.round_rect(t.accent_soft, ix, y, inner_w, 26, 6);
            } else if hot {
                c.round_rect(t.hover_on(t.card), ix, y, inner_w, 26, 6);
            }
            c.text_in(
                t.text,
                12,
                true,
                ix + 8,
                y,
                46,
                26,
                &sch.time,
                TextAlign::Left,
                false,
            );
            c.text_in(
                t.sub,
                11,
                false,
                ix + 58,
                y,
                64,
                26,
                &mb_domain::timeutil::days_label(&sch.days),
                TextAlign::Left,
                true,
            );
            let tpl_name = self
                .cfg
                .snapshot_templates
                .iter()
                .find(|x| x.id == sch.template)
                .map(|x| x.name.as_str())
                .unwrap_or("（模板已丢失）");
            // 状态列右缘与卡片内容右边界 ir 对齐，模板名区随之收窄避免与状态列重叠
            let status_w = 300;
            let status_x = ir - status_w;
            let name_x = ix + 128;
            let name_w = (status_x - 8 - name_x).max(120);
            c.text_in(
                t.text,
                12,
                false,
                name_x,
                y,
                name_w,
                26,
                tpl_name,
                TextAlign::Left,
                true,
            );
            let status_text: String = match self.plan_status.get(&sch.id) {
                Some(s) => s.clone(),
                None if self.statuses_loaded => describe_status(None),
                None => "状态读取中".to_string(),
            };
            let sc = if status_text.contains("正常") {
                t.ok
            } else if status_text.contains("读取") || status_text.contains("未知") {
                t.muted
            } else {
                t.warn
            };
            c.text_in(
                sc,
                11,
                false,
                status_x,
                y,
                status_w,
                26,
                &status_text,
                TextAlign::Right,
                true,
            );
            self.hits.add(Rect::new(ix, y, inner_w, 26), id);
        }
        c.restore_dc(save);

        // 操作按钮行
        let ay = card.y + 168;
        let new_r = Rect::new(ix, ay, 94, 28);
        let run_r = Rect::new(ix + 100, ay, 94, 28);
        let edit_r = Rect::new(ix + 200, ay, 62, 28);
        let del_r = Rect::new(ix + 268, ay, 78, 28);
        ctx.button(
            new_r,
            "新建计划",
            Some(ICON_ADD),
            BtnKind::Normal,
            true,
            hover == Some(HIT_PLAN_NEW),
            false,
        );
        self.hits.add(new_r, HIT_PLAN_NEW);
        ctx.button(
            run_r,
            "立即执行",
            Some(ICON_PLAY),
            BtnKind::Normal,
            true,
            hover == Some(HIT_PLAN_RUN),
            false,
        );
        self.hits.add(run_r, HIT_PLAN_RUN);
        ctx.button(
            edit_r,
            "编辑",
            None,
            BtnKind::Normal,
            true,
            hover == Some(HIT_PLAN_EDIT),
            false,
        );
        self.hits.add(edit_r, HIT_PLAN_EDIT);
        ctx.button(
            del_r,
            "删除",
            Some(ICON_DELETE),
            BtnKind::Danger,
            true,
            hover == Some(HIT_PLAN_DEL),
            false,
        );
        self.hits.add(del_r, HIT_PLAN_DEL);
    }

    fn paint_statusbar(&self, c: &Canvas, t: &Theme) {
        c.rect(t.divider, 0, STATUS_Y, WINDOW_W, 1);
        c.text_in(
            t.sub,
            11,
            false,
            16,
            STATUS_Y + 1,
            640,
            30,
            &self.status_text,
            TextAlign::Left,
            true,
        );
        c.text_in(
            t.muted,
            11,
            false,
            644,
            STATUS_Y + 1,
            240,
            30,
            &format!("v{APP_VERSION} · 原生 Win32"),
            TextAlign::Right,
            true,
        );
    }

    // ---- 自绘交互 -----------------------------------------------------------

    fn logical_xy(&self, hwnd: Hwnd, lparam: isize) -> (i32, i32) {
        let (px, py) = ui::mouse_xy(lparam);
        let dpi = ui::dpi_of(hwnd).max(96);
        (ui::to_logical(dpi, px), ui::to_logical(dpi, py))
    }

    fn level_from_x(&self, x: i32) -> u8 {
        let frac = ((x - TRACK_X) as f64 / TRACK_W as f64).clamp(0.0, 1.0);
        (frac * 100.0).round() as u8
    }

    fn on_mouse_down(&mut self, hwnd: Hwnd, lparam: isize) {
        let (x, y) = self.logical_xy(hwnd, lparam);
        if self.hits.hit(x, y) == Some(HIT_SLIDER) {
            if self.selected_level().is_some() {
                self.drag_level = Some(self.level_from_x(x));
                ui::set_capture(hwnd, true);
                ui::invalidate(hwnd);
            } else {
                self.set_status("请先在上方列表选中显示器");
            }
        }
    }

    fn on_mouse_move(&mut self, hwnd: Hwnd, wparam: usize, lparam: isize) {
        let (x, y) = self.logical_xy(hwnd, lparam);
        if self.drag_level.is_some() && wparam & ui::MK_LBUTTON != 0 {
            let lv = self.level_from_x(x);
            if self.drag_level != Some(lv) {
                self.drag_level = Some(lv);
                ui::invalidate(hwnd);
            }
            return;
        }
        let h = self.hits.hit(x, y);
        if h != self.hover {
            self.hover = h;
            ui::invalidate(hwnd);
        }
        let clickable =
            h.is_some() && !(h == Some(HIT_SLIDER) && self.selected_level().is_none());
        ui::set_cursor_hand(clickable);
    }

    fn on_mouse_up(&mut self, hwnd: Hwnd, wparam: usize, lparam: isize) {
        let (x, y) = self.logical_xy(hwnd, lparam);
        if let Some(lv) = self.drag_level.take() {
            ui::set_capture(hwnd, false);
            self.apply_level(lv);
            ui::invalidate(hwnd);
            return;
        }
        let hit = self.hits.hit(x, y);
        let Some(id) = hit else { return };
        self.on_action(id, wparam);
    }

    fn on_dblclk(&mut self, hwnd: Hwnd, lparam: isize) {
        let (x, y) = self.logical_xy(hwnd, lparam);
        if let Some(id) = self.hits.hit(x, y) {
            if (HIT_TPL_BASE..HIT_TPL_BASE + 64).contains(&id) {
                let i = (id - HIT_TPL_BASE) as usize;
                if i < self.cfg.snapshot_templates.len() {
                    self.selected_tpl = Some(i);
                    ui::invalidate(hwnd);
                    self.switch_scene(i, true);
                }
            } else if (HIT_MON_TAG_BASE..HIT_MON_TAG_BASE + 32).contains(&id) {
                // 双击显示器标签：按稳定锚点重命名（清空输入框即恢复默认名称）
                let i = (id - HIT_MON_TAG_BASE) as usize;
                let Some((anchor, base, initial)) = self.monitors.get(i).map(|m| {
                    let base = present::monitor_short_name(&m.label);
                    let anchor = m.anchor.clone();
                    let initial = if anchor.is_empty() {
                        self.cfg.monitor_names.get(&base).cloned().unwrap_or_default()
                    } else {
                        self.cfg
                            .monitor_names
                            .get(&anchor)
                            .or_else(|| self.cfg.monitor_names.get(&base))
                            .cloned()
                            .unwrap_or_default()
                    };
                    (anchor, base, initial)
                }) else {
                    return;
                };
                if let Some(newname) =
                    crate::dialogs::rename_monitor(hwnd, "重命名显示器", &initial)
                {
                    let trimmed = newname.trim();
                    let key = if anchor.is_empty() { base.clone() } else { anchor };
                    if key != base {
                        self.cfg.monitor_names.remove(&base);
                    }
                    if trimmed.is_empty() {
                        self.cfg.monitor_names.remove(&key);
                    } else {
                        self.cfg.monitor_names.insert(key, trimmed.to_string());
                    }
                    self.save_cfg();
                    self.set_status("显示器名称已更新");
                    ui::invalidate(hwnd);
                }
            }
        }
    }

    fn on_wheel(&mut self, hwnd: Hwnd, wparam: usize, lparam: isize) {
        let (sx, sy) = ui::mouse_xy(lparam);
        let (cx, cy) = ui::screen_to_client(hwnd, sx, sy);
        let dpi = ui::dpi_of(hwnd).max(96);
        let x = ui::to_logical(dpi, cx);
        let y = ui::to_logical(dpi, cy);
        let delta = ui::wheel_delta(wparam);
        let step = if delta > 0 { -1 } else { 1 };
        if x < SIDEBAR_W && (TPL_LIST_Y..=TPL_LIST_Y + TPL_LIST_H).contains(&y) {
            self.tpl_scroll += step * TPL_ITEM_STEP;
            let n = self.cfg.snapshot_templates.len() as i32;
            let max_scroll = (n * TPL_ITEM_STEP - 2 - TPL_LIST_H).max(0);
            self.tpl_scroll = self.tpl_scroll.clamp(0, max_scroll);
            ui::invalidate(hwnd);
        } else if (PLAN_LIST_Y..=PLAN_LIST_Y + PLAN_LIST_H).contains(&y) {
            self.plan_scroll += step * PLAN_ROW_STEP;
            let n = self.cfg.snapshot_schedules.len() as i32;
            let max_scroll = (n * PLAN_ROW_STEP - 2 - PLAN_LIST_H).max(0);
            self.plan_scroll = self.plan_scroll.clamp(0, max_scroll);
            ui::invalidate(hwnd);
        }
    }

    fn select_monitor(&mut self, idx: usize, mods: usize) {
        if idx >= self.monitors.len() {
            return;
        }
        let ctrl = mods & ui::MK_CONTROL != 0;
        let shift = mods & ui::MK_SHIFT != 0;
        if shift && !self.sel_mon.is_empty() {
            let a = self.mon_anchor.min(self.monitors.len() - 1);
            let (lo, hi) = if a <= idx { (a, idx) } else { (idx, a) };
            self.sel_mon = (lo..=hi).collect();
        } else if ctrl {
            if let Some(pos) = self.sel_mon.iter().position(|i| *i == idx) {
                self.sel_mon.remove(pos);
            } else {
                self.sel_mon.push(idx);
                self.sel_mon.sort_unstable();
            }
            self.mon_anchor = idx;
        } else {
            self.sel_mon = vec![idx];
            self.mon_anchor = idx;
        }
        ui::invalidate(self.hwnd);
    }

    fn on_action(&mut self, id: u32, mods: usize) {
        if (HIT_PRESET_BASE..HIT_PRESET_BASE + 3).contains(&id) {
            let i = (id - HIT_PRESET_BASE) as usize;
            if let Some(level) = self.cfg.presets.get(i).copied() {
                self.apply_level(level);
            }
            return;
        }
        if (HIT_TPL_BASE..HIT_TPL_BASE + 64).contains(&id) {
            let i = (id - HIT_TPL_BASE) as usize;
            if i < self.cfg.snapshot_templates.len() {
                self.selected_tpl = Some(i);
                ui::invalidate(self.hwnd);
            }
            return;
        }
        if (HIT_MON_BASE..HIT_MON_BASE + 32).contains(&id) {
            let i = (id - HIT_MON_BASE) as usize;
            self.select_monitor(i, mods);
            return;
        }
        if (HIT_MON_TAG_BASE..HIT_MON_TAG_BASE + 32).contains(&id) {
            let i = (id - HIT_MON_TAG_BASE) as usize;
            self.select_monitor(i, mods);
            return;
        }
        if (HIT_PLAN_BASE..HIT_PLAN_BASE + 64).contains(&id) {
            let i = (id - HIT_PLAN_BASE) as usize;
            if i < self.cfg.snapshot_schedules.len() {
                self.selected_plan = Some(i);
                ui::invalidate(self.hwnd);
            }
            return;
        }
        match id {
            HIT_KEEP_AWAKE => self.toggle_keep_awake(),
            HIT_SETTINGS => self.open_settings(),
            HIT_HELP => self.show_help(),
            HIT_UPDATE => self.show_update(),
            HIT_CAPTURE => self.dispatch(Op::CaptureTemplate, Tag::CaptureNew),
            HIT_TPL_MORE => self.show_tpl_menu(),
            HIT_QUICK => self.open_quick(false),
            HIT_RESTORE_SCENE => {
                if let Some(idx) = self.selected_tpl {
                    self.switch_scene(idx, true);
                }
            }
            HIT_STORE_SCENE => self.dispatch(Op::CaptureTemplate, Tag::CaptureStore),
            HIT_OFF_SEL => {
                let ids = self.selected_indices();
                self.request_off(ids);
            }
            HIT_ON_SEL => {
                let ids = self.selected_indices();
                self.screen_on(ids);
            }
            HIT_OFF_ALL => {
                let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                self.request_off(all);
            }
            HIT_ON_ALL => {
                let all: Vec<u32> = self.monitors.iter().map(|m| m.index).collect();
                self.screen_on(all);
            }
            HIT_CANCEL_SWITCH => self.cancel_switch(true),
            HIT_PLAN_SWITCH => {
                let on = !self.plan_switch_on();
                self.toggle_plan_enabled(on);
            }
            HIT_PLAN_NEW => self.open_schedule_editor(None, None),
            HIT_PLAN_RUN => self.run_selected_plan(),
            HIT_PLAN_EDIT => {
                if let Some(i) = self.selected_plan {
                    self.open_schedule_editor(Some(i), None);
                } else {
                    self.set_status("先选择一个定时计划");
                }
            }
            HIT_PLAN_DEL => self.delete_plan(),
            _ => {}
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
        ui::kill_timer(self.hwnd, TIMER_UPDATE_CHECK);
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
                self.hwnd = hwnd;
                Some(0)
            }
            WM_APP_INIT => {
                self.on_started();
                Some(0)
            }
            ui::WM_ERASEBKGND_MSG => Some(1),
            ui::WM_PAINT_MSG => {
                self.paint(hwnd);
                Some(0)
            }
            ui::WM_MOUSEMOVE_MSG => {
                self.on_mouse_move(hwnd, wparam, lparam);
                Some(0)
            }
            ui::WM_LBUTTONDOWN_MSG => {
                self.on_mouse_down(hwnd, lparam);
                Some(0)
            }
            ui::WM_LBUTTONUP_MSG => {
                self.on_mouse_up(hwnd, wparam, lparam);
                Some(0)
            }
            WM_LBUTTONDBLCLK_MSG => {
                self.on_dblclk(hwnd, lparam);
                Some(0)
            }
            ui::WM_MOUSEWHEEL_MSG => {
                self.on_wheel(hwnd, wparam, lparam);
                Some(0)
            }
            ui::WM_KEYDOWN_MSG => None,
            ui::WM_COMMAND => Some(0),
            ui::WM_TIMER => {
                // 模态/菜单/消息框打开期间暂停倒计时与静默更新检查，关闭后自然恢复。
                if ui::is_modal_active() {
                    return Some(0);
                }
                if wparam == TIMER_COUNTDOWN {
                    self.on_countdown_tick();
                } else if wparam == TIMER_UPDATE_CHECK {
                    ui::kill_timer(self.hwnd, TIMER_UPDATE_CHECK);
                    self.start_silent_update_check();
                }
                Some(0)
            }
            ui::WM_APP_OP_DONE => {
                if ui::is_modal_active() {
                    ui::post_message(self.hwnd, msg, wparam, lparam);
                } else {
                    self.on_op_done();
                }
                Some(0)
            }
            WM_APP_UPDATE_DONE => {
                if ui::is_modal_active() {
                    ui::post_message(self.hwnd, msg, wparam, lparam);
                } else {
                    self.on_update_result();
                }
                Some(0)
            }
            WM_APP_UPDATE_EXIT => {
                if ui::is_modal_active() {
                    ui::post_message(self.hwnd, msg, wparam, lparam);
                } else {
                    ui::destroy_window(self.hwnd);
                }
                Some(0)
            }
            ui::WM_TRAY_CALLBACK => {
                if !ui::is_modal_active() {
                    self.on_tray_callback(lparam);
                }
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
                ui::invalidate(self.hwnd);
                None
            }
            _ => None,
        }
    }
}

fn update_prompt(info: &mb_update::manifest::Manifest) -> String {
    let notes = info.notes.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut text = format!(
        "当前 v{APP_VERSION} → 最新 v{}（更新包 {}）",
        info.version,
        mb_update::manifest::human_size(info.size)
    );
    if !notes.is_empty() {
        text.push_str("\n\n");
        text.extend(notes.chars().take(300));
    }
    text.push_str("\n\n下载完成后程序会自动关闭、替换文件并重新启动。");
    text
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_maps_track_endpoints_to_0_and_100() {
        let hit = slider_rect();
        assert!(hit.contains(TRACK_X, hit.y + 1));
        assert!(hit.contains(TRACK_X + TRACK_W, hit.y + 1));
        assert!(TRACK_X > hit.x && TRACK_X + TRACK_W < hit.x + hit.w);
    }

    #[test]
    fn monitor_body_hit_does_not_include_label() {
        let bezel = Rect::new(100, 50, 120, 80);
        let (body, tag) = monitor_hit_rects(bezel, 110, 160, 80, 22);
        assert!(body.contains(150, 90));
        assert!(!body.contains(150, 165));
        assert!(tag.contains(150, 165));
        assert!(!tag.contains(150, 90));
    }

    #[test]
    fn plan_state_rollback_only_touches_plan_fields() {
        let mut cfg = Config {
            enabled: true,
            restore_seconds: 9,
            ..Config::default()
        };
        cfg.snapshot_schedules.push(SnapshotSchedule {
            id: "bbbbbbbb".into(),
            template: "aaaaaaaa".into(),
            time: "21:00".into(),
            days: vec![1],
        });
        let base = PlanState::capture(&cfg);
        cfg.enabled = false;
        cfg.snapshot_schedules.clear();
        cfg.window_follow = false;
        base.apply(&mut cfg);
        assert!(cfg.enabled);
        assert_eq!(cfg.snapshot_schedules.len(), 1);
        assert_eq!(cfg.restore_seconds, 9);
        assert!(!cfg.window_follow);
    }
}
