//! 布局快照抓取与执行（等价迁移 `snapshots.py` 的 capture/apply 主链路）。
//!
//! 纯业务编排，不直接触碰 unsafe；CCD/DDC/显示模式均走 `mb-platform`。

use std::collections::{BTreeMap, BTreeSet};

use mb_config::Config;
use mb_domain::model::{Align, Side, SnapshotScreen, SnapshotTemplate};
use mb_domain::snapshot::layout_positions;
use mb_platform::task_scheduler::SnapshotTaskSpec;
use mb_platform::topology::{self, short_dev, TopologyConfig};
use mb_platform::{ccd, ddc, display_mode, geometry};

fn row_vdd(rows: &[ccd::RawPathRow], anchor: &str) -> bool {
    rows.iter().any(|r| r.anchor == anchor && r.vdd)
}

fn dedup_anchors(rows: &[ccd::RawPathRow], active_only: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in rows {
        if r.anchor.is_empty() {
            continue;
        }
        if active_only && !(r.active && r.connected) {
            continue;
        }
        if !out.iter().any(|a| a == &r.anchor) {
            out.push(r.anchor.clone());
        }
    }
    out
}

fn row_for<'a>(rows: &'a [ccd::RawPathRow], anchor: &str) -> Option<&'a ccd::RawPathRow> {
    rows.iter()
        .find(|r| r.anchor == anchor && r.active && r.connected)
}

fn brightness_for(anchors: &[String]) -> BTreeMap<String, Option<u32>> {
    let idx_map = topology::topology_index_map(anchors, false);
    if idx_map.is_empty() {
        return BTreeMap::new();
    }
    let indices: Vec<u32> = idx_map.values().copied().collect();
    match ddc::get_brightness_many(&indices) {
        Ok((values, _errs)) => idx_map
            .iter()
            .map(|(a, i)| (a.clone(), values.get(i).copied().flatten()))
            .collect(),
        Err(_) => BTreeMap::new(),
    }
}

fn primary_anchor(active_rows: &[ccd::RawPathRow], anchors: &[String]) -> Option<String> {
    let targets = ddc::enumerate_targets();
    let primary_dev = targets
        .iter()
        .find(|t| t.primary)
        .map(|t| short_dev(&t.dev))
        .unwrap_or_default();
    if !primary_dev.is_empty() {
        for a in anchors {
            if let Some(r) = row_for(active_rows, a) {
                if short_dev(&r.gdi) == primary_dev {
                    return Some(a.clone());
                }
            }
        }
    }
    None
}

fn screen_label(anchor: &str, friendly: &str, gdi: &str) -> String {
    if !friendly.is_empty() {
        friendly.to_string()
    } else if !gdi.is_empty() {
        gdi.to_string()
    } else {
        anchor.to_string()
    }
}

fn side_align_for(
    anchor: &str,
    prim: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    pw: geometry::Rect,
) -> (Side, Align) {
    if anchor == prim {
        return (Side::Right, Align::Top);
    }
    let left = (x as f64) + (w as f64) / 2.0 < (pw.0 as f64) + (pw.2 as f64) / 2.0;
    let side = if left { Side::Left } else { Side::Right };
    let d_top = (y - pw.1).abs();
    let d_bottom = ((y + h) - (pw.1 + pw.3)).abs();
    let align = if d_top <= d_bottom {
        Align::Top
    } else {
        Align::Bottom
    };
    (side, align)
}

fn screen_display_size(dev: &str, vdd: bool, w0: i32, h0: i32) -> (i32, i32, u32) {
    let (mut w, mut h, mut hz) = (w0, h0, 0u32);
    if vdd {
        if let Some(cur) = display_mode::current_mode(dev) {
            hz = cur.2;
            if w == 0 || h == 0 {
                w = cur.0 as i32;
                h = cur.1 as i32;
            }
        } else if w == 0 || h == 0 {
            if let Some(&(mw, mh, mhz)) = display_mode::list_modes(dev).last() {
                w = mw as i32;
                h = mh as i32;
                hz = mhz;
            }
        }
    } else if !dev.is_empty() {
        if let Some(cur) = display_mode::current_mode(dev) {
            hz = cur.2;
        }
    }
    (w, h, hz)
}

