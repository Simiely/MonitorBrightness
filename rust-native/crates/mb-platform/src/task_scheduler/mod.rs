//! Windows 任务计划（Task Scheduler COM）：快照计划任务、每日对账任务与归属判据。
//!
//! 对应 Python 版 `snapshot_schedule.py` 的任务计划逻辑：
//!   - 任务名：`MonitorBrightness_Snapshot_<计划id>`（快照计划）、
//!     `MonitorBrightness_SelfCheck`（每日对账 03:10）；
//!   - 历史遗留任务名（`MonitorBrightness_Day` / `Night` / 单任务 `Snapshot`）仅在归属/接管校验通过时清理；
//!   - 归属判据：按 action 的 exe / 源码态脚本路径判断“本安装”，别家安装的同名任务不接管、不删除；
//!   - 已存在优先原地更新（COM `TASK_UPDATE`），失败才卸载重注册；
//!   - 触发器按时间与星期生成：选满 7 天或为空按 Daily，否则按 Weekly；
//!   - `StartWhenAvailable` 必须开启；每日对账任务失败不影响快照任务；
//!   - 支持任务名前缀沙箱（`TaskSchedulerClient::new(Some("MBTest_xxx_"))`），
//!     测试可真实注册/查询/更新/删除自己的任务而不触碰真实 `MonitorBrightness_*` 业务任务。
//!
//! 纯逻辑部分（归属判据、触发器指纹、XML/结构生成、报告解析）与 COM 部分分离，便于单测。

use std::fmt;

use mb_domain::timeutil::parse_hhmm;
use windows::core::BSTR;

// ============================================================
// 常量（与 mb-schedule / Python 版保持逐字一致）
// ============================================================

/// v1.2.x 及更早的分档任务名：注册前清掉，避免残留。
pub const LEGACY_TASKS: [&str; 2] = ["MonitorBrightness_Day", "MonitorBrightness_Night"];
/// 快照任务名前缀（实际任务名为 `<前缀>_<计划id>`）。
pub const TASK_SNAPSHOT_PREFIX: &str = "MonitorBrightness_Snapshot";
/// v2.05.0 单任务名：只用于清理，不再创建。
pub const TASK_SNAPSHOT_LEGACY: &str = "MonitorBrightness_Snapshot";
/// 每日对账任务名。
pub const TASK_SELF_CHECK: &str = "MonitorBrightness_SelfCheck";
/// 每日对账任务时间。
pub const SELF_CHECK_TIME: &str = "03:10";
/// 启动自检“零写入”结果前缀。
pub const SYNC_SKIP_PREFIX: &str = "SKIP ";

/// `--apply-snapshot-schedule [id]`：快照任务参数。
pub const ARG_APPLY_SNAPSHOT_SCHEDULE: &str = "--apply-snapshot-schedule";
/// `--ensure-snapshot-schedule`：每日对账任务参数。
pub const ARG_ENSURE_SNAPSHOT_SCHEDULE: &str = "--ensure-snapshot-schedule";

/// ISO 星期 1=周一 … 7=周日 → Task Scheduler XML / PowerShell 星期名。
pub const WEEKDAY_NAMES_PS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
/// ISO 星期 1=周一 … 7=周日 → 中文单字标签。
pub const WEEKDAY_LABELS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

/// 任务快照定义中的固定执行时限（PT10M）。
const SNAPSHOT_EXEC_LIMIT: &str = "PT10M";
/// 任务快照定义中的固定重试间隔（PT1M）。
const SNAPSHOT_RESTART_INTERVAL: &str = "PT1M";
/// 任务快照定义中的固定重试次数。
const SNAPSHOT_RESTART_COUNT: u32 = 3;

// ============================================================
// 错误类型
// ============================================================

/// Task Scheduler 操作错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskError {
    /// 出错的操作（中文，用于拼错误文案）。
    pub operation: &'static str,
    /// 底层错误文本（COM HRESULT 文案等）。
    pub message: String,
}

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}失败：{}", self.operation, self.message)
    }
}

impl std::error::Error for TaskError {}

fn com_err(operation: &'static str, err: windows::core::Error) -> TaskError {
    TaskError {
        operation,
        message: err.to_string(),
    }
}

fn bstr_text(value: &BSTR) -> String {
    String::from_utf16_lossy(value)
}

// ============================================================
// 纯逻辑：星期 / 时间
// ============================================================

