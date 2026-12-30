#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use mb_domain::model::{
    default_slots, Align, ScreenAction, Side, Slot, SnapshotSchedule, SnapshotScreen,
    SnapshotTemplate,
};
use mb_domain::timeutil::normalize_time_input;
use serde_json::{Map, Value};

pub const SETTING_KEYS: [&str; 16] = [
    "monitors",
    "monitor_ids",
    "presets",
    "slots",
    "snapshot_templates",
    "snapshot_schedules",
    "restore_seconds",
    "enabled",
    "catch_up_on_logon",
    "tray_enabled",
    "monitor_anchors",
    "monitor_positions",
    "diag_log",
    "window_follow",
    "keep_awake",
    "monitor_names",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub monitors: Vec<u32>,
    pub monitor_ids: Vec<String>,
    pub presets: Vec<u8>,
    pub slots: Vec<Slot>,
    pub snapshot_templates: Vec<SnapshotTemplate>,
    pub snapshot_schedules: Vec<SnapshotSchedule>,
    pub restore_seconds: u8,
    pub enabled: bool,
    pub catch_up_on_logon: bool,
    pub tray_enabled: bool,
    pub monitor_anchors: Vec<String>,
    pub monitor_positions: BTreeMap<String, [i64; 4]>,
    pub diag_log: bool,
    pub window_follow: bool,
    /// 不息屏开关：阻止系统空闲休眠与显示器自动关闭（仅本程序运行期间生效）
    pub keep_awake: bool,
    /// 显示器自定义名称：键优先为稳定锚点，兼容旧版短名键；值为用户起的名称
    pub monitor_names: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            monitors: Vec::new(),
            monitor_ids: Vec::new(),
            presets: vec![0, 75, 100],
            slots: default_slots(),
            snapshot_templates: Vec::new(),
            snapshot_schedules: Vec::new(),
            restore_seconds: 3,
            enabled: false,
            catch_up_on_logon: true,
            tray_enabled: true,
            monitor_anchors: Vec::new(),
            monitor_positions: BTreeMap::new(),
            diag_log: true,
            window_follow: true,
            keep_awake: false,
            monitor_names: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RuntimeCache {
    pub models: BTreeMap<String, String>,
    pub caps: BTreeMap<String, String>,
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

fn next_hex8() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let c = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut z = nanos ^ (pid << 32) ^ c.wrapping_mul(0x9E3779B97F4A7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^= z >> 31;
    format!("{:08x}", z as u32)
}

pub fn is_valid_snapshot_id(text: &str) -> bool {
    text.len() == 8 && text.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

pub fn snapshot_task_id(value: Option<&str>) -> String {
    let tid = value.unwrap_or("").trim().to_lowercase();
    if is_valid_snapshot_id(&tid) {
        tid
    } else {
        next_hex8()
    }
}

pub fn value_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => value.to_string(),
    }
}

pub fn value_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|v| v != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn value_to_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn value_to_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|v| v.trunc() as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        Value::Bool(b) => Some(if *b { 1 } else { 0 }),
        _ => None,
    }
}

fn clamp_level_value(value: Option<&Value>, fallback: u8) -> u8 {
    let Some(v) = value else {
        return fallback;
    };
    let Some(f) = value_to_f64(v) else {
        return fallback;
    };
    if !f.is_finite() {
        return fallback;
    }
    (f.trunc() as i64).clamp(0, 100) as u8
}

fn normalize_days_value(value: Option<&Value>) -> Vec<u8> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    let nums = items.iter().filter_map(value_to_i64);
    mb_domain::timeutil::normalize_days(nums)
}

