//! mb-platform 任务计划 / 自启 / 单实例的纯逻辑与真实系统沙箱测试。
//!
//! 真实 Task Scheduler 测试一律使用唯一前缀 `MBTest_<tag>_<pid>_<nonce>_`，
//! 并通过 `SandboxCleanup` 的 `Drop` 兜底删除该前缀下的所有任务（含别家归属的测试任务），
//! 绝不触碰真实 `MonitorBrightness_*` 业务任务。

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use mb_platform::autostart::{get_run_value, set_run_value, AUTOSTART_RUN_NAME};
use mb_platform::single_instance::{SingleInstance, SINGLE_INSTANCE_MUTEX_NAME};
use mb_platform::task_scheduler::*;

/// COM 沙箱测试串行执行，避免并发注册/枚举带来的偶发抖动。
static COM_LOCK: Mutex<()> = Mutex::new(());

fn nonce() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn com_guard() -> std::sync::MutexGuard<'static, ()> {
    COM_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

struct SandboxCleanup {
    prefix: String,
    client: TaskSchedulerClient,
}

impl SandboxCleanup {
    fn new(tag: &str) -> Self {
        let prefix = format!("MBTest_{}_{}_{}_", tag, std::process::id(), nonce());
        let client = TaskSchedulerClient::new(Some(&prefix));
        Self { prefix, client }
    }
}

impl Drop for SandboxCleanup {
    fn drop(&mut self) {
        // 兜底清理：无论测试断言是否失败，都删掉本前缀下的所有任务
        if let Ok(tasks) = self.client.list_tasks() {
            for task in tasks {
                if task.name.starts_with(&self.prefix) {
                    let _ = self.client.delete_task(&task.name);
                }
            }
        }
    }
}

// ============================================================
// 纯逻辑测试（不需要 Task Scheduler 服务）
// ============================================================

#[test]
fn task_names_and_arguments_follow_contract() {
    let owner = OwnerSignature::frozen(r"C:\Apps\mb\monitor_brightness.exe");
    let prod = TaskSchedulerClient::with_owner(None, owner.clone());
    assert_eq!(prod.schedule_name(), "MonitorBrightness_Schedule");
    assert_eq!(prod.catchup_name(), "MonitorBrightness_CatchUp");
    assert_eq!(prod.snapshot_name("a1b2c3d4"), "MonitorBrightness_Snapshot_a1b2c3d4");
    assert_eq!(prod.selfcheck_name(), "MonitorBrightness_SelfCheck");
    assert_eq!(
        prod.legacy_names(),
        vec![
            "MonitorBrightness_Day".to_string(),
            "MonitorBrightness_Night".to_string()
        ]
    );

    let sandbox =
        TaskSchedulerClient::with_owner(Some("MBTest_x_"), owner.clone());
    assert_eq!(sandbox.schedule_name(), "MBTest_x_MonitorBrightness_Schedule");
    assert_eq!(sandbox.catchup_name(), "MBTest_x_MonitorBrightness_CatchUp");
    assert_eq!(
        sandbox.snapshot_name("a1b2c3d4"),
        "MBTest_x_MonitorBrightness_Snapshot_a1b2c3d4"
    );
    assert_eq!(sandbox.selfcheck_name(), "MBTest_x_MonitorBrightness_SelfCheck");

    let action = schedule_action(&owner);
    assert_eq!(action.exe, r"C:\Apps\mb\monitor_brightness.exe");
    assert_eq!(action.arguments, "--apply-schedule");
    assert_eq!(
        snapshot_action(&owner, Some("a1b2c3d4")).arguments,
        "--apply-snapshot-schedule a1b2c3d4"
    );
    assert_eq!(
        snapshot_action(&owner, None).arguments,
        "--apply-snapshot-schedule"
    );
    assert_eq!(snapshot_action_arg(Some("")), "--apply-snapshot-schedule");
    assert_eq!(
        ensure_snapshot_action(&owner).arguments,
        "--ensure-snapshot-schedule"
    );

    let source = OwnerSignature::source(r"C:\Py\pythonw.exe", r"C:\Src\monitor_brightness.py");
    let action = schedule_action(&source);
    assert_eq!(action.exe, r"C:\Py\pythonw.exe");
    assert_eq!(
        action.arguments,
        "\"C:\\Src\\monitor_brightness.py\" --apply-schedule"
    );
    assert_eq!(
        source.action("").arguments,
        "\"C:\\Src\\monitor_brightness.py\""
    );
    assert!(source.is_source());
    assert!(!owner.is_source());
}

