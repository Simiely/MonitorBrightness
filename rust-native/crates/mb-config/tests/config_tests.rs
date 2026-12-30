use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mb_config::{
    coerce_positions, coerce_presets, coerce_slots, coerce_snapshot_templates, migrate_raw,
    prune_snapshot_schedules, snapshot_task_id, stable_anchor, Config, ConfigStore, RuntimeCache,
};
use mb_domain::model::ScreenAction;
use serde_json::{json, Map, Value};

static DIR_COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "mb-config-test-{}-{}-{}",
            tag,
            std::process::id(),
            n
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn default_config_and_missing_file() {
    let cfg = Config::default();
    assert_eq!(cfg.monitors, Vec::<u32>::new());
    assert_eq!(cfg.presets, vec![0, 75, 100]);
    assert_eq!(cfg.slots.len(), 2);
    assert_eq!(cfg.slots[0].time, "08:30");
    assert_eq!(cfg.slots[0].level, 80);
    assert_eq!(cfg.slots[1].level, 0);
    assert_eq!(cfg.restore_seconds, 3);
    assert!(!cfg.enabled);
    assert!(cfg.catch_up_on_logon);
    assert!(cfg.tray_enabled);
    assert!(cfg.diag_log);
    assert!(cfg.window_follow);

    let tmp = TempDir::new("missing");
    let store = ConfigStore::new(tmp.path());
    let loaded = store.load();
    assert!(loaded.warning.is_empty());
    assert_eq!(loaded.config, cfg);
    assert!(loaded.cache.models.is_empty() && loaded.cache.caps.is_empty());
}

#[test]
fn coerce_slots_presets_and_positions() {
    let slots = coerce_slots(&json!([
        {"time":"9:5","level":"80","screen":"ON","days":[7,1,1]},
        {"time":"09:05","level":10},
        {"time":"21:00","level":150,"screen":"bad","days":[1,2,3,4,5,6,7]}
    ]));
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0].time, "09:05");
    assert_eq!(slots[0].level, 80);
    assert_eq!(slots[0].screen, ScreenAction::On);
    assert_eq!(slots[0].days, vec![1, 7]);
    assert_eq!(slots[1].time, "21:00");
    assert_eq!(slots[1].level, 100);
    assert_eq!(slots[1].screen, ScreenAction::None);
    assert!(slots[1].days.is_empty());

    let fallback = coerce_slots(&json!([{"time":"bad"}]));
    assert_eq!(fallback.len(), 2);
    assert_eq!(fallback[0].time, "08:30");

    assert_eq!(coerce_presets(&json!([])), vec![0, 75, 100]);
    assert_eq!(coerce_presets(&json!([50])), vec![50, 75, 100]);
    assert_eq!(coerce_presets(&json!([10, "bad", 200])), vec![10, 100, 100]);

    let pos = coerce_positions(&json!({
        "a": [0, 0, 1920, 1080],
        "bad_len": [1, 2],
        "zero_size": [0, 0, 0, 1080],
        "bad_num": [0, 0, "x", 1080]
    }));
    assert_eq!(pos.len(), 1);
    assert_eq!(pos.get("a"), Some(&[0, 0, 1920, 1080]));
}

#[test]
fn coerce_snapshot_templates_and_ids() {
    assert!(mb_config::is_valid_snapshot_id("deadbeef"));
    assert!(!mb_config::is_valid_snapshot_id("DEADBEEF"));
    assert_eq!(snapshot_task_id(Some("deadbeef")), "deadbeef");
    let generated = snapshot_task_id(None);
    assert!(mb_config::is_valid_snapshot_id(&generated));

    let long_name = "x".repeat(50);
    let templates = coerce_snapshot_templates(&json!([{
        "id": "DEADBEEF",
        "name": long_name,
        "screens": [
            {"anchor":"a","primary":true,"active":true,"w":1920,"h":1080,"side":"LEFT","align":"bottom"},
            {"anchor":"b","primary":true,"active":true,"w":1280,"h":720,"hz":"144"},
            {"anchor":"","primary":true}
        ]
    }, {
        "id": "deadbeef",
        "name": "重复 id",
        "screens": [{"anchor":"c","active":false}]
    }, {
        "id": "cafebabe",
        "screens": []
    }]));
    assert_eq!(templates.len(), 2);
    assert_eq!(templates[0].id, "deadbeef");
    assert_eq!(templates[0].name.chars().count(), 40);
    assert_eq!(templates[0].screens.len(), 2);
    assert!(templates[0].screens[0].primary);
    assert!(!templates[0].screens[1].primary);
    assert_eq!(templates[0].screens[1].hz, 144);
    assert_ne!(templates[1].id, "deadbeef");
    assert!(!templates[1].screens[0].primary);
}