pub fn coerce_monitors(value: &Value) -> Vec<u32> {
    let mut raw: Vec<Value> = match value {
        Value::Null => Vec::new(),
        Value::String(s) => {
            if s.is_empty() || s == "all" {
                Vec::new()
            } else {
                s.replace(' ', "")
                    .split(',')
                    .filter(|p| !p.is_empty())
                    .map(|p| Value::String(p.to_string()))
                    .collect()
            }
        }
        Value::Number(_) => vec![value.clone()],
        Value::Array(items) => items.clone(),
        _ => Vec::new(),
    };
    let mut out: Vec<u32> = Vec::new();
    for item in raw.drain(..) {
        if let Some(i) = value_to_i64(&item) {
            if i >= 0 && i <= u32::MAX as i64 {
                let u = i as u32;
                if !out.contains(&u) {
                    out.push(u);
                }
            }
        }
    }
    out.sort_unstable();
    out
}

pub fn coerce_presets(value: &Value) -> Vec<u8> {
    let fallback = [0u8, 75, 100];
    let mut out: Vec<u8> = Vec::new();
    if let Value::Array(items) = value {
        for item in items {
            if out.len() >= 3 {
                break;
            }
            if let Some(f) = value_to_f64(item) {
                if f.is_finite() {
                    out.push((f.trunc() as i64).clamp(0, 100) as u8);
                }
            }
        }
    }
    while out.len() < 3 {
        out.push(fallback[out.len()]);
    }
    out.truncate(3);
    out
}

