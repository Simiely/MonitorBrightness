//! 拓扑熄/亮与护栏（从 hw/topology.py 等价迁移）。
//!
//! 断开/接回/主屏交接/位置摆放。真正的 Win32 调用集中在 `ccd.rs` / `geometry.rs` /
//! `winfollow.rs`；本文件把「计划决策」（纯函数）与「执行时序」分层，便于测试。
//!
//! 与 Python 的差异（工程实现层面）：
//! - `cfg` 用 [`TopologyConfig`] 表示（只含拓扑用到的 `monitor_anchors` /
//!   `monitor_positions` / `window_follow` 三个字段），避免与 `mb-config` 循环依赖；
//! - `topology_off` 不再自己 `save_config`：传入 `Some(cfg)` 时调用期间会更新
//!   `monitor_positions`（与 Python 一样发生在提交之前），调用方在返回后负责落盘；
//! - `topology_on` 的 `write_event_log` 文案放在 [`TopologyOnOutcome::events`]，
//!   由调用方写 events.log；
//! - diag.log 的 `dlog` 调用未迁移（平台层无日志依赖）。


use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::ccd::{ccd_probe_topology, ccd_query_raw, ccd_rc_hint, RawPathRow, TopologyRow};
use crate::geometry::Rect;
// ---- 配置与枚举输入 -----------------------------------------------------------

/// 拓扑函数用到的配置切片（与 `mb_config::Config` 解耦；调用方按需转换）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyConfig {
    /// 配置里的 `monitor_anchors`：用户勾选的显示器锚点
    pub monitor_anchors: Vec<String>,
    /// 配置里的 `monitor_positions`：锚点 → `(x, y, w, h)`（断开前抓的摆放偏好）
    pub monitor_positions: BTreeMap<String, Rect>,
    /// 配置里的 `window_follow`（缺省 true）
    pub window_follow: bool,
}

impl Default for TopologyConfig {
    fn default() -> Self {
        Self {
            monitor_anchors: Vec::new(),
            monitor_positions: BTreeMap::new(),
            window_follow: true,
        }
    }
}

/// 拓扑动作用到的显示器枚举信息（对应 Python `enumerate_targets()` 的 index/dev/primary）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DisplayTarget {
    pub index: u32,
    pub dev: String,
    pub primary: bool,
}

/// 供 GUI 用的「设备还连着但 ACTIVE=0」的屏（对应 Python `topology_inactive_rows` 的一项）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InactiveRow {
    pub anchor: String,
    pub friendly: String,
    pub gdi: String,
    pub vdd: bool,
}

/// `topology_plan_off` 的结果（对应 Python 的 plan dict）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OffPlan {
    /// 要摘掉的锚点（可能包含当前主屏）
    pub off: Vec<String>,
    /// 接班当主屏的那块；None = 主屏不动
    pub heir: Option<String>,
    /// False 表示它当前断着，需要先接回
    pub heir_active: bool,
}

/// `topology_state_for` 的结果（对应 Python 返回的 dict）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TopologyState {
    /// "on" | "off" | "unknown"
    pub state: String,
    pub detail: String,
    pub rows: Vec<TopologyRow>,
}

/// `screen_verdict` 的结果（对应 Python 返回的 dict）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScreenVerdict {
    pub state: String,
    pub text: String,
    pub evidence: String,
    pub detail: String,
}

/// `topology_on` 的结果。
///
/// 对应 Python 的返回值 `(ok, errs, restored)`，另加 `events`：
/// Python 里 `write_event_log` 写的用户可见句子（降级重试 / 拒绝访问），由调用方写 events.log。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TopologyOnOutcome {
    pub ok: Vec<u32>,
    pub errs: Vec<(i32, String)>,
    pub restored: Vec<String>,
    pub events: Vec<String>,
}

// ---- 纯逻辑：名称与序号 -------------------------------------------------------

/// `'\\.\DISPLAY1'` / `'DISPLAY1'` → `'display1'`（大小写、前缀都归一）。
pub fn short_dev(name: &str) -> String {
    name.rsplit('\\')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase()
}

