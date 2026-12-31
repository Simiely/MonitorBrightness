//! UI 用的显示器读数、锚点解析与主屏交接候选（只读硬件汇总，便于测试替换）。

use std::collections::BTreeMap;

use mb_config::Config;
use mb_platform::ddc::Target;
use mb_platform::topology::{self, short_dev, DisplayTarget, TopologyConfig};
use mb_platform::{ccd, ddc};

/// 主界面显示器行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorRow {
    pub index: u32,
    /// 稳定锚点（与模板/位置/自定义名称共用同一标识）
    pub anchor: String,
    pub label: String,
    pub w: i32,
    pub h: i32,
    pub primary: bool,
    pub brightness: Option<u32>,
}

/// 主屏交接候选屏。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeirCandidate {
    pub anchor: String,
    pub label: String,
    pub vdd: bool,
    pub active: bool,
}

/// 当前拓扑里每块连着屏的实时亮灭/亮度（供「偏离场景」提示用，不落盘）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveScreen {
    pub anchor: String,
    pub active: bool,
    pub vdd: bool,
    /// 点亮物理屏的当前亮度；读不到或虚拟屏为 None。
    pub level: Option<u8>,
}

/// 一次刷新用的只读硬件快照：显示器行、实时亮灭与亮灭结论共享同一轮读取结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorSnapshot {
    pub monitors: Vec<MonitorRow>,
    pub live: Vec<LiveScreen>,
    pub verdict: (String, String),
}

/// 一次采集当前显示器行、实时亮灭与亮灭结论。
///
/// 每轮只做 1 次 DDC 枚举、1 次 CCD 拓扑探查、1 次亮度读取（旧实现分别重复 4 / 4 / 2 次）。
pub fn snapshot(cfg: &Config) -> MonitorSnapshot {
    let targets = ddc::enumerate_targets();
    let rows = ccd::ccd_probe_topology();
    let values = if targets.is_empty() {
        BTreeMap::new()
    } else {
        ddc::get_brightness_many_for(&targets, &[])
            .map(|(vals, _)| vals)
            .unwrap_or_default()
    };
    let monitors = build_monitor_rows(&targets, &rows, &values);
    let display_targets: Vec<DisplayTarget> = targets
        .iter()
        .map(|t| DisplayTarget {
            index: t.index,
            dev: t.dev.clone(),
            primary: t.primary,
        })
        .collect();
    let live = build_live_screens(&rows, &display_targets, &values);
    let topo = topology::topology_state_for(&topology_config(cfg), Some(&rows));
    let v = topology::screen_verdict_from(&topo);
    MonitorSnapshot {
        monitors,
        live,
        verdict: (v.text, v.detail),
    }
}

fn topology_config(cfg: &Config) -> TopologyConfig {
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

struct RowInput<'a> {
    index: u32,
    dev: &'a str,
    w: i32,
    h: i32,
    primary: bool,
    desc: &'a str,
}

fn build_monitor_rows(
    targets: &[Target],
    rows: &[ccd::TopologyRow],
    values: &BTreeMap<u32, Option<u32>>,
) -> Vec<MonitorRow> {
    targets
        .iter()
        .map(|t| {
            monitor_row(
                RowInput {
                    index: t.index,
                    dev: &t.dev,
                    w: t.w,
                    h: t.h,
                    primary: t.primary,
                    desc: &t.desc,
                },
                rows,
                values,
            )
        })
        .collect()
}

fn monitor_row(
    input: RowInput<'_>,
    rows: &[ccd::TopologyRow],
    values: &BTreeMap<u32, Option<u32>>,
) -> MonitorRow {
    let short = short_dev(input.dev);
    let ccd_row = rows.iter().find(|r| {
        short_dev(&r.gdi) == short || r.aliases.iter().any(|a| short_dev(a) == short)
    });
    let model = ccd_row
        .map(|r| {
            if r.friendly.is_empty() {
                r.gdi.clone()
            } else {
                r.friendly.clone()
            }
        })
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if input.desc.is_empty() {
                None
            } else {
                Some(input.desc.to_string())
            }
        });
    let label = ddc::monitor_label(
        input.index,
        Some((input.dev, input.w, input.h, input.primary)),
        model.as_deref(),
    );
    MonitorRow {
        index: input.index,
        anchor: ccd_row.map(|r| r.anchor.clone()).unwrap_or_default(),
        label,
        w: input.w,
        h: input.h,
        primary: input.primary,
        brightness: values.get(&input.index).copied().flatten(),
    }
}

fn build_live_screens(
    rows: &[ccd::TopologyRow],
    targets: &[DisplayTarget],
    values: &BTreeMap<u32, Option<u32>>,
) -> Vec<LiveScreen> {
    let mut out: Vec<LiveScreen> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for r in rows {
        if r.anchor.is_empty() || !r.connected || seen.contains(&r.anchor) {
            continue;
        }
        seen.push(r.anchor.clone());
        out.push(LiveScreen {
            anchor: r.anchor.clone(),
            active: r.active,
            vdd: r.vdd,
            level: None,
        });
    }
    let anchors: Vec<String> = out
        .iter()
        .filter(|s| s.active && !s.vdd)
        .map(|s| s.anchor.clone())
        .collect();
    let idx_map = topology::topology_index_map_from(&anchors, false, rows, targets);
    for s in out.iter_mut() {
        if let Some(idx) = idx_map.get(&s.anchor) {
            s.level = values.get(idx).copied().flatten().map(|v| v.min(255) as u8);
        }
    }
    out
}