pub fn coerce_ids(value: &Value) -> Vec<String> {
    let Value::Array(items) = value else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let name = value_text(item).trim().to_string();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

pub fn coerce_slots(value: &Value) -> Vec<Slot> {
    let mut out: Vec<Slot> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    if let Value::Array(items) = value {
        for item in items {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let t = obj
                .get("time")
                .map(|v| normalize_time_input(&value_text(v)))
                .unwrap_or(None);
            let Some(t) = t else { continue };
            if seen.contains(&t) {
                continue;
            }
            seen.push(t.clone());
            let lv = clamp_level_value(obj.get("level"), 50);
            let scr = obj
                .get("screen")
                .map(|v| value_text(v).trim().to_lowercase())
                .unwrap_or_default();
            let screen = match scr.as_str() {
                "off" => ScreenAction::Off,
                "on" => ScreenAction::On,
                _ => ScreenAction::None,
            };
            out.push(Slot {
                time: t,
                level: lv,
                screen,
                days: normalize_days_value(obj.get("days")),
            });
        }
    }
    if out.is_empty() {
        return default_slots();
    }
    out.sort_by_key(|s| mb_domain::timeutil::parse_hhmm(&s.time, (0, 0)));
    out
}

pub fn coerce_snapshot_screen(value: &Value) -> Option<SnapshotScreen> {
    let obj = value.as_object()?;
    let anchor = obj
        .get("anchor")
        .map(value_text)
        .unwrap_or_default()
        .trim()
        .to_string();
    if anchor.is_empty() {
        return None;
    }
    let level = clamp_level_value(obj.get("level"), 50);
    let hz = obj
        .get("hz")
        .and_then(value_to_f64)
        .map(|v| v.trunc() as i64)
        .unwrap_or(0)
        .clamp(0, 1000) as u32;
    let side_text = obj
        .get("side")
        .filter(|v| !v.is_null())
        .map(value_text)
        .unwrap_or_else(|| "right".to_string())
        .to_lowercase();
    let align_text = obj
        .get("align")
        .filter(|v| !v.is_null())
        .map(value_text)
        .unwrap_or_else(|| "top".to_string())
        .to_lowercase();
    let side = if side_text == "left" { Side::Left } else { Side::Right };
    let align = if align_text == "bottom" { Align::Bottom } else { Align::Top };
    let label: String = obj
        .get("label")
        .filter(|v| !v.is_null())
        .map(value_text)
        .unwrap_or_default()
        .chars()
        .take(80)
        .collect();
    let dev: String = obj
        .get("dev")
        .filter(|v| !v.is_null())
        .map(value_text)
        .unwrap_or_default()
        .chars()
        .take(64)
        .collect();
    let vdd = obj.get("vdd").map(value_truthy).unwrap_or(false);
    let active = obj.get("active").map(value_truthy).unwrap_or(true);
    let primary = obj.get("primary").map(value_truthy).unwrap_or(false);
    let w = obj
        .get("w")
        .filter(|v| value_truthy(v))
        .and_then(value_to_i64)
        .unwrap_or(0)
        .max(0) as u32;
    let h = obj
        .get("h")
        .filter(|v| value_truthy(v))
        .and_then(value_to_i64)
        .unwrap_or(0)
        .max(0) as u32;
    Some(SnapshotScreen {
        anchor,
        label,
        dev,
        vdd,
        hz,
        active,
        level,
        primary,
        side,
        align,
        w,
        h,
    })
}

pub fn ensure_one_primary(screens: &mut [SnapshotScreen]) {
    let prim: Vec<usize> = screens
        .iter()
        .enumerate()
        .filter(|(_, s)| s.primary && s.active)
        .map(|(i, _)| i)
        .collect();
    if prim.len() > 1 {
        for idx in &prim[1..] {
            screens[*idx].primary = false;
        }
    } else if prim.is_empty() {
        if let Some(idx) = screens.iter().position(|s| s.active) {
            screens[idx].primary = true;
        }
    }
}

pub fn coerce_snapshot_templates(value: &Value) -> Vec<SnapshotTemplate> {
    let Value::Array(items) = value else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for item in items.iter().take(64) {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let mut tid = snapshot_task_id(obj.get("id").map(value_text).as_deref());
        while seen.contains(&tid) {
            tid = next_hex8();
        }
        seen.push(tid.clone());
        let mut screens = Vec::new();
        if let Some(Value::Array(arr)) = obj.get("screens") {
            for s in arr.iter().take(32) {
                if let Some(got) = coerce_snapshot_screen(s) {
                    screens.push(got);
                }
            }
        }
        if screens.is_empty() {
            continue;
        }
        ensure_one_primary(&mut screens);
        let name: String = obj
            .get("name")
            .filter(|v| value_truthy(v))
            .map(value_text)
            .unwrap_or_else(|| "布局模板".to_string())
            .chars()
            .take(40)
            .collect();
        out.push(SnapshotTemplate {
            id: tid,
            name,
            screens,
        });
    }
    out
}

pub fn coerce_snapshot_schedules(value: &Value) -> Vec<SnapshotSchedule> {
    let Value::Array(items) = value else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for item in items.iter().take(128) {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let time = obj
            .get("time")
            .and_then(|v| normalize_time_input(&value_text(v)));
        let Some(time) = time else { continue };
        let template = obj
            .get("template")
            .map(|v| value_text(v).trim().to_lowercase())
            .unwrap_or_default();
        if template.is_empty() {
            continue;
        }
        let mut sid = snapshot_task_id(obj.get("id").map(value_text).as_deref());
        while seen.contains(&sid) {
            sid = next_hex8();
        }
        seen.push(sid.clone());
        out.push(SnapshotSchedule {
            id: sid,
            template,
            time,
            days: normalize_days_value(obj.get("days")),
        });
    }
    out.sort_by_key(|s| mb_domain::timeutil::parse_hhmm(&s.time, (0, 0)));
    out
}

pub fn coerce_positions(value: &Value) -> BTreeMap<String, [i64; 4]> {
    let mut out = BTreeMap::new();
    let Value::Object(map) = value else {
        return out;
    };
    for (k, v) in map {
        let Value::Array(arr) = v else { continue };
        if arr.len() != 4 {
            continue;
        }
        let mut nums = [0i64; 4];
        let mut bad = false;
        for (i, item) in arr.iter().enumerate() {
            let Some(f) = value_to_f64(item) else {
                bad = true;
                break;
            };
            if !f.is_finite() {
                bad = true;
                break;
            }
            nums[i] = f.round() as i64;
        }
        if bad || nums[2] <= 0 || nums[3] <= 0 {
            continue;
        }
        out.insert(k.clone(), nums);
        if out.len() >= 16 {
            break;
        }
    }
    out
}

pub fn coerce_anchors(value: &Value) -> Vec<String> {
    let Value::Array(items) = value else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let text = value_text(item).trim().to_string();
        if !text.is_empty() && !out.contains(&text) {
            out.push(text);
        }
        if out.len() >= 32 {
            break;
        }
    }
    out
}

