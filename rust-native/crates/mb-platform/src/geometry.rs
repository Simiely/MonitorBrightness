//! CCD 布局几何（从 hw/geometry.py 等价迁移）。
//!
//! 位置读写、source mode 合成、plan 写入等纯几何操作；拓扑状态机在 `topology.rs`。
//! 除 `ccd_preferred_size` 外都不做 Win32 调用，可直接用构造数据单测。

use std::collections::{BTreeMap, HashSet};

use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_0, DISPLAYCONFIG_MODE_INFO_TYPE,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_PIXELFORMAT, DISPLAYCONFIG_SOURCE_MODE,
    DISPLAYCONFIG_TARGET_PREFERRED_MODE,
};
use windows::Win32::Foundation::{LUID, POINTL};

use crate::ccd::{CCD_MODE_IDX_INVALID, CCD_PATH_ACTIVE, CCD_PIXELFORMAT_NONGDI, CCD_TYPE_SOURCE};
pub use crate::ccd::{fold_raw_rows, RawPathRow};

/// 桌面矩形 `(x, y, w, h)`（与 Python 的 `(x, y, w, h)` 元组一致）。
pub type Rect = (i32, i32, i32, i32);

/// `topology_plan_on` 的输出项，也是 `ccd_fill_missing_source_modes` /
/// `ccd_apply_plan_on` 的输入项（对应 Python 的 plan dict）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OnPlanItem {
    pub path_index: usize,
    pub anchor: String,
    pub src_id: u32,
    pub tgt_id: u32,
    pub luid_low: u32,
    pub luid_high: u32,
    pub tgt_adapter_low: u32,
    pub tgt_adapter_high: u32,
    /// None 表示 source mode 已不在 modes 数组里，需要现造（见 `make_source_mode`）
    pub source_mode_idx: Option<u32>,
    pub make_source_mode: bool,
    /// None 表示交给 Windows 定
    pub target_mode_idx: Option<u32>,
    /// None 表示交给 Windows 定
    pub desktop_mode_idx: Option<u32>,
}

/// 读取一条 mode 项的 sourceMode 视图（按值复制）。
///
/// 只应在确认该 mode 项是 SOURCE 类型时调用；与 Python 无类型检查的 ctypes 读取
/// 行为一致（sourceInfo.modeInfoIdx 指向的元素由系统保证是 SOURCE mode）。
fn source_mode_of(mode: &DISPLAYCONFIG_MODE_INFO) -> DISPLAYCONFIG_SOURCE_MODE {
    // SAFETY: DISPLAYCONFIG_MODE_INFO_0 是联合体，sourceMode 是其中合法成员。
    unsafe { mode.Anonymous.sourceMode }
}

/// 读取 path 的 sourceInfo.modeInfoIdx（位域联合体）。
fn source_mode_idx(path: &DISPLAYCONFIG_PATH_INFO) -> u32 {
    // SAFETY: modeInfoIdx 是联合体成员，与位域同宽（u32）。
    unsafe { path.sourceInfo.Anonymous.modeInfoIdx }
}

