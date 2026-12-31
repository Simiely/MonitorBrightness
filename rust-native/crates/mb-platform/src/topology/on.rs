//! 拓扑接回的执行时序（声明式现算 + 两档降级重试）。

use std::collections::BTreeMap;

use crate::ccd::{
    ccd_apply, ccd_mode_entries, ccd_query_raw, ccd_wait_state, CcdRawQuery, TOPO_VERIFY_TIMEOUT,
};
use crate::geometry::{ccd_apply_plan_on, ccd_fill_missing_source_modes, Rect};

use super::{
    topo_apply_error, topo_on_fallback_event, topology_indices_for_anchors, topology_plan_on,
    TopologyConfig, TopologyOnOutcome, TOPO_ON_DENIED_EVENT, TOPO_ON_VERIFY_ERROR,
};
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
enum OnAttempt {
    /// 终态：直接返回该结果
    Final(TopologyOnOutcome),
    /// 本次提交被拒绝（rc != 0）：由外层决定是否降级重试
    Rejected { rc: i32, message: String },
}

/// 一次尝试：现读 → 现算 → 提交 → 回读；`None` 表示 CCD 查询失败。
fn try_on_once(
    anchors: &[String],
    cfg: Option<&TopologyConfig>,
    allow_vdd: bool,
    mode: &str,
    events: &mut Vec<String>,
) -> Option<OnAttempt> {
    let raw = ccd_query_raw()?;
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
        return Some(OnAttempt::Final(TopologyOnOutcome {
            errs: errs.into_iter().map(|e| (-1, e)).collect(),
            events: std::mem::take(events),
            ..Default::default()
        }));
    }
    if noop {
        // 已经全亮：不提交、不写日志
        return Some(OnAttempt::Final(TopologyOnOutcome {
            events: std::mem::take(events),
            ..Default::default()
        }));
    }
    if mode != "full" {
        for item in plan.iter_mut() {
            item.target_mode_idx = None;
            item.desktop_mode_idx = None;
        }
    }
    let want: BTreeMap<String, Rect> = cfg.map(|c| c.monitor_positions.clone()).unwrap_or_default();
    // 真实断开后 Windows 会把这块屏的 SOURCE mode 从 modes 数组里摘掉，
    // 这里现造一条补进数组末尾（位置优先摆回断开前的原位）。
    let (cur_modes, cur_mc) =
        ccd_fill_missing_source_modes(&paths, modes, mc, &raw_rows, &mut plan, &want);
    let restored = ccd_apply_plan_on(&mut paths, &plan);
    let rc = ccd_apply(&paths[..pc as usize], &cur_modes[..cur_mc as usize]);
    if rc != 0 {
        return Some(OnAttempt::Rejected { rc, message: topo_apply_error(rc) });
    }
    Some(on_success_outcome(restored, allow_vdd, events))
}

/// 提交成功后回读确认，并生成终态结果。
fn on_success_outcome(restored: Vec<String>, allow_vdd: bool, events: &mut Vec<String>) -> OnAttempt {
    let confirmed = ccd_wait_state(&restored, true, TOPO_VERIFY_TIMEOUT, allow_vdd)
        || ccd_wait_state(&restored, true, TOPO_VERIFY_TIMEOUT, allow_vdd);
    if !confirmed {
        return OnAttempt::Final(TopologyOnOutcome {
            errs: vec![(-1, TOPO_ON_VERIFY_ERROR.to_string())],
            events: std::mem::take(events),
            ..Default::default()
        });
    }
    let ok = topology_indices_for_anchors(&restored, false);
    OnAttempt::Final(TopologyOnOutcome {
        ok,
        errs: Vec::new(),
        restored,
        events: std::mem::take(events),
    })
}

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
        let attempt = match try_on_once(anchors, cfg, allow_vdd, mode, &mut events) {
            Some(a) => a,
            None => {
                return TopologyOnOutcome {
                    errs: vec![(-1, last_err)],
                    events,
                    ..Default::default()
                };
            }
        };
        match attempt {
            OnAttempt::Final(out) => return out,
            OnAttempt::Rejected { rc, message } => {
                last_err = message;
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
        }
    }
    TopologyOnOutcome {
        errs: vec![(-1, last_err)],
        events,
        ..Default::default()
    }
}