/// 把各种写法规整成 1-7 的有序去重列表；选满 7 天归一成空（=每天）。
///
/// 去重/排序/满 7 天归并的唯一实现在 `mb-domain::timeutil::normalize_days`，
/// 这里只做 `u8` 星期列到 `i64` 输入的适配。
fn normalize_days(days: &[u8]) -> Vec<u8> {
    mb_domain::timeutil::normalize_days(days.iter().map(|d| *d as i64))
}

/// ISO 星期 → Task Scheduler 的 DaysOfWeek 位掩码（周日=1、周一=2 … 周六=64）。
pub fn weekday_bit(day: u8) -> i16 {
    if !(1..=7).contains(&day) {
        return 0;
    }
    1i16 << (day % 7)
}

/// 星期集合 → DaysOfWeek 位掩码。
pub fn days_bitmask(days: &[u8]) -> i16 {
    normalize_days(days)
        .iter()
        .fold(0i16, |mask, d| mask | weekday_bit(*d))
}

fn format_minutes(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// `short_dt`：'2026-11-04 08:30' → '11-04 08:30'；格式不认识就原样返回。
pub fn short_dt(text: &str) -> String {
    let trimmed = text.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() == 16
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b' '
        && bytes[13] == b':'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 4 | 7 | 10 | 13) || b.is_ascii_digit())
    {
        format!("{}-{} {}", &trimmed[5..7], &trimmed[8..10], &trimmed[11..16])
    } else {
        trimmed.to_string()
    }
}

// ============================================================
// 纯逻辑：触发器 / 动作 / 设置 结构与 XML 生成
// ============================================================

/// 一个档位的日历触发器（`time` 为 HH:MM；`days` 为 ISO 1=周一 … 7=周日，空=每天）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarTrigger {
    pub time: String,
    pub days: Vec<u8>,
}

impl CalendarTrigger {
    pub fn new(time: impl Into<String>, days: &[u8]) -> Self {
        Self {
            time: time.into(),
            days: days.to_vec(),
        }
    }

    /// 规整后的星期列表；空表示每天。
    pub fn normalized_days(&self) -> Vec<u8> {
        normalize_days(&self.days)
    }

    /// 当日分钟数（解析失败按 00:00）。
    pub fn minute_of_day(&self) -> u32 {
        parse_hhmm(&self.time, (0, 0))
    }

    /// 任务 XML 的 StartBoundary：`<日期>T<HH:MM>:00`。
    pub fn start_boundary(&self, anchor_date: &str) -> String {
        format!("{}T{}:00", anchor_date, format_minutes(self.minute_of_day()))
    }

}

/// 登录触发器（登录补跑任务用，Python 版为 `-AtLogOn -User $me` + `Delay = 'PT30S'`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogonTrigger {
    pub user: Option<String>,
    pub delay: Option<String>,
}


/// 任务动作（程序路径 + 参数）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskAction {
    pub exe: String,
    pub arguments: String,
}

/// 本安装的属主签名：打包态只比 exe；源码态再比 Arguments 里的脚本路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerSignature {
    pub exe: String,
    /// 源码态入口脚本路径；打包态为空串。
    pub script: String,
}

impl OwnerSignature {
    /// 打包态：只认 exe。
    pub fn frozen(exe: impl Into<String>) -> Self {
        Self {
            exe: exe.into(),
            script: String::new(),
        }
    }

    /// 源码态：exe 通常是同一个 pythonw.exe，必须再比脚本路径。
    pub fn source(exe: impl Into<String>, script: impl Into<String>) -> Self {
        Self {
            exe: exe.into(),
            script: script.into(),
        }
    }

    /// 当前进程的属主签名（把当前 exe 当作本安装）。
    pub fn current_process() -> Self {
        let exe = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self::frozen(exe)
    }

    /// 当前属主应写进任务的 action。
    pub fn action(&self, arg: &str) -> TaskAction {
        let arg = arg.trim();
        if self.script.is_empty() {
            TaskAction {
                exe: self.exe.clone(),
                arguments: arg.to_string(),
            }
        } else {
            let arguments = if arg.is_empty() {
                format!("\"{}\"", self.script)
            } else {
                format!("\"{}\" {}", self.script, arg)
            };
            TaskAction {
                exe: self.exe.clone(),
                arguments,
            }
        }
    }

    /// 归属判据（纯逻辑，与 PowerShell `Is-Mine` 同口径）。
    pub fn is_owner_match(&self, command: &str, arguments: &str) -> bool {
        is_owner_match(&self.exe, &self.script, command, arguments)
    }