/// 问 Windows：这块屏的首选分辨率。查不到返回 None。
#[cfg(windows)]
pub fn ccd_preferred_size(adapter_low: u32, adapter_high: u32, target_id: u32) -> Option<(i32, i32)> {
    let mut info = DISPLAYCONFIG_TARGET_PREFERRED_MODE::default();
    info.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_PREFERRED_MODE;
    info.header.size = std::mem::size_of::<DISPLAYCONFIG_TARGET_PREFERRED_MODE>() as u32;
    info.header.adapterId = LUID {
        LowPart: adapter_low,
        HighPart: adapter_high as i32,
    };
    info.header.id = target_id;
    // SAFETY: info 是栈上已初始化的结构，header 指向自身。
    let rc = unsafe { DisplayConfigGetDeviceInfo(&mut info.header) };
    if rc != 0 {
        return None;
    }
    let (w, h) = (info.width as i32, info.height as i32);
    if w != 0 && h != 0 {
        Some((w, h))
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn ccd_preferred_size(_adapter_low: u32, _adapter_high: u32, _target_id: u32) -> Option<(i32, i32)> {
    None
}

/// 兜底尺寸：抄一块**正在用**的屏的 source mode。
///
/// 同机同型号很常见，比硬编码 1920x1080 更可能被 Windows 接受。
pub fn ccd_live_size(
    rows: &[RawPathRow],
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> (i32, i32) {
    for r in rows {
        if !(r.active && r.connected) {
            continue;
        }
        let Some(p) = paths.get(r.path_index) else {
            continue;
        };
        let idx = source_mode_idx(p);
        if idx == CCD_MODE_IDX_INVALID {
            continue;
        }
        let src = ((idx >> 16) & 0xFFFF) as usize;
        if src >= modes.len() {
            continue;
        }
        let sm = source_mode_of(&modes[src]);
        if sm.width != 0 && sm.height != 0 {
            return (sm.width as i32, sm.height as i32);
        }
    }
    (1920, 1080)
}

/// `{锚点: (x, y, w, h)}` —— 当前桌面上每块活动屏的位置。
pub fn ccd_layout_by_anchor(
    rows: &[RawPathRow],
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> BTreeMap<String, Rect> {
    let mut out = BTreeMap::new();
    for r in rows {
        if !(r.active && r.connected) {
            continue;
        }
        let Some(p) = paths.get(r.path_index) else {
            continue;
        };
        let idx = source_mode_idx(p);
        if idx == CCD_MODE_IDX_INVALID {
            continue;
        }
        let src = ((idx >> 16) & 0xFFFF) as usize;
        if src >= modes.len() {
            continue;
        }
        let sm = source_mode_of(&modes[src]);
        if sm.width != 0 && sm.height != 0 {
            out.insert(
                r.anchor.clone(),
                (
                    sm.position.x,
                    sm.position.y,
                    sm.width as i32,
                    sm.height as i32,
                ),
            );
        }
    }
    out
}

/// 当前桌面上每块活动屏的 `(x, y, w, h)`。
pub fn ccd_layout_rects(
    rows: &[RawPathRow],
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> Vec<Rect> {
    ccd_layout_by_anchor(rows, paths, modes)
        .into_values()
        .collect()
}

/// 当前桌面最右边的 x —— 接回时「没记住原位置」的兜底落点。
pub fn ccd_free_origin(
    rows: &[RawPathRow],
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> i32 {
    ccd_layout_rects(rows, paths, modes)
        .iter()
        .map(|r| r.0 + r.2)
        .max()
        .unwrap_or(0)
}

/// 给一块要接回的屏决定桌面位置：优先摆回**原位置**，重叠才退回最右边。
///
/// **重叠必须避免**：实测把新屏放在 (0,0) 与主屏重叠，`SetDisplayConfig` 直接
/// rc=87 接不回来。原位置来自 `monitor_positions`（断开前抓的摆放偏好）。
pub fn ccd_place(want_xy: Option<(i32, i32)>, w: i32, h: i32, rects: &[Rect]) -> (i32, i32) {
    if let Some((x, y)) = want_xy {
        let clash = rects
            .iter()
            .any(|&(rx, ry, rw, rh)| x < rx + rw && rx < x + w && y < ry + rh && ry < y + h);
        if !clash {
            return (x, y);
        }
    }
    let right = rects.iter().map(|&(rx, _ry, rw, _rh)| rx + rw).max().unwrap_or(0);
    (right, 0)
}

/// 在 modes 数组末尾**追加**一条 SOURCE mode 项，返回 `(新数组, 新下标)`。
///
/// 真实断开后 Windows 会把该屏的 SOURCE mode 从 modes 数组里摘掉，接回时没有
/// 下标可引用（引用 INVALID 必 rc=87）。实测只有自己补一条能过：
/// - pixelFormat 必须是 `CCD_PIXELFORMAT_NONGDI`（Python 口径 = 4），填 32BPP 会被拒；
/// - 位置不能与现有屏重叠（重叠会被拒）。
///
/// 原数组不被改动（返回的是新 Vec）。
// 参数与 Python 的 ccd_append_source_mode 一一对应，故意不合并成结构体。
#[allow(clippy::too_many_arguments)]
pub fn ccd_append_source_mode(
    modes: &[DISPLAYCONFIG_MODE_INFO],
    mc: u32,
    adapter_low: u32,
    adapter_high: u32,
    source_id: u32,
    width: i32,
    height: i32,
    x: i32,
    y: i32,
) -> (Vec<DISPLAYCONFIG_MODE_INFO>, u32) {
    let mut out: Vec<DISPLAYCONFIG_MODE_INFO> = modes[..mc as usize].to_vec();
    let idx = mc;
    let mode = DISPLAYCONFIG_MODE_INFO {
        infoType: DISPLAYCONFIG_MODE_INFO_TYPE(CCD_TYPE_SOURCE as i32),
        id: source_id,
        adapterId: LUID {
            LowPart: adapter_low,
            HighPart: adapter_high as i32,
        },
        Anonymous: DISPLAYCONFIG_MODE_INFO_0 {
            sourceMode: DISPLAYCONFIG_SOURCE_MODE {
                width: width as u32,
                height: height as u32,
                pixelFormat: DISPLAYCONFIG_PIXELFORMAT(CCD_PIXELFORMAT_NONGDI),
                position: POINTL { x, y },
            },
        },
    };
    out.push(mode);
    (out, idx)
}

/// 记下这些屏**此刻**的桌面位置与尺寸，供下次接回摆回原位。
///
/// 只在「断开之前」调用 —— 断开之后 Windows 会把该屏的 mode 项摘掉，位置就再也
/// 读不到了。它存的是摆放偏好，且每次断开前都按当下真实值重写，不是状态账。
pub fn ccd_capture_positions(
    anchors: &[String],
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    mc: u32,
    rows: &[RawPathRow],
) -> BTreeMap<String, Rect> {
    let want: HashSet<&str> = anchors.iter().map(String::as_str).collect();
    let mut out = BTreeMap::new();
    for r in rows {
        if !want.contains(r.anchor.as_str()) || !r.active || r.vdd {
            continue;
        }
        let Some(p) = paths.get(r.path_index) else {
            continue;
        };
        let idx = source_mode_idx(p);
        if idx == CCD_MODE_IDX_INVALID {
            continue;
        }
        let src = ((idx >> 16) & 0xFFFF) as usize;
        if src >= mc as usize || src >= modes.len() {
            continue;
        }
        let sm = source_mode_of(&modes[src]);
        if sm.width == 0 || sm.height == 0 {
            continue;
        }
        out.insert(
            r.anchor.clone(),
            (
                sm.position.x,
                sm.position.y,
                sm.width as i32,
                sm.height as i32,
            ),
        );
    }
    out
}

/// 给 plan 里 source mode 已缺失的项**现造**一条补进 modes 数组（可注入首选分辨率查询）。
///
/// 真实断开后这是常态而非异常（Windows 会把断开屏的 SOURCE mode 从 modes 数组
/// 里摘掉），所以不能报错，只能自己补。返回 `(新 modes 数组, 新计数)`。
///
/// - 尺寸：`want` 里记着就照记着的（保真），否则用 `preferred`，再不行抄一块正在用的屏；
/// - 位置：`want` 里记着就摆回原位（不与现有屏重叠的前提下），否则桌面最右边。
pub fn ccd_fill_missing_source_modes_with<F>(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    mc: u32,
    rows: &[RawPathRow],
    plan: &mut [OnPlanItem],
    want: &BTreeMap<String, Rect>,
    mut preferred: F,
) -> (Vec<DISPLAYCONFIG_MODE_INFO>, u32)
where
    F: FnMut(u32, u32, u32) -> Option<(i32, i32)>,
{
    if !plan.iter().any(|it| it.make_source_mode) {
        return (modes, mc);
    }
    let mut rects = ccd_layout_rects(rows, paths, &modes);
    let mut cur_modes = modes;
    let mut cur_mc = mc;
    for it in plan.iter_mut() {
        if !it.make_source_mode {
            continue;
        }
        let saved = want.get(&it.anchor).copied();
        let (w, h) = match saved {
            Some(v) => (v.2, v.3),
            None => preferred(it.tgt_adapter_low, it.tgt_adapter_high, it.tgt_id)
                .unwrap_or_else(|| ccd_live_size(rows, paths, &cur_modes)),
        };
        let want_xy = saved.map(|v| (v.0, v.1));
        let (x, y) = ccd_place(want_xy, w, h, &rects);
        rects.push((x, y, w, h));
        let (grown, idx) = ccd_append_source_mode(
            &cur_modes,
            cur_mc,
            it.luid_low,
            it.luid_high,
            it.src_id,
            w,
            h,
            x,
            y,
        );
        cur_modes = grown;
        cur_mc += 1;
        it.source_mode_idx = Some(idx);
        it.make_source_mode = false;
    }
    (cur_modes, cur_mc)
}

/// 给 plan 里 source mode 已缺失的项现造一条补进 modes 数组（走真实首选分辨率查询）。
pub fn ccd_fill_missing_source_modes(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    mc: u32,
    rows: &[RawPathRow],
    plan: &mut [OnPlanItem],
    want: &BTreeMap<String, Rect>,
) -> (Vec<DISPLAYCONFIG_MODE_INFO>, u32) {
    ccd_fill_missing_source_modes_with(paths, modes, mc, rows, plan, want, ccd_preferred_size)
}

/// 把接回计划就地写进 paths 数组。返回真正改动的锚点列表。
///
/// ⚠️ **sourceInfo.modeInfoIdx 绝不能置 INVALID**（真机定论）：只把 source 置
/// INVALID 会让 `SetDisplayConfig` 立刻 rc=87；target 置 INVALID 反而 rc=0。
/// 因此 `source_mode_idx` 为 None 的项整条跳过，且在置 ACTIVE **之前**判。
/// 把桌面位置写回当前拓扑（快照模板执行时用）。
///
/// 只改活动屏 source mode 的 position；提交失败返回中文错误；回读未确认只记未确认，
/// 不把已写回判成失败（与 Python `_apply_positions` 一致）。
pub fn ccd_apply_positions(positions: &BTreeMap<String, Rect>) -> Result<(), String> {
    if positions.is_empty() {
        return Ok(());
    }
    let Some(mut raw) = crate::ccd::ccd_query_raw() else {
        return Err("读不到当前拓扑，位置未写入".to_string());
    };
    for r in &raw.rows {
        if !(r.active && r.connected) {
            continue;
        }
        let Some(&(x, y, _, _)) = positions.get(&r.anchor) else {
            continue;
        };
        let Some(p) = raw.paths.get(r.path_index) else {
            continue;
        };
        let idx = source_mode_idx(p);
        if idx == CCD_MODE_IDX_INVALID {
            continue;
        }
        let src = ((idx >> 16) & 0xFFFF) as usize;
        if src >= raw.mode_count as usize || src >= raw.modes.len() {
            continue;
        }
        // SAFETY: 上面已校验 src 在有效 mode 计数内；sourceMode 是联合体合法成员。
        unsafe {
            let sm = &mut raw.modes[src].Anonymous.sourceMode;
            sm.position.x = x;
            sm.position.y = y;
        }
    }
    let pc = raw.path_count as usize;
    let mc = raw.mode_count as usize;
    let paths = &raw.paths[..pc.min(raw.paths.len())];
    let modes = &raw.modes[..mc.min(raw.modes.len())];
    let rc = crate::ccd::ccd_apply(paths, modes);
    if rc != 0 {
        let hint = crate::ccd::ccd_rc_hint(rc);
        return Err(format!(
            "位置写回失败：SetDisplayConfig rc={rc}{}",
            if hint.is_empty() {
                String::new()
            } else {
                format!("：{hint}")
            }
        ));
    }
    let anchors: Vec<String> = positions.keys().cloned().collect();
    let _ = crate::ccd::ccd_wait_state(&anchors, true, crate::ccd::TOPO_VERIFY_TIMEOUT, true);
    Ok(())
}

pub fn ccd_apply_plan_on(paths: &mut [DISPLAYCONFIG_PATH_INFO], plan: &[OnPlanItem]) -> Vec<String> {
    let mut done = Vec::new();
    for item in plan {
        let Some(s) = item.source_mode_idx else {
            // plan 阶段已经拦过；真走到这里只能跳过，硬写 INVALID 必然 rc=87。
            continue;
        };
        let p = &mut paths[item.path_index];
        p.flags |= CCD_PATH_ACTIVE;
        let src_idx = s.wrapping_shl(16) | 0xFFFF;
        // 写联合体成员 modeInfoIdx（u32）在 Rust 里是安全操作（读取才需要 unsafe）。
        p.sourceInfo.Anonymous.modeInfoIdx = src_idx;
        p.targetInfo.Anonymous.modeInfoIdx = match (item.target_mode_idx, item.desktop_mode_idx) {
            (Some(t), Some(d)) => t.wrapping_shl(16) | d,
            // 这块屏的 target/desktop mode 已不在 modes 数组里 → 交 Windows 定
            _ => CCD_MODE_IDX_INVALID,
        };
        p.sourceInfo.statusFlags = 0;
        p.targetInfo.statusFlags = 0;
        done.push(item.anchor.clone());
    }
    done
}
