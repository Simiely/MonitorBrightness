use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mb_cli::{
    parse_hz_arg, parse_index_arg, parse_level_arg, parse_screen_action, run_with,
};
use mb_config::{Config, ConfigStore, RuntimeCache};
use mb_domain::model::{ScreenAction, Slot, APP_VERSION};
use mb_domain::OpResult;
use mb_service::Hardware;
use serde_json::Value;

static DIR_COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let n = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "mb-cli-test-{}-{}",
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

#[derive(Default)]
struct MockHardware {
    brightness_calls: Vec<(Vec<u32>, u8)>,
    refresh_calls: Vec<(Vec<u32>, u32)>,
    off_calls: Vec<Vec<u32>>,
    on_calls: Vec<Vec<u32>>,
    brightness_result: OpResult,
    refresh_result: OpResult,
    screen_result: OpResult,
}

impl Hardware for MockHardware {
    fn set_brightness_many(&mut self, indices: &[u32], level: u8) -> OpResult {
        self.brightness_calls.push((indices.to_vec(), level));
        self.brightness_result.clone()
    }
    fn screen_off(&mut self, _cfg: &mut Config, targets: &[u32]) -> OpResult {
        self.off_calls.push(targets.to_vec());
        self.screen_result.clone()
    }
    fn screen_on(&mut self, _cfg: &Config, targets: &[u32]) -> OpResult {
        self.on_calls.push(targets.to_vec());
        self.screen_result.clone()
    }
    fn set_refresh(&mut self, indices: &[u32], hz: u32) -> OpResult {
        self.refresh_calls.push((indices.to_vec(), hz));
        self.refresh_result.clone()
    }
}

fn argc(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).collect()
}

#[test]
fn parsers_match_python_contract() {
    assert_eq!(parse_level_arg("0"), Some(0));
    assert_eq!(parse_level_arg(" 100 "), Some(100));
    assert_eq!(parse_level_arg("101"), None);
    assert_eq!(parse_level_arg("-1"), None);
    assert_eq!(parse_level_arg("5.5"), None);
    assert_eq!(parse_index_arg("all"), Some(vec![]));
    assert_eq!(parse_index_arg("*"), Some(vec![]));
    assert_eq!(parse_index_arg("0, 2,2"), Some(vec![0, 2]));
    assert_eq!(parse_index_arg("2,0"), Some(vec![0, 2]));
    assert_eq!(parse_index_arg("0,"), Some(vec![0]));
    assert_eq!(parse_index_arg("0,-1"), None);
    assert_eq!(parse_index_arg(""), None);
    assert_eq!(parse_hz_arg("144"), Some(144));
    assert_eq!(parse_hz_arg("0"), None);
    assert_eq!(parse_hz_arg("1001"), None);
    assert_eq!(parse_screen_action(" OFF "), Some(ScreenAction::Off));
    assert_eq!(parse_screen_action("on"), Some(ScreenAction::On));
    assert_eq!(parse_screen_action("dim"), None);
}

#[test]
fn selftest_text_matches_default_timeline() {
    let tmp = TempDir::new();
    let store = ConfigStore::new(tmp.path());
    let mut hw = MockHardware::default();
    let res = run_with(&argc(&["--selftest"]), &store, &mut hw, 9 * 60, 1);
    assert_eq!(res.code, 0);
    assert!(res.err.is_empty());
    assert!(res.out.contains("配置：08:30->80% / 21:00->0%\n"));
    assert!(res.out.contains("当前档：80%\n"));
    assert!(res.out.contains("  00:00 -> 0%\n"));
    assert!(res.out.contains("  08:28 -> 0%\n"));
    assert!(res.out.contains("  08:30 -> 80%\n"));
    assert!(res.out.contains("  21:00 -> 0%\n"));
    assert_eq!(res.out.lines().count(), 11);
}

#[test]
fn selftest_json_fields_are_compatible() {
    let tmp = TempDir::new();
    let store = ConfigStore::new(tmp.path());
    let mut hw = MockHardware::default();
    let res = run_with(&argc(&["--selftest", "--json"]), &store, &mut hw, 9 * 60, 1);
    assert_eq!(res.code, 0);
    let value: Value = serde_json::from_str(res.out.trim()).unwrap();
    for key in [
        "app",
        "version",
        "ok",
        "platform",
        "python",
        "config",
        "active_level",
        "timeline",
        "structs",
        "enums",
    ] {
        assert!(value.get(key).is_some(), "missing key {key}");
    }
    assert_eq!(value["app"], "显示器亮度定时调节");
    assert_eq!(value["version"], APP_VERSION);
    assert_eq!(value["ok"], true);
    assert_eq!(value["platform"], "win32");
    assert!(value["python"].is_null());
    assert_eq!(value["active_level"], 80);
    assert_eq!(value["config"]["enabled"], false);
    assert_eq!(value["config"]["slots"].as_array().unwrap().len(), 2);
    let timeline = value["timeline"].as_array().unwrap();
    assert_eq!(timeline.len(), 9);
    assert_eq!(timeline[0]["at"], "00:00");
    assert_eq!(timeline[0]["level"], 0);
    assert_eq!(timeline[2]["at"], "08:30");
    assert_eq!(timeline[2]["level"], 80);
    assert!(value["structs"].is_object());
    assert!(value["enums"].is_object());
}

