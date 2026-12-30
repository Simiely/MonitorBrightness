//! 后台硬件/计划任务操作（在短生命周期工作线程里执行，完成后 PostMessage 回 UI 线程）。

use std::collections::BTreeMap;

use mb_config::Config;
use mb_domain::SnapshotTemplate;
use mb_platform::ddc;
use mb_platform::task_scheduler::{SnapshotTaskStatus, TaskSchedulerClient};
use mb_service::monitors::{self, LiveScreen, MonitorRow};
use mb_service::snapshot;
use mb_service::win32::Win32Hardware;
use mb_service::Hardware;

/// 倒计时恢复用的操作前快照。
#[derive(Clone)]
pub enum RestoreSnapshot {
    /// 亮度：显示器下标 → 修改前亮度。
    Brightness(Vec<(u32, u8)>),
    /// 布局：操作前抓取的整份布局（到期后按它恢复）。
    Layout(SnapshotTemplate),
}

/// UI 线程派发的操作。
#[derive(Clone)]
pub enum Op {
    Refresh,
    SetLevel {
        indices: Vec<u32>,
        level: u8,
    },
    ScreenOff {
        indices: Vec<u32>,
        heir: Option<String>,
    },
    ScreenOn {
        indices: Vec<u32>,
    },
    ApplyTemplate {
        template: SnapshotTemplate,
        capture_before: bool,
    },
    RestoreLayout {
        template: SnapshotTemplate,
    },
    RestoreBrightness {
        levels: Vec<(u32, u8)>,
    },
    CaptureTemplate,
    /// 按当前配置重写快照计划任务（含归属受限回收）。
    SyncTasks {
        cfg: Config,
        enabled: bool,
        allow_disable: bool,
    },
    /// 启动自检：只补缺，绝不注销。
    StartupSync {
        cfg: Config,
    },
    /// 只读查询每条计划任务的真实状态。
    PlanStatus,
}

/// 工作线程结果（通过共享槽交回 UI 线程）。
#[derive(Default)]
pub struct OpOutcome {
    pub message: String,
    pub errors: Vec<String>,
    pub monitors: Option<Vec<MonitorRow>>,
    pub live: Option<Vec<LiveScreen>>,
    pub verdict: Option<(String, String)>,
    pub captured: Option<SnapshotTemplate>,
    pub new_positions: Option<BTreeMap<String, [i64; 4]>>,
    /// 可选的倒计时还原点。
    pub restore: Option<RestoreSnapshot>,
    /// 计划任务同步结果：(是否成功, 是否写入, 被回收的任务名)。
    pub tasks: Option<(bool, bool, Vec<String>)>,
    pub plan_status: Option<Vec<SnapshotTaskStatus>>,
    /// 完成后是否需要回读一次设备状态。
    pub needs_refresh: bool,
}

fn format_errs(errs: &[(i32, String)]) -> Vec<String> {
    errs.iter()
        .map(|(i, e)| {
            if *i < 0 {
                e.clone()
            } else {
                format!("显示器 {i}：{e}")
            }
        })
        .collect()
}

