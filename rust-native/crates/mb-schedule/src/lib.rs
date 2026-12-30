#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use mb_domain::timeutil::WEEKDAY_LABELS;

pub const TASK_SCHEDULE: &str = "MonitorBrightness_Schedule";
pub const TASK_CATCHUP: &str = "MonitorBrightness_CatchUp";
pub const LEGACY_TASKS: [&str; 2] = ["MonitorBrightness_Day", "MonitorBrightness_Night"];
pub const TASK_SHORT: [(&str, &str); 2] = [(TASK_SCHEDULE, "定时"), (TASK_CATCHUP, "登录校准")];
pub const SNAPSHOT_TASK_PREFIX: &str = "MonitorBrightness_Snapshot";

pub fn next_run_text(
    minutes_list: &[i64],
    today: u8,
    now_min: i64,
    days_by_min: &BTreeMap<i64, BTreeSet<u8>>,
) -> String {
    if minutes_list.is_empty() {
        return String::new();
    }
    let mut best: Option<(i64, i64)> = None;
    for m in minutes_list {
        let empty = BTreeSet::new();
        let days = days_by_min.get(m).unwrap_or(&empty);
        for delta in 0..8 {
            let wd = ((today as i64 - 1 + delta) % 7) as u8 + 1;
            if !days.is_empty() && !days.contains(&wd) {
                continue;
            }
            if delta == 0 && *m <= now_min {
                continue;
            }
            let cand = (delta, *m);
            if best.is_none_or(|b| cand < b) {
                best = Some(cand);
            }
            break;
        }
    }
    let Some((delta, m)) = best else {
        return String::new();
    };
    let day = if delta == 0 {
        "今天".to_string()
    } else if delta == 1 {
        "明天".to_string()
    } else {
        format!(
            "周{}",
            WEEKDAY_LABELS[((today as i64 - 1 + delta) % 7) as usize]
        )
    };
    format!("{} {:02}:{:02}", day, m / 60, m % 60)
}

pub fn days_by_min_from_fp(
    fingerprint: &[(i64, BTreeSet<u8>)],
) -> BTreeMap<i64, BTreeSet<u8>> {
    let mut out: BTreeMap<i64, BTreeSet<u8>> = BTreeMap::new();
    for (mins, days) in fingerprint {
        out.entry(*mins).or_default().extend(days.iter().copied());
    }
    out
}

pub fn snapshot_task_name(schedule_id: &str) -> String {
    format!("{SNAPSHOT_TASK_PREFIX}_{schedule_id}")
}

pub fn snapshot_action_arg(schedule_id: Option<&str>) -> String {
    match schedule_id {
        Some(id) if !id.is_empty() => format!("--apply-snapshot-schedule {id}"),
        _ => "--apply-snapshot-schedule".to_string(),
    }
}

pub fn parse_pruned(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("PRUNED=") else {
            continue;
        };
        let name = rest.trim();
        if !name.is_empty() && !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    names
}