/// 把显示器序号整理成有序去重列表；空 = 全部（对应 Python `normalize_indices`）。
pub fn normalize_indices(indices: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for i in indices {
        if !out.contains(i) {
            out.push(*i);
        }
    }
    out.sort_unstable();
    out
}

// ---- 纯逻辑：状态与结论 -------------------------------------------------------

/// 纯逻辑：把拓扑行按 `monitor_anchors` 折叠成一句状态；只认 `monitor_anchors`，没配置就不猜。
///
/// 判据：ACTIVE=1 表示 Windows 正在这条 path 上输出；targetAvailable=1 表示设备
/// 仍连接（被禁用也仍是 1）。VDD 永远排除在状态判定之外。
pub fn topology_state_from_rows(anchors: &[String], rows: &[TopologyRow]) -> TopologyState {
    let wanted: HashSet<&str> = anchors.iter().map(String::as_str).collect();
    let filtered: Vec<TopologyRow> = rows
        .iter()
        .filter(|r| !r.vdd && (wanted.is_empty() || wanted.contains(r.anchor.as_str())))
        .cloned()
        .collect();
    if filtered.is_empty() {
        return TopologyState {
            state: "unknown".to_string(),
            detail: "拓扑里没有匹配的物理屏（未配置锚点？）".to_string(),
            rows: Vec::new(),
        };
    }
    let total = filtered.len();
    let active = filtered.iter().filter(|r| r.active).count();
    if active > 0 {
        TopologyState {
            state: "on".to_string(),
            detail: format!("拓扑 ACTIVE={active}/{total}"),
            rows: filtered,
        }
    } else {
        TopologyState {
            state: "off".to_string(),
            detail: format!("拓扑 inactive={total}/{total}，设备仍连接"),
            rows: filtered,
        }
    }
}

/// 把拓扑行折叠成一句状态（`rows` 为 None 时现读当前拓扑）。
pub fn topology_state_for(cfg: &TopologyConfig, rows: Option<&[TopologyRow]>) -> TopologyState {
    let owned;
    let rows: &[TopologyRow] = match rows {
        Some(r) => r,
        None => {
            owned = ccd_probe_topology();
            &owned
        }
    };
    topology_state_from_rows(&cfg.monitor_anchors, rows)
}

/// 纯逻辑：由状态结论生成亮灭文案（对应 Python `screen_verdict` 的后半段）。
pub fn screen_verdict_from(topo: &TopologyState) -> ScreenVerdict {
    let (text, tail) = match topo.state.as_str() {
        "on" => (
            "屏幕：显示中（拓扑）",
            "物理电源键、Windows 自动熄屏不在拓扑追踪范围内",
        ),
        "off" => ("屏幕：已断开（拓扑）", "接回时按当前拓扑现算，再写亮度"),
        _ => ("屏幕：状态未知（拓扑）", topo.detail.as_str()),
    };
    let mut detail = format!("依据：{}", topo.detail);
    if !tail.is_empty() {
        detail.push('｜');
        detail.push_str(tail);
    }
    ScreenVerdict {
        state: topo.state.clone(),
        text: text.to_string(),
        evidence: topo.detail.clone(),
        detail,
    }
}

/// 给出亮灭结论：只依据 CCD 拓扑的 ACTIVE flag；读不到就说「不知道」。
pub fn screen_verdict(cfg: &TopologyConfig) -> ScreenVerdict {
    let topo = topology_state_for(cfg, None);
    screen_verdict_from(&topo)
}

// ---- 纯逻辑：位置记录合并 -----------------------------------------------------

/// 把「本次断开前捕获的位置」按平移量记入配置：**已有记录不覆盖**（v2.01.11）。
///
/// 交接主屏会把接班屏挪到桌面原点，于是「断开那一刻的位置」已不是用户摆的位置；
/// 照它覆盖会把副屏记录写成 (0,0)。所以只对没有记录的锚点写入平移后的坐标。
pub fn merge_positions(
    existing: &mut BTreeMap<String, Rect>,
    captured: &BTreeMap<String, Rect>,
    shift: (i32, i32),
) {
    for (anchor, &(x, y, w, h)) in captured {
        existing
            .entry(anchor.clone())
            .or_insert((x + shift.0, y + shift.1, w, h));
    }
}

