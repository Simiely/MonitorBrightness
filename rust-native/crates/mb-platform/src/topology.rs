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

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_0, DISPLAYCONFIG_PATH_INFO,
};

use crate::ccd::{
    ccd_apply, ccd_mode_entries, ccd_make_snapshot, ccd_pick_mode, ccd_probe_topology,
    ccd_query_raw, ccd_rc_hint, ccd_restore_from_bytes, ccd_wait_state, CcdRawQuery, CcdSnapshot,
    ModeEntry, RawPathRow, TopologyRow, CCD_MODE_IDX_INVALID, CCD_PATH_ACTIVE, CCD_TYPE_DESKTOP,
    CCD_TYPE_SOURCE, CCD_TYPE_TARGET, TOPO_VERIFY_TIMEOUT,
};
use crate::geometry::{
    ccd_apply_plan_on, ccd_capture_positions, ccd_fill_missing_source_modes,
    ccd_layout_by_anchor, fold_raw_rows, OnPlanItem, Rect,
};
use crate::winfollow::{win_follow, win_snapshot, WinSnapItem};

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

// ---- 纯逻辑：plan_off ---------------------------------------------------------

/// 纯函数：算出把这些屏从拓扑里摘掉要动哪些 path，**必要时交接主屏**。
///
/// Windows 没有「设置主显示器」的 API —— 主屏就是桌面原点 (0,0) 所在的那块屏，
/// 而且不允许把它从拓扑里摘掉（实测 rc=87）。所以想断开主屏，只能先把 (0,0)
/// 让给别人：接班屏平移到 (0,0)、其余屏跟着平移（相对布局不变），再摘原主屏。
///
/// 护栏：
/// - VDD 默认不作**断开目标**（`allow_vdd=True` 只给快照/点名虚拟屏的场景）；
/// - 断开后桌面必须还剩至少一块屏（否则黑屏）；
/// - `dev_to_index` 给定时只认 ACTIVE source 的 gdi（不拿 aliases 匹配）。
///
/// 返回 `(plan, errs, noop)`。
pub fn topology_plan_off(
    indices: &[u32],
    rows: &[RawPathRow],
    primary_gdis: Option<&[String]>,
    dev_to_index: Option<&BTreeMap<String, u32>>,
    heir: Option<&str>,
    allow_vdd: bool,
) -> (OffPlan, Vec<String>, bool) {
    let primary: HashSet<String> = primary_gdis
        .map(|list| list.iter().map(|g| short_dev(g)).collect())
        .unwrap_or_default();
    let idx: HashSet<u32> = indices.iter().copied().collect();
    let wanted_names: Option<HashSet<String>> = dev_to_index.and_then(|map| {
        if idx.is_empty() {
            None
        } else {
            Some(
                map.iter()
                    .filter(|(_, i)| idx.contains(i))
                    .map(|(name, _)| short_dev(name))
                    .collect(),
            )
        }
    });

    let mut selected: Vec<&RawPathRow> = Vec::new();
    for r in rows {
        if (r.vdd && !allow_vdd) || r.anchor.is_empty() {
            continue;
        }
        if let Some(names) = &wanted_names {
            // 只认 ACTIVE 的 source：aliases 会把两块屏的 DISPLAYn 混在一起
            if !names.contains(&short_dev(&r.gdi)) {
                continue;
            }
        } else if !idx.is_empty() {
            let hit = matches!(r.index, Some(i) if i >= 0 && idx.contains(&(i as u32)));
            if !hit {
                continue;
            }
        }
        selected.push(r);
    }

    let mut off: Vec<String> = Vec::new();
    for r in &selected {
        if r.active && !off.contains(&r.anchor) {
            off.push(r.anchor.clone());
        }
    }
    if off.is_empty() {
        if !selected.is_empty() {
            return (OffPlan::default(), Vec::new(), true);
        }
        return (
            OffPlan::default(),
            vec!["没有可断开的屏（VDD 不作目标，未连接的屏也断不了）".to_string()],
            false,
        );
    }

    // 当前主屏（摆在 0,0 的那块）在不在这次要摘的名单里？
    let cur_primary: Vec<&str> = rows
        .iter()
        .filter(|r| r.active && r.connected && primary.contains(&short_dev(&r.gdi)))
        .map(|r| r.anchor.as_str())
        .collect();
    let must_handover = cur_primary.iter().any(|a| off.iter().any(|o| o == a));
    if !must_handover {
        return (
            OffPlan {
                off,
                heir: None,
                heir_active: false,
            },
            Vec::new(),
            false,
        );
    }

    // 候选接班屏：连着、且不在这次要摘的名单里
    let cands: Vec<&RawPathRow> = rows
        .iter()
        .filter(|r| r.connected && !r.anchor.is_empty() && !off.contains(&r.anchor))
        .collect();
    let heir_arg = heir.filter(|h| !h.is_empty());
    let pick: &RawPathRow = if let Some(h) = heir_arg {
        match cands.iter().find(|r| r.anchor == h) {
            Some(r) => r,
            None => {
                return (
                    OffPlan::default(),
                    vec!["指定接班的屏不在了（可能刚被拔掉），请重新选择".to_string()],
                    false,
                );
            }
        }
    } else {
        if cands.is_empty() {
            return (
                OffPlan::default(),
                vec![
                    "断开后桌面上就一块屏都不剩（会黑屏），Windows 不允许。\n\
                     先留一块屏当主显示器，或把虚拟显示器接上再试。"
                        .to_string(),
                ],
                false,
            );
        }
        // 自动选：优先物理屏（用户看得见），再考虑虚拟屏
        if let Some(phys) = cands.iter().copied().find(|r| !r.vdd) {
            phys
        } else {
            cands[0]
        }
    };

    (
        OffPlan {
            off,
            heir: Some(pick.anchor.clone()),
            heir_active: pick.active,
        },
        Vec::new(),
        false,
    )
}