#[test]
fn trigger_generation_and_fingerprint_roundtrip() {
    let daily = CalendarTrigger::new("08:30", &[]);
    assert!(daily.is_daily());
    assert_eq!(daily.minute_of_day(), 510);
    assert_eq!(daily.start_boundary("2026-11-27"), "2026-11-27T08:30:00");

    let all_days = CalendarTrigger::new("07:00", &[7, 1, 2, 3, 4, 5, 6]);
    assert!(all_days.is_daily());
    assert_eq!(all_days.normalized_days(), Vec::<u8>::new());

    let weekly = CalendarTrigger::new("20:00", &[6, 3, 1, 3]);
    assert!(!weekly.is_daily());
    assert_eq!(weekly.normalized_days(), vec![1, 3, 6]);

    assert_eq!(normalize_days(&[0, 8, 2, 2]), vec![2]);
    assert_eq!(weekday_bit(1), 2);
    assert_eq!(weekday_bit(7), 1);
    assert_eq!(weekday_bit(9), 0);
    assert_eq!(days_bitmask(&[1, 7]), 3);
    assert_eq!(parse_hhmm("08:30", (1, 2)), 510);
    assert_eq!(parse_hhmm("bad", (1, 2)), 62);

    let weekly_xml = weekly.to_xml("2026-11-27");
    assert!(weekly_xml.contains("<ScheduleByWeek>"));
    assert!(weekly_xml.contains("<Monday />"));
    assert!(weekly_xml.contains("<Wednesday />"));
    assert!(weekly_xml.contains("<Saturday />"));
    assert!(!weekly_xml.contains("<Tuesday />"));
    assert!(weekly_xml.contains("<StartBoundary>2026-11-27T20:00:00</StartBoundary>"));

    let daily_xml = daily.to_xml("2026-11-27");
    assert!(daily_xml.contains("<ScheduleByDay>"));
    assert!(daily_xml.contains("<DaysInterval>1</DaysInterval>"));
    assert_eq!(xml_trigger_fingerprint(&daily_xml), vec![(510, Vec::new())]);

    let triggers = vec![daily.clone(), weekly.clone()];
    let fp = slot_trigger_fingerprint(&triggers);
    assert_eq!(fp, vec![(510, Vec::new()), (1200, vec![1, 3, 6])]);
    assert_eq!(fp_text(&fp), "08:30(每天) 20:00(周一,三,六)");
    assert_eq!(fp_text(&Vec::new()), "无触发器");

    let def = TaskDefinitionSpec {
        name: "TestTask".to_string(),
        description: "测试 & <说明>".to_string(),
        action: TaskAction {
            exe: r"C:\a b\tool.exe".to_string(),
            arguments: "--x \"1\" & --y".to_string(),
        },
        calendar_triggers: triggers.clone(),
        logon_trigger: Some(LogonTrigger::catch_up(Some("alice".to_string()))),
        settings: TaskSettingsSpec::schedule_default(),
    };
    let full_xml = def.to_xml_at("2026-11-27");
    assert_eq!(xml_trigger_fingerprint(&full_xml), fp);
    let (cmd, args) = task_definition(&full_xml);
    assert_eq!(cmd, r"C:\a b\tool.exe");
    assert_eq!(args, "--x \"1\" & --y");
    let block = settings_block(&full_xml);
    assert_eq!(xml_flag(block, "StartWhenAvailable"), Some(true));
    assert_eq!(xml_flag(block, "Enabled"), Some(true));
    assert_eq!(xml_flag(block, "DisallowStartIfOnBatteries"), Some(false));
    assert_eq!(xml_flag(block, "StopIfGoingOnBatteries"), Some(false));
    assert!(full_xml.contains("<Delay>PT30S</Delay>"));
    assert!(full_xml.contains("<UserId>alice</UserId>"));
    assert!(full_xml.contains("&lt;说明&gt;"));
    assert!(full_xml.contains("&amp;"));

    let snap_settings = TaskSettingsSpec::snapshot_default().to_xml();
    assert!(snap_settings.contains("<RestartOnFailure>"));
    assert!(snap_settings.contains("<Interval>PT1M</Interval>"));
    assert!(snap_settings.contains("<Count>3</Count>"));
    assert!(snap_settings.contains("<ExecutionTimeLimit>PT10M</ExecutionTimeLimit>"));
    assert!(!TaskSettingsSpec::schedule_default()
        .to_xml()
        .contains("RestartOnFailure"));

    assert_eq!(boundary_to_minutes("2026-11-27T08:30:00"), Some(510));
    assert_eq!(boundary_to_minutes("2026-11-27T08:30:00Z"), Some(510));
    assert_eq!(boundary_to_minutes("2026-02-29T08:30:00"), None);
    assert_eq!(boundary_to_minutes("2024-02-29T08:30:00"), Some(510));
    assert_eq!(boundary_to_minutes("bogus"), None);
    assert_eq!(boundary_minutes_all(&full_xml), vec![510, 1200]);
}

