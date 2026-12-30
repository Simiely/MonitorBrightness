#![forbid(unsafe_code)]

use mb_config::Config;
use mb_domain::slots::active_slot_dict;
use mb_domain::timeutil::slots_for_weekday;
use mb_domain::{OpResult, ScreenAction};

pub mod monitors;
pub mod snapshot;
pub mod win32;
pub use win32::Win32Hardware;

pub trait Hardware {
    fn set_brightness_many(&mut self, indices: &[u32], level: u8) -> OpResult;
    fn screen_off(&mut self, cfg: &mut Config, targets: &[u32]) -> OpResult;
    fn screen_on(&mut self, cfg: &Config, targets: &[u32]) -> OpResult;
    fn set_refresh(&mut self, indices: &[u32], hz: u32) -> OpResult;
    /// 把配置里的选择解析成当前显示器下标；默认退化为 `monitors`，硬件适配器可覆盖。
    fn resolve_targets(&mut self, cfg: &Config) -> Vec<u32> {
        resolve_targets(cfg)
    }
    /// 当前亮灭结论；默认返回 None（未接入硬件）。
    fn screen_status(&mut self, _cfg: &Config) -> Option<(String, String)> {
        None
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedHardware;

impl Hardware for UnsupportedHardware {
    fn set_brightness_many(&mut self, indices: &[u32], _level: u8) -> OpResult {
        OpResult {
            ok: Vec::new(),
            errs: if indices.is_empty() {
                vec![(-1, "平台层尚未接入".to_string())]
            } else {
                indices
                    .iter()
                    .map(|i| (*i as i32, "平台层尚未接入".to_string()))
                    .collect()
            },
            restored: Vec::new(),
        }
    }

    fn screen_off(&mut self, _cfg: &mut Config, _targets: &[u32]) -> OpResult {
        OpResult {
            ok: Vec::new(),
            errs: vec![(-1, "平台层尚未接入".to_string())],
            restored: Vec::new(),
        }
    }

    fn screen_on(&mut self, _cfg: &Config, _targets: &[u32]) -> OpResult {
        OpResult {
            ok: Vec::new(),
            errs: vec![(-1, "平台层尚未接入".to_string())],
            restored: Vec::new(),
        }
    }

    fn set_refresh(&mut self, indices: &[u32], _hz: u32) -> OpResult {
        OpResult {
            ok: Vec::new(),
            errs: if indices.is_empty() {
                vec![(-1, "平台层尚未接入".to_string())]
            } else {
                indices
                    .iter()
                    .map(|i| (*i as i32, "平台层尚未接入".to_string()))
                    .collect()
            },
            restored: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRun {
    pub level: u8,
    pub screen: ScreenAction,
    pub result: OpResult,
}

pub fn resolve_targets(cfg: &Config) -> Vec<u32> {
    cfg.monitors.clone()
}

pub fn apply_schedule_at(
    cfg: &mut Config,
    now_min: u32,
    weekday: u8,
    hw: &mut dyn Hardware,
) -> ScheduleRun {
    let slots = slots_for_weekday(&cfg.slots, weekday);
    let slot = active_slot_dict(&slots, now_min);
    let (level, screen) = match slot {
        Some(s) => (s.level, s.screen),
        None => (50, ScreenAction::None),
    };
    let targets = hw.resolve_targets(cfg);
    let mut result = OpResult::default();

    if !matches!(screen, ScreenAction::Off | ScreenAction::On) {
        let r = hw.set_brightness_many(&targets, level);
        result.ok.extend(r.ok);
        result.errs.extend(r.errs);
        result.restored.extend(r.restored);
    }

    let sres = match screen {
        ScreenAction::Off => hw.screen_off(cfg, &targets),
        ScreenAction::On => hw.screen_on(cfg, &targets),
        ScreenAction::None => OpResult::default(),
    };
    result.ok.extend(sres.ok);
    result.restored.extend(sres.restored);
    for (i, e) in sres.errs {
        result
            .errs
            .push((-1, format!("屏幕 {i}: {e}")));
    }
    ScheduleRun {
        level,
        screen,
        result,
    }
}