/// DDC 序号 → 稳定锚点（通过 GDI 短名匹配当前拓扑）。
pub fn target_anchors(indices: &[u32]) -> BTreeMap<u32, String> {
    let targets = ddc::enumerate_targets();
    let rows = ccd::ccd_probe_topology();
    let mut out = BTreeMap::new();
    for t in &targets {
        if !indices.is_empty() && !indices.contains(&t.index) {
            continue;
        }
        let short = short_dev(&t.dev);
        if let Some(r) = rows.iter().find(|r| {
            short_dev(&r.gdi) == short || r.aliases.iter().any(|a| short_dev(a) == short)
        }) {
            out.insert(t.index, r.anchor.clone());
        }
    }
    out
}

/// 当前主显示器对应的锚点。
pub fn primary_anchor() -> Option<String> {
    let targets = ddc::enumerate_targets();
    let prim = targets.iter().find(|t| t.primary)?;
    let short = short_dev(&prim.dev);
    let rows = ccd::ccd_probe_topology();
    rows.iter()
        .find(|r| {
            r.active
                && (short_dev(&r.gdi) == short
                    || r.aliases.iter().any(|a| short_dev(a) == short))
        })
        .map(|r| r.anchor.clone())
}

/// 断开名单之外、仍在连着的屏（物理屏优先、已激活优先）。
pub fn heir_candidates(off_anchors: &[String]) -> Vec<HeirCandidate> {
    let rows = ccd::ccd_probe_topology();
    let mut out: Vec<HeirCandidate> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for r in &rows {
        if !r.connected || r.anchor.is_empty() || off_anchors.contains(&r.anchor) {
            continue;
        }
        if seen.contains(&r.anchor) {
            continue;
        }
        seen.push(r.anchor.clone());
        out.push(HeirCandidate {
            anchor: r.anchor.clone(),
            label: if r.friendly.is_empty() {
                r.anchor.clone()
            } else {
                r.friendly.clone()
            },
            vdd: r.vdd,
            active: r.active,
        });
    }
    out.sort_by_key(|c| (c.vdd, !c.active));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(anchor: &str, gdi: &str, friendly: &str, active: bool, vdd: bool) -> ccd::TopologyRow {
        ccd::TopologyRow {
            anchor: anchor.to_string(),
            active,
            connected: true,
            in_use: active,
            friendly: friendly.to_string(),
            gdi: gdi.to_string(),
            vdd,
            pos: String::new(),
            size: String::new(),
            aliases: Vec::new(),
        }
    }

    fn target(index: u32, dev: &str, primary: bool) -> DisplayTarget {
        DisplayTarget {
            index,
            dev: dev.to_string(),
            primary,
        }
    }

    #[test]
    fn monitor_row_uses_topology_anchor_and_shared_brightness() {
        let rows = vec![row("ANCHOR_A", "DISPLAY1", "R27qe", true, false)];
        let values = BTreeMap::from([(0u32, Some(75u32))]);
        let input = RowInput {
            index: 0,
            dev: "DISPLAY1",
            w: 2560,
            h: 1440,
            primary: true,
            desc: "Generic PnP Monitor",
        };
        let out = monitor_row(input, &rows, &values);
        assert_eq!(out.anchor, "ANCHOR_A");
        assert_eq!(out.brightness, Some(75));
        assert_eq!((out.w, out.h, out.primary), (2560, 1440, true));
        assert!(out.label.contains("R27qe"), "label = {}", out.label);
    }

    #[test]
    fn live_screens_map_levels_from_shared_brightness_and_values() {
        let rows = vec![
            row("A", "DISPLAY1", "R27qe", true, false),
            row("A", "DISPLAY1", "R27qe", true, false),
            row("B", "DISPLAY2", "R27qe", true, false),
            row("V", "DISPLAY3", "VDD by MTT", true, true),
            row("C", "DISPLAY4", "R27qe", false, false),
        ];
        let targets = vec![
            target(0, "DISPLAY1", true),
            target(1, "DISPLAY2", false),
            target(2, "DISPLAY3", false),
            target(3, "DISPLAY4", false),
        ];
        let values = BTreeMap::from([(0u32, Some(80u32)), (1u32, None)]);
        let live = build_live_screens(&rows, &targets, &values);
        let summary: Vec<(&str, bool, bool, Option<u8>)> = live
            .iter()
            .map(|s| (s.anchor.as_str(), s.active, s.vdd, s.level))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("A", true, false, Some(80)),
                ("B", true, false, None),
                ("V", true, true, None),
                ("C", false, false, None),
            ]
        );
    }
}