#[test]
fn ownership_and_takeover_contract() {
    let exe = r"C:\Program Files\MB\monitor_brightness.exe";
    let script = r"C:\Program Files\MB\monitor_brightness.py";

    assert!(same_path(r"C:\A\B\Tool.exe", "c:/a/b/tool.exe"));
    assert!(same_path("\"C:\\A\\B\\Tool.exe\"", r"C:\A\B\Tool.exe"));
    assert!(!same_path(r"C:\A\Tool.exe", r"C:\A\Other.exe"));

    assert!(is_owner_match(
        exe,
        "",
        r"c:\program files\mb\monitor_brightness.exe",
        "--apply-schedule"
    ));
    assert!(!is_owner_match(exe, "", r"C:\Other\app.exe", ""));
    assert!(!is_owner_match(exe, "", "", ""));

    let py = r"C:\Py\pythonw.exe";
    assert!(is_owner_match(
        py,
        script,
        py,
        "\"c:\\program files\\mb\\monitor_brightness.py\" --apply-schedule"
    ));
    assert!(!is_owner_match(
        py,
        script,
        py,
        "\"C:\\Other\\x.py\" --apply-schedule"
    ));

    // 本安装任务可接管；路径已不存在的旧任务可接管；路径仍在的别家任务不碰
    assert!(can_take(exe, "", exe, "--apply-schedule", |_| true));
    assert!(!can_take(exe, "", r"C:\Other\app.exe", "", |_| true));
    assert!(can_take(exe, "", r"C:\Other\gone.exe", "", |_| false));
    assert!(can_take(exe, "", "", "", |_| true));

    let owner = OwnerSignature::source(py, script);
    assert!(owner.is_owner_match(py, "\"C:\\Program Files\\MB\\monitor_brightness.py\" --ensure"));
    assert!(!owner.is_owner_match(r"C:\Other\pythonw.exe", "\"C:\\Program Files\\MB\\monitor_brightness.py\""));
}