    /// 接管判据（纯逻辑，与 PowerShell `Test-CanTake` 同口径）。
    pub fn can_take(&self, command: &str, arguments: &str, path_exists: impl Fn(&str) -> bool) -> bool {
        can_take(&self.exe, &self.script, command, arguments, path_exists)
    }
}

/// 快照任务参数：`--apply-snapshot-schedule` + 可选 id。
pub fn snapshot_action_arg(schedule_id: Option<&str>) -> String {
    match schedule_id {
        Some(id) if !id.is_empty() => format!("{ARG_APPLY_SNAPSHOT_SCHEDULE} {id}"),
        _ => ARG_APPLY_SNAPSHOT_SCHEDULE.to_string(),
    }
}

/// 快照任务 action。
pub fn snapshot_action(owner: &OwnerSignature, schedule_id: Option<&str>) -> TaskAction {
    owner.action(&snapshot_action_arg(schedule_id))
}

/// 每日对账任务 action。
pub fn ensure_snapshot_action(owner: &OwnerSignature) -> TaskAction {
    owner.action(ARG_ENSURE_SNAPSHOT_SCHEDULE)
}

/// 任务设置（两族共用；快照族额外带失败重试 3 次 × 1 分钟）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSettingsSpec {
    pub start_when_available: bool,
    pub allow_start_if_on_batteries: bool,
    pub stop_if_going_on_batteries: bool,
    pub multiple_instances_ignore_new: bool,
    pub execution_time_limit_minutes: u32,
    pub restart_count: u32,
    pub restart_interval_minutes: u32,
    pub enabled: bool,
}

impl TaskSettingsSpec {
    /// 档位族默认设置：错过补跑、电池可启动/不中断、忽略新实例、时限 10 分钟、不重试。
    pub fn schedule_default() -> Self {
        Self {
            start_when_available: true,
            allow_start_if_on_batteries: true,
            stop_if_going_on_batteries: false,
            multiple_instances_ignore_new: true,
            execution_time_limit_minutes: 10,
            restart_count: 0,
            restart_interval_minutes: 1,
            enabled: true,
        }
    }

    /// 快照族默认设置：失败重试 3 次 × 1 分钟（亮度/拓扑幂等，瞬时失败可自愈）。
    pub fn snapshot_default() -> Self {
        Self {
            restart_count: SNAPSHOT_RESTART_COUNT,
            restart_interval_minutes: 1,
            ..Self::schedule_default()
        }
    }

    pub fn execution_time_limit(&self) -> String {
        format!("PT{}M", self.execution_time_limit_minutes)
    }

    pub fn restart_interval(&self) -> String {
        format!("PT{}M", self.restart_interval_minutes)
    }

}

impl Default for TaskSettingsSpec {
    fn default() -> Self {
        Self::schedule_default()
    }
}

/// 任务定义（结构生成；COM 注册与 XML 生成共用同一份结构信息）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDefinitionSpec {
    pub name: String,
    pub description: String,
    pub action: TaskAction,
    pub calendar_triggers: Vec<CalendarTrigger>,
    pub logon_trigger: Option<LogonTrigger>,
    pub settings: TaskSettingsSpec,
}


/// 单条快照计划任务状态（对应 `parse_status_output` 的条目）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotTaskStatus {
    pub name: String,
    pub last_run: String,
    pub result: i64,
    pub next_run: String,
    pub state: String,
}

/// 结果码 → 人话（0 = 成功；已知 SCHED_S_* 按语义；其它按失败展示）。
pub fn result_text(code: u32) -> String {
    let known = match code {
        0x00041300 => Some("待触发"),
        0x00041301 => Some("正在运行"),
        0x00041302 => Some("任务被禁用"),
        0x00041303 => Some("尚未运行"),
        0x00041304 => Some("无后续触发"),
        0x00041306 => Some("被中止"),
        0x8004_131F => Some("已有实例在运行"),
        0x8007_0005 => Some("拒绝访问"),
        0x8007_04DD => Some("账户未登录"),
        _ => None,
    };
    if code == 0 {
        return "成功".to_string();
    }
    if let Some(text) = known {
        return text.to_string();
    }
    if code & 0x8000_0000 != 0 {
        format!("失败（0x{code:08X}）")
    } else {
        format!("失败（程序返回 {code}）")
    }
}

