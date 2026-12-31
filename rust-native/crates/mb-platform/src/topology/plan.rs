//! 拓扑断开/接回的计划计算（纯函数：不触碰任何 Win32 API）。

use std::collections::{BTreeMap, HashSet};

use crate::ccd::{
    ccd_pick_mode, ModeEntry, RawPathRow, CCD_TYPE_DESKTOP, CCD_TYPE_SOURCE, CCD_TYPE_TARGET,
};
use crate::geometry::OnPlanItem;

use super::{short_dev, OffPlan};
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
    let wanted_names = wanted_device_names(&idx, dev_to_index);
    let selected = select_off_rows(rows, &idx, &wanted_names, allow_vdd);
    let off = off_anchors(&selected);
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
    let must_handover = primary_anchors(rows, &primary)
        .iter()
        .any(|a| off.iter().any(|o| o == a));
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
    let cands: Vec<&RawPathRow> = rows
        .iter()
        .filter(|r| r.connected && !r.anchor.is_empty() && !off.contains(&r.anchor))
        .collect();
    match pick_heir(&cands, heir) {
        Ok(pick) => (
            OffPlan {
                off,
                heir: Some(pick.anchor.clone()),
                heir_active: pick.active,
            },
            Vec::new(),
            false,
        ),
        Err(e) => (OffPlan::default(), vec![e], false),
    }
}

/// 当前主屏（摆在 0,0 的那块）的锚点列表。
fn primary_anchors<'a>(rows: &'a [RawPathRow], primary: &HashSet<String>) -> Vec<&'a str> {
    rows.iter()
        .filter(|r| r.active && r.connected && primary.contains(&short_dev(&r.gdi)))
        .map(|r| r.anchor.as_str())
        .collect()
}

/// `dev_to_index` 给定时，把要断开的序号换算成要匹配的 gdi 简称集合。
fn wanted_device_names(
    idx: &HashSet<u32>,
    dev_to_index: Option<&BTreeMap<String, u32>>,
) -> Option<HashSet<String>> {
    dev_to_index.and_then(|map| {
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
    })
}

fn select_off_rows<'a>(
    rows: &'a [RawPathRow],
    idx: &HashSet<u32>,
    wanted_names: &Option<HashSet<String>>,
    allow_vdd: bool,
) -> Vec<&'a RawPathRow> {
    let mut selected: Vec<&RawPathRow> = Vec::new();
    for r in rows {
        if (r.vdd && !allow_vdd) || r.anchor.is_empty() {
            continue;
        }
        if let Some(names) = wanted_names {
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
    selected
}

fn off_anchors(selected: &[&RawPathRow]) -> Vec<String> {
    let mut off: Vec<String> = Vec::new();
    for r in selected {
        if r.active && !off.contains(&r.anchor) {
            off.push(r.anchor.clone());
        }
    }
    off
}

/// 指定了接班屏就只认它；没指定则优先物理屏（用户看得见），再考虑虚拟屏。
fn pick_heir<'a>(cands: &[&'a RawPathRow], heir: Option<&str>) -> Result<&'a RawPathRow, String> {
    if let Some(h) = heir.filter(|h| !h.is_empty()) {
        return cands
            .iter()
            .copied()
            .find(|r| r.anchor == h)
            .ok_or_else(|| "指定接班的屏不在了（可能刚被拔掉），请重新选择".to_string());
    }
    if cands.is_empty() {
        return Err(
            "断开后桌面上就一块屏都不剩（会黑屏），Windows 不允许。\n\
             先留一块屏当主显示器，或把虚拟显示器接上再试。"
                .to_string(),
        );
    }
    Ok(cands
        .iter()
        .copied()
        .find(|r| !r.vdd)
        .unwrap_or(cands[0]))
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
        match plan_anchor_on(anchor, rows, &mut used, mode_entries, allow_vdd) {
            Ok(Some(item)) => plan.push(item),
            Ok(None) => {}
            Err(e) => errs.push(e),
        }
    }
    let noop = plan.is_empty() && errs.is_empty();
    (plan, errs, noop)
}

/// 为单个锚点算接回项：`Ok(None)` 表示已经亮着（no-op）。
fn plan_anchor_on(
    anchor: &str,
    rows: &[RawPathRow],
    used: &mut HashSet<(u32, u32)>,
    mode_entries: &[ModeEntry],
    allow_vdd: bool,
) -> Result<Option<OnPlanItem>, String> {
    let mine: Vec<&RawPathRow> = rows
        .iter()
        .filter(|r| r.anchor.as_str() == anchor && r.connected)
        .collect();
    if mine.is_empty() {
        return Err(format!("锚点 {anchor} 在拓扑里没有已连接的 path（可能已拔线）"));
    }
    if mine.iter().any(|r| r.vdd) && !allow_vdd {
        return Err(format!("虚拟屏 {anchor} 不作接回目标"));
    }
    if mine.iter().any(|r| r.active) {
        return Ok(None);
    }
    let free: Vec<&RawPathRow> = mine
        .iter()
        .copied()
        .filter(|r| !used.contains(&(r.luid_low, r.src_id)))
        .collect();
    if free.is_empty() {
        return Err(format!("锚点 {anchor} 没有空闲 source（全被其它屏占用）"));
    }
    // 确定性：source id 最小 → pathIndex 最小。不依赖「上次用的是哪条」。
    let pick: &RawPathRow = free
        .iter()
        .min_by_key(|r| (r.src_id, r.path_index))
        .copied()
        .expect("free 已判非空");
    used.insert((pick.luid_low, pick.src_id));
    Ok(Some(build_on_item(anchor, pick, mode_entries)))
}

fn build_on_item(anchor: &str, pick: &RawPathRow, mode_entries: &[ModeEntry]) -> OnPlanItem {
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
    OnPlanItem {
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
    }
}