// ---- 纯逻辑：序号映射 ---------------------------------------------------------

fn by_dev_map(targets: &[DisplayTarget]) -> HashMap<String, u32> {
    let mut by_dev = HashMap::new();
    for t in targets {
        by_dev.insert(short_dev(&t.dev), t.index);
    }
    by_dev
}

/// 纯逻辑：锚点 → 当前显示器下标（判据与 `topology_indices_for_anchors_from` 完全一致）。
///
/// 逐锚点对应是唯一安全的用法：两个序列按顺序 zip 会在重插/换口后把 A 屏的亮度写到 B 屏上。
pub fn topology_index_map_from(
    anchors: &[String],
    allow_vdd: bool,
    rows: &[TopologyRow],
    targets: &[DisplayTarget],
) -> BTreeMap<String, u32> {
    let wanted: HashSet<&str> = anchors.iter().map(String::as_str).collect();
    if wanted.is_empty() {
        return BTreeMap::new();
    }
    let by_dev = by_dev_map(targets);
    let mut out = BTreeMap::new();
    for r in rows {
        if wanted.contains(r.anchor.as_str()) && (allow_vdd || !r.vdd) {
            if let Some(&i) = by_dev.get(&short_dev(&r.gdi)) {
                out.entry(r.anchor.clone()).or_insert(i);
            }
        }
    }
    out
}

/// 纯逻辑：把恢复出来的锚点映射回**当前**显示器下标（只认 ACTIVE source 的 GDI）。
///
/// 不能走 resolve_monitors()：它的 aliases 会把同一块屏的多个 DISPLAYn 混在一起。
pub fn topology_indices_for_anchors_from(
    anchors: &[String],
    allow_vdd: bool,
    rows: &[TopologyRow],
    targets: &[DisplayTarget],
) -> Vec<u32> {
    let wanted: HashSet<&str> = anchors.iter().map(String::as_str).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let by_dev = by_dev_map(targets);
    let mut out: Vec<u32> = Vec::new();
    for r in rows {
        if wanted.contains(r.anchor.as_str()) && (allow_vdd || !r.vdd) {
            if let Some(&i) = by_dev.get(&short_dev(&r.gdi)) {
                if !out.contains(&i) {
                    out.push(i);
                }
            }
        }
    }
    out.sort_unstable();
    out
}

// ---- 显示器枚举（委托 ddc::enumerate_targets，全程序唯一枚举源）---------------

/// 枚举当前显示输出（只读）：取 `ddc::enumerate_targets()` 的 index / dev / primary。
///
/// 与 Python 一样直接用 DDC 枚举结果：顺序与物理显示器句柄编号都来自同一处，
/// 不会出现两套编号对不上的问题；句柄在枚举结果离开作用域时由 `Target::drop` 释放。
pub fn enumerate_display_targets() -> Vec<DisplayTarget> {
    let mut out = Vec::new();
    for t in crate::ddc::enumerate_targets() {
        out.push(DisplayTarget {
            index: t.index,
            dev: t.dev.clone(),
            primary: t.primary,
        });
    }
    out
}

// ---- 序号映射 / 待点亮锚点（公开硬件入口）-------------------------------------

/// 锚点 → 当前显示器下标（现读拓扑与当前枚举）。
pub fn topology_index_map(anchors: &[String], allow_vdd: bool) -> BTreeMap<String, u32> {
    if anchors.is_empty() {
        return BTreeMap::new();
    }
    let targets = enumerate_display_targets();
    let rows = ccd_probe_topology();
    topology_index_map_from(anchors, allow_vdd, &rows, &targets)
}

/// 把恢复出来的锚点映射回**当前**显示器下标（只认 ACTIVE source 的 GDI）。
pub fn topology_indices_for_anchors(anchors: &[String], allow_vdd: bool) -> Vec<u32> {
    if anchors.is_empty() {
        return Vec::new();
    }
    let targets = enumerate_display_targets();
    let rows = ccd_probe_topology();
    topology_indices_for_anchors_from(anchors, allow_vdd, &rows, &targets)
}

