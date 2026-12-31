//! 快照计划任务与每日对账任务的注册、对账、回收（COM 客户端）。

use windows::core::BSTR;
use windows::Win32::System::TaskScheduler::{
    TASK_CREATE, TASK_LOGON_INTERACTIVE_TOKEN, TASK_UPDATE,
};
use windows::Win32::System::Variant::VARIANT;

use super::com::{
    build_com_definition, create_service, i32_variant, is_not_found_error, record_from_task,
    root_folder,
};
use super::xml::{can_take, real_path_exists, slot_trigger_fingerprint, snapshot_task_mismatch};
use mb_domain::timeutil::parse_hhmm;

use super::{
    com_err, ensure_snapshot_action, snapshot_action, CalendarTrigger, OwnerSignature,
    SnapshotInspectReport, SnapshotRegisterReport, SnapshotTaskResult, SnapshotTaskSpec,
    SnapshotTaskStatus, SyncResult, TaskAction, TaskDefinitionSpec, TaskError, TaskRecord,
    TaskSettingsSpec, TriggerFingerprint, UpsertOutcome, LEGACY_TASKS, SELF_CHECK_TIME,
    SYNC_SKIP_PREFIX, TASK_SELF_CHECK, TASK_SNAPSHOT_LEGACY, TASK_SNAPSHOT_PREFIX,
};

/// Task Scheduler COM 客户端。
///
/// `prefix` 为空表示真实业务任务；测试可传 `Some("MBTest_xxx_")` 形成沙箱前缀，
/// 所有任务名都会变成 `<prefix><基础任务名>`，不会触碰真实 `MonitorBrightness_*` 任务。
#[derive(Debug, Clone)]
pub struct TaskSchedulerClient {
    prefix: String,
    owner: OwnerSignature,
}

impl TaskSchedulerClient {
    /// 用当前进程 exe 作为属主；`prefix` 为 `Some("MBTest_xxx_")` 时启用任务名前缀沙箱。
    pub fn new(prefix: Option<&str>) -> Self {
        Self::with_owner(prefix, OwnerSignature::current_process())
    }

