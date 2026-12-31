//! 主窗口「场景台」：全自绘 GDI 界面（场景簿 + 合成屏舞台 + 亮度控制坞 + 定时恢复坞 + 调整场景浮层）。

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use mb_config::{Config, ConfigStore, RuntimeCache};
use mb_domain::{SnapshotSchedule, SnapshotTemplate, APP_TITLE, APP_VERSION};
use mb_platform::autostart;
use mb_platform::paint::{Canvas, Color, TextAlign};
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

mod actions;
mod core;
mod input;
mod paint;
mod paint_dock;
mod update;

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