#[test]
fn xml_matching_helpers_match_python_semantics() {
    let owner = OwnerSignature::frozen(r"C:\Apps\mb.exe");
    let action = schedule_action(&owner);
    let triggers = vec![CalendarTrigger::new("08:30", &[])];
    let def = TaskDefinitionSpec {
        name: TASK_SCHEDULE.to_string(),
        description: String::new(),
        action: action.clone(),
        calendar_triggers: triggers.clone(),
        logon_trigger: None,
        settings: TaskSettingsSpec::schedule_default(),
    };
    let xml = def.to_xml_at("2026-11-27");
    assert_eq!(task_match_reason(&xml, &action, &triggers), "");
    assert!(task_match_reason("", &action, &triggers).contains("未注册"));
    assert!(task_match_reason(
        &xml,
        &action,
        &[CalendarTrigger::new("09:00", &[])]
    )
    .contains("触发时间不一致"));
    assert!(task_match_reason(
        &xml,
        &action,
        &[CalendarTrigger::new("08:30", &[1])]
    )
    .contains("触发星期不一致"));
    let other = schedule_action(&OwnerSignature::frozen(r"C:\Other\mb.exe"));
    assert!(task_match_reason(&xml, &other, &triggers).contains("程序路径不一致"));
    assert!(task_match_reason(&xml, &owner.action("--other"), &triggers).contains("启动参数不一致"));
    let swa_off = xml.replace(
        "<StartWhenAvailable>true</StartWhenAvailable>",
        "<StartWhenAvailable>false</StartWhenAvailable>",
    );
    assert!(task_match_reason(&swa_off, &action, &triggers).contains("StartWhenAvailable"));

    let plan = SnapshotTaskSpec::new("a1b2c3d4", "工作", "09:00", &[]);
    let snap_def = TaskDefinitionSpec {
        name: TASK_SNAPSHOT_PREFIX.to_string() + "_a1b2c3d4",
        description: "快照".to_string(),
        action: snapshot_action(&owner, Some("a1b2c3d4")),
        calendar_triggers: vec![plan.trigger.clone()],
        logon_trigger: None,
        settings: TaskSettingsSpec::snapshot_default(),
    };
    let snap_xml = snap_def.to_xml_at("2026-11-27");
    let fp = slot_trigger_fingerprint(std::slice::from_ref(&plan.trigger));
    assert_eq!(snapshot_task_mismatch(&snap_xml, &snap_def.action, &fp), "");
    let bad_retry = snap_xml.replace("<Count>3</Count>", "<Count>1</Count>");
    assert!(snapshot_task_mismatch(&bad_retry, &snap_def.action, &fp).contains("失败重试"));
    let bad_instances = snap_xml.replace(
        "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
        "<MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>",
    );
    assert!(snapshot_task_mismatch(&bad_instances, &snap_def.action, &fp).contains("多实例"));
    let bad_battery = snap_xml.replace(
        "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
        "<StopIfGoingOnBatteries>true</StopIfGoingOnBatteries>",
    );
    assert!(snapshot_task_mismatch(&bad_battery, &snap_def.action, &fp).contains("电池停止"));
    let bad_fp = vec![(600, Vec::new())];
    assert!(snapshot_task_mismatch(&snap_xml, &snap_def.action, &bad_fp).contains("触发时间/星期"));
}

