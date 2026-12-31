//! 纯展示逻辑（不触碰 Win32）：列表文案、偏离判断、下一次计划提示。

use std::collections::BTreeMap;

use mb_config::Config;
use mb_domain::SnapshotTemplate;
use mb_platform::task_scheduler::{
    describe_status, short_dt, SnapshotTaskStatus, TASK_SNAPSHOT_PREFIX,
};
use mb_service::monitors::{LiveScreen, MonitorRow};

/// 模板摘要：`2 屏点亮 · A 72% · B 45%`。
pub fn template_summary(tpl: &SnapshotTemplate) -> String {
    let active: Vec<&mb_domain::SnapshotScreen> = tpl.screens.iter().filter(|s| s.active).collect();
    if active.is_empty() {
        return "全部熄灭（保留布局可随时点亮）".to_string();
    }
    let mut parts = vec![format!("{} 屏点亮", active.len())];
    for s in active {
        let label = if s.label.is_empty() { &s.anchor } else { &s.label };
        parts.push(format!("{label} {}%", s.level));
    }
    parts.join(" · ")
}

/// 场景簿用的紧凑摘要（列表较窄，只给屏数与亮度）。
pub fn template_short_summary(tpl: &SnapshotTemplate) -> String {
    let active: Vec<&mb_domain::SnapshotScreen> = tpl.screens.iter().filter(|s| s.active).collect();
    if active.is_empty() {
        return "全部熄灭".to_string();
    }
    let levels: Vec<String> = active.iter().map(|s| format!("{}%", s.level)).collect();
    format!("{} 屏 {}", active.len(), levels.join("/"))
}

/// 场景簿列表行。
pub fn template_row(tpl: &SnapshotTemplate) -> String {
    format!("{} — {}", tpl.name, template_short_summary(tpl))
}

/// 从 `monitor_label` 的长文案里取短名（型号名）。
pub fn monitor_short_name(label: &str) -> String {
    let rest = match label.split_once(": ") {
        Some((left, right)) if !left.is_empty() && left.chars().all(|c| c.is_ascii_digit()) => right,
        _ => label,
    };
    rest.split(" · ").next().unwrap_or(rest).trim().to_string()
}

/// 显示器在界面上的显示名：优先按稳定锚点取自定义名称，兼容旧版按短名保存的键。
pub fn monitor_name(cfg: &Config, anchor: &str, label: &str) -> String {
    let base = monitor_short_name(label);
    let anchor = anchor.trim();
    let custom = if anchor.is_empty() {
        None
    } else {
        cfg.monitor_names.get(anchor)
    }
    .or_else(|| cfg.monitor_names.get(&base));
    custom
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or(base)
}

/// 当前画面是否与模板一致（模板里出现的屏才比较；虚拟屏不比亮度）。
pub fn template_matches(tpl: &SnapshotTemplate, live: &[LiveScreen]) -> bool {
    for s in &tpl.screens {
        if s.anchor.is_empty() {
            continue;
        }
        let Some(l) = live.iter().find(|l| l.anchor == s.anchor) else {
            return false;
        };
        if l.active != s.active {
            return false;
        }
        if s.active && !s.vdd {
            match l.level {
                Some(lv) if lv == s.level => {}
                _ => return false,
            }
        }
    }
    for l in live {
        if !l.active {
            continue;
        }
        let covered = tpl
            .screens
            .iter()
            .any(|s| s.anchor == l.anchor && s.active);
        if !covered {
            return false;
        }
    }
    true
}

/// 定时恢复卡片上的「下一次 …」一行：只使用系统任务返回的 `NextRunTime`，不自行推算星期。
pub fn next_plan_line(
    cfg: &Config,
    plan_next: &BTreeMap<String, String>,
    statuses_loaded: bool,
) -> String {
    if !cfg.enabled {
        return "定时恢复已停用".to_string();
    }
    if cfg.snapshot_schedules.is_empty() {
        return "暂无计划".to_string();
    }
    if !statuses_loaded {
        return "正在读取计划任务状态…".to_string();
    }
    let mut best: Option<(&str, &str)> = None;
    for s in &cfg.snapshot_schedules {
        let Some(tpl) = cfg.snapshot_templates.iter().find(|t| t.id == s.template) else {
            continue;
        };
        let Some(next) = plan_next
            .get(&s.id)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if best.map(|(b, _)| next < b).unwrap_or(true) {
            best = Some((next, tpl.name.as_str()));
        }
    }
    match best {
        Some((next, name)) => format!("下一次 {} 自动执行「{}」", short_dt(next), name),
        None => "暂无后续执行（请检查定时计划任务）".to_string(),
    }
}