fn active_screen_entry(
    anchor: &str,
    active_rows: &[ccd::RawPathRow],
    layout: &BTreeMap<String, geometry::Rect>,
    prim: &str,
    pw: geometry::Rect,
    bright: &BTreeMap<String, Option<u32>>,
) -> SnapshotScreen {
    let (x, y, w0, h0) = layout.get(anchor).copied().unwrap_or((0, 0, 0, 0));
    let (side, align) = side_align_for(anchor, prim, x, y, w0, h0, pw);
    let Some(row) = row_for(active_rows, anchor) else {
        return SnapshotScreen {
            anchor: anchor.to_string(),
            label: anchor.to_string(),
            dev: String::new(),
            vdd: false,
            hz: 0,
            active: true,
            level: 50,
            primary: anchor == prim,
            side,
            align,
            w: w0.max(0) as u32,
            h: h0.max(0) as u32,
        };
    };
    let dev = row.gdi.clone();
    let (w, h, hz) = screen_display_size(&dev, row.vdd, w0, h0);
    let level = if row.vdd {
        50
    } else {
        bright.get(anchor).copied().flatten().unwrap_or(50) as u8
    };
    SnapshotScreen {
        anchor: anchor.to_string(),
        label: screen_label(anchor, &row.friendly, &row.gdi),
        dev,
        vdd: row.vdd,
        hz,
        active: true,
        level,
        primary: anchor == prim,
        side,
        align,
        w: w.max(0) as u32,
        h: h.max(0) as u32,
    }
}

/// 抓取当前物理屏的亮灭、亮度、主屏与位置，生成快照模板。
pub fn capture_layout(name: &str) -> Result<SnapshotTemplate, String> {
    let raw = ccd::ccd_query_raw().ok_or_else(|| "读不到当前显示器拓扑".to_string())?;
    let rows = &raw.rows;
    let active_rows: Vec<ccd::RawPathRow> = rows
        .iter()
        .filter(|r| r.active && r.connected && !r.anchor.is_empty())
        .cloned()
        .collect();
    if active_rows.is_empty() {
        return Err("当前没有活动的显示器".to_string());
    }
    let anchors = dedup_anchors(&active_rows, true);
    let layout = geometry::ccd_layout_by_anchor(rows, &raw.paths, &raw.modes);
    let phys: Vec<String> = anchors
        .iter()
        .filter(|a| !row_vdd(&active_rows, a))
        .cloned()
        .collect();
    let bright = brightness_for(&phys);
    let prim = primary_anchor(&active_rows, &anchors).unwrap_or_else(|| anchors[0].clone());
    let pw = layout.get(&prim).copied().unwrap_or((0, 0, 1920, 1080));
    let mut screens: Vec<SnapshotScreen> = anchors
        .iter()
        .map(|a| active_screen_entry(a, &active_rows, &layout, &prim, pw, &bright))
        .collect();
    append_disconnected_screens(rows, &mut screens);
    Ok(SnapshotTemplate {
        id: mb_config::snapshot_task_id(None),
        name: name.to_string(),
        screens,
    })
}

fn disconnected_screen(r: &ccd::RawPathRow) -> SnapshotScreen {
    let (w, h, hz) = if r.vdd {
        let cur = display_mode::current_mode(&r.gdi);
        match cur {
            Some(m) => (m.0 as i32, m.1 as i32, m.2),
            None => match display_mode::list_modes(&r.gdi).last() {
                Some(&(mw, mh, mhz)) => (mw as i32, mh as i32, mhz),
                None => (0, 0, 0),
            },
        }
    } else {
        (0, 0, 0)
    };
    SnapshotScreen {
        anchor: r.anchor.clone(),
        label: screen_label(&r.anchor, &r.friendly, &r.gdi),
        dev: r.gdi.clone(),
        vdd: r.vdd,
        hz,
        active: false,
        level: if r.vdd { 0 } else { 50 },
        primary: false,
        side: Side::Right,
        align: Align::Top,
        w: w.max(0) as u32,
        h: h.max(0) as u32,
    }
}

/// 断开但连着的屏（含虚拟屏）也要写进快照，保证日后能原样接回。
fn append_disconnected_screens(rows: &[ccd::RawPathRow], screens: &mut Vec<SnapshotScreen>) {
    let mut seen: BTreeSet<String> = screens.iter().map(|s| s.anchor.clone()).collect();
    for r in rows {
        if r.anchor.is_empty() || !r.connected || r.active {
            continue;
        }
        if !seen.insert(r.anchor.clone()) {
            continue;
        }
        screens.push(disconnected_screen(r));
    }
}