#[test]
fn report_parsing_and_summary() {
    let status_text = concat!(
        "TASK=MonitorBrightness_Snapshot_aaaa1111|NEVER|267011|2026-11-04 08:30|Ready\n",
        "TASK=MonitorBrightness_Snapshot_bbbb2222|2026-11-03 21:00|0|NONE|Ready\n",
        "TASK=MonitorBrightness_Snapshot_cccc3333|2026-11-03 21:00|0|2026-11-04 09:00|Disabled\n",
        "TASK=MonitorBrightness_Snapshot_dddd4444|2026-11-03 21:00|not-int|NONE|Ready\n",
        "GARBAGE\n"
    );
    let map = parse_status_output(status_text);
    assert_eq!(map.len(), 3);
    let a = &map["aaaa1111"];
    assert_eq!(a.last_run, "");
    assert_eq!(a.result, 267011);
    assert_eq!(a.next_run, "2026-11-04 08:30");
    assert!(describe_status(Some(a)).contains("等待首次执行"));
    let b = &map["bbbb2222"];
    assert!(describe_status(Some(b)).contains("成功"));
    assert!(describe_status(Some(&map["cccc3333"])).contains("已禁用"));
    assert!(describe_status(None).contains("未注册"));

    assert_eq!(result_text(0), "成功");
    assert_eq!(result_text(0x41301), "正在运行");
    assert_eq!(result_text(0x41303), "尚未运行");
    assert_eq!(result_text(0x80070005), "拒绝访问");
    assert_eq!(result_text(0x800704DD), "账户未登录");
    assert_eq!(result_text(1), "失败（程序返回 1）");
    assert_eq!(result_text(0x80070002), "失败（0x80070002）");

    assert_eq!(task_result_code_text("267011"), "从未运行");
    assert_eq!(task_result_code_text("0"), "成功");
    assert_eq!(task_result_code_text("5"), "0x5");
    assert_eq!(task_result_code_text("abc"), "abc");

    assert_eq!(
        parse_pruned("noise\nPRUNED=A\nPRUNED= B \nPRUNED=A\nPRUNED=\n"),
        vec!["A".to_string(), "B".to_string()]
    );
    assert_eq!(
        task_info_next("TaskInfo=Foo|Ready|2026-11-04 08:30\n"),
        "2026-11-04 08:30"
    );
    assert_eq!(task_info_next("TaskInfo=Foo|MISSING|NONE\n"), "");

    let fp = vec![(510, Vec::new()), (1200, vec![1, 3, 6])];
    let by_min = days_by_min_from_fp(&fp);
    assert_eq!(next_run_text(&[510, 1200], 1, 480, &by_min), "今天 08:30");
    assert_eq!(next_run_text(&[510, 1200], 1, 510, &by_min), "今天 20:00");
    assert_eq!(next_run_text(&[510, 1200], 1, 1200, &by_min), "明天 08:30");
    // 周二 10:00 → 明天（周三）20:00
    assert_eq!(next_run_text(&[1200], 2, 600, &by_min), "明天 20:00");
    // 周六 21:40 → 后天（周一）20:00
    assert_eq!(next_run_text(&[1200], 6, 1300, &by_min), "周一 20:00");
    // 仅周六有计划时，从周二看是“周六”
    let sat_only = days_by_min_from_fp(&vec![(1200, vec![6])]);
    assert_eq!(next_run_text(&[1200], 2, 600, &sat_only), "周六 20:00");
    assert_eq!(next_run_text(&[], 1, 0, &by_min), "");
    assert_eq!(short_dt("2026-11-04 08:30"), "11-04 08:30");
    assert_eq!(short_dt("raw"), "raw");

    let slots = vec!["08:30".to_string(), "20:00".to_string()];
    let s = task_summary(
        "MonitorBrightness_Schedule=Ready|2026-11-04 08:30|SWA=True|TRIG=510,1200\n\
         MonitorBrightness_CatchUp=Ready|NONE\n",
        &slots,
        "",
    );
    assert_eq!(s.state, "ok");
    assert_eq!(s.title, "任务计划：已启用");
    assert_eq!(s.next, "下次 11-04 08:30");
    assert!(s.detail.contains("2 个触发点"));
    assert!(s.detail.contains("补跑已开"));
    assert!(s.detail.contains("登录校准已注册"));

    let missing = task_summary("MonitorBrightness_Schedule=MISSING\n", &slots, "");
    assert_eq!(missing.state, "warn");
    assert!(missing.title.contains("未注册"));
    let broken = task_summary("", &slots, "");
    assert_eq!(broken.state, "error");

    let extra = task_summary(
        "MonitorBrightness_Schedule=Ready|NONE|SWA=True|TRIG=510,540,1200\n",
        &slots,
        "RUNTIME=2026-11-03 20:00|0|2026-11-04 08:30|Ready\n",
    );
    assert_eq!(extra.state, "ok");
    assert_eq!(extra.next, "下次 11-04 08:30");
    assert!(extra.detail.contains("1 个触发点不在当前配置"));
    assert!(extra.detail.contains("上次 11-03 20:00（成功）"));
}

// ============================================================
// 真实 Task Scheduler 沙箱测试（前缀隔离 + Drop 兜底清理）
// ============================================================