#[test]
fn legacy_and_snapshot_task_migration() {
    let mut raw: Map<String, Value> = json!({
        "day_time": "7:5",
        "day_level": 60,
        "night_time": "22:30",
        "night_level": 15,
        "monitor": 1,
        "snapshot_tasks": [
            {"id":"deadbeef","name":"布局A","time":"22:00","days":[1],"screens":[
                {"anchor":"a1","level":80,"active":true,"primary":true,"w":1920,"h":1080}
            ]},
            {"id":"cafebabe","name":"布局B","time":"23:00","screens":[
                {"anchor":"a1","level":80,"active":true,"primary":true,"w":1920,"h":1080}
            ]},
            {"id":"12345678","name":"布局C","time":"7:5","screens":[
                {"anchor":"a2","level":40,"active":true,"w":1920,"h":1080,"side":"left"}
            ]}
        ]
    })
    .as_object()
    .cloned()
    .unwrap();
    migrate_raw(&mut raw);
    assert_eq!(raw.get("monitors"), Some(&json!([1])));
    assert_eq!(raw["slots"][0]["time"].as_str(), Some("7:5"));
    let templates = raw["snapshot_templates"].as_array().unwrap();
    let schedules = raw["snapshot_schedules"].as_array().unwrap();
    assert_eq!(templates.len(), 2);
    assert_eq!(schedules.len(), 3);
    let s_dead = schedules
        .iter()
        .find(|s| s["id"] == "deadbeef")
        .unwrap();
    let s_cafe = schedules
        .iter()
        .find(|s| s["id"] == "cafebabe")
        .unwrap();
    assert_eq!(s_dead["template"], s_cafe["template"]);

    assert_eq!(stable_anchor("00010CBD:00000000/AE30/68C7/1"), "AE30/68C7/1");
    assert_eq!(stable_anchor("plain"), "plain");
}

#[test]
fn load_migrates_legacy_keys_anchor_and_prunes_schedules() {
    let tmp = TempDir::new("migrate");
    let store = ConfigStore::new(tmp.path());
    let raw = json!({
        "day_time": "7:5", "day_level": 60, "night_time": "22:30", "night_level": 15,
        "monitor": 1,
        "restore_seconds": 999,
        "unknown_key": "drop",
        "monitor_anchors": ["00010CBD:00000000/AE30/68C7/1", "plain"],
        "monitor_positions": {"00010CBD:00000000/AE30/68C7/1": [0,0,1920,1080]},
        "snapshot_templates": [{
            "id":"deadbeef","name":"T","screens":[
                {"anchor":"00010CBD:00000000/AE30/68C7/1","active":true,"primary":true}
            ]
        }],
        "snapshot_schedules": [
            {"id":"01010101","template":"deadbeef","time":"22:00","days":[]},
            {"id":"02020202","template":"ffffffff","time":"23:00","days":[]}
        ]
    });
    fs::write(store.config_file(), raw.to_string()).unwrap();
    let loaded = store.load();
    assert!(loaded.warning.is_empty());
    let cfg = loaded.config;
    assert_eq!(cfg.monitors, vec![1]);
    assert_eq!(cfg.slots[0].time, "07:05");
    assert_eq!(cfg.slots[0].level, 60);
    assert_eq!(cfg.slots[1].time, "22:30");
    assert_eq!(cfg.slots[1].level, 15);
    assert_eq!(cfg.restore_seconds, 60);
    assert_eq!(cfg.monitor_anchors[0], "AE30/68C7/1");
    assert!(cfg.monitor_positions.contains_key("AE30/68C7/1"));
    assert_eq!(
        cfg.snapshot_templates[0].screens[0].anchor,
        "AE30/68C7/1"
    );
    assert_eq!(cfg.snapshot_schedules.len(), 1);
    assert_eq!(cfg.snapshot_schedules[0].id, "01010101");
}