pub fn coerce_int(value: &Value, lo: i64, hi: i64, default: i64) -> i64 {
    let Some(n) = value_to_i64(value) else {
        return default;
    };
    n.clamp(lo, hi)
}

pub fn apply_setting(cfg: &mut Config, key: &str, value: &Value) {
    match key {
        "monitors" => cfg.monitors = coerce_monitors(value),
        "monitor_ids" => cfg.monitor_ids = coerce_ids(value),
        "presets" => cfg.presets = coerce_presets(value),
        "slots" => cfg.slots = coerce_slots(value),
        "snapshot_templates" => cfg.snapshot_templates = coerce_snapshot_templates(value),
        "snapshot_schedules" => cfg.snapshot_schedules = coerce_snapshot_schedules(value),
        "restore_seconds" => cfg.restore_seconds = coerce_int(value, 0, 60, 3) as u8,
        "enabled" => cfg.enabled = value_truthy(value),
        "catch_up_on_logon" => cfg.catch_up_on_logon = value_truthy(value),
        "tray_enabled" => cfg.tray_enabled = value_truthy(value),
        "monitor_anchors" => cfg.monitor_anchors = coerce_anchors(value),
        "monitor_positions" => cfg.monitor_positions = coerce_positions(value),
        "diag_log" => cfg.diag_log = value_truthy(value),
        "window_follow" => cfg.window_follow = value_truthy(value),
        "keep_awake" => cfg.keep_awake = value_truthy(value),
        "monitor_names" => {
            cfg.monitor_names.clear();
            if let Value::Object(map) = value {
                for (k, v) in map {
                    if let Some(name) = v.as_str() {
                        let name = name.trim();
                        if !name.is_empty() && !k.trim().is_empty() {
                            cfg.monitor_names.insert(k.clone(), name.to_string());
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

pub fn config_to_value(cfg: &Config) -> Value {
    let mut obj = Map::new();
    obj.insert(
        "monitors".into(),
        Value::Array(cfg.monitors.iter().map(|v| Value::from(*v)).collect()),
    );
    obj.insert(
        "monitor_ids".into(),
        Value::Array(cfg.monitor_ids.iter().cloned().map(Value::String).collect()),
    );
    obj.insert(
        "presets".into(),
        Value::Array(cfg.presets.iter().map(|v| Value::from(*v)).collect()),
    );
    obj.insert("slots".into(), serde_json::to_value(&cfg.slots).unwrap());
    obj.insert(
        "snapshot_templates".into(),
        serde_json::to_value(&cfg.snapshot_templates).unwrap(),
    );
    obj.insert(
        "snapshot_schedules".into(),
        serde_json::to_value(&cfg.snapshot_schedules).unwrap(),
    );
    obj.insert("restore_seconds".into(), Value::from(cfg.restore_seconds));
    obj.insert("enabled".into(), Value::Bool(cfg.enabled));
    obj.insert(
        "catch_up_on_logon".into(),
        Value::Bool(cfg.catch_up_on_logon),
    );
    obj.insert("tray_enabled".into(), Value::Bool(cfg.tray_enabled));
    obj.insert(
        "monitor_anchors".into(),
        serde_json::to_value(&cfg.monitor_anchors).unwrap(),
    );
    obj.insert(
        "monitor_positions".into(),
        serde_json::to_value(&cfg.monitor_positions).unwrap(),
    );
    obj.insert("diag_log".into(), Value::Bool(cfg.diag_log));
    obj.insert("window_follow".into(), Value::Bool(cfg.window_follow));
    obj.insert("keep_awake".into(), Value::Bool(cfg.keep_awake));
    obj.insert(
        "monitor_names".into(),
        serde_json::to_value(&cfg.monitor_names).unwrap_or(Value::Object(Default::default())),
    );
    Value::Object(obj)
}