/// 拓扑模式「点亮」要接回哪些屏 —— **每次现算**，不读任何记账。
///
/// 优先用用户勾选时存下的锚点（`monitor_anchors`）；没存过就表示「全部接回」，
/// 取当前拓扑里所有 connected + inactive 的物理屏（VDD 除外），排序去重。
pub fn topology_wanted_anchors(cfg: &TopologyConfig, rows: Option<&[RawPathRow]>) -> Vec<String> {
    let saved: Vec<String> = cfg
        .monitor_anchors
        .iter()
        .filter(|a| !a.is_empty())
        .cloned()
        .collect();
    if !saved.is_empty() {
        return saved;
    }
    let owned: Vec<RawPathRow>;
    let rows: &[RawPathRow] = match rows {
        Some(r) => r,
        None => {
            owned = ccd_query_raw().map(|raw| raw.rows).unwrap_or_default();
            &owned
        }
    };
    let set: BTreeSet<String> = rows
        .iter()
        .filter(|r| r.connected && !r.active && !r.vdd && !r.anchor.is_empty())
        .map(|r| r.anchor.clone())
        .collect();
    set.into_iter().collect()
}

/// 给 GUI 用：拓扑里「设备还连着但 ACTIVE=0」的屏 —— **全部**列出来。
///
/// 不排除 VDD（只把 `vdd` 标记带出去由界面决定怎么呈现）。VDD 仍永不作断开目标，
/// 那由 `topology_plan_off` 的护栏负责，与「能不能看见」是两件事。
pub fn topology_inactive_rows(rows: Option<&[TopologyRow]>) -> Vec<InactiveRow> {
    let owned;
    let rows: &[TopologyRow] = match rows {
        Some(r) => r,
        None => {
            owned = ccd_probe_topology();
            &owned
        }
    };
    let mut out = Vec::new();
    for r in rows {
        if r.active || r.anchor.is_empty() {
            continue;
        }
        if !r.connected {
            continue;
        }
        out.push(InactiveRow {
            anchor: r.anchor.clone(),
            friendly: r.friendly.clone(),
            gdi: r.gdi.clone(),
            vdd: r.vdd,
        });
    }
    out
}

// ---- 错误文案（与 Python 逐字符一致）------------------------------------------

/// SetDisplayConfig 失败文案（rc != 0，拓扑未改动）。
pub fn topo_apply_error(rc: i32) -> String {
    let hint = ccd_rc_hint(rc);
    if hint.is_empty() {
        format!("SetDisplayConfig 失败 rc={rc}（拓扑未改动）")
    } else {
        format!("SetDisplayConfig 失败 rc={rc}：{hint}（拓扑未改动）")
    }
}

/// 断开回读未确认（已回滚）的文案；回滚也失败时追加提示。
pub fn topo_off_verify_error(ok_heir: bool, rollback_rc: i32) -> String {
    let mut why = if ok_heir {
        "回读未确认断开，已回滚"
    } else {
        "主屏接班没生效，已回滚"
    }
    .to_string();
    if rollback_rc != 0 {
        why.push_str(&format!(
            "；回滚失败 rc={rollback_rc}（请用 --screen on 重试）"
        ));
    }
    why
}

/// 接回后回读未确认 ACTIVE（已重试）的错误文案。
pub const TOPO_ON_VERIFY_ERROR: &str = "接回后回读未确认 ACTIVE（已重试）；亮度未写，请检测";
/// 接回时 Windows 拒绝访问（锁屏/非控制台会话）的 events.log 文案。
pub const TOPO_ON_DENIED_EVENT: &str =
    "接回显示器：Windows 拒绝访问（锁屏或非控制台会话），请在桌面上重试";
/// 接回第一套参数被拒后降级重试的 events.log 文案。
pub fn topo_on_fallback_event(rc: i32) -> String {
    format!("接回显示器：第一套参数被 Windows 拒绝（rc={rc}），已自动换一种方式重试")
}

mod off;
mod on;
mod plan;

pub use off::{topology_off, topology_off_with_targets};
pub use on::topology_on;
pub use plan::{topology_plan_off, topology_plan_on};