#[test]
fn embedded_cache_is_read_from_old_config_and_written_to_cache_json() {
    let tmp = TempDir::new("cache");
    let store = ConfigStore::new(tmp.path());
    let old = json!({
        "version": 10,
        "models": {"0": "OLD Monitor"},
        "caps": {"dev#uid": "cap-string", "dev-only": "ignored", "bad": 1},
        "monitors": [0, 1],
        "slots": [{"time": "9:5", "level": 70, "screen": "off", "days": [1, 1, 7]}]
    });
    fs::write(store.config_file(), old.to_string()).unwrap();
    let loaded = store.load();
    assert!(loaded.warning.is_empty());
    assert_eq!(loaded.config.monitors, vec![0, 1]);
    assert_eq!(loaded.config.slots[0].time, "09:05");
    assert_eq!(loaded.config.slots[0].screen, ScreenAction::Off);
    assert_eq!(loaded.cache.models.get("0").map(String::as_str), Some("OLD Monitor"));
    assert_eq!(
        loaded.cache.caps.get("dev#uid").map(String::as_str),
        Some("cap-string")
    );
    assert!(!loaded.cache.caps.contains_key("dev-only"));

    let mut cache = RuntimeCache::default();
    cache.models.insert("0".into(), "NEW Monitor".into());
    cache.caps.insert("dev#uid".into(), "cap2".into());
    store.save(&loaded.config, &cache).unwrap();
    let cfg_text = fs::read_to_string(store.config_file()).unwrap();
    let cfg_val: Value = serde_json::from_str(&cfg_text).unwrap();
    assert_eq!(cfg_val["version"], 12);
    assert!(cfg_val.get("models").is_none());
    assert!(cfg_val.get("caps").is_none());
    assert!(cfg_val.get("unknown_key").is_none());
    let cache_val: Value =
        serde_json::from_str(&fs::read_to_string(store.cache_file()).unwrap()).unwrap();
    assert_eq!(cache_val["models"]["0"], "NEW Monitor");
    assert_eq!(cache_val["caps"]["dev#uid"], "cap2");

    let reloaded = store.load();
    assert_eq!(reloaded.cache.models.get("0").map(String::as_str), Some("NEW Monitor"));
    assert_eq!(reloaded.cache.caps.get("dev#uid").map(String::as_str), Some("cap2"));
}

#[test]
fn cache_json_takes_priority_over_embedded_cache() {
    let tmp = TempDir::new("cache-priority");
    let store = ConfigStore::new(tmp.path());
    fs::write(
        store.config_file(),
        json!({"models": {"0": "OLD"}, "caps": {"a#b": "old"}}).to_string(),
    )
    .unwrap();
    fs::write(
        store.cache_file(),
        json!({"models": {"0": "NEW"}, "caps": {"a#b": "new"}}).to_string(),
    )
    .unwrap();
    let loaded = store.load();
    assert_eq!(loaded.cache.models.get("0").map(String::as_str), Some("NEW"));
    assert_eq!(loaded.cache.caps.get("a#b").map(String::as_str), Some("new"));
}

#[test]
fn bad_config_is_backed_up_and_defaults_are_used() {
    let tmp = TempDir::new("bad");
    let store = ConfigStore::new(tmp.path());
    fs::write(store.config_file(), "{not json").unwrap();
    let loaded = store.load();
    assert_eq!(loaded.config, Config::default());
    assert!(loaded.warning.contains("配置文件读取失败"));
    assert!(loaded.warning.contains("已备份为"));
    assert!(loaded.warning.contains("本次使用默认值"));
    let entries: Vec<String> = fs::read_dir(tmp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(entries.iter().any(|n| n.starts_with("config.json.bad-")));
    assert_eq!(fs::read_to_string(store.config_file()).unwrap(), "{not json");

    fs::write(store.config_file(), "[]").unwrap();
    let loaded2 = store.load();
    assert_eq!(loaded2.config, Config::default());
    assert!(loaded2.warning.contains("顶层不是 JSON 对象"));
}

#[test]
fn prune_schedules_helper_keeps_only_existing_templates() {
    let tmp = TempDir::new("prune");
    let store = ConfigStore::new(tmp.path());
    fs::write(
        store.config_file(),
        json!({
            "snapshot_templates": [{
                "id": "deadbeef", "name": "T",
                "screens": [{"anchor": "a", "active": true, "primary": true}]
            }],
            "snapshot_schedules": [
                {"id": "11111111", "template": "deadbeef", "time": "22:00"},
                {"id": "22222222", "template": "aaaaaaaa", "time": "23:00"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let mut cfg = store.load().config;
    assert_eq!(cfg.snapshot_schedules.len(), 1);
    prune_snapshot_schedules(&mut cfg);
    assert_eq!(cfg.snapshot_schedules.len(), 1);
}