#[test]
fn sandbox_schedule_register_update_and_unregister() {
    let _lock = com_guard();
    let sb = SandboxCleanup::new("sched");
    let client = &sb.client;

    let triggers = vec![
        CalendarTrigger::new("08:30", &[]),
        CalendarTrigger::new("21:00", &[1, 3, 5]),
    ];
    let report = client
        .register_schedule(&triggers, true)
        .expect("沙箱注册档位任务失败（真实 Task Scheduler）");
    assert_eq!(report.main, UpsertOutcome::New);
    assert_eq!(report.catchup, CatchUpOutcome::Ok);

    let main = client
        .get_task(&client.schedule_name())
        .expect("查询主任务失败")
        .expect("主任务未创建");
    let (cmd, args) = main.command_and_arguments();
    assert!(
        same_path(&cmd, &OwnerSignature::current_process().exe),
        "主任务 action exe 应为当前测试进程：{cmd}"
    );
    assert_eq!(args, "--apply-schedule");
    assert_eq!(task_match_reason(&main.xml, &schedule_action(client.owner()), &triggers), "");
    assert_eq!(main.start_when_available(), Some(true));
    assert_eq!(main.trigger_count(), 2);
    assert_eq!(main.trigger_fingerprint(), slot_trigger_fingerprint(&triggers));

    let catchup = client
        .get_task(&client.catchup_name())
        .expect("查询补跑任务失败")
        .expect("登录补跑任务未创建");
    assert!(catchup.xml.contains("<LogonTrigger"));
    assert!(catchup.xml.contains("<Delay>PT30S</Delay>"));
    assert_eq!(catchup.command_and_arguments().1, "--apply-schedule");

    // 原地更新：改触发点 + 关闭登录补跑
    let new_triggers = vec![CalendarTrigger::new("09:15", &[])];
    let report = client
        .register_schedule(&new_triggers, false)
        .expect("沙箱更新档位任务失败");
    assert_eq!(report.main, UpsertOutcome::Updated);
    assert_eq!(report.catchup, CatchUpOutcome::DisabledRemoved);
    let main = client.get_task(&client.schedule_name()).unwrap().unwrap();
    assert_eq!(main.trigger_fingerprint(), vec![(9 * 60 + 15, Vec::new())]);
    assert_eq!(main.start_when_available(), Some(true));
    assert!(client.get_task(&client.catchup_name()).unwrap().is_none());

    let removed = client.unregister_schedule().expect("沙箱清理档位任务失败");
    assert!(removed.contains(&client.schedule_name()));
    assert!(client.get_task(&client.schedule_name()).unwrap().is_none());
}

#[test]
fn sandbox_snapshots_register_prune_unregister() {
    let _lock = com_guard();
    let sb = SandboxCleanup::new("snap");
    let client = &sb.client;

    let plan_a = SnapshotTaskSpec::new("aaaa1111", "工作", "09:00", &[1, 2, 3, 4, 5]);
    let plan_b = SnapshotTaskSpec::new("bbbb2222", "游戏", "21:30", &[]);
    let plans = vec![plan_a.clone(), plan_b.clone()];
    let report = client
        .register_snapshots(&plans, true)
        .expect("沙箱注册快照任务失败（真实 Task Scheduler）");
    assert_eq!(report.tasks.len(), 2);
    assert_eq!(report.tasks[0].outcome, UpsertOutcome::New);
    assert_eq!(report.tasks[1].outcome, UpsertOutcome::New);
    assert_eq!(report.self_check, Ok(UpsertOutcome::New));
    assert!(report.pruned.is_empty());

    let snap_a = client
        .get_task(&client.snapshot_name("aaaa1111"))
        .expect("查询快照任务失败")
        .expect("快照任务 A 未创建");
    assert_eq!(
        snap_a.command_and_arguments().1,
        "--apply-snapshot-schedule aaaa1111"
    );
    let action_a = snapshot_action(client.owner(), Some("aaaa1111"));
    let fp_a = slot_trigger_fingerprint(std::slice::from_ref(&plan_a.trigger));
    assert_eq!(
        snapshot_task_mismatch(&snap_a.xml, &action_a, &fp_a),
        "",
        "实际 XML:\n{}",
        snap_a.xml
    );
    assert!(snap_a.xml.contains("<RestartOnFailure>"));

    let selfcheck = client
        .get_task(&client.selfcheck_name())
        .expect("查询对账任务失败")
        .expect("每日对账任务未创建");
    assert_eq!(selfcheck.command_and_arguments().1, "--ensure-snapshot-schedule");
    assert_eq!(selfcheck.trigger_fingerprint(), vec![(3 * 60 + 10, Vec::new())]);

    // 只保留 B：A 被回收，B 原地更新
    let report = client
        .register_snapshots(std::slice::from_ref(&plan_b), true)
        .expect("沙箱回收式注册失败");
    assert!(report.pruned.contains(&client.snapshot_name("aaaa1111")));
    assert_eq!(report.tasks[0].outcome, UpsertOutcome::Updated);
    assert!(client.get_task(&client.snapshot_name("aaaa1111")).unwrap().is_none());
    assert!(client.get_task(&client.snapshot_name("bbbb2222")).unwrap().is_some());

    let pruned = client.unregister_snapshots().expect("沙箱清理快照任务失败");
    assert!(pruned.contains(&client.snapshot_name("bbbb2222")));
    assert!(pruned.contains(&client.selfcheck_name()));
    assert!(client.get_task(&client.selfcheck_name()).unwrap().is_none());
    assert!(client.get_task(&client.snapshot_name("bbbb2222")).unwrap().is_none());
}