fn apply_one_screen_mode(
    s: &SnapshotScreen,
    dev: &str,
    cur: Option<(u32, u32, u32)>,
) -> Option<(i32, String)> {
    let label = if s.label.is_empty() {
        s.anchor.clone()
    } else {
        s.label.clone()
    };
    let (w, h) = (s.w, s.h);
    if !s.vdd {
        if s.hz == 0 {
            return None;
        }
        if w > 0 && h > 0 {
            if let Some(c) = cur {
                if c.0 == w && c.1 == h && c.2 == s.hz {
                    return None;
                }
            }
            let (ok, err) = display_mode::set_mode(dev, w as i32, h as i32, s.hz as i32);
            return (!ok).then(|| (-1, format!("{label} 模式未写入：{err}")));
        }
        let (ok, msg, _actual) = display_mode::set_refresh(dev, s.hz as i32);
        if !ok {
            return Some((-1, format!("{label} 刷新率未写入：{msg}")));
        }
        return (!msg.is_empty()).then(|| (-1, format!("{label}：{msg}")));
    }
    if w == 0 || h == 0 {
        return None;
    }
    if let Some(c) = cur {
        if c.0 == w && c.1 == h && (s.hz == 0 || c.2 == s.hz) {
            return None;
        }
    }
    let (ok, err) = display_mode::set_mode(dev, w as i32, h as i32, s.hz as i32);
    (!ok).then(|| (-1, format!("{label} 分辨率未写入：{err}")))
}

fn apply_modes_details(screens: &[SnapshotScreen]) -> Vec<(i32, String)> {
    let mut errs: Vec<(i32, String)> = Vec::new();
    let rows = ccd::ccd_probe_topology();
    for s in screens {
        let dev = rows
            .iter()
            .find(|r| r.anchor == s.anchor)
            .map(|r| r.gdi.clone())
            .filter(|g| !g.is_empty())
            .unwrap_or_else(|| s.dev.clone());
        let cur = if dev.is_empty() {
            None
        } else {
            display_mode::current_mode(&dev)
        };
        if let Some(e) = apply_one_screen_mode(s, &dev, cur) {
            errs.push(e);
        }
    }
    errs
}

fn cfg_topology(cfg: &Config) -> TopologyConfig {
    TopologyConfig {
        monitor_anchors: cfg.monitor_anchors.clone(),
        monitor_positions: cfg
            .monitor_positions
            .iter()
            .map(|(k, v)| (k.clone(), (v[0] as i32, v[1] as i32, v[2] as i32, v[3] as i32)))
            .collect(),
        window_follow: cfg.window_follow,
    }
}

type Positions = BTreeMap<String, (i64, i64, i64, i64)>;

fn pos_rects(positions: &Positions) -> BTreeMap<String, geometry::Rect> {
    positions
        .iter()
        .map(|(k, v)| (k.clone(), (v.0 as i32, v.1 as i32, v.2 as i32, v.3 as i32)))
        .collect()
}

fn target_topology(wanted: &[String], positions: &Positions, follow: bool) -> TopologyConfig {
    TopologyConfig {
        monitor_anchors: wanted.to_vec(),
        monitor_positions: pos_rects(positions),
        window_follow: follow,
    }
}

fn extra_screens(rows: &[ccd::TopologyRow], wanted: &[String]) -> Vec<String> {
    let current: BTreeSet<String> = rows
        .iter()
        .filter(|r| r.active && r.connected)
        .map(|r| r.anchor.clone())
        .collect();
    let wanted_set: BTreeSet<&str> = wanted.iter().map(String::as_str).collect();
    current
        .into_iter()
        .filter(|a| !wanted_set.contains(a.as_str()))
        .collect()
}

fn disconnect_extra(extra: &[String], cfg: &Config) -> Vec<(i32, String)> {
    if extra.is_empty() {
        return Vec::new();
    }
    let idxs = topology::topology_indices_for_anchors(extra, true);
    if idxs.is_empty() {
        return vec![(
            -1,
            format!("多余屏未找到对应显示器：{}（已跳过断开）", extra.join(", ")),
        )];
    }
    let mut tcfg = cfg_topology(cfg);
    let (_ok, e) = topology::topology_off(&idxs, Some(&mut tcfg), None, true);
    e
}

fn apply_brightness(active: &[SnapshotScreen]) -> Vec<(i32, String)> {
    let mut errs: Vec<(i32, String)> = Vec::new();
    for s in active {
        if s.vdd {
            continue;
        }
        let idxs = topology::topology_indices_for_anchors(std::slice::from_ref(&s.anchor), false);
        if idxs.is_empty() {
            let label = if s.label.is_empty() { s.anchor.clone() } else { s.label.clone() };
            errs.push((-1, format!("{label} 未接回，亮度未写")));
            continue;
        }
        match ddc::set_brightness_many(&idxs, s.level) {
            Ok((_ok, e)) => errs.extend(e.into_iter().map(|(i, msg)| (i as i32, msg))),
            Err(e) => errs.push((-1, e)),
        }
    }
    errs
}

