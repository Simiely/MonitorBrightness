//! 无界面命令行入口：供系统计划任务与脚本调用（快照计划相关）。

use mb_config::ConfigStore;
use mb_domain::snapshot::find_template;
use mb_platform::task_scheduler::TaskSchedulerClient;
use mb_service::snapshot;

/// 处理已知命令行参数；不是命令行分支返回 None（由 GUI 继续）。
pub fn run(args: &[String]) -> Option<i32> {
    let cmd = args.first()?.as_str();
    match cmd {
        "--apply-snapshot-schedule" => {
            let id = args.get(1).map(String::as_str);
            Some(apply_snapshot_schedule(id))
        }
        "--ensure-snapshot-schedule" => Some(ensure_snapshot_schedule()),
        _ => None,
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
            cfg.snapshot_schedules.iter().find(|s| s.time == target)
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