    /// 指定属主签名与前缀（测试“别家安装”归属判据时用）。
    pub fn with_owner(prefix: Option<&str>, owner: OwnerSignature) -> Self {
        Self {
            prefix: prefix.unwrap_or("").to_string(),
            owner,
        }
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    pub fn owner(&self) -> &OwnerSignature {
        &self.owner
    }

    fn prefixed(&self, base: &str) -> String {
        format!("{}{}", self.prefix, base)
    }

    /// 快照任务名：`<prefix>MonitorBrightness_Snapshot_<计划id>`。
    pub fn snapshot_name(&self, schedule_id: &str) -> String {
        self.prefixed(&format!("{TASK_SNAPSHOT_PREFIX}_{schedule_id}"))
    }

    pub fn selfcheck_name(&self) -> String {
        self.prefixed(TASK_SELF_CHECK)
    }

    /// 单条快照计划任务定义。
    pub fn snapshot_definition(&self, plan: &SnapshotTaskSpec) -> TaskDefinitionSpec {
        TaskDefinitionSpec {
            name: self.snapshot_name(&plan.schedule_id),
            description: format!("MonitorBrightness 布局：{}", plan.template_name),
            action: snapshot_action(&self.owner, Some(&plan.schedule_id)),
            calendar_triggers: vec![plan.trigger.clone()],
            logon_trigger: None,
            settings: TaskSettingsSpec::snapshot_default(),
        }
    }

    /// 每日对账任务定义（03:10 每日）。
    pub fn selfcheck_definition(&self) -> TaskDefinitionSpec {
        TaskDefinitionSpec {
            name: self.selfcheck_name(),
            description: "MonitorBrightness 每日对账：把计划任务与配置对齐".to_string(),
            action: ensure_snapshot_action(&self.owner),
            calendar_triggers: vec![CalendarTrigger::new(SELF_CHECK_TIME, &[])],
            logon_trigger: None,
            settings: TaskSettingsSpec::snapshot_default(),
        }
    }

    /// 按名字查询单个任务；不存在返回 `Ok(None)`。
    pub fn get_task(&self, name: &str) -> Result<Option<TaskRecord>, TaskError> {
        let service = create_service()?;
        let folder = root_folder(&service)?;
        unsafe {
            match folder.GetTask(&BSTR::from(name)) {
                Ok(task) => record_from_task(&task).map(Some),
                Err(err) if is_not_found_error(&err) => Ok(None),
                Err(err) => Err(com_err("查询任务", err)),
            }
        }
    }

    /// 列出根目录下全部任务。
    pub fn list_tasks(&self) -> Result<Vec<TaskRecord>, TaskError> {
        let service = create_service()?;
        let folder = root_folder(&service)?;
        let mut out = Vec::new();
        unsafe {
            let collection = folder
                .GetTasks(0)
                .map_err(|e| com_err("枚举任务", e))?;
            let count = collection.Count().map_err(|e| com_err("读取任务数量", e))?;
            for index in 1..=count {
                let task = collection
                    .get_Item(&i32_variant(index))
                    .map_err(|e| com_err("读取第 N 条任务", e))?;
                out.push(record_from_task(&task)?);
            }
        }
        Ok(out)
    }

    /// 删除任务；任务本来就不存在视为成功。
    pub fn delete_task(&self, name: &str) -> Result<(), TaskError> {
        let service = create_service()?;
        let folder = root_folder(&service)?;
        unsafe {
            match folder.DeleteTask(&BSTR::from(name), 0) {
                Ok(()) => Ok(()),
                Err(err) if is_not_found_error(&err) => Ok(()),
                Err(err) => Err(com_err("删除任务", err)),
            }
        }
    }

    fn register_com(&self, def: &TaskDefinitionSpec, flags: i32) -> Result<(), TaskError> {
        let service = create_service()?;
        let folder = root_folder(&service)?;
        let com_def = build_com_definition(&service, def)?;
        let empty = VARIANT::default();
        unsafe {
            folder
                .RegisterTaskDefinition(
                    &BSTR::from(def.name.as_str()),
                    &com_def,
                    flags,
                    &empty,
                    &empty,
                    TASK_LOGON_INTERACTIVE_TOKEN,
                    &empty,
                )
                .map_err(|e| com_err("注册任务", e))?;
        }
        Ok(())
    }

    /// 归属受限的 upsert：已存在优先原地更新，失败才卸载重注册；别家任务不接管。
    pub fn register_task(&self, def: &TaskDefinitionSpec) -> Result<UpsertOutcome, TaskError> {
        let existing = self.get_task(&def.name)?;
        if let Some(record) = existing {
            let (command, arguments) = record.command_and_arguments();
            if !can_take(
                &self.owner.exe,
                &self.owner.script,
                &command,
                &arguments,
                real_path_exists,
            ) {
                return Ok(UpsertOutcome::SkippedForeign);
            }
            match self.register_com(def, TASK_UPDATE.0) {
                Ok(()) => Ok(UpsertOutcome::Updated),
                Err(update_err) => {
                    // 原地更新失败：卸载后重新注册（与 Python 版 FALLBACK 语义一致）
                    self.delete_task(&def.name)?;
                    self.register_com(def, TASK_CREATE.0)?;
                    Ok(UpsertOutcome::Fallback(update_err.to_string()))
                }
            }
        } else {
            self.register_com(def, TASK_CREATE.0)?;
            Ok(UpsertOutcome::New)
        }
    }

    fn prune_snapshot_tasks(
        &self,
        keep: &[String],
        include_self_check: bool,
    ) -> Result<Vec<String>, TaskError> {
        let prefix = format!("{}{}_", self.prefix, TASK_SNAPSHOT_PREFIX);
        let mut watched = vec![
            self.prefixed(TASK_SNAPSHOT_LEGACY),
            self.prefixed(LEGACY_TASKS[0]),
            self.prefixed(LEGACY_TASKS[1]),
        ];
        if include_self_check {
            watched.push(self.selfcheck_name());
        }
        let mut pruned = Vec::new();
        for record in self.list_tasks()? {
            let name = &record.name;
            let name_matches = name.starts_with(&prefix) || watched.iter().any(|w| w == name);
            if !name_matches || keep.iter().any(|k| k == name) {
                continue;
            }
            // 归属校验：只删本安装建的任务（名字只用来缩小查询范围）
            if !record.is_owner_match(&self.owner) {
                continue;
            }
            self.delete_task(name)?;
            pruned.push(name.clone());
        }
        Ok(pruned)
    }

    /// 注册/更新本配置需要的快照任务与每日对账任务（对应 `snapshot_schedule.build_register_script`）。
    pub fn register_snapshots(
        &self,
        plans: &[SnapshotTaskSpec],
        prune: bool,
    ) -> Result<SnapshotRegisterReport, TaskError> {
        let keep: Vec<String> = plans
            .iter()
            .map(|plan| self.snapshot_name(&plan.schedule_id))
            .collect();
        let pruned = if prune {
            self.prune_snapshot_tasks(&keep, false)?
        } else {
            Vec::new()
        };

        let mut tasks = Vec::new();
        for plan in plans {
            let def = self.snapshot_definition(plan);
            let outcome = self.register_task(&def)?;
            tasks.push(SnapshotTaskResult {
                name: def.name,
                outcome,
            });
        }

        // 每日对账任务：失败不影响主任务，单独记录
        let self_check = match self.register_task(&self.selfcheck_definition()) {
            Ok(outcome) => Ok(outcome),
            Err(err) => Err(err.to_string()),
        };

        Ok(SnapshotRegisterReport {
            tasks,
            self_check,
            pruned,
        })
    }

    /// 归属受限地清空本安装建的所有快照任务 + 对账任务（对应 `unregister_snapshot_tasks`）。
    pub fn unregister_snapshots(&self) -> Result<Vec<String>, TaskError> {
        self.prune_snapshot_tasks(&[], true)
    }

    /// 只读比对当前配置期望的全部任务（对应 `inspect_snapshot_tasks`）。
    pub fn inspect_snapshots(
        &self,
        plans: &[SnapshotTaskSpec],
    ) -> Result<SnapshotInspectReport, TaskError> {
        let mut expected: Vec<(String, TaskAction, TriggerFingerprint)> = Vec::new();
        for plan in plans {
            expected.push((
                self.snapshot_name(&plan.schedule_id),
                snapshot_action(&self.owner, Some(&plan.schedule_id)),
                slot_trigger_fingerprint(std::slice::from_ref(&plan.trigger)),
            ));
        }
        expected.push((
            self.selfcheck_name(),
            ensure_snapshot_action(&self.owner),
            vec![(parse_hhmm(SELF_CHECK_TIME, (0, 0)), Vec::new())],
        ));

        let mut matched = true;
        let mut problems = Vec::new();
        let mut foreign = Vec::new();
        for (name, action, expected_fp) in expected {
            let Some(record) = self.get_task(&name)? else {
                matched = false;
                problems.push(format!("{name} 未注册或读不到"));
                continue;
            };
            if record.xml.is_empty() {
                matched = false;
                problems.push(format!("{name} 未注册或读不到"));
                continue;
            }
            let (command, _) = record.command_and_arguments();
            if command.is_empty() {
                matched = false;
                problems.push(format!("{name} 任务定义里没有 action"));
                continue;
            }
            if !record.can_take(&self.owner, real_path_exists) {
                matched = false;
                foreign.push(name);
                continue;
            }
            let reason = snapshot_task_mismatch(&record.xml, &action, &expected_fp);
            if !reason.is_empty() {
                matched = false;
                problems.push(format!("{name} {reason}"));
            }
        }
        Ok(SnapshotInspectReport {
            matched,
            problems,
            foreign,
        })
    }

    /// 启动对齐：只补不缺，绝不注销（对应 `sync_snapshot_tasks`）。
    pub fn sync_snapshots(
        &self,
        plans: &[SnapshotTaskSpec],
        enabled: bool,
    ) -> Result<SyncResult, TaskError> {
        if plans.is_empty() {
            return Ok(SyncResult {
                ok: true,
                wrote: false,
                message: "还没有定时计划".to_string(),
                report: None,
            });
        }
        if !enabled {
            return Ok(SyncResult {
                ok: true,
                wrote: false,
                message: format!("定时恢复未启用（{} 条计划）", plans.len()),
                report: None,
            });
        }
        let inspected = self.inspect_snapshots(plans)?;
        if !inspected.foreign.is_empty() {
            return Ok(SyncResult {
                ok: true,
                wrote: false,
                message: format!(
                    "{SYNC_SKIP_PREFIX}检测到不属于本安装的任务，未写入：{}",
                    inspected.foreign.join("、")
                ),
                report: None,
            });
        }
        if inspected.matched {
            return Ok(SyncResult {
                ok: true,
                wrote: false,
                message: format!("{SYNC_SKIP_PREFIX}任务与配置一致，跳过写入"),
                report: None,
            });
        }
        match self.register_snapshots(plans, false) {
            Ok(report) => {
                let ok = report.self_check.is_ok();
                Ok(SyncResult {
                    ok,
                    wrote: true,
                    message: "REGISTER_OK".to_string(),
                    report: Some(report),
                })
            }
            Err(err) => Ok(SyncResult {
                ok: false,
                wrote: false,
                message: format!("注册任务失败：{err}"),
                report: None,
            }),
        }
    }

    /// 把系统对齐到配置（对应 `apply_snapshot_tasks`）。
    ///
    /// 启用且有计划 → 补齐 + 归属受限回收；否则清空本安装的任务。
    /// `allow_disable=false`（保存模板/计划这类路径）时未启用什么都不做。
    pub fn apply_snapshots(
        &self,
        plans: &[SnapshotTaskSpec],
        enabled: bool,
        allow_disable: bool,
    ) -> SyncResult {
        if enabled && !plans.is_empty() {
            return match self.register_snapshots(plans, true) {
                Ok(report) => {
                    let ok = report.self_check.is_ok();
                    SyncResult {
                        ok,
                        wrote: true,
                        message: "REGISTER_OK".to_string(),
                        report: Some(report),
                    }
                }
                Err(err) => SyncResult {
                    ok: false,
                    wrote: false,
                    message: format!("注册任务失败：{err}"),
                    report: None,
                },
            };
        }
        if !allow_disable {
            return SyncResult {
                ok: true,
                wrote: false,
                message: "快照任务未启用，不做任何改动".to_string(),
                report: None,
            };
        }
        match self.unregister_snapshots() {
            Ok(pruned) => SyncResult {
                ok: true,
                wrote: true,
                message: "快照任务未启用，已清理本安装的任务".to_string(),
                report: Some(SnapshotRegisterReport {
                    tasks: Vec::new(),
                    self_check: Ok(UpsertOutcome::Updated),
                    pruned,
                }),
            },
            Err(err) => {
                let text = err.to_string();
                let tail = if text.chars().count() > 200 {
                    text.chars().skip(text.chars().count() - 200).collect::<String>()
                } else {
                    text
                };
                SyncResult {
                    ok: false,
                    wrote: false,
                    message: format!("清理任务失败：{tail}"),
                    report: None,
                }
            }
        }
    }

    /// 查询本前缀下所有快照任务的真实状态条目（对应 `parse_status_output` 的产出）。
    pub fn query_snapshot_status_entries(&self) -> Result<Vec<SnapshotTaskStatus>, TaskError> {
        let marker = format!("{}{}_", self.prefix, TASK_SNAPSHOT_PREFIX);
        let mut out = Vec::new();
        for record in self.list_tasks()? {
            if !record.name.starts_with(&marker) {
                continue;
            }
            out.push(SnapshotTaskStatus {
                name: record.name.clone(),
                last_run: record.last_run_time.clone().unwrap_or_default(),
                result: i64::from(record.last_result),
                next_run: record.next_run_time.clone().unwrap_or_default(),
                state: record.state.clone(),
            });
        }
        Ok(out)
    }
}