#[test]
fn sandbox_foreign_task_is_not_taken_over_or_deleted() {
    let _lock = com_guard();
    let sb = SandboxCleanup::new("foreign");
    // 用一个真实存在的系统 exe 作为“别家安装”
    let foreign_exe = r"C:\Windows\System32\notepad.exe";
    assert!(
        std::path::Path::new(foreign_exe).exists(),
        "测试机缺少 notepad.exe，无法验证别家归属"
    );
    let foreign_owner = OwnerSignature::frozen(foreign_exe);
    let foreign_client = TaskSchedulerClient::with_owner(Some(&sb.prefix), foreign_owner.clone());
    let report = foreign_client
        .register_schedule(&[CalendarTrigger::new("08:00", &[])], false)
        .expect("注册别家测试任务失败");
    assert_eq!(report.main, UpsertOutcome::New);

    // 本安装客户端不接管别家的同名任务，但可新建本安装的补跑任务
    let report = sb
        .client
        .register_schedule(&[CalendarTrigger::new("09:00", &[])], true)
        .expect("本安装沙箱注册失败");
    assert_eq!(report.main, UpsertOutcome::SkippedForeign);
    assert_eq!(report.catchup, CatchUpOutcome::Ok);
    let remaining = sb
        .client
        .get_task(&sb.client.schedule_name())
        .unwrap()
        .expect("别家任务被误删");
    assert!(same_path(&remaining.command_and_arguments().0, foreign_exe));

    // 清理也不碰别家任务
    let removed = sb.client.unregister_schedule().expect("沙箱清理失败");
    assert!(!removed.contains(&sb.client.schedule_name()));
    assert!(sb.client.get_task(&sb.client.schedule_name()).unwrap().is_some());

    // 遗留任务：只清理本安装的，别家遗留保留
    let legacy_own = TaskDefinitionSpec {
        name: sb.client.legacy_names()[0].clone(),
        description: "本安装遗留".to_string(),
        action: schedule_action(sb.client.owner()),
        calendar_triggers: vec![CalendarTrigger::new("07:00", &[])],
        logon_trigger: None,
        settings: TaskSettingsSpec::schedule_default(),
    };
    assert_eq!(sb.client.register_task(&legacy_own).unwrap(), UpsertOutcome::New);
    let legacy_foreign = TaskDefinitionSpec {
        name: sb.client.legacy_names()[1].clone(),
        description: "别家遗留".to_string(),
        action: schedule_action(&foreign_owner),
        calendar_triggers: vec![CalendarTrigger::new("07:00", &[])],
        logon_trigger: None,
        settings: TaskSettingsSpec::schedule_default(),
    };
    assert_eq!(
        foreign_client.register_task(&legacy_foreign).unwrap(),
        UpsertOutcome::New
    );
    let report = sb
        .client
        .register_schedule(&[CalendarTrigger::new("10:00", &[])], false)
        .expect("再次注册失败");
    assert!(report.legacy_removed.contains(&legacy_own.name));
    assert!(!report.legacy_removed.contains(&legacy_foreign.name));
    assert!(sb.client.get_task(&legacy_foreign.name).unwrap().is_some());
}

