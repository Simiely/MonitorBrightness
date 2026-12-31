//! 无界面命令行入口：供系统计划任务与脚本调用（快照计划相关）。
//!
//! 这是 CLI 的**唯一事实源**：文档（README / AGENTS / 合同）里出现的参数必须在本文件
//! 的 [`dispatch`] 里有分支，由 `tests/architecture.rs` 机器校验。

use mb_config::ConfigStore;
use mb_domain::snapshot::find_template;
use mb_domain::timeutil::days_match;
use mb_domain::{SnapshotSchedule, APP_VERSION};
use mb_platform::task_scheduler::TaskSchedulerClient;
use mb_service::snapshot;

/// 命令行用法（未知参数时打印到 stderr）。
pub const USAGE: &str = "\
用法：MonitorBrightness [命令]
  --apply-snapshot-schedule [id]  按 id 或当前时间执行快照计划
  --ensure-snapshot-schedule      按当前配置补齐/回收快照任务
  --check-update                  只读检查更新（0=最新 3=有新版 1=失败）
  --minimized                     启动 GUI 且初始最小化
  --apply-update ...              内部：替换器执行替换
  --stage-update <目录> <版本>     内部：把暂存目录的新 exe 交给替换器
  --update-ready <握手文件>        内部：更新后写就绪握手";

/// 一次命令行分派的结果。
#[derive(Debug, PartialEq, Eq)]
pub enum Invocation {
    /// 无界面分支已执行完，直接以该退出码结束进程。
    Exit(i32),
    /// 没有命令行参数或只带 GUI 标志：继续启动 GUI。
    Gui,
    /// 未知参数：调用方打印用法并以退出码 2 结束。
    Unknown(String),
}

/// 把参数分派到对应分支；空参数与 `--minimized` 归 GUI。
pub fn dispatch(args: &[String]) -> Invocation {
    let Some(cmd) = args.first().map(String::as_str) else {
        return Invocation::Gui;
    };
    match cmd {
        "--minimized" if args.len() == 1 => Invocation::Gui,
        "--apply-snapshot-schedule" => {
            let id = args.get(1).map(String::as_str);
            Invocation::Exit(apply_snapshot_schedule(id))
        }
        "--ensure-snapshot-schedule" => Invocation::Exit(ensure_snapshot_schedule()),
        "--apply-update" => Invocation::Exit(mb_update::apply::cli_entry(&args[1..])),
        "--stage-update" => Invocation::Exit(stage_update(args)),
        "--check-update" => Invocation::Exit(check_update()),
        _ => Invocation::Unknown(cmd.to_string()),
    }
}

/// 只读检查更新：退出码 0=已是最新、3=有新版、1=检查失败。
fn check_update() -> i32 {
    let url = mb_update::online::manifest_url();
    match mb_update::online::fetch_manifest(&url, mb_update::online::MANIFEST_TIMEOUT_MS) {
        Ok(info) => {
            if mb_update::manifest::is_newer(&info.version, APP_VERSION) {
                println!(
                    "发现新版本 v{}（当前 v{}）",
                    info.version, APP_VERSION
                );
                println!(
                    "更新包大小：{}",
                    mb_update::manifest::human_size(info.size)
                );
                let notes = info.notes.split_whitespace().collect::<Vec<_>>().join(" ");
                if !notes.is_empty() {
                    println!("{notes}");
                }
                3
            } else {
                println!("已是最新版本 v{APP_VERSION}");
                0
            }
        }
        Err(e) => {
            eprintln!("检查更新失败：{e}");
            eprintln!("可手动下载：{}", mb_update::online::RELEASES_URL);
            1
        }
    }
}

