//! UI 用的显示器读数、锚点解析与主屏交接候选（只读硬件汇总，便于测试替换）。

use std::collections::BTreeMap;

use mb_config::Config;
use mb_platform::topology::{self, short_dev, TopologyConfig};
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

/// 枚举当前显示器与亮度读数（只读，不写配置/不碰硬件状态）。
pub fn list_monitors() -> Vec<MonitorRow> {
    let targets = ddc::enumerate_targets();
    if targets.is_empty() {
        return Vec::new();
    }
    let values = match ddc::get_brightness_many(&[]) {
        Ok((vals, _errs)) => vals,
        Err(_) => BTreeMap::new(),
    };
    let rows = ccd::ccd_probe_topology();
    let mut out = Vec::new();
    for t in &targets {
        let short = short_dev(&t.dev);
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
                if t.desc.is_empty() {
                    None
                } else {
                    Some(t.desc.clone())
                }
            });
        let label = ddc::monitor_label(
            t.index,
            Some((&t.dev, t.w, t.h, t.primary)),
            model.as_deref(),
        );
        out.push(MonitorRow {
            index: t.index,
            anchor: ccd_row.map(|r| r.anchor.clone()).unwrap_or_default(),
            label,
            w: t.w,
            h: t.h,
            primary: t.primary,
            brightness: values.get(&t.index).copied().flatten(),
        });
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

/// 当前拓扑里每块连着屏的实时亮灭/亮度（供「偏离场景」提示用，不落盘）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveScreen {
    pub anchor: String,
    pub active: bool,
    pub vdd: bool,
    /// 点亮物理屏的当前亮度；读不到或虚拟屏为 None。
    pub level: Option<u8>,
}

/// 现场读取当前各屏亮灭与亮度（只读）。
pub fn live_screens() -> Vec<LiveScreen> {
    let rows = ccd::ccd_probe_topology();
    let mut out: Vec<LiveScreen> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for r in &rows {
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
    let idx_map = topology::topology_index_map(&anchors, false);
    if !idx_map.is_empty() {
        let indices: Vec<u32> = idx_map.values().copied().collect();
        if let Ok((values, _)) = ddc::get_brightness_many(&indices) {
            for s in out.iter_mut() {
                if let Some(idx) = idx_map.get(&s.anchor) {
                    s.level = values.get(idx).copied().flatten().map(|v| v.min(255) as u8);
                }
            }
        }
    }
    out
}

/// 当前屏幕亮灭结论文案与依据。
pub fn screen_verdict(cfg: &Config) -> (String, String) {
    let tcfg = TopologyConfig {
        monitor_anchors: cfg.monitor_anchors.clone(),
        monitor_positions: cfg
            .monitor_positions
            .iter()
            .map(|(k, v)| (k.clone(), (v[0] as i32, v[1] as i32, v[2] as i32, v[3] as i32)))
            .collect(),
        window_follow: cfg.window_follow,
    };
    let v = topology::screen_verdict(&tcfg);
    (v.text, v.detail)
}