#[test]
fn sandbox_inspect_sync_and_apply_snapshots() {
    let _lock = com_guard();
    let sb = SandboxCleanup::new("sync");
    let client = &sb.client;
    let plan_a = SnapshotTaskSpec::new("cccc3333", "工作", "09:00", &[1, 2, 3, 4, 5]);
    let plan_b = SnapshotTaskSpec::new("dddd4444", "游戏", "21:30", &[]);
    let plans = vec![plan_a, plan_b];

    // 未启用：零写入
    let r = client.sync_snapshots(&plans, false).unwrap();
    assert!(r.ok && !r.wrote);
    let r = client.apply_snapshots(&plans, false, false);
    assert!(r.ok && !r.wrote);
    assert!(client
        .list_tasks()
        .unwrap()
        .iter()
        .all(|t| !t.name.starts_with(&sb.prefix)));

    // 启用：启动同步补齐
    let r = client.sync_snapshots(&plans, true).unwrap();
    assert!(r.ok && r.wrote, "sync 失败：{}", r.message);
    assert_eq!(r.message, "REGISTER_OK");
    let inspected = client.inspect_snapshots(&plans).unwrap();
    assert!(
        inspected.matched,
        "inspect 不一致：problems={:?} foreign={:?}",
        inspected.problems, inspected.foreign
    );

    // 再同步：已一致，零写入
    let r = client.sync_snapshots(&plans, true).unwrap();
    assert!(r.ok && !r.wrote, "二次 sync 应跳过：{}", r.message);
    assert!(r.message.starts_with(SYNC_SKIP_PREFIX), "msg={}", r.message);

    // 只保留 B：apply 启用并归属受限回收
    let r = client.apply_snapshots(plans[1..].to_vec().as_slice(), true, true);
    assert!(r.ok && r.wrote, "apply 失败：{}", r.message);
    let report = r.report.unwrap();
    assert!(report.pruned.contains(&client.snapshot_name("cccc3333")));
    assert!(client.get_task(&client.snapshot_name("cccc3333")).unwrap().is_none());
    assert!(client.get_task(&client.snapshot_name("dddd4444")).unwrap().is_some());

    // 禁用且允许禁用：全部清理
    let r = client.apply_snapshots(&[], false, true);
    assert!(r.ok && r.wrote, "禁用清理失败：{}", r.message);
    assert!(client.get_task(&client.snapshot_name("dddd4444")).unwrap().is_none());
    assert!(client.get_task(&client.selfcheck_name()).unwrap().is_none());
}

// ============================================================
// 开机自启：仅用独立测试值名，绝不改真实 MonitorBrightness 值
// ============================================================

struct RunValueCleanup(String);

impl Drop for RunValueCleanup {
    fn drop(&mut self) {
        let _ = set_run_value(false, &self.0, "");
    }
}

#[test]
fn autostart_temp_value_roundtrip_keeps_real_value_untouched() {
    let before = get_run_value(AUTOSTART_RUN_NAME);
    let value_name = format!("MonitorBrightness_Test_{}_{}", std::process::id(), nonce());
    let _cleanup = RunValueCleanup(value_name.clone());

    let (exists, text) = get_run_value(&value_name).expect("读取测试自启值失败");
    assert!(!exists);
    assert_eq!(text, "");

    let command = "\"C:\\Program Files\\MB\\monitor_brightness.exe\" --tray";
    set_run_value(true, &value_name, command).expect("写入测试自启值失败");
    let (exists, got) = get_run_value(&value_name).expect("读取测试自启值失败");
    assert!(exists);
    assert_eq!(got, command);

    let updated = "\"C:\\Apps\\mb.exe\"";
    set_run_value(true, &value_name, updated).expect("更新测试自启值失败");
    let (exists, got) = get_run_value(&value_name).expect("读取测试自启值失败");
    assert!(exists);
    assert_eq!(got, updated);

    set_run_value(false, &value_name, "").expect("删除测试自启值失败");
    let (exists, got) = get_run_value(&value_name).expect("读取测试自启值失败");
    assert!(!exists);
    assert_eq!(got, "");
    // 重复删除幂等
    set_run_value(false, &value_name, "").expect("重复删除测试自启值失败");

    let after = get_run_value(AUTOSTART_RUN_NAME);
    assert_eq!(before, after, "测试不应改动真实自启动项");
}

// ============================================================
// 单实例互斥体
// ============================================================

#[test]
fn named_mutex_detects_second_instance_and_releases_on_drop() {
    assert_eq!(SINGLE_INSTANCE_MUTEX_NAME, "MonitorBrightness_SingleInstance");
    let name = format!("MBTest_Mutex_{}_{}", std::process::id(), nonce());

    let first = SingleInstance::acquire(&name).expect("创建测试互斥体失败");
    assert!(!first.already_running());
    assert!(first.is_primary());
    assert_eq!(first.name(), name);

    let second = SingleInstance::acquire(&name).expect("第二实例打开测试互斥体失败");
    assert!(second.already_running());
    assert!(!second.is_primary());

    drop(first);
    drop(second);

    let third = SingleInstance::acquire(&name).expect("释放后重建测试互斥体失败");
    assert!(!third.already_running());
    assert!(third.is_primary());
}
