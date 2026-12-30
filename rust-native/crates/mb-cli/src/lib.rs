#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use mb_config::ConfigStore;
use mb_domain::model::{APP_TITLE, APP_VERSION};
use mb_domain::slots::{active_slot, slot_minutes_from_slots};
use mb_domain::ScreenAction;
use mb_service::{apply_schedule_at, Hardware};
use serde_json::{json, Value};

pub const SELFTEST_TIMES: [(u32, u32); 9] = [
    (0, 0),
    (8, 28),
    (8, 30),
    (8, 32),
    (12, 0),
    (20, 58),
    (21, 0),
    (21, 2),
    (23, 59),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliResult {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl CliResult {
    fn ok(out: String) -> Self {
        Self {
            code: 0,
            out,
            err: String::new(),
        }
    }

    fn fail(code: i32, out: String, err: String) -> Self {
        Self { code, out, err }
    }
}

pub fn parse_level_arg(text: &str) -> Option<u8> {
    let v = text.trim().parse::<i32>().ok()?;
    if (0..=100).contains(&v) {
        Some(v as u8)
    } else {
        None
    }
}

pub fn parse_index_arg(spec: &str) -> Option<Vec<u32>> {
    let s = spec.trim().to_lowercase().replace(' ', "");
    if s == "all" || s == "*" {
        return Some(Vec::new());
    }
    let parts: Vec<&str> = s.split(',').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    let mut out: Vec<u32> = Vec::new();
    for p in parts {
        let i = p.parse::<i32>().ok()?;
        if i < 0 {
            return None;
        }
        let u = i as u32;
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out.sort_unstable();
    Some(out)
}

pub fn parse_hz_arg(text: &str) -> Option<u32> {
    let v = text.trim().parse::<i32>().ok()?;
    if (1..=1000).contains(&v) {
        Some(v as u32)
    } else {
        None
    }
}

pub fn parse_screen_action(text: &str) -> Option<ScreenAction> {
    match text.trim().to_lowercase().as_str() {
        "off" => Some(ScreenAction::Off),
        "on" => Some(ScreenAction::On),
        _ => None,
    }
}

fn py_repr_string(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('\'', "\\'");
    format!("'{escaped}'")
}

fn selftest_text(cfg: &mb_config::Config, now_min: u32) -> String {
    let slots = slot_minutes_from_slots(&cfg.slots);
    let mut out = String::new();
    let parts: Vec<String> = cfg
        .slots
        .iter()
        .map(|s| format!("{}->{}%", s.time, s.level))
        .collect();
    out.push_str(&format!("配置：{}\n", parts.join(" / ")));
    let current = active_slot(&slots, now_min).map(|x| x.1).unwrap_or(50);
    out.push_str(&format!("当前档：{current}%\n"));
    for (hh, mm) in SELFTEST_TIMES {
        let t = hh * 60 + mm;
        let level = active_slot(&slots, t).map(|x| x.1).unwrap_or(50);
        out.push_str(&format!("  {hh:02}:{mm:02} -> {level}%\n"));
    }
    out
}

fn selftest_json(cfg: &mb_config::Config, now_min: u32) -> String {
    let slots = slot_minutes_from_slots(&cfg.slots);
    let active_level = active_slot(&slots, now_min).map(|x| x.1).unwrap_or(50);
    let cfg_slots: Vec<Value> = cfg
        .slots
        .iter()
        .map(|s| {
            json!({
                "time": s.time,
                "level": s.level,
                "days": s.days,
            })
        })
        .collect();
    let timeline: Vec<Value> = SELFTEST_TIMES
        .iter()
        .map(|(hh, mm)| {
            let t = hh * 60 + mm;
            json!({
                "at": format!("{hh:02}:{mm:02}"),
                "level": active_slot(&slots, t).map(|x| x.1).unwrap_or(50),
            })
        })
        .collect();
    let mut root: BTreeMap<String, Value> = BTreeMap::new();
    root.insert("active_level".into(), Value::from(active_level));
    root.insert("app".into(), Value::String(APP_TITLE.to_string()));
    root.insert(
        "config".into(),
        json!({
            "enabled": cfg.enabled,
            "slots": cfg_slots,
        }),
    );
    root.insert("enums".into(), json!({}));
    root.insert("ok".into(), Value::Bool(true));
    root.insert("platform".into(), Value::String(if cfg!(windows) {
        "win32".to_string()
    } else if cfg!(target_os = "macos") {
        "darwin".to_string()
    } else {
        std::env::consts::OS.to_string()
    }));
    root.insert("python".into(), Value::Null);
    root.insert("structs".into(), json!({}));
    root.insert("timeline".into(), Value::Array(timeline));
    root.insert("version".into(), Value::String(APP_VERSION.to_string()));
    serde_json::to_string(&root).unwrap_or_else(|_| "{}".to_string())
}

pub fn run_with(
    args: &[String],
    store: &ConfigStore,
    hw: &mut dyn Hardware,
    now_min: u32,
    weekday: u8,
) -> CliResult {
    if args.is_empty() {
        return CliResult::fail(
            2,
            String::new(),
            "用法：mb-cli <--selftest [--json]|--set ...|--set-refresh ...|--screen ...|--apply-schedule>\n".to_string(),
        );
    }
    let cmd = args[0].as_str();
    match cmd {
        "--selftest" => {
            let loaded = store.load();
            if args.iter().any(|a| a == "--json") {
                CliResult::ok(format!("{}\n", selftest_json(&loaded.config, now_min)))
            } else {
                CliResult::ok(selftest_text(&loaded.config, now_min))
            }
        }
        "--set" => {
            if args.len() < 3 {
                return CliResult::fail(
                    2,
                    String::new(),
                    "用法：--set <all|0,1> <0-100>".to_string(),
                );
            }
            let spec = &args[1];
            let value = &args[2];
            let Some(level) = parse_level_arg(value) else {
                return CliResult::fail(
                    2,
                    String::new(),
                    format!("亮度必须是 0-100 的整数，收到：{}", py_repr_string(value)),
                );
            };
            let Some(indices) = parse_index_arg(spec) else {
                return CliResult::fail(
                    2,
                    String::new(),
                    format!(
                        "显示器序号不合法，应为 all 或 0,1 这样的写法，收到：{}",
                        py_repr_string(spec)
                    ),
                );
            };
            let res = hw.set_brightness_many(&indices, level);
            let mut err = String::new();
            for (i, e) in &res.errs {
                err.push_str(&format!("显示器 {i}: {e}\n"));
            }
            CliResult::fail(if res.success() { 0 } else { 1 }, String::new(), err)
        }
        "--set-refresh" => {
            if args.len() < 3 {
                return CliResult::fail(
                    2,
                    String::new(),
                    "用法：--set-refresh <all|0,1> <hz>".to_string(),
                );
            }
            let spec = &args[1];
            let value = &args[2];
            let Some(hz) = parse_hz_arg(value) else {
                return CliResult::fail(
                    2,
                    String::new(),
                    format!(
                        "刷新率必须是 1-1000 的整数，收到：{}（可选档位见 --diag）",
                        py_repr_string(value)
                    ),
                );
            };
            let Some(indices) = parse_index_arg(spec) else {
                return CliResult::fail(
                    2,
                    String::new(),
                    format!(
                        "显示器序号不合法，应为 all 或 0,1 这样的写法，收到：{}",
                        py_repr_string(spec)
                    ),
                );
            };
            let res = hw.set_refresh(&indices, hz);
            let mut err = String::new();
            for (i, e) in &res.errs {
                err.push_str(&format!("显示器 {i}: {e}\n"));
            }
            CliResult::fail(if res.success() { 0 } else { 1 }, String::new(), err)
        }
        "--screen" => {
            if args.len() < 2 {
                return CliResult::fail(2, String::new(), "用法：--screen status|off|on".to_string());
            }
            let arg = args[1].trim().to_lowercase();
            if arg == "status" {
                let loaded = store.load();
                return match hw.screen_status(&loaded.config) {
                    Some((text, detail)) => {
                        let mut out = format!("{text}\n");
                        if !detail.is_empty() {
                            out.push_str(&format!("  {detail}\n"));
                        }
                        CliResult::ok(out)
                    }
                    None => CliResult::fail(1, "平台层尚未接入\n".to_string(), String::new()),
                };
            }
            let Some(action) = parse_screen_action(&arg) else {
                return CliResult::fail(2, "--screen 参数需为 off 或 on\n".to_string(), String::new());
            };
            let mut loaded = store.load();
            let targets = hw.resolve_targets(&loaded.config);
            let before_positions = loaded.config.monitor_positions.clone();
            let res = match action {
                ScreenAction::Off => hw.screen_off(&mut loaded.config, &targets),
                ScreenAction::On => hw.screen_on(&loaded.config, &targets),
                ScreenAction::None => unreachable!(),
            };
            if loaded.config.monitor_positions != before_positions {
                let _ = store.save(&loaded.config, &loaded.cache);
            }
            let mut out = String::new();
            let line = match (action, res.success()) {
                (ScreenAction::Off, true) => "已熄灭显示器",
                (ScreenAction::On, true) => "已点亮显示器",
                (ScreenAction::Off, false) => "熄灭失败",
                (ScreenAction::On, false) => "点亮失败",
                _ => "",
            };
            out.push_str(&format!("{line}\n"));
            for (i, e) in &res.errs {
                out.push_str(&format!("显示器 {i}：{e}\n"));
            }
            CliResult::fail(if res.success() { 0 } else { 1 }, out, String::new())
        }
        "--apply-schedule" => {
            let mut loaded = store.load();
            if !loaded.config.enabled {
                return CliResult::ok("定时已关闭（enabled=false），本次不执行档位\n".to_string());
            }
            let before_positions = loaded.config.monitor_positions.clone();
            let run = apply_schedule_at(&mut loaded.config, now_min, weekday, hw);
            if loaded.config.monitor_positions != before_positions {
                let _ = store.save(&loaded.config, &loaded.cache);
            }
            let mut out = String::new();
            let mut err = String::new();
            for (i, e) in &run.result.errs {
                err.push_str(&format!("显示器 {i}: {e}\n"));
            }
            if run.screen != ScreenAction::None {
                out.push_str(&format!("屏幕动作: {}\n", run.screen.as_str()));
            }
            CliResult::fail(
                if run.result.success() { 0 } else { 1 },
                out,
                err,
            )
        }
        "--check-update" => CliResult::fail(
            1,
            "检查更新失败：平台层尚未接入\n".to_string(),
            String::new(),
        ),
        "--list" | "--probe" | "--diag" | "--diag-log" | "--diag-export"
        | "--ensure-schedule" | "--ensure-snapshot-schedule" | "--apply-snapshot-schedule" => {
            CliResult::fail(1, "平台层尚未接入\n".to_string(), String::new())
        }
        other => CliResult::fail(
            2,
            String::new(),
            format!("未知参数：{other}\n"),
        ),
    }
}