fn read_levels(indices: &[u32]) -> Vec<(u32, u8)> {
    match ddc::get_brightness_many(indices) {
        Ok((values, _)) => indices
            .iter()
            .filter_map(|i| {
                let v = values.get(i).copied().flatten()?;
                Some((*i, v.min(255) as u8))
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// 执行一个操作（无 UI 依赖，可在线程或测试里直接调用）。
pub fn run_op(op: Op, cfg: &Config) -> OpOutcome {
    match op {
        Op::Refresh => {
            let monitors = monitors::list_monitors();
            let live = monitors::live_screens();
            let verdict = monitors::screen_verdict(cfg);
            let message = if monitors.is_empty() {
                "未检测到支持 DDC/CI 的显示器".to_string()
            } else {
                format!("已读取 {} 台显示器", monitors.len())
            };
            OpOutcome {
                message,
                monitors: Some(monitors),
                live: Some(live),
                verdict: Some(verdict),
                ..Default::default()
            }
        }
        Op::SetLevel { indices, level } => {
            // 先读出原亮度，供倒计时到期还原
            let prev = read_levels(&indices);
            let mut hw = Win32Hardware;
            let res = hw.set_brightness_many(&indices, level);
            let errors = format_errs(&res.errs);
            let restore = if prev.is_empty() {
                None
            } else {
                Some(RestoreSnapshot::Brightness(prev))
            };
            OpOutcome {
                message: if res.success() {
                    format!("亮度已设置为 {level}%（已写回 {} 台显示器）", res.ok.len())
                } else {
                    "设置亮度失败".to_string()
                },
                errors,
                restore: if res.success() { restore } else { None },
                needs_refresh: true,
                ..Default::default()
            }
        }
        Op::ScreenOff { indices, heir } => {
            let prev = snapshot::capture_layout("还原点").ok();
            let mut c2 = cfg.clone();
            let hw = Win32Hardware;
            let res = hw.screen_off_with_heir(&mut c2, &indices, heir.as_deref());
            let errors = format_errs(&res.errs);
            let new_positions = if c2.monitor_positions != cfg.monitor_positions {
                Some(c2.monitor_positions.clone())
            } else {
                None
            };
            let ok = res.success();
            OpOutcome {
                message: if ok {
                    "已熄灭所选显示器".to_string()
                } else {
                    "熄灭失败".to_string()
                },
                errors,
                new_positions,
                restore: if ok { prev.map(RestoreSnapshot::Layout) } else { None },
                needs_refresh: true,
                ..Default::default()
            }
        }
        Op::ScreenOn { indices } => {
            let prev = snapshot::capture_layout("还原点").ok();
            let mut hw = Win32Hardware;
            let res = hw.screen_on(cfg, &indices);
            let errors = format_errs(&res.errs);
            let ok = res.success();
            OpOutcome {
                message: if ok {
                    "已点亮所选显示器".to_string()
                } else {
                    "点亮失败".to_string()
                },
                errors,
                restore: if ok { prev.map(RestoreSnapshot::Layout) } else { None },
                needs_refresh: true,
                ..Default::default()
            }
        }
        Op::ApplyTemplate {
            template,
            capture_before,
        } => {
            let prev = if capture_before {
                snapshot::capture_layout("还原点").ok()
            } else {
                None
            };
            let (_ok, errs) = snapshot::apply_template(&template, cfg);
            let errors = format_errs(&errs);
            let ok = errors.is_empty();
            OpOutcome {
                message: if ok {
                    format!("布局「{}」已执行", template.name)
                } else {
                    "布局执行完成，但有失败项".to_string()
                },
                errors,
                restore: if ok { prev.map(RestoreSnapshot::Layout) } else { None },
                needs_refresh: true,
                ..Default::default()
            }
        }
        Op::RestoreLayout { template } => {
            let (_ok, errs) = snapshot::apply_template(&template, cfg);
            let errors = format_errs(&errs);
            OpOutcome {
                message: if errors.is_empty() {
                    "已恢复原布局与亮度".to_string()
                } else {
                    "恢复布局完成，但有失败项".to_string()
                },
                errors,
                needs_refresh: true,
                ..Default::default()
            }
        }
        Op::RestoreBrightness { levels } => {
            let mut hw = Win32Hardware;
            let mut errs: Vec<(i32, String)> = Vec::new();
            let mut ok_all = true;
            for (idx, level) in levels {
                let res = hw.set_brightness_many(&[idx], level);
                if !res.success() {
                    ok_all = false;
                }
                errs.extend(res.errs);
            }
            let errors = format_errs(&errs);
            OpOutcome {
                message: if ok_all {
                    "已恢复原亮度".to_string()
                } else {
                    "恢复亮度完成，但有失败项".to_string()
                },
                errors,
                needs_refresh: true,
                ..Default::default()
            }
        }
        Op::CaptureTemplate => match snapshot::capture_layout("布局模板") {
            Ok(tpl) => OpOutcome {
                message: "已抓取当前布局".to_string(),
                captured: Some(tpl),
                ..Default::default()
            },
            Err(e) => OpOutcome {
                message: "抓取布局失败".to_string(),
                errors: vec![e],
                ..Default::default()
            },
        },
        Op::SyncTasks {
            cfg: c,
            enabled,
            allow_disable,
        } => {
            let plans = snapshot::task_plans(&c);
            let client = TaskSchedulerClient::new(None);
            let r = client.apply_snapshots(&plans, enabled, allow_disable);
            let pruned = r
                .report
                .as_ref()
                .map(|rep| rep.pruned.clone())
                .unwrap_or_default();
            let message = if r.ok && r.wrote && enabled && !plans.is_empty() {
                "计划任务已按当前配置更新".to_string()
            } else if r.ok && r.wrote {
                "本安装创建的计划任务已清理".to_string()
            } else {
                r.message.clone()
            };
            OpOutcome {
                message,
                tasks: Some((r.ok, r.wrote, pruned)),
                errors: if r.ok {
                    Vec::new()
                } else {
                    vec![r.message]
                },
                ..Default::default()
            }
        }
        Op::StartupSync { cfg: c } => {
            let plans = snapshot::task_plans(&c);
            let client = TaskSchedulerClient::new(None);
            match client.sync_snapshots(&plans, c.enabled) {
                Ok(r) => OpOutcome {
                    message: r.message.clone(),
                    tasks: Some((r.ok, r.wrote, Vec::new())),
                    errors: if r.ok { Vec::new() } else { vec![r.message] },
                    ..Default::default()
                },
                Err(e) => OpOutcome {
                    message: "计划任务自检失败".to_string(),
                    tasks: Some((false, false, Vec::new())),
                    errors: vec![e.to_string()],
                    ..Default::default()
                },
            }
        }
        Op::PlanStatus => {
            let client = TaskSchedulerClient::new(None);
            match client.query_snapshot_status_entries() {
                Ok(entries) => OpOutcome {
                    plan_status: Some(entries),
                    ..Default::default()
                },
                Err(e) => OpOutcome {
                    errors: vec![e.to_string()],
                    ..Default::default()
                },
            }
        }
    }
}
