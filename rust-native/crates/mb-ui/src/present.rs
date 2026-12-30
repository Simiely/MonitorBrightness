//! 纯展示逻辑（不触碰 Win32）：列表文案、偏离判断、下一次计划提示。

use std::collections::BTreeMap;

use mb_config::Config;
use mb_domain::timeutil::days_label;
use mb_domain::{SnapshotSchedule, SnapshotTemplate};
use mb_platform::task_scheduler::{describe_status, SnapshotTaskStatus, TASK_SNAPSHOT_PREFIX};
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

/// 显示器在界面上的显示名：用户自定义名称优先，没有则用型号短名。
pub fn monitor_name(cfg: &Config, label: &str) -> String {
    let base = monitor_short_name(label);
    cfg.monitor_names
        .get(&base)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or(base)
}

/// 显示器列表行。
pub fn monitor_row(m: &MonitorRow) -> String {
    match m.brightness {
        Some(b) => format!("● {} · 亮度 {b}%", m.label),
        None => format!("○ {} · 亮度不可读", m.label),
    }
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

fn minute_of(text: &str) -> Option<u32> {
    let (h, m) = text.trim().split_once(':')?;
    let h: u32 = h.trim().parse().ok()?;
    let m: u32 = m.trim().parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some(h * 60 + m)
}

/// 定时恢复卡片上的「现在 … · 下一次 …」一行。
pub fn next_plan_line(cfg: &Config, now_min: u32) -> String {
    let hhmm = format!("{:02}:{:02}", now_min / 60, now_min % 60);
    if !cfg.enabled {
        return format!("现在 {hhmm} · 定时恢复已停用");
    }
    let mut best: Option<(u32, &SnapshotSchedule, &SnapshotTemplate)> = None;
    for s in &cfg.snapshot_schedules {
        let Some(tpl) = cfg.snapshot_templates.iter().find(|t| t.id == s.template) else {
            continue;
        };
        let Some(mins) = minute_of(&s.time) else {
            continue;
        };
        let mut diff = mins as i64 - now_min as i64;
        if diff <= 0 {
            diff += 1440;
        }
        let diff = diff as u32;
        if best.map(|(d, _, _)| diff < d).unwrap_or(true) {
            best = Some((diff, s, tpl));
        }
    }
    match best {
        None => format!("现在 {hhmm} · 暂无计划"),
        Some((diff, s, tpl)) => {
            let h = diff / 60;
            let m = diff % 60;
            format!(
                "现在 {hhmm} · 下一次 {} 自动执行「{}」 · 还有 {} 小时 {} 分",
                s.time, tpl.name, h, m
            )
        }
    }
}

/// 计划列表行。
pub fn plan_row(sch: &SnapshotSchedule, tpl_name: Option<&str>, status: Option<&str>) -> String {
    format!(
        "{}  {}  →  {}  ·  {}",
        sch.time,
        days_label(&sch.days),
        tpl_name.unwrap_or("（模板已丢失）"),
        status.unwrap_or("状态读取中")
    )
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
    use mb_domain::model::{Align, Side, SnapshotScreen};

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
    fn next_plan_line_covers_disabled_empty_and_next() {
        let mut cfg = Config {
            enabled: true,
            ..Config::default()
        };
        assert!(next_plan_line(&cfg, 9 * 60 + 41).contains("暂无计划"));
        cfg.snapshot_templates.push(tpl(vec![screen("A", true, 72, false)]));
        cfg.snapshot_schedules.push(SnapshotSchedule {
            id: "bbbbbbbb".into(),
            template: "aaaaaaaa".into(),
            time: "21:00".into(),
            days: vec![],
        });
        cfg.enabled = true;
        let line = next_plan_line(&cfg, 9 * 60 + 41);
        assert!(line.contains("现在 09:41"));
        assert!(line.contains("下一次 21:00 自动执行「工作」"));
        assert!(line.contains("还有 11 小时 19 分"));
        // 已过 21:00 → 顺延到明天
        let line = next_plan_line(&cfg, 22 * 60);
        assert!(line.contains("还有 23 小时 0 分"));
        cfg.enabled = false;
        assert!(next_plan_line(&cfg, 9 * 60 + 41).contains("已停用"));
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
    }
}