/// 内部参数：把暂存目录里的新 exe 交给替换器（自复制为 `update\apply.exe`）接管；
/// `app_dir = 当前 exe 所在目录`。调用后本进程应立即退出。
fn stage_update(args: &[String]) -> i32 {
    if args.len() < 3 {
        return 1;
    }
    let mut staging = std::path::PathBuf::from(&args[1]);
    if !staging.is_absolute() {
        if let Ok(cwd) = std::env::current_dir() {
            staging = cwd.join(staging);
        }
    }
    if !staging.join(mb_update::apply::EXE_NAME).is_file() {
        return 1;
    }
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return 1,
    };
    let Some(app_dir) = exe.parent().map(|p| p.to_path_buf()) else {
        return 1;
    };
    match mb_update::apply::launch(&app_dir, &staging, std::process::id(), &args[2], &exe) {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

fn apply_snapshot_schedule(task_id: Option<&str>) -> i32 {
    let store = ConfigStore::default_store();
    let loaded = store.load();
    let cfg = loaded.config;
    let schedule = match task_id {
        Some(id) => cfg
            .snapshot_schedules
            .iter()
            .find(|s| s.id.eq_ignore_ascii_case(id)),
        None => {
            let now = mb_platform::local_now();
            let minute = now.minute_of_day();
            let target = format!("{:02}:{:02}", minute / 60, minute % 60);
            cfg.snapshot_schedules
                .iter()
                .find(|s| schedule_matches_minute(s, &target, now.weekday))
        }
    };
    let Some(sch) = schedule else {
        eprintln!("未找到对应的定时恢复计划");
        return 1;
    };
    let Some(tpl) = find_template(&cfg.snapshot_templates, &sch.template) else {
        eprintln!("计划引用的布局模板已丢失");
        return 1;
    };
    let (_ok, errs) = snapshot::apply_template(tpl, &cfg);
    if errs.is_empty() {
        println!("布局「{}」已执行", tpl.name);
        0
    } else {
        for (i, e) in errs {
            eprintln!("显示器 {i}：{e}");
        }
        1
    }
}

fn schedule_matches_minute(sch: &SnapshotSchedule, hhmm: &str, weekday: u8) -> bool {
    sch.time == hhmm && days_match(&sch.days, weekday)
}

fn ensure_snapshot_schedule() -> i32 {
    let store = ConfigStore::default_store();
    let loaded = store.load();
    let cfg = loaded.config;
    let plans = snapshot::task_plans(&cfg);
    let client = TaskSchedulerClient::new(None);
    let r = client.apply_snapshots(&plans, cfg.enabled, true);
    if r.ok {
        println!("{}", r.message);
        0
    } else {
        eprintln!("{}", r.message);
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule(id: &str, time: &str, days: Vec<u8>) -> SnapshotSchedule {
        SnapshotSchedule {
            id: id.into(),
            template: "aaaaaaaa".into(),
            time: time.into(),
            days,
        }
    }

    #[test]
    fn dispatch_empty_and_minimized_start_gui() {
        assert_eq!(dispatch(&[]), Invocation::Gui);
        assert_eq!(dispatch(&["--minimized".to_string()]), Invocation::Gui);
    }

    #[test]
    fn dispatch_rejects_unknown_args_instead_of_falling_back_to_gui() {
        assert_eq!(
            dispatch(&["--bogus".to_string()]),
            Invocation::Unknown("--bogus".to_string())
        );
        // GUI 标志后不跟其它参数，避免 `--minimized --check-update` 这类组合被静默吞掉。
        assert_eq!(
            dispatch(&["--minimized".to_string(), "--x".to_string()]),
            Invocation::Unknown("--minimized".to_string())
        );
    }

    #[test]
    fn dispatch_internal_update_commands_report_errors_without_side_effects() {
        let bad_apply = vec!["--apply-update".to_string(), "--bogus".to_string()];
        assert_eq!(dispatch(&bad_apply), Invocation::Exit(1));
        let missing_stage = vec!["--stage-update".to_string()];
        assert_eq!(dispatch(&missing_stage), Invocation::Exit(1));
    }

    #[test]
    fn fallback_schedule_selection_respects_weekday_and_duplicate_times() {
        let monday = schedule("11111111", "22:00", vec![1]);
        let daily = schedule("22222222", "22:00", vec![]);
        // 周三：仅周一的同名计划不能命中，只有每天计划命中。
        assert!(!schedule_matches_minute(&monday, "22:00", 3));
        assert!(schedule_matches_minute(&daily, "22:00", 3));
        // 周一：先匹配到只属于周一的计划。
        assert!(schedule_matches_minute(&monday, "22:00", 1));
        assert!(!schedule_matches_minute(&monday, "22:01", 1));
    }
}
