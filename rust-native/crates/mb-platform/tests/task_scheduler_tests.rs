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
fn snapshot_names_and_arguments_follow_contract() {
    let owner = OwnerSignature::frozen(r"C:\Apps\mb\MonitorBrightness.exe");
    let prod = TaskSchedulerClient::with_owner(None, owner.clone());
    assert_eq!(prod.snapshot_name("a1b2c3d4"), "MonitorBrightness_Snapshot_a1b2c3d4");
    assert_eq!(prod.selfcheck_name(), "MonitorBrightness_SelfCheck");

    let sandbox = TaskSchedulerClient::with_owner(Some("MBTest_x_"), owner.clone());
    assert_eq!(
        sandbox.snapshot_name("a1b2c3d4"),
        "MBTest_x_MonitorBrightness_Snapshot_a1b2c3d4"
    );
    assert_eq!(sandbox.selfcheck_name(), "MBTest_x_MonitorBrightness_SelfCheck");

    let action = snapshot_action(&owner, Some("a1b2c3d4"));
    assert_eq!(action.exe, r"C:\Apps\mb\MonitorBrightness.exe");
    assert_eq!(action.arguments, "--apply-snapshot-schedule a1b2c3d4");
    assert_eq!(snapshot_action(&owner, None).arguments, "--apply-snapshot-schedule");
    assert_eq!(snapshot_action_arg(Some("")), "--apply-snapshot-schedule");
    assert_eq!(snapshot_action_arg(Some("a1b2c3d4")), "--apply-snapshot-schedule a1b2c3d4");
    assert_eq!(
        ensure_snapshot_action(&owner).arguments,
        "--ensure-snapshot-schedule"
    );
}

#[test]
fn trigger_fingerprint_and_boundary_parsing() {
    let daily = CalendarTrigger::new("08:30", &[]);
    assert_eq!(daily.normalized_days(), Vec::<u8>::new());
    assert_eq!(daily.minute_of_day(), 510);
    assert_eq!(daily.start_boundary("2026-11-27"), "2026-11-27T08:30:00");

    let weekly = CalendarTrigger::new("20:00", &[6, 3, 1, 3]);
    assert_eq!(weekly.normalized_days(), vec![1, 3, 6]);
    assert_eq!(weekly.minute_of_day(), 1200);

    assert_eq!(weekday_bit(1), 2);
    assert_eq!(weekday_bit(7), 1);
    assert_eq!(weekday_bit(9), 0);
    assert_eq!(days_bitmask(&[1, 7]), 3);
    assert_eq!(days_bitmask(&[]), 0);

    let triggers = vec![daily.clone(), weekly.clone()];
    let fp = slot_trigger_fingerprint(&triggers);
    assert_eq!(fp, vec![(510, Vec::new()), (1200, vec![1, 3, 6])]);
    assert_eq!(fp_text(&fp), "08:30(每天) 20:00(周一,三,六)");
    assert_eq!(fp_text(&Vec::new()), "无触发器");

    assert_eq!(boundary_to_minutes("2026-11-27T08:30:00"), Some(510));
    assert_eq!(boundary_to_minutes("2026-11-27T08:30:00Z"), Some(510));
    assert_eq!(boundary_to_minutes("2026-02-29T08:30:00"), None);
    assert_eq!(boundary_to_minutes("2024-02-29T08:30:00"), Some(510));
    assert_eq!(boundary_to_minutes("bogus"), None);

    // 任务 XML 侧：有 <DaysOfWeek> 按 Weekly，否则 Daily；选满 7 天归成空集（每天）。
    let weekly_xml = r#"<Triggers><CalendarTrigger>
        <StartBoundary>2026-11-27T08:30:00</StartBoundary>
        <ScheduleByWeek><DaysOfWeek><Monday /><Wednesday /></DaysOfWeek></ScheduleByWeek>
    </CalendarTrigger></Triggers>"#;
    assert_eq!(
        xml_trigger_fingerprint(weekly_xml),
        vec![(510, vec![1, 3])]
    );
    let all_days_xml = r#"<Triggers><CalendarTrigger>
        <StartBoundary>2026-11-27T08:30:00</StartBoundary>
        <ScheduleByWeek><DaysOfWeek>
            <Monday /><Tuesday /><Wednesday /><Thursday /><Friday /><Saturday /><Sunday />
        </DaysOfWeek></ScheduleByWeek>
    </CalendarTrigger></Triggers>"#;
    assert_eq!(xml_trigger_fingerprint(all_days_xml), vec![(510, Vec::new())]);
    let daily_xml = r#"<Triggers><CalendarTrigger>
        <StartBoundary>2026-11-27T08:30:00</StartBoundary>
        <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
    </CalendarTrigger></Triggers>"#;
    assert_eq!(xml_trigger_fingerprint(daily_xml), vec![(510, Vec::new())]);
}

