//! 拓扑断开的执行时序（快照 → 交接 → 平移 → 摘除 → 回读/回滚）。

use std::collections::{BTreeMap, HashSet};

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_0, DISPLAYCONFIG_PATH_INFO,
};

use crate::ccd::{
    ccd_apply, ccd_make_snapshot, ccd_mode_entries, ccd_query_raw, ccd_restore_from_bytes,
    ccd_wait_state, CcdRawQuery, CcdSnapshot, RawPathRow, CCD_MODE_IDX_INVALID, CCD_PATH_ACTIVE,
    TOPO_VERIFY_TIMEOUT,
};
use crate::geometry::{
    ccd_apply_plan_on, ccd_capture_positions, ccd_fill_missing_source_modes, ccd_layout_by_anchor,
    fold_raw_rows, Rect,
};
use crate::winfollow::{win_follow, win_snapshot, WinSnapItem};

use super::{
    enumerate_display_targets, merge_positions, normalize_indices, short_dev, topo_apply_error,
    topo_off_verify_error, topology_plan_off, topology_plan_on, DisplayTarget, OffPlan,
    TopologyConfig,
};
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
    cfg: Option<&mut TopologyConfig>,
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
    let (plan, dev_to_index) = match request_off_plan(indices, heir, allow_vdd, &raw.rows, targets) {
        Err(e) => return (Vec::new(), e),
        Ok(None) => return (normalize_indices(indices), Vec::new()),
        Ok(Some(v)) => v,
    };
    execute_off_plan(raw, &plan, &dev_to_index, indices, cfg, allow_vdd)
}

/// 断开执行：快照 → 记录位置/窗口 → 改拓扑 → 回读/回滚 → 报告结果。
fn execute_off_plan(
    raw: CcdRawQuery,
    plan: &OffPlan,
    dev_to_index: &BTreeMap<String, u32>,
    indices: &[u32],
    cfg: Option<&mut TopologyConfig>,
    allow_vdd: bool,
) -> (Vec<u32>, Vec<(i32, String)>) {
    let CcdRawQuery {
        paths,
        modes,
        path_count,
        mode_count: mc,
        rows: raw_rows,
    } = raw;
    let anchors = plan.off.clone();
    let heir_anchor = plan.heir.clone();
    let heir_active = plan.heir_active;
    // 动作前拍一份**本进程内**的原始字节快照，只用于「这次操作失败就原样撤回」
    let snap = ccd_make_snapshot(&paths, &modes, path_count, mc, &anchors);
    let shift = topo_off_handover_shift(
        &paths,
        &modes,
        mc,
        &raw_rows,
        heir_anchor.as_deref(),
        heir_active,
    );
    let win_snap = capture_off_state(cfg, shift, &anchors, &paths, &modes, mc, &raw_rows);
    let changes = OffChanges {
        paths,
        modes,
        mc,
        raw_rows: &raw_rows,
        anchors: &anchors,
        heir_anchor: heir_anchor.as_deref(),
        heir_active,
        shift,
        snap: &snap,
        allow_vdd,
    };
    if let Err(e) = run_off_changes(changes) {
        return (Vec::new(), e);
    }
    let done = topo_off_report_and_follow(
        &raw_rows,
        &anchors,
        dev_to_index,
        indices,
        &win_snap,
        shift,
    );
    (done, Vec::new())
}

/// 趁断开前把位置记进配置，并记下「每个应用窗口在哪块屏上」（只在真会平移时才记）。
fn capture_off_state(
    cfg: Option<&mut TopologyConfig>,
    shift: (i32, i32),
    anchors: &[String],
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    mc: u32,
    raw_rows: &[RawPathRow],
) -> Vec<WinSnapItem> {
    let window_follow = cfg.as_deref().map(|c| c.window_follow).unwrap_or(true);
    if let Some(cfg) = cfg {
        topo_off_capture_positions(cfg, shift, anchors, paths, modes, mc, raw_rows);
    }
    if shift != (0, 0) && window_follow {
        win_snapshot(&ccd_layout_by_anchor(raw_rows, paths, modes))
    } else {
        Vec::new()
    }
}

/// 断开计划 + 各锚点对应的 path 模式索引。
type OffRequest = (OffPlan, BTreeMap<String, u32>);

/// 现读拓扑后的纯计划：`Ok(None)` 表示无需改动（no-op）。
fn request_off_plan(
    indices: &[u32],
    heir: Option<&str>,
    allow_vdd: bool,
    raw_rows: &[RawPathRow],
    targets: &[DisplayTarget],
) -> Result<Option<OffRequest>, Vec<(i32, String)>> {
    let (primary, dev_to_index) = off_targets(targets);
    let folded = fold_raw_rows(raw_rows);
    let (plan, errs, noop) = topology_plan_off(
        indices,
        &folded,
        Some(&primary),
        Some(&dev_to_index),
        heir,
        allow_vdd,
    );
    if !errs.is_empty() {
        return Err(errs.into_iter().map(|e| (-1, e)).collect());
    }
    if noop {
        return Ok(None);
    }
    Ok(Some((plan, dev_to_index)))
}

fn off_targets(targets: &[DisplayTarget]) -> (Vec<String>, BTreeMap<String, u32>) {
    let primary: Vec<String> = targets
        .iter()
        .filter(|t| t.primary)
        .map(|t| t.dev.clone())
        .collect();
    let dev_to_index: BTreeMap<String, u32> = targets
        .iter()
        .map(|t| (t.dev.clone(), t.index))
        .collect();
    (primary, dev_to_index)
}

/// 一次断开要提交的全部改动（借齐所需输入，避免超长参数列表）。
struct OffChanges<'a> {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    mc: u32,
    raw_rows: &'a [RawPathRow],
    anchors: &'a [String],
    heir_anchor: Option<&'a str>,
    heir_active: bool,
    shift: (i32, i32),
    snap: &'a CcdSnapshot,
    allow_vdd: bool,
}

/// 接班接回 → 其余屏平移 → 摘除目标屏 → 提交并回读验证。
fn run_off_changes(ch: OffChanges<'_>) -> Result<(), Vec<(i32, String)>> {
    let mut paths = ch.paths;
    let (cur_modes, cur_mc, _heir_active, h_errs) = topo_off_activate_heir(
        ch.heir_anchor,
        ch.heir_active,
        ch.raw_rows,
        &mut paths,
        ch.modes,
        ch.mc,
    );
    if !h_errs.is_empty() {
        return Err(h_errs);
    }
    let mut cur_modes = cur_modes;
    // 其余屏跟着平移（按 mode 下标去重：同一块屏的多条 path 共用一条 mode 项）
    topo_off_shift_other_modes(&mut cur_modes, cur_mc, ch.raw_rows, &paths, ch.anchors, ch.shift);
    topo_off_detach(&mut paths, ch.raw_rows, ch.anchors);
    let (ok, v_errs) = topo_off_apply_and_verify(
        &paths,
        &cur_modes,
        cur_mc,
        ch.anchors,
        ch.heir_anchor,
        ch.snap,
        ch.allow_vdd,
    );
    if !ok {
        return Err(v_errs);
    }
    Ok(())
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