// ---- 纯逻辑：plan_on ----------------------------------------------------------

/// 纯函数：算出「把 anchors 里的屏加回**当前**拓扑」要动哪几条 path。
///
/// 全部输入都是本次现读的：`rows` 为逐 path 原始行，`mode_entries` 为当前 modes
/// 数组摘要。不读快照、不记历史。
///
/// 护栏：
/// - 只认 connected 的 path（拔了线的接不回来）；
/// - VDD 默认不作目标（`allow_vdd=True` 才允许）；
/// - 已 ACTIVE 的锚点直接跳过（幂等）；
/// - source id 是 **adapter 内**独占资源，只挑没被同 adapter 的 ACTIVE path 占用的；
/// - source mode 缺失不算错误：标记 `make_source_mode`，由调用方现造一条补进去。
pub fn topology_plan_on(
    anchors: &[String],
    rows: &[RawPathRow],
    mode_entries: &[ModeEntry],
    allow_vdd: bool,
) -> (Vec<OnPlanItem>, Vec<String>, bool) {
    let wanted: Vec<&str> = anchors
        .iter()
        .map(String::as_str)
        .filter(|a| !a.is_empty())
        .collect();
    let mut used: HashSet<(u32, u32)> = HashSet::new();
    for r in rows {
        if r.active && r.connected {
            used.insert((r.luid_low, r.src_id));
        }
    }
    let mut plan: Vec<OnPlanItem> = Vec::new();
    let mut errs: Vec<String> = Vec::new();
    for anchor in wanted {
        let mine: Vec<&RawPathRow> = rows
            .iter()
            .filter(|r| r.anchor.as_str() == anchor && r.connected)
            .collect();
        if mine.is_empty() {
            errs.push(format!("锚点 {anchor} 在拓扑里没有已连接的 path（可能已拔线）"));
            continue;
        }
        if mine.iter().any(|r| r.vdd) && !allow_vdd {
            errs.push(format!("虚拟屏 {anchor} 不作接回目标"));
            continue;
        }
        if mine.iter().any(|r| r.active) {
            // 已经亮着：no-op
            continue;
        }
        let free: Vec<&RawPathRow> = mine
            .iter()
            .copied()
            .filter(|r| !used.contains(&(r.luid_low, r.src_id)))
            .collect();
        if free.is_empty() {
            errs.push(format!("锚点 {anchor} 没有空闲 source（全被其它屏占用）"));
            continue;
        }
        // 确定性：source id 最小 → pathIndex 最小。不依赖「上次用的是哪条」。
        let pick: &RawPathRow = free
            .iter()
            .min_by_key(|r| (r.src_id, r.path_index))
            .copied()
            .expect("free 已判非空");
        let smode = ccd_pick_mode(
            mode_entries,
            CCD_TYPE_SOURCE,
            pick.src_id,
            Some(pick.luid_low),
        );
        let tmode = ccd_pick_mode(
            mode_entries,
            CCD_TYPE_TARGET,
            pick.tgt_id,
            Some(pick.tgt_adapter_low),
        );
        let dmode = ccd_pick_mode(
            mode_entries,
            CCD_TYPE_DESKTOP,
            pick.tgt_id,
            Some(pick.tgt_adapter_low),
        );
        plan.push(OnPlanItem {
            path_index: pick.path_index,
            anchor: anchor.to_string(),
            src_id: pick.src_id,
            tgt_id: pick.tgt_id,
            luid_low: pick.luid_low,
            luid_high: pick.luid_high,
            tgt_adapter_low: pick.tgt_adapter_low,
            tgt_adapter_high: pick.tgt_adapter_high,
            source_mode_idx: smode,
            make_source_mode: smode.is_none(),
            target_mode_idx: tmode,
            desktop_mode_idx: dmode,
        });
        used.insert((pick.luid_low, pick.src_id));
    }
    let noop = plan.is_empty() && errs.is_empty();
    (plan, errs, noop)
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

// ---- 断开时序（私有辅助）------------------------------------------------------

/// 读取 path 的 sourceInfo.modeInfoIdx（联合体 u32）。
fn source_mode_idx(path: &DISPLAYCONFIG_PATH_INFO) -> u32 {
    // SAFETY: modeInfoIdx 是联合体成员，与位域同宽（u32）。
    unsafe { path.sourceInfo.Anonymous.modeInfoIdx }
}

/// 算「把接班屏挪到 (0,0)」需要的平移量；不需要交接时返回 (0,0)。
fn topo_off_handover_shift(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    mc: u32,
    raw_rows: &[RawPathRow],
    heir_anchor: Option<&str>,
    heir_active: bool,
) -> (i32, i32) {
    let mut shift = (0, 0);
    if let (Some(heir), true) = (heir_anchor.filter(|a| !a.is_empty()), heir_active) {
        if let Some(row) = raw_rows
            .iter()
            .find(|r| r.anchor.as_str() == heir && r.active)
        {
            if let Some(p) = paths.get(row.path_index) {
                let idx = source_mode_idx(p);
                if idx != CCD_MODE_IDX_INVALID {
                    let s = (idx >> 16) & 0xFFFF;
                    if s < mc {
                        if let Some(mode) = modes.get(s as usize) {
                            // SAFETY: sourceInfo.modeInfoIdx 指向的 mode 按 sourceMode 解读。
                            let sm = unsafe { mode.Anonymous.sourceMode };
                            shift = (-sm.position.x, -sm.position.y);
                        }
                    }
                }
            }
        }
    }
    shift
}

/// 断开前记下这些屏此刻的位置（平移后的坐标），已有记录不覆盖。
fn topo_off_capture_positions(
    cfg: &mut TopologyConfig,
    shift: (i32, i32),
    anchors: &[String],
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    mc: u32,
    raw_rows: &[RawPathRow],
) {
    let captured = ccd_capture_positions(anchors, paths, modes, mc, raw_rows);
    if captured.is_empty() {
        return;
    }
    merge_positions(&mut cfg.monitor_positions, &captured, shift);
}

/// 接班屏断着就先接回并放到 (0,0)。
///
/// 返回 `(cur_modes, cur_mc, heir_active, errs)`：
/// - 不用交接 / 它其实已亮 → 原样返回；
/// - 接不回来 → errs 非空，调用方直接失败返回。
fn topo_off_activate_heir(
    heir_anchor: Option<&str>,
    heir_active: bool,
    raw_rows: &[RawPathRow],
    paths: &mut [DISPLAYCONFIG_PATH_INFO],
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    mc: u32,
) -> (Vec<DISPLAYCONFIG_MODE_INFO>, u32, bool, Vec<(i32, String)>) {
    let Some(heir) = heir_anchor.filter(|a| !a.is_empty()) else {
        return (modes, mc, heir_active, Vec::new());
    };
    if heir_active {
        return (modes, mc, heir_active, Vec::new());
    }
    let entries = ccd_mode_entries(&modes, mc);
    let (mut p_on, e_on, n_on) = topology_plan_on(&[heir.to_string()], raw_rows, &entries, true);
    if !e_on.is_empty() {
        return (
            modes,
            mc,
            heir_active,
            e_on.into_iter().map(|e| (-1, e)).collect(),
        );
    }
    if n_on {
        // 它其实已经亮着，按「在拓扑里」处理
        return (modes, mc, true, Vec::new());
    }
    let empty_want: BTreeMap<String, Rect> = BTreeMap::new();
    let (mut cur_modes, cur_mc) =
        ccd_fill_missing_source_modes(paths, modes, mc, raw_rows, &mut p_on, &empty_want);
    let midx = p_on[0]
        .source_mode_idx
        .expect("plan_on 成功项必有 sourceModeIdx") as usize;
    // SAFETY: sourceMode 是联合体合法成员；改完 position 后整体写回联合体。
    unsafe {
        let mut sm = cur_modes[midx].Anonymous.sourceMode;
        sm.position.x = 0;
        sm.position.y = 0;
        cur_modes[midx].Anonymous = DISPLAYCONFIG_MODE_INFO_0 { sourceMode: sm };
    }
    ccd_apply_plan_on(paths, &p_on);
    (cur_modes, cur_mc, heir_active, Vec::new())
}

/// 交接主屏后，其余屏跟着平移（按 mode 下标去重，避免同一块屏被移两次）。
fn topo_off_shift_other_modes(
    cur_modes: &mut [DISPLAYCONFIG_MODE_INFO],
    cur_mc: u32,
    raw_rows: &[RawPathRow],
    paths: &[DISPLAYCONFIG_PATH_INFO],
    anchors: &[String],
    shift: (i32, i32),
) {
    if shift == (0, 0) {
        return;
    }
    let mut moved: HashSet<u32> = HashSet::new();
    for r in raw_rows {
        if !(r.active && r.connected) {
            continue;
        }
        if anchors.iter().any(|a| a == &r.anchor) {
            continue;
        }
        let Some(p) = paths.get(r.path_index) else {
            continue;
        };
        let idx = source_mode_idx(p);
        if idx == CCD_MODE_IDX_INVALID {
            continue;
        }
        let s = (idx >> 16) & 0xFFFF;
        if moved.contains(&s) || s >= cur_mc || s as usize >= cur_modes.len() {
            continue;
        }
        moved.insert(s);
        let si = s as usize;
        // SAFETY: sourceMode 是联合体合法成员；改完 position 后整体写回联合体。
        unsafe {
            let mut sm = cur_modes[si].Anonymous.sourceMode;
            sm.position.x += shift.0;
            sm.position.y += shift.1;
            cur_modes[si].Anonymous = DISPLAYCONFIG_MODE_INFO_0 { sourceMode: sm };
        }
    }
}

/// 把目标屏的 ACTIVE path 置为断开：只清 ACTIVE 的那条 path，同一块屏的其它
/// source 原样保留，快照负责兜底恢复。
fn topo_off_detach(
    paths: &mut [DISPLAYCONFIG_PATH_INFO],
    raw_rows: &[RawPathRow],
    anchors: &[String],
) {
    for (i, p) in paths.iter_mut().enumerate() {
        let Some(info) = raw_rows.iter().find(|x| x.path_index == i) else {
            continue;
        };
        if !anchors.iter().any(|a| a == &info.anchor) || !info.connected || !info.active {
            continue;
        }
        p.flags &= !CCD_PATH_ACTIVE;
        // 写联合体成员在 Rust 里是安全操作（读取才需要 unsafe）。
        p.sourceInfo.Anonymous.modeInfoIdx = CCD_MODE_IDX_INVALID;
        p.targetInfo.Anonymous.modeInfoIdx = CCD_MODE_IDX_INVALID;
        p.sourceInfo.statusFlags = 0;
        p.targetInfo.statusFlags = 0;
    }
}

/// 提交拓扑 → 回读验证；任一项不过就按快照回滚一次。返回 `(成功?, errs)`。
fn topo_off_apply_and_verify(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    cur_modes: &[DISPLAYCONFIG_MODE_INFO],
    cur_mc: u32,
    anchors: &[String],
    heir_anchor: Option<&str>,
    snap: &CcdSnapshot,
    allow_vdd: bool,
) -> (bool, Vec<(i32, String)>) {
    let rc = ccd_apply(paths, &cur_modes[..cur_mc as usize]);
    if rc != 0 {
        return (false, vec![(-1, topo_apply_error(rc))]);
    }
    let heir = heir_anchor.filter(|a| !a.is_empty()).map(|a| a.to_string());
    let wait_heir = || match &heir {
        Some(h) => ccd_wait_state(
            std::slice::from_ref(h),
            true,
            TOPO_VERIFY_TIMEOUT,
            true,
        ),
        None => true,
    };
    let mut ok_off = ccd_wait_state(anchors, false, TOPO_VERIFY_TIMEOUT, allow_vdd);
    let mut ok_heir = wait_heir();
    if !(ok_off && ok_heir) {
        // 锁屏/VDD 回读可能慢半拍：再确认一轮，别把「还没读到」当「断开失败」
        ok_off = ccd_wait_state(anchors, false, TOPO_VERIFY_TIMEOUT, allow_vdd);
        ok_heir = wait_heir();
    }
    if ok_off && ok_heir {
        return (true, Vec::new());
    }
    let back = ccd_restore_from_bytes(snap);
    (false, vec![(-1, topo_off_verify_error(ok_heir, back))])
}

/// 算出「真正被断开」的下标，并把窗口搬回跟着它的屏的位置。
fn topo_off_report_and_follow(
    raw_rows: &[RawPathRow],
    anchors: &[String],
    dev_to_index: &BTreeMap<String, u32>,
    indices: &[u32],
    win_snap: &[WinSnapItem],
    shift: (i32, i32),
) -> Vec<u32> {
    let done_devs: HashSet<String> = raw_rows
        .iter()
        .filter(|r| anchors.iter().any(|a| a == &r.anchor) && r.connected && r.active)
        .map(|r| short_dev(&r.gdi))
        .collect();
    let mut done: Vec<u32> = dev_to_index
        .iter()
        .filter(|(name, _)| done_devs.contains(&short_dev(name)))
        .map(|(_, i)| *i)
        .collect();
    done.sort_unstable();
    done.dedup();
    if !win_snap.is_empty() {
        let _moved = win_follow(win_snap, shift, anchors);
    }
    if done.is_empty() {
        normalize_indices(indices)
    } else {
        done
    }
}

// ---- 公开：拓扑断开 -----------------------------------------------------------

/// 拓扑断开：先快照，再提交，再回读；失败自动回滚一次。
///
/// 如果这次要摘的屏里包含**当前主屏**，会先把主屏角色交接给 `heir`（不指定就自动
/// 选：优先物理屏，其次虚拟屏）：接班屏平移到 (0,0)、其余屏跟着平移，再摘原主屏。
///
/// `cfg` 给了就把这些屏**此刻**的桌面位置写进 `monitor_positions`（记录的是平移后
/// 的坐标），已有记录不覆盖。**调用方：`Some(cfg)` 传入时请在返回后保存配置**
/// （与 Python 一样，位置记录发生在提交之前，即使后续失败也已写入）。
///
/// 返回 `(成功下标列表, [(下标, 错误), ...])`，与逐台接口同形状。
pub fn topology_off_with_targets(
    indices: &[u32],
    mut cfg: Option<&mut TopologyConfig>,
    heir: Option<&str>,
    allow_vdd: bool,
    targets: &[DisplayTarget],
) -> (Vec<u32>, Vec<(i32, String)>) {
    if !cfg!(windows) {
        return (Vec::new(), vec![(-1, "拓扑模式仅支持 Windows".to_string())]);
    }
    let Some(raw) = ccd_query_raw() else {
        return (
            Vec::new(),
            vec![(-1, "CCD 查询失败，未做任何改动".to_string())],
        );
    };
    let CcdRawQuery {
        paths,
        modes,
        path_count,
        mode_count: mc,
        rows: raw_rows,
    } = raw;

    let primary: Vec<String> = targets
        .iter()
        .filter(|t| t.primary)
        .map(|t| t.dev.clone())
        .collect();
    let dev_to_index: BTreeMap<String, u32> = targets
        .iter()
        .map(|t| (t.dev.clone(), t.index))
        .collect();
    let folded = fold_raw_rows(&raw_rows);
    let (plan, errs, noop) = topology_plan_off(
        indices,
        &folded,
        Some(&primary),
        Some(&dev_to_index),
        heir,
        allow_vdd,
    );
    if !errs.is_empty() {
        return (Vec::new(), errs.into_iter().map(|e| (-1, e)).collect());
    }
    if noop {
        return (normalize_indices(indices), Vec::new());
    }
    let anchors = plan.off;
    let heir_anchor = plan.heir;
    let heir_active = plan.heir_active;

    // 动作前拍一份**本进程内**的原始字节快照，只用于「这次操作失败就原样撤回」
    let snap = ccd_make_snapshot(&paths, &modes, path_count, mc, &anchors);

    // 接班屏已在拓扑里 → 算出「把它挪到 (0,0)」需要的平移量
    let shift = topo_off_handover_shift(
        &paths,
        &modes,
        mc,
        &raw_rows,
        heir_anchor.as_deref(),
        heir_active,
    );

    // 趁断开前把位置记下来
    if let Some(cfg) = cfg.as_deref_mut() {
        topo_off_capture_positions(cfg, shift, &anchors, &paths, &modes, mc, &raw_rows);
    }

    // 动作前记下「每个应用窗口在哪块屏上」：只在 shift≠0（真会平移）时才记
    let window_follow = cfg.as_deref().map(|c| c.window_follow).unwrap_or(true);
    let mut win_snap: Vec<WinSnapItem> = Vec::new();
    if shift != (0, 0) && window_follow {
        let layout = ccd_layout_by_anchor(&raw_rows, &paths, &modes);
        win_snap = win_snapshot(&layout);
    }

    let mut paths = paths;
    let cur_mc = mc;

    // 接班屏当前是断着的（虚拟显示器）→ 先把它接回，并直接放到 (0,0)
    let (cur_modes, cur_mc, _heir_active, h_errs) = topo_off_activate_heir(
        heir_anchor.as_deref(),
        heir_active,
        &raw_rows,
        &mut paths,
        modes,
        cur_mc,
    );
    if !h_errs.is_empty() {
        return (Vec::new(), h_errs);
    }
    let mut cur_modes = cur_modes;

    // 其余屏跟着平移（按 mode 下标去重：同一块屏的多条 path 共用一条 mode 项）
    topo_off_shift_other_modes(&mut cur_modes, cur_mc, &raw_rows, &paths, &anchors, shift);

    topo_off_detach(&mut paths, &raw_rows, &anchors);

    let (ok, v_errs) = topo_off_apply_and_verify(
        &paths,
        &cur_modes,
        cur_mc,
        &anchors,
        heir_anchor.as_deref(),
        &snap,
        allow_vdd,
    );
    if !ok {
        return (Vec::new(), v_errs);
    }
    let done = topo_off_report_and_follow(
        &raw_rows,
        &anchors,
        &dev_to_index,
        indices,
        &win_snap,
        shift,
    );
    (done, Vec::new())
}

/// 拓扑断开（显示器枚举走 `ddc::enumerate_targets`，与 Python 一致）。
pub fn topology_off(
    indices: &[u32],
    cfg: Option<&mut TopologyConfig>,
    heir: Option<&str>,
    allow_vdd: bool,
) -> (Vec<u32>, Vec<(i32, String)>) {
    if !cfg!(windows) {
        return (Vec::new(), vec![(-1, "拓扑模式仅支持 Windows".to_string())]);
    }
    let targets = enumerate_display_targets();
    topology_off_with_targets(indices, cfg, heir, allow_vdd, &targets)
}

// ---- 公开：拓扑接回 -----------------------------------------------------------

/// 拓扑接回：把 anchors 里的屏加回**当前**拓扑（声明式，无历史快照）。
///
/// 步骤：现读拓扑 → 现算要动哪几条 path / 哪个 mode → 提交 → 有界回读。
/// 同一块屏接两次与接一次结果相同（已 ACTIVE 的锚点直接跳过）。
///
/// 两档，每档都重新现读、绝不复用被改过的数组；**只有上一档被拒才降级**：
/// 1) 现算 source/target/desktop 三个 modeInfoIdx；
/// 2) source 仍用现算值，target/desktop 交 INVALID 让 Windows 定。
///
/// ⚠️ 两条真机定论：
/// - `sourceInfo.modeInfoIdx` 一旦置 INVALID 就必然 rc=87；
/// - 全量提交（整份 QDC_ALL_PATHS）本身合法 rc=0，不要改成部分提交。
///
/// 返回 [`TopologyOnOutcome`]；亮度不在这里写（必须由上层用接回后的下标写）。
pub fn topology_on(
    anchors: &[String],
    cfg: Option<&TopologyConfig>,
    allow_vdd: bool,
) -> TopologyOnOutcome {
    if !cfg!(windows) {
        return TopologyOnOutcome {
            errs: vec![(-1, "拓扑模式仅支持 Windows".to_string())],
            ..Default::default()
        };
    }
    let tries = ["full", "windows-picks-target"];
    let mut last_err = "CCD 查询失败，未做任何改动".to_string();
    let mut events: Vec<String> = Vec::new();
    for (n, mode) in tries.iter().enumerate() {
        let Some(raw) = ccd_query_raw() else {
            return TopologyOnOutcome {
                errs: vec![(-1, last_err)],
                events,
                ..Default::default()
            };
        };
        let CcdRawQuery {
            mut paths,
            modes,
            path_count: pc,
            mode_count: mc,
            rows: raw_rows,
        } = raw;
        let entries = ccd_mode_entries(&modes, mc);
        let (mut plan, errs, noop) = topology_plan_on(anchors, &raw_rows, &entries, allow_vdd);
        if !errs.is_empty() {
            return TopologyOnOutcome {
                errs: errs.into_iter().map(|e| (-1, e)).collect(),
                events,
                ..Default::default()
            };
        }
        if noop {
            // 已经全亮：不提交、不写日志
            return TopologyOnOutcome {
                events,
                ..Default::default()
            };
        }
        if *mode != "full" {
            for item in plan.iter_mut() {
                item.target_mode_idx = None;
                item.desktop_mode_idx = None;
            }
        }
        let want: BTreeMap<String, Rect> = cfg
            .map(|c| c.monitor_positions.clone())
            .unwrap_or_default();
        // 真实断开后 Windows 会把这块屏的 SOURCE mode 从 modes 数组里摘掉，
        // 这里现造一条补进数组末尾（位置优先摆回断开前的原位）。
        let (cur_modes, cur_mc) =
            ccd_fill_missing_source_modes(&paths, modes, mc, &raw_rows, &mut plan, &want);
        let restored = ccd_apply_plan_on(&mut paths, &plan);
        let rc = ccd_apply(&paths[..pc as usize], &cur_modes[..cur_mc as usize]);
        if rc == 0 {
            let confirmed = ccd_wait_state(&restored, true, TOPO_VERIFY_TIMEOUT, allow_vdd)
                || ccd_wait_state(&restored, true, TOPO_VERIFY_TIMEOUT, allow_vdd);
            if !confirmed {
                return TopologyOnOutcome {
                    errs: vec![(-1, TOPO_ON_VERIFY_ERROR.to_string())],
                    events,
                    ..Default::default()
                };
            }
            let ok = topology_indices_for_anchors(&restored, false);
            return TopologyOnOutcome {
                ok,
                errs: Vec::new(),
                restored,
                events,
            };
        }
        last_err = topo_apply_error(rc);
        if rc == 5 {
            // 锁屏/非控制台会话：换一套参数也不会放行，直接停
            events.push(TOPO_ON_DENIED_EVENT.to_string());
            break;
        }
        if n + 1 < tries.len() {
            // 降级是用户能感知的（结果一样但过程换了路），说人话
            events.push(topo_on_fallback_event(rc));
        }
    }
    TopologyOnOutcome {
        errs: vec![(-1, last_err)],
        events,
        ..Default::default()
    }
}