#[test]
fn ownership_and_takeover_contract() {
    let exe = r"C:\Program Files\MB\MonitorBrightness.exe";
    let script = r"C:\Program Files\MB\monitor_brightness.py";

    assert!(same_path(r"C:\A\B\Tool.exe", "c:/a/b/tool.exe"));
    assert!(same_path("\"C:\\A\\B\\Tool.exe\"", r"C:\A\B\Tool.exe"));
    assert!(!same_path(r"C:\A\Tool.exe", r"C:\A\Other.exe"));

    assert!(is_owner_match(
        exe,
        "",
        r"c:\program files\mb\monitorbrightness.exe",
        "--apply-snapshot-schedule"
    ));
    assert!(!is_owner_match(exe, "", r"C:\Other\app.exe", ""));
    assert!(!is_owner_match(exe, "", "", ""));

    let py = r"C:\Py\pythonw.exe";
    assert!(is_owner_match(
        py,
        script,
        py,
        "\"c:\\program files\\mb\\monitor_brightness.py\" --apply-snapshot-schedule"
    ));
    assert!(!is_owner_match(
        py,
        script,
        py,
        "\"C:\\Other\\x.py\" --apply-snapshot-schedule"
    ));

    // 本安装任务可接管；路径已不存在的旧任务可接管；路径仍在的别家任务不碰
    assert!(can_take(exe, "", exe, "--apply-snapshot-schedule", |_| true));
    assert!(!can_take(exe, "", r"C:\Other\app.exe", "", |_| true));
    assert!(can_take(exe, "", r"C:\Other\gone.exe", "", |_| false));
    assert!(can_take(exe, "", "", "", |_| true));

    let owner = OwnerSignature::source(py, script);
    assert!(owner.is_owner_match(py, "\"C:\\Program Files\\MB\\monitor_brightness.py\" --ensure"));
    assert!(!owner.is_owner_match(r"C:\Other\pythonw.exe", "\"C:\\Program Files\\MB\\monitor_brightness.py\""));
}

/// 一条与 `build_com_definition` 写入结果同构的快照任务 XML（每周一、三 09:00）。
const SNAP_XML: &str = r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>2026-11-27T09:00:00</StartBoundary>
      <Enabled>true</Enabled>
      <ScheduleByWeek>
        <DaysOfWeek><Monday /><Wednesday /></DaysOfWeek>
        <WeeksInterval>1</WeeksInterval>
      </ScheduleByWeek>
    </CalendarTrigger>
  </Triggers>
  <Actions Context="Author">
    <Exec>
      <Command>C:\Apps\mb.exe</Command>
      <Arguments>--apply-snapshot-schedule a1b2c3d4</Arguments>
    </Exec>
  </Actions>
  <Settings>
    <Enabled>true</Enabled>
    <StartWhenAvailable>true</StartWhenAvailable>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <ExecutionTimeLimit>PT10M</ExecutionTimeLimit>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>3</Count>
    </RestartOnFailure>
  </Settings>