/// 执行快照模板：摘掉多余屏 → 接回目标屏 → 写模式 → 写位置 → 写亮度。
///
/// 返回 `(成功点亮的锚点, [(错误来源, 错误文案)])`，与 Python `apply_snapshot_task` 同形状。
pub fn apply_template(tpl: &SnapshotTemplate, cfg: &Config) -> (Vec<String>, Vec<(i32, String)>) {
    let screens: Vec<&SnapshotScreen> = tpl
        .screens
        .iter()
        .filter(|s| !s.anchor.is_empty())
        .collect();
    if screens.is_empty() {
        return (Vec::new(), vec![(-1, "快照里没有显示器".to_string())]);
    }
    let active: Vec<&SnapshotScreen> = screens.iter().filter(|s| s.active).copied().collect();
    if active.is_empty() {
        return (Vec::new(), vec![(-1, "快照里没有点亮任何显示器".to_string())]);
    }
    let positions = layout_positions(tpl);
    let wanted: Vec<String> = active.iter().map(|s| s.anchor.clone()).collect();
    let rows = ccd::ccd_probe_topology();
    let extra = extra_screens(&rows, &wanted);
    let mut errs = disconnect_extra(&extra, cfg);
    let tcfg2 = target_topology(&wanted, &positions, cfg.window_follow);
    let outcome = topology::topology_on(&wanted, Some(&tcfg2), true);
    errs.extend(outcome.errs);

    let active_owned: Vec<SnapshotScreen> = active.iter().map(|s| (*s).clone()).collect();
    errs.extend(apply_modes_details(&active_owned));
    if let Err(perr) = geometry::ccd_apply_positions(&pos_rects(&positions)) {
        errs.push((-1, perr));
    }
    errs.extend(apply_brightness(&active_owned));
    if errs.is_empty() {
        (wanted, errs)
    } else {
        (Vec::new(), errs)
    }
}

/// 按当前配置生成快照计划任务规格（供任务计划注册/对账）。
pub fn task_plans(cfg: &Config) -> Vec<SnapshotTaskSpec> {
    let mut out = Vec::new();
    for s in &cfg.snapshot_schedules {
        let name = mb_domain::snapshot::find_template(&cfg.snapshot_templates, &s.template)
            .map(|t| t.name.clone())
            .unwrap_or_default();
        out.push(SnapshotTaskSpec::new(
            s.id.clone(),
            name,
            s.time.clone(),
            &s.days,
        ));
    }
    out
}

/// 校验并生成模板 ID（沿用配置层的 8 位十六进制规则）。
pub fn new_template_id(existing: &[SnapshotTemplate]) -> String {
    loop {
        let id = mb_config::snapshot_task_id(None);
        if !existing.iter().any(|t| t.id.eq_ignore_ascii_case(&id)) {
            return id;
        }
    }
}

/// 校验并生成计划 ID。
pub fn new_schedule_id(existing: &[mb_domain::SnapshotSchedule]) -> String {
    loop {
        let id = mb_config::snapshot_task_id(None);
        if !existing.iter().any(|t| t.id.eq_ignore_ascii_case(&id)) {
            return id;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_domain::SnapshotSchedule;

    #[test]
    fn task_plans_follow_schedule_and_template_name() {
        let mut cfg = Config::default();
        cfg.snapshot_templates.push(SnapshotTemplate {
            id: "aaaaaaaa".into(),
            name: "日间".into(),
            screens: vec![SnapshotScreen {
                anchor: "A".into(),
                label: "A".into(),
                dev: "DISPLAY1".into(),
                vdd: false,
                hz: 0,
                active: true,
                level: 60,
                primary: true,
                side: Side::Right,
                align: Align::Top,
                w: 1920,
                h: 1080,
            }],
        });
        cfg.snapshot_schedules.push(SnapshotSchedule {
            id: "bbbbbbbb".into(),
            template: "aaaaaaaa".into(),
            time: "08:30".into(),
            days: vec![1, 3],
        });
        let plans = task_plans(&cfg);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].schedule_id, "bbbbbbbb");
        assert_eq!(plans[0].template_name, "日间");
        assert_eq!(plans[0].trigger.time, "08:30");
        assert_eq!(plans[0].trigger.days, vec![1, 3]);
    }

    #[test]
    fn new_ids_are_unique_and_valid() {
        let mut existing = Vec::new();
        for _ in 0..4 {
            let id = new_template_id(&existing);
            assert!(mb_config::schema::is_valid_snapshot_id(&id));
            assert!(!existing.iter().any(|t: &SnapshotTemplate| t.id == id));
            existing.push(SnapshotTemplate {
                id: id.clone(),
                name: "x".into(),
                screens: Vec::new(),
            });
        }
    }
}
