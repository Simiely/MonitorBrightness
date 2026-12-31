use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::schema::{value_text, value_truthy, Config};

pub fn stable_anchor(anchor: &str) -> String {
    let s = anchor;
    if let Some((head, rest)) = s.split_once('/') {
        if head.contains(':') {
            return rest.to_string();
        }
    }
    s.to_string()
}

#[derive(PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
struct ScreenKey(
    String,
    i64,
    i64,
    i64,
    String,
    String,
    i64,
    i64,
    i64,
    i64,
);

fn screens_key(screens: &[Value]) -> String {
    let mut rows: Vec<ScreenKey> = Vec::new();
    for s in screens {
        let Some(obj) = s.as_object() else { continue };
        let text = |k: &str| obj.get(k).map(value_text).unwrap_or_default();
        let int = |k: &str| {
            obj.get(k)
                .and_then(|v| match v {
                    Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
                    Value::String(s) => s.trim().parse::<i64>().ok(),
                    Value::Bool(b) => Some(if *b { 1 } else { 0 }),
                    _ => None,
                })
                .unwrap_or(0)
        };
        let flag = |k: &str| {
            obj.get(k)
                .map(|v| if value_truthy(v) { 1 } else { 0 })
                .unwrap_or(0)
        };
        rows.push(ScreenKey(
            text("anchor"),
            flag("active"),
            int("level"),
            flag("primary"),
            text("side"),
            text("align"),
            int("w"),
            int("h"),
            int("hz"),
            flag("vdd"),
        ));
    }
    rows.sort();
    serde_json::to_string(&rows).unwrap_or_default()
}

fn task_screens(obj: &Map<String, Value>) -> Vec<Value> {
    match obj.get("screens") {
        Some(Value::Array(arr)) => arr.iter().filter(|s| s.is_object()).cloned().collect(),
        _ => Vec::new(),
    }
}

fn task_text(obj: &Map<String, Value>, key: &str, fallback: &str) -> String {
    obj.get(key)
        .filter(|v| value_truthy(v))
        .map(value_text)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn task_template_id(
    obj: &Map<String, Value>,
    screens: &[Value],
    templates: &mut Vec<Value>,
    by_key: &mut BTreeMap<String, String>,
) -> String {
    let key = screens_key(screens);
    if let Some(existing) = by_key.get(&key) {
        return existing.clone();
    }
    let id = crate::schema::snapshot_task_id(None);
    let name: String = task_text(obj, "name", "布局模板").chars().take(40).collect();
    let mut tpl = Map::new();
    tpl.insert("id".into(), Value::String(id.clone()));
    tpl.insert("name".into(), Value::String(name));
    tpl.insert("screens".into(), Value::Array(screens.to_vec()));
    templates.push(Value::Object(tpl));
    by_key.insert(key, id.clone());
    id
}

fn migrate_one_task(
    obj: &Map<String, Value>,
    templates: &mut Vec<Value>,
    by_key: &mut BTreeMap<String, String>,
    schedules: &mut Vec<Value>,
) {
    let screens = task_screens(obj);
    if screens.is_empty() {
        return;
    }
    let tpl_id = task_template_id(obj, &screens, templates, by_key);
    let schedule_id = task_text(obj, "id", &crate::schema::snapshot_task_id(None));
    let time = obj
        .get("time")
        .filter(|v| value_truthy(v))
        .cloned()
        .unwrap_or_else(|| Value::String("22:00".to_string()));
    let days = obj
        .get("days")
        .filter(|v| value_truthy(v))
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let mut sch = Map::new();
    sch.insert("id".into(), Value::String(schedule_id));
    sch.insert("template".into(), Value::String(tpl_id));
    sch.insert("time".into(), time);
    sch.insert("days".into(), days);
    schedules.push(Value::Object(sch));
}

pub fn migrate_snapshot_tasks(raw: &mut Map<String, Value>) {
    let Some(Value::Array(tasks)) = raw.get("snapshot_tasks").cloned() else {
        return;
    };
    if tasks.is_empty() {
        return;
    }
    let templates_existing = raw.get("snapshot_templates").map(value_truthy).unwrap_or(false);
    let schedules_existing = raw.get("snapshot_schedules").map(value_truthy).unwrap_or(false);
    if templates_existing || schedules_existing {
        return;
    }
    let mut templates: Vec<Value> = Vec::new();
    let mut by_key: BTreeMap<String, String> = BTreeMap::new();
    let mut schedules: Vec<Value> = Vec::new();
    for item in tasks.iter().take(64) {
        if let Some(obj) = item.as_object() {
            migrate_one_task(obj, &mut templates, &mut by_key, &mut schedules);
        }
    }
    if templates.is_empty() {
        return;
    }
    raw.insert("snapshot_templates".into(), Value::Array(templates));
    raw.insert("snapshot_schedules".into(), Value::Array(schedules));
}

pub fn migrate_legacy_keys(raw: &mut Map<String, Value>) {
    if !raw.contains_key("slots") && raw.contains_key("day_time") {
        let day_time = raw
            .get("day_time")
            .cloned()
            .unwrap_or_else(|| Value::from("09:00"));
        let day_level = raw.get("day_level").cloned().unwrap_or_else(|| Value::from(80));
        let night_time = raw
            .get("night_time")
            .cloned()
            .unwrap_or_else(|| Value::from("20:00"));
        let night_level = raw.get("night_level").cloned().unwrap_or_else(|| Value::from(30));
        let mut s1 = Map::new();
        s1.insert("time".into(), day_time);
        s1.insert("level".into(), day_level);
        let mut s2 = Map::new();
        s2.insert("time".into(), night_time);
        s2.insert("level".into(), night_level);
        raw.insert(
            "slots".into(),
            Value::Array(vec![Value::Object(s1), Value::Object(s2)]),
        );
    }
    if !raw.contains_key("monitors") && raw.contains_key("monitor") {
        if let Some(mon) = raw.get("monitor").cloned() {
            raw.insert("monitors".into(), Value::Array(vec![mon]));
        }
    }
}

pub fn migrate_raw(raw: &mut Map<String, Value>) {
    migrate_snapshot_tasks(raw);
    migrate_legacy_keys(raw);
}

pub fn migrate_anchor_luid(cfg: &mut Config) {
    cfg.monitor_anchors = cfg
        .monitor_anchors
        .iter()
        .map(|a| stable_anchor(a))
        .collect();
    let mut positions = BTreeMap::new();
    for (k, v) in &cfg.monitor_positions {
        positions.insert(stable_anchor(k), *v);
    }
    cfg.monitor_positions = positions;
    for tpl in &mut cfg.snapshot_templates {
        for screen in &mut tpl.screens {
            screen.anchor = stable_anchor(&screen.anchor);
        }
    }
}

pub fn prune_snapshot_schedules(cfg: &mut Config) {
    let ids: Vec<String> = cfg
        .snapshot_templates
        .iter()
        .map(|t| t.id.clone())
        .collect();
    cfg.snapshot_schedules
        .retain(|s| ids.iter().any(|id| id == &s.template));
}