</Task>"#;

#[test]
fn snapshot_task_mismatch_passes_and_reports_first_difference() {
    let action = TaskAction {
        exe: r"C:\Apps\mb.exe".to_string(),
        arguments: "--apply-snapshot-schedule a1b2c3d4".to_string(),
    };
    let fp = slot_trigger_fingerprint(&[CalendarTrigger::new("09:00", &[1, 3])]);
    assert_eq!(snapshot_task_mismatch(SNAP_XML, &action, &fp), "");

    let (cmd, args) = task_definition(SNAP_XML);
    assert_eq!(cmd, r"C:\Apps\mb.exe");
    assert_eq!(args, "--apply-snapshot-schedule a1b2c3d4");
    let block = settings_block(SNAP_XML);
    assert_eq!(xml_flag(block, "StartWhenAvailable"), Some(true));
    assert_eq!(xml_flag(block, "Enabled"), Some(true));
    assert_eq!(xml_flag(block, "DisallowStartIfOnBatteries"), Some(false));
    assert_eq!(xml_flag(block, "StopIfGoingOnBatteries"), Some(false));

    let wrong_path = SNAP_XML.replace(r"C:\Apps\mb.exe", r"C:\Other\mb.exe");
    assert_eq!(snapshot_task_mismatch(&wrong_path, &action, &fp), "程序路径不一致");

    let wrong_args = action_with("-apply-something");
    assert_eq!(snapshot_task_mismatch(SNAP_XML, &wrong_args, &fp), "启动参数不一致");

    let disabled = SNAP_XML.replace("<Enabled>true</Enabled>", "<Enabled>false</Enabled>");
    assert_eq!(snapshot_task_mismatch(&disabled, &action, &fp), "任务未启用");

    let no_catchup = SNAP_XML.replace(
        "<StartWhenAvailable>true</StartWhenAvailable>",
        "<StartWhenAvailable>false</StartWhenAvailable>",
    );
    assert_eq!(
        snapshot_task_mismatch(&no_catchup, &action, &fp),
        "未开启「错过补跑」"
    );

    let battery = SNAP_XML.replace(
        "<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>",
        "<DisallowStartIfOnBatteries>true</DisallowStartIfOnBatteries>",
    );
    assert_eq!(snapshot_task_mismatch(&battery, &action, &fp), "电池启动策略不一致");

    let stop_battery = SNAP_XML.replace(
        "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
        "<StopIfGoingOnBatteries>true</StopIfGoingOnBatteries>",
    );
    assert_eq!(
        snapshot_task_mismatch(&stop_battery, &action, &fp),
        "电池停止策略不一致"
    );

    let parallel = SNAP_XML.replace(
        "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
        "<MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>",
    );
    assert_eq!(snapshot_task_mismatch(&parallel, &action, &fp), "多实例策略不一致");

    let limit = SNAP_XML.replace("<ExecutionTimeLimit>PT10M</ExecutionTimeLimit>", "<ExecutionTimeLimit>PT1H</ExecutionTimeLimit>");
    assert_eq!(snapshot_task_mismatch(&limit, &action, &fp), "执行时限不一致");

    let no_retry = SNAP_XML.replace(
        "<RestartOnFailure>\n      <Interval>PT1M</Interval>\n      <Count>3</Count>\n    </RestartOnFailure>",
        "",
    );
    assert_eq!(snapshot_task_mismatch(&no_retry, &action, &fp), "未设置失败重试");

    let bad_retry = SNAP_XML.replace("<Count>3</Count>", "<Count>1</Count>");
    assert_eq!(
        snapshot_task_mismatch(&bad_retry, &action, &fp),
        "失败重试设置不一致"
    );

    let bad_fp = vec![(600, Vec::new())];
    assert!(
        snapshot_task_mismatch(SNAP_XML, &action, &bad_fp).starts_with("触发时间/星期不一致")
    );
}