/// 一条快照任务状态 → 给用户看的话。
pub fn describe_status(entry: Option<&SnapshotTaskStatus>) -> String {
    let Some(entry) = entry else {
        return "未注册（保存一次或点开关会重建）".to_string();
    };
    let tail = if entry.next_run.is_empty() {
        " · 没有后续计划".to_string()
    } else {
        format!(" · 计划中：{}", short_dt(&entry.next_run))
    };
    if entry.state.eq_ignore_ascii_case("disabled") {
        return format!("已禁用，到点不会执行{tail}");
    }
    let code = entry.result as u32;
    if entry.last_run.is_empty() {
        return format!("正常运行，等待首次执行{tail}");
    }
    if code == 0 {
        return format!("正常运行 · 上次 {} 成功{tail}", short_dt(&entry.last_run));
    }
    format!(
        "上次 {} {}{tail}",
        short_dt(&entry.last_run),
        result_text(code)
    )
}

/// 已注册任务的只读快照（XML 定义 + 运行状态）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRecord {
    pub name: String,
    pub path: String,
    pub xml: String,
    /// Unknown / Disabled / Queued / Ready / Running
    pub state: String,
    pub enabled: bool,
    pub last_run_time: Option<String>,
    pub last_result: u32,
    pub next_run_time: Option<String>,
}

impl TaskRecord {
    /// 从任务 XML 取 `(Command, Arguments)`。
    pub fn command_and_arguments(&self) -> (String, String) {
        task_definition(&self.xml)
    }

    pub fn is_owner_match(&self, owner: &OwnerSignature) -> bool {
        let (command, arguments) = self.command_and_arguments();
        owner.is_owner_match(&command, &arguments)
    }

    pub fn can_take(&self, owner: &OwnerSignature, path_exists: impl Fn(&str) -> bool) -> bool {
        let (command, arguments) = self.command_and_arguments();
        owner.can_take(&command, &arguments, path_exists)
    }

    pub fn start_when_available(&self) -> Option<bool> {
        xml_flag(settings_block(&self.xml), "StartWhenAvailable")
    }

}

/// 一次注册/更新任务的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpsertOutcome {
    /// 原本不存在，已新建。
    New,
    /// 原本存在，已原地更新（保留上次运行记录）。
    Updated,
    /// 原地更新失败，已卸载后重新注册。
    Fallback(String),
    /// 同名任务属于别家安装，未接管。
    SkippedForeign,
}

/// 快照计划输入项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotTaskSpec {
    /// 计划 id（8 位十六进制）。
    pub schedule_id: String,
    /// 模板名（写进任务描述）。
    pub template_name: String,
    /// 时间与星期。
    pub trigger: CalendarTrigger,
}

impl SnapshotTaskSpec {
    pub fn new(
        schedule_id: impl Into<String>,
        template_name: impl Into<String>,
        time: impl Into<String>,
        days: &[u8],
    ) -> Self {
        Self {
            schedule_id: schedule_id.into(),
            template_name: template_name.into(),
            trigger: CalendarTrigger::new(time, days),
        }
    }
}

/// 单条快照任务的注册结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotTaskResult {
    pub name: String,
    pub outcome: UpsertOutcome,
}

/// 快照族注册报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotRegisterReport {
    pub tasks: Vec<SnapshotTaskResult>,
    /// 每日对账任务：失败不影响主任务，所以单独记。
    pub self_check: Result<UpsertOutcome, String>,
    /// 本次归属受限回收掉的任务名。
    pub pruned: Vec<String>,
}

/// 只读比对结果（对应 `inspect_snapshot_tasks`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotInspectReport {
    pub matched: bool,
    pub problems: Vec<String>,
    pub foreign: Vec<String>,
}

/// 对账/应用结果（对应 `sync_snapshot_tasks` / `apply_snapshot_tasks` 的 `(ok, msg)`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncResult {
    pub ok: bool,
    /// 是否对系统做了写入。
    pub wrote: bool,
    pub message: String,
    pub report: Option<SnapshotRegisterReport>,
}

// ============================================================
// 子模块与对外导出
// ============================================================

mod client;
mod com;
mod xml;

pub use client::TaskSchedulerClient;
pub use xml::{
    boundary_to_minutes, can_take, fp_text, is_owner_match, same_path, settings_block,
    slot_trigger_fingerprint, snapshot_task_mismatch, task_definition, xml_flag,
    xml_trigger_fingerprint, TriggerFingerprint,
};
