use mb_config::Config;
use mb_domain::model::{ScreenAction, Slot};
use mb_domain::OpResult;
use mb_service::{apply_schedule_at, Hardware};

#[derive(Default)]
struct MockHardware {
    brightness_calls: Vec<(Vec<u32>, u8)>,
    off_calls: Vec<Vec<u32>>,
    on_calls: Vec<Vec<u32>>,
    brightness_result: OpResult,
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

    fn set_refresh(&mut self, _indices: &[u32], _hz: u32) -> OpResult {
        OpResult::default()
    }
}

fn cfg_with(slots: Vec<Slot>) -> Config {
    Config {
        monitors: vec![0, 1],
        slots,
        ..Default::default()
    }
}

fn slot(time: &str, level: u8, screen: ScreenAction, days: Vec<u8>) -> Slot {
    Slot {
        time: time.to_string(),
        level,
        screen,
        days,
    }
}

#[test]
fn apply_schedule_sets_brightness_for_normal_slot() {
    let mut cfg = cfg_with(vec![
        slot("08:30", 80, ScreenAction::None, vec![]),
        slot("21:00", 30, ScreenAction::None, vec![]),
    ]);
    let mut hw = MockHardware {
        brightness_result: OpResult {
            ok: vec![0, 1],
            errs: vec![],
            restored: vec![],
        },
        ..Default::default()
    };
    let run = apply_schedule_at(&mut cfg, 9 * 60, 1, &mut hw);
    assert_eq!(run.level, 80);
    assert_eq!(run.screen, ScreenAction::None);
    assert_eq!(hw.brightness_calls, vec![(vec![0, 1], 80)]);
    assert!(hw.off_calls.is_empty() && hw.on_calls.is_empty());
    assert_eq!(run.result.ok, vec![0, 1]);
    assert!(run.result.errs.is_empty());
}

#[test]
fn apply_schedule_skips_ddc_brightness_when_screen_off_and_wraps_midnight() {
    let mut cfg = cfg_with(vec![
        slot("08:30", 80, ScreenAction::None, vec![]),
        slot("21:00", 0, ScreenAction::Off, vec![]),
    ]);
    let mut hw = MockHardware {
        screen_result: OpResult {
            ok: vec![1],
            errs: vec![(-1, "屏幕 1: 断开失败".to_string())],
            restored: vec!["r".to_string()],
        },
        ..Default::default()
    };
    let run = apply_schedule_at(&mut cfg, 60, 1, &mut hw);
    assert_eq!(run.level, 0);
    assert_eq!(run.screen, ScreenAction::Off);
    assert!(hw.brightness_calls.is_empty());
    assert_eq!(hw.off_calls, vec![vec![0, 1]]);
    assert_eq!(run.result.ok, vec![1]);
    assert_eq!(run.result.restored, vec!["r".to_string()]);
    assert_eq!(
        run.result.errs,
        vec![(-1, "屏幕 -1: 屏幕 1: 断开失败".to_string())]
    );
}

#[test]
fn apply_schedule_screen_on_and_weekday_filter() {
    let mut cfg = cfg_with(vec![
        slot("08:00", 90, ScreenAction::None, vec![1]),
        slot("21:00", 10, ScreenAction::On, vec![3]),
    ]);
    let mut hw = MockHardware::default();
    let run = apply_schedule_at(&mut cfg, 9 * 60, 3, &mut hw);
    assert_eq!(run.level, 10);
    assert_eq!(run.screen, ScreenAction::On);
    assert!(hw.brightness_calls.is_empty());
    assert_eq!(hw.on_calls, vec![vec![0, 1]]);
    assert!(hw.off_calls.is_empty());

    let mut hw2 = MockHardware::default();
    let run1 = apply_schedule_at(&mut cfg, 9 * 60, 1, &mut hw2);
    assert_eq!(run1.level, 90);
    assert_eq!(hw2.brightness_calls, vec![(vec![0, 1], 90)]);
}