fn action_with(arguments: &str) -> TaskAction {
    TaskAction {
        exe: r"C:\Apps\mb.exe".to_string(),
        arguments: arguments.to_string(),
    }
}

#[test]
fn status_text_matches_contract() {
    let status = |last_run: &str, result: i64, next_run: &str, state: &str| SnapshotTaskStatus {
        name: "t".to_string(),
        last_run: last_run.to_string(),
        result,
        next_run: next_run.to_string(),
        state: state.to_string(),
    };

    assert!(describe_status(None).contains("未注册"));
    assert!(describe_status(Some(&status("", 267011, "2026-11-04 08:30", "Ready")))
        .contains("等待首次执行"));
    assert!(describe_status(Some(&status("2026-11-04 08:30", 0, "2026-11-05 08:30", "Ready")))
        .contains("正常运行 · 上次 11-04 08:30 成功"));
    assert!(describe_status(Some(&status("2026-11-04 08:30", 0, "", "Disabled")))
        .contains("已禁用"));
    assert!(describe_status(Some(&status("2026-11-04 08:30", 1, "2026-11-05 08:30", "Ready")))
        .contains("失败（程序返回 1）"));
    assert!(describe_status(Some(&status("", 0, "", "Ready"))).contains("没有后续计划"));

    assert_eq!(result_text(0), "成功");
    assert_eq!(result_text(0x41301), "正在运行");
    assert_eq!(result_text(0x41303), "尚未运行");
    assert_eq!(result_text(0x80070005), "拒绝访问");
    assert_eq!(result_text(0x800704DD), "账户未登录");
    assert_eq!(result_text(1), "失败（程序返回 1）");
    assert_eq!(result_text(0x80070002), "失败（0x80070002）");

    assert_eq!(short_dt("2026-11-04 08:30"), "11-04 08:30");
    assert_eq!(short_dt("raw"), "raw");
}

// ============================================================
// 真实 Task Scheduler 沙箱测试（前缀隔离 + Drop 兜底清理）
// ============================================================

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
    assert_eq!(xml_trigger_fingerprint(&selfcheck.xml), vec![(3 * 60 + 10, Vec::new())]);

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
    let foreign_def = TaskDefinitionSpec {
        name: sb.client.snapshot_name("f0f0f0f0"),
        description: "别家快照任务".to_string(),
        action: snapshot_action(&foreign_owner, Some("f0f0f0f0")),
        calendar_triggers: vec![CalendarTrigger::new("08:00", &[])],
        logon_trigger: None,
        settings: TaskSettingsSpec::snapshot_default(),
    };
    assert_eq!(
        foreign_client.register_task(&foreign_def).unwrap(),
        UpsertOutcome::New
    );

    // 本安装客户端不接管别家的同名任务，但仍会新建自己的快照任务
    let mine = SnapshotTaskSpec::new("f0f0f0f0", "撞名", "09:00", &[]);
    let other = SnapshotTaskSpec::new("11112222", "本安装", "10:00", &[]);
    let report = sb
        .client
        .register_snapshots(&[mine, other], true)
        .expect("本安装沙箱注册失败");
    assert_eq!(report.tasks[0].outcome, UpsertOutcome::SkippedForeign);
    assert_eq!(report.tasks[1].outcome, UpsertOutcome::New);
    let remaining = sb
        .client
        .get_task(&sb.client.snapshot_name("f0f0f0f0"))
        .unwrap()
        .expect("别家任务被误删");
    assert!(same_path(&remaining.command_and_arguments().0, foreign_exe));

    // 清理也不碰别家任务
    let pruned = sb.client.unregister_snapshots().expect("沙箱清理失败");
    assert!(pruned.contains(&sb.client.snapshot_name("11112222")));
    assert!(!pruned.contains(&sb.client.snapshot_name("f0f0f0f0")));
    assert!(sb
        .client
        .get_task(&sb.client.snapshot_name("f0f0f0f0"))
        .unwrap()
        .is_some());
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