/// 从系统任务状态条目提取 `计划 id -> NextRunTime`。
pub fn plan_next_runs(entries: &[SnapshotTaskStatus]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for e in entries {
        if let Some(id) = schedule_id_from_task_name(&e.name) {
            let next = e.next_run.trim();
            if !next.is_empty() {
                out.insert(id, next.to_string());
            }
        }
    }
    out
}

/// 把系统任务名里的计划 id 取出来；不是快照任务返回 None。
pub fn schedule_id_from_task_name(name: &str) -> Option<String> {
    let prefix = format!("{TASK_SNAPSHOT_PREFIX}_");
    name.strip_prefix(&prefix).map(|s| s.to_string())
}

/// 任务状态条目 → 计划 id → 一行状态文案。
pub fn plan_status_texts(entries: &[SnapshotTaskStatus]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for e in entries {
        if let Some(id) = schedule_id_from_task_name(&e.name) {
            out.insert(id, describe_status(Some(e)));
        }
    }
    out
}

/// 托盘悬停摘要。
pub fn tray_tooltip(verdict_text: &str, monitors: &[MonitorRow]) -> String {
    let prim = monitors
        .iter()
        .find(|m| m.primary)
        .or_else(|| monitors.first());
    let mut text = if verdict_text.is_empty() {
        "MonitorBrightness · 正在读取显示器状态".to_string()
    } else {
        format!("MonitorBrightness · {verdict_text}")
    };
    if let Some(p) = prim {
        if let Some(b) = p.brightness {
            text.push_str(&format!(" · 主屏亮度 {b}%"));
        }
    }
    if text.chars().count() > 120 {
        text = text.chars().take(120).collect();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use mb_domain::model::{Align, Side, SnapshotSchedule, SnapshotScreen};

    fn screen(anchor: &str, active: bool, level: u8, vdd: bool) -> SnapshotScreen {
        SnapshotScreen {
            anchor: anchor.into(),
            label: anchor.into(),
            dev: String::new(),
            vdd,
            hz: 0,
            active,
            level,
            primary: anchor == "A",
            side: Side::Right,
            align: Align::Top,
            w: 1920,
            h: 1080,
        }
    }

    fn tpl(screens: Vec<SnapshotScreen>) -> SnapshotTemplate {
        SnapshotTemplate {
            id: "aaaaaaaa".into(),
            name: "工作".into(),
            screens,
        }
    }

    #[test]
    fn template_summary_and_row() {
        let t = tpl(vec![screen("A", true, 72, false), screen("B", true, 45, false)]);
        assert_eq!(template_summary(&t), "2 屏点亮 · A 72% · B 45%");
        assert_eq!(template_row(&t), "工作 — 2 屏 72%/45%");
        let off = tpl(vec![screen("A", false, 0, false)]);
        assert!(template_summary(&off).contains("全部熄灭"));
        assert!(template_row(&off).contains("全部熄灭"));
    }

    #[test]
    fn template_match_checks_active_and_level_but_ignores_vdd_level() {
        let t = tpl(vec![
            screen("A", true, 72, false),
            screen("B", false, 0, false),
            screen("V", true, 50, true),
        ]);
        let live = vec![
            LiveScreen {
                anchor: "A".into(),
                active: true,
                vdd: false,
                level: Some(72),
            },
            LiveScreen {
                anchor: "B".into(),
                active: false,
                vdd: false,
                level: None,
            },
            LiveScreen {
                anchor: "V".into(),
                active: true,
                vdd: true,
                level: None,
            },
        ];
        assert!(template_matches(&t, &live));
        let mut changed = live.clone();
        changed[0].level = Some(50);
        assert!(!template_matches(&t, &changed));
        let mut extra = live.clone();
        extra.push(LiveScreen {
            anchor: "C".into(),
            active: true,
            vdd: false,
            level: Some(10),
        });
        assert!(!template_matches(&t, &extra));
    }

    #[test]
    fn next_plan_line_uses_system_next_run_only() {
        let mut cfg = Config {
            enabled: true,
            ..Config::default()
        };
        let empty = BTreeMap::new();
        assert!(next_plan_line(&cfg, &empty, true).contains("暂无计划"));
        cfg.snapshot_templates.push(tpl(vec![screen("A", true, 72, false)]));
        cfg.snapshot_schedules.push(SnapshotSchedule {
            id: "bbbbbbbb".into(),
            template: "aaaaaaaa".into(),
            time: "21:00".into(),
            // 仅周一有效：显示值必须完全服从系统任务返回的 NextRunTime，不自行补齐或推算。
            days: vec![1],
        });
        assert!(next_plan_line(&cfg, &empty, false).contains("正在读取"));
        let mut next = BTreeMap::new();
        next.insert("bbbbbbbb".to_string(), "2027-01-04 21:00".to_string());
        let line = next_plan_line(&cfg, &next, true);
        assert!(line.contains("下一次 01-04 21:00 自动执行「工作」"), "{line}");
        cfg.enabled = false;
        assert!(next_plan_line(&cfg, &next, true).contains("已停用"));
    }

    #[test]
    fn monitor_name_prefers_anchor_and_falls_back_to_legacy_short_name() {
        let mut cfg = Config::default();
        cfg.monitor_names.insert("A1".into(), "左屏".into());
        cfg.monitor_names.insert("B1".into(), "右屏".into());
        cfg.monitor_names.insert("Dell U2720Q".into(), "旧名字".into());
        assert_eq!(monitor_name(&cfg, "A1", "1: Dell U2720Q · 3840×2160"), "左屏");
        assert_eq!(monitor_name(&cfg, "B1", "2: Dell U2720Q · 3840×2160"), "右屏");
        assert_eq!(monitor_name(&cfg, "C1", "3: Dell U2720Q · 3840×2160"), "旧名字");
        assert_eq!(monitor_name(&cfg, "C2", "4: LG 27UK850 · 3840×2160"), "LG 27UK850");
    }

    #[test]
    fn plan_status_texts_map_task_names_to_schedule_ids() {
        let entries = vec![SnapshotTaskStatus {
            name: format!("{TASK_SNAPSHOT_PREFIX}_bbbbbbbb"),
            last_run: "2026-12-30 08:30:00".into(),
            result: 0,
            next_run: "2026-12-31 08:30:00".into(),
            state: "Ready".into(),
        }];
        let map = plan_status_texts(&entries);
        let text = map.get("bbbbbbbb").unwrap();
        assert!(text.contains("正常运行"));
        assert!(plan_status_texts(&[]).is_empty());
        let next = plan_next_runs(&entries);
        assert_eq!(
            next.get("bbbbbbbb").map(String::as_str),
            Some("2026-12-31 08:30:00")
        );
        // 非快照任务（每日对账）不映射成计划 id
        assert_eq!(schedule_id_from_task_name("MonitorBrightness_SelfCheck"), None);
        assert_eq!(schedule_id_from_task_name("Other_task"), None);
    }

    fn row(primary: bool, brightness: Option<u32>) -> MonitorRow {
        MonitorRow {
            index: 0,
            anchor: "A".into(),
            label: "A".into(),
            w: 1920,
            h: 1080,
            primary,
            brightness,
        }
    }

    #[test]
    fn tray_tooltip_uses_primary_brightness_and_caps_length() {
        assert_eq!(
            tray_tooltip("", &[]),
            "MonitorBrightness · 正在读取显示器状态"
        );
        let two = vec![row(false, Some(10)), row(true, Some(72))];
        assert_eq!(tray_tooltip("2 屏亮", &two), "MonitorBrightness · 2 屏亮 · 主屏亮度 72%");
        // 没有主屏时退回第一台；读不到亮度就不写亮度段
        assert_eq!(
            tray_tooltip("1 屏亮", &[row(false, None)]),
            "MonitorBrightness · 1 屏亮"
        );
        let long = tray_tooltip(&"很".repeat(200), &two);
        assert_eq!(long.chars().count(), 120);
    }
}