#[test]
fn set_validation_and_hardware_dispatch() {
    let tmp = TempDir::new();
    let store = ConfigStore::new(tmp.path());
    let mut hw = MockHardware::default();

    let res = run_with(&argc(&["--set", "all", "101"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 2);
    assert!(res.err.contains("亮度必须是 0-100 的整数，收到：'101'"));
    assert!(hw.brightness_calls.is_empty());

    let res = run_with(&argc(&["--set", "1,x", "80"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 2);
    assert!(res.err.contains("显示器序号不合法，应为 all 或 0,1 这样的写法，收到：'1,x'"));

    hw.brightness_result = OpResult {
        ok: vec![0, 1],
        errs: vec![],
        restored: vec![],
    };
    let res = run_with(&argc(&["--set", "0,1", "80"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 0);
    assert_eq!(hw.brightness_calls, vec![(vec![0, 1], 80)]);

    hw.brightness_result = OpResult {
        ok: vec![],
        errs: vec![(0, "写入失败".to_string())],
        restored: vec![],
    };
    let res = run_with(&argc(&["--set", "0", "50"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 1);
    assert_eq!(res.err, "显示器 0: 写入失败\n");
}

#[test]
fn set_refresh_validation_and_dispatch() {
    let tmp = TempDir::new();
    let store = ConfigStore::new(tmp.path());
    let mut hw = MockHardware::default();

    let res = run_with(&argc(&["--set-refresh"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 2);
    assert_eq!(res.err, "用法：--set-refresh <all|0,1> <hz>");

    let res = run_with(&argc(&["--set-refresh", "all", "1440"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 2);
    assert!(res
        .err
        .contains("刷新率必须是 1-1000 的整数，收到：'1440'（可选档位见 --diag）"));

    hw.refresh_result = OpResult {
        ok: vec![0],
        errs: vec![],
        restored: vec![],
    };
    let res = run_with(&argc(&["--set-refresh", "0", "144"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 0);
    assert_eq!(hw.refresh_calls, vec![(vec![0], 144)]);
}

#[test]
fn screen_validation_and_dispatch() {
    let tmp = TempDir::new();
    let store = ConfigStore::new(tmp.path());
    let mut hw = MockHardware::default();

    let res = run_with(&argc(&["--screen", "dim"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 2);
    assert_eq!(res.out, "--screen 参数需为 off 或 on\n");

    hw.screen_result = OpResult {
        ok: vec![1],
        errs: vec![],
        restored: vec![],
    };
    let res = run_with(&argc(&["--screen", "off"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 0);
    assert_eq!(res.out, "已熄灭显示器\n");
    assert_eq!(hw.off_calls, vec![Vec::<u32>::new()]);

    hw.screen_result = OpResult {
        ok: vec![],
        errs: vec![(0, "断开失败".to_string())],
        restored: vec![],
    };
    let res = run_with(&argc(&["--screen", "off"]), &store, &mut hw, 0, 1);
    assert_eq!(res.code, 1);
    assert_eq!(res.out, "熄灭失败\n显示器 0：断开失败\n");
}

#[test]
fn apply_schedule_disabled_and_enabled_paths() {
    let tmp = TempDir::new();
    let store = ConfigStore::new(tmp.path());
    let mut hw = MockHardware::default();

    let res = run_with(&argc(&["--apply-schedule"]), &store, &mut hw, 22 * 60, 1);
    assert_eq!(res.code, 0);
    assert_eq!(res.out, "定时已关闭（enabled=false），本次不执行档位\n");

    let cfg = Config {
        enabled: true,
        monitors: vec![0],
        slots: vec![
            Slot {
                time: "08:30".into(),
                level: 80,
                screen: ScreenAction::None,
                days: vec![],
            },
            Slot {
                time: "21:00".into(),
                level: 0,
                screen: ScreenAction::Off,
                days: vec![],
            },
        ],
        ..Default::default()
    };
    store.save(&cfg, &RuntimeCache::default()).unwrap();
    hw.screen_result = OpResult {
        ok: vec![0],
        errs: vec![],
        restored: vec![],
    };
    let res = run_with(&argc(&["--apply-schedule"]), &store, &mut hw, 22 * 60, 1);
    assert_eq!(res.code, 0);
    assert_eq!(res.out, "屏幕动作: off\n");
    assert!(hw.brightness_calls.is_empty());
    assert_eq!(hw.off_calls, vec![vec![0]]);
}
