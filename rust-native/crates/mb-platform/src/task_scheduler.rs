//! Windows 任务计划（Task Scheduler COM）等价迁移。
//!
//! 对应 Python 版 `core/task_scheduler.py`、`schedule.py`、`schedule_report.py`、
//! `snapshot_schedule.py` 中的任务计划逻辑：
//!   - 任务名：`MonitorBrightness_Schedule`（档位主任务）、`MonitorBrightness_CatchUp`
//!     （登录补跑，延迟 PT30S）、`MonitorBrightness_Snapshot_<计划id>`（快照计划）、
//!     `MonitorBrightness_SelfCheck`（每日对账）；
//!   - 遗留任务 `MonitorBrightness_Day` / `MonitorBrightness_Night` 仅在归属/接管校验通过时清理；
//!   - 归属判据：按 action 的 exe / 源码态脚本路径判断“本安装”，别家安装的同名任务不接管、不删除；
//!   - 已存在优先原地更新（COM `TASK_UPDATE`），失败才卸载重注册；
//!   - 触发器按时间与星期生成：选满 7 天或为空按 Daily，否则按 Weekly；
//!   - `StartWhenAvailable` 必须开启；登录补跑失败不影响主任务；
//!   - 支持任务名前缀沙箱（`TaskSchedulerClient::new(Some("MBTest_xxx_"))`），
//!     测试可真实注册/查询/更新/删除自己的任务而不触碰真实 `MonitorBrightness_*` 业务任务。
//!
//! 纯逻辑部分（归属判据、触发器指纹、XML/结构生成、报告解析）与 COM 部分分离，便于单测。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use windows::core::{init_mta, BSTR, Interface};
use windows::Win32::Foundation::{VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ILogonTrigger, IRegisteredTask, ITaskDefinition, ITaskFolder, ITaskService,
    IDailyTrigger, IWeeklyTrigger, TaskScheduler, TASK_ACTION_EXEC, TASK_CREATE, TASK_INSTANCES_IGNORE_NEW,
    TASK_INSTANCES_PARALLEL, TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_LUA, TASK_STATE, TASK_UPDATE,
    TASK_TRIGGER_DAILY, TASK_TRIGGER_LOGON, TASK_TRIGGER_WEEKLY,
};
use windows::Win32::System::Variant::{VariantTimeToSystemTime, VARIANT, VT_I4};

// ============================================================
// 常量（与 mb-schedule / Python 版保持逐字一致）
// ============================================================

/// 档位主任务名。
pub const TASK_SCHEDULE: &str = "MonitorBrightness_Schedule";
/// 登录补跑任务名。
pub const TASK_CATCHUP: &str = "MonitorBrightness_CatchUp";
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
/// 登录补跑延迟。
pub const CATCHUP_DELAY: &str = "PT30S";
/// 启动自检“零写入”结果前缀。
pub const SYNC_SKIP_PREFIX: &str = "SKIP ";

/// `--apply-schedule`：档位任务参数。
pub const ARG_APPLY_SCHEDULE: &str = "--apply-schedule";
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
pub fn normalize_days(days: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = days.iter().copied().filter(|d| (1..=7).contains(d)).collect();
    out.sort_unstable();
    out.dedup();
    if out.len() >= 7 {
        Vec::new()
    } else {
        out
    }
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

/// ISO 星期 → XML 星期名；非法返回 `""`。
pub fn weekday_ps_name(day: u8) -> &'static str {
    if (1..=7).contains(&day) {
        WEEKDAY_NAMES_PS[(day - 1) as usize]
    } else {
        ""
    }
}

/// 'HH:MM' → 当日分钟数；解析失败返回 default。
pub fn parse_hhmm(text: &str, default: (u32, u32)) -> u32 {
    if let Some((h, m)) = text.trim().split_once(':') {
        if let (Ok(h), Ok(m)) = (h.trim().parse::<u32>(), m.trim().parse::<u32>()) {
            if h <= 23 && m <= 59 {
                return h * 60 + m;
            }
        }
    }
    default.0 * 60 + default.1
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

    /// 是否按 Daily 注册（空 / 选满 7 天）。
    pub fn is_daily(&self) -> bool {
        self.normalized_days().is_empty()
    }

    /// 当日分钟数（解析失败按 00:00）。
    pub fn minute_of_day(&self) -> u32 {
        parse_hhmm(&self.time, (0, 0))
    }

    /// 任务 XML 的 StartBoundary：`<日期>T<HH:MM>:00`。
    pub fn start_boundary(&self, anchor_date: &str) -> String {
        format!("{}T{}:00", anchor_date, format_minutes(self.minute_of_day()))
    }

    /// 生成 `<CalendarTrigger>` XML（Daily / Weekly 与 Python 版注册结果一致）。
    pub fn to_xml(&self, anchor_date: &str) -> String {
        let days = self.normalized_days();
        let mut out = String::new();
        out.push_str("    <CalendarTrigger>\n");
        out.push_str(&format!(
            "      <StartBoundary>{}</StartBoundary>\n",
            self.start_boundary(anchor_date)
        ));
        out.push_str("      <Enabled>true</Enabled>\n");
        if days.is_empty() {
            out.push_str("      <ScheduleByDay>\n");
            out.push_str("        <DaysInterval>1</DaysInterval>\n");
            out.push_str("      </ScheduleByDay>\n");
        } else {
            out.push_str("      <ScheduleByWeek>\n");
            out.push_str("        <DaysOfWeek>\n");
            for d in &days {
                out.push_str(&format!("          <{} />\n", weekday_ps_name(*d)));
            }
            out.push_str("        </DaysOfWeek>\n");
            out.push_str("        <WeeksInterval>1</WeeksInterval>\n");
            out.push_str("      </ScheduleByWeek>\n");
        }
        out.push_str("    </CalendarTrigger>\n");
        out
    }
}

/// 登录触发器（登录补跑任务用，Python 版为 `-AtLogOn -User $me` + `Delay = 'PT30S'`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogonTrigger {
    pub user: Option<String>,
    pub delay: Option<String>,
}

impl LogonTrigger {
    /// 登录补跑默认触发器：延迟 PT30S，指定用户。
    pub fn catch_up(user: Option<String>) -> Self {
        Self {
            user,
            delay: Some(CATCHUP_DELAY.to_string()),
        }
    }

    pub fn to_xml(&self) -> String {
        let mut out = String::new();
        out.push_str("    <LogonTrigger>\n");
        out.push_str("      <Enabled>true</Enabled>\n");
        if let Some(user) = &self.user {
            if !user.is_empty() {
                out.push_str(&format!("      <UserId>{}</UserId>\n", xml_escape(user)));
            }
        }
        if let Some(delay) = &self.delay {
            if !delay.is_empty() {
                out.push_str(&format!("      <Delay>{}</Delay>\n", xml_escape(delay)));
            }
        }
        out.push_str("    </LogonTrigger>\n");
        out
    }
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

    pub fn is_source(&self) -> bool {
        !self.script.is_empty()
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

/// 档位任务参数（`--apply-schedule`）。
pub fn schedule_action(owner: &OwnerSignature) -> TaskAction {
    owner.action(ARG_APPLY_SCHEDULE)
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

    /// 生成 `<Settings>` XML。
    pub fn to_xml(&self) -> String {
        let mut out = String::new();
        out.push_str("  <Settings>\n");
        out.push_str(&format!(
            "    <MultipleInstancesPolicy>{}</MultipleInstancesPolicy>\n",
            if self.multiple_instances_ignore_new {
                "IgnoreNew"
            } else {
                "Parallel"
            }
        ));
        out.push_str(&format!(
            "    <DisallowStartIfOnBatteries>{}</DisallowStartIfOnBatteries>\n",
            bool_xml(!self.allow_start_if_on_batteries)
        ));
        out.push_str(&format!(
            "    <StopIfGoingOnBatteries>{}</StopIfGoingOnBatteries>\n",
            bool_xml(self.stop_if_going_on_batteries)
        ));
        out.push_str("    <AllowHardTerminate>true</AllowHardTerminate>\n");
        out.push_str(&format!(
            "    <StartWhenAvailable>{}</StartWhenAvailable>\n",
            bool_xml(self.start_when_available)
        ));
        out.push_str("    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>\n");
        out.push_str("    <IdleSettings>\n");
        out.push_str("      <StopOnIdleEnd>false</StopOnIdleEnd>\n");
        out.push_str("      <RestartOnIdle>false</RestartOnIdle>\n");
        out.push_str("    </IdleSettings>\n");
        out.push_str("    <AllowStartOnDemand>true</AllowStartOnDemand>\n");
        out.push_str(&format!(
            "    <Enabled>{}</Enabled>\n",
            bool_xml(self.enabled)
        ));
        out.push_str("    <Hidden>false</Hidden>\n");
        out.push_str("    <RunOnlyIfIdle>false</RunOnlyIfIdle>\n");
        out.push_str("    <WakeToRun>false</WakeToRun>\n");
        out.push_str(&format!(
            "    <ExecutionTimeLimit>{}</ExecutionTimeLimit>\n",
            self.execution_time_limit()
        ));
        out.push_str("    <Priority>7</Priority>\n");
        if self.restart_count > 0 {
            out.push_str("    <RestartOnFailure>\n");
            out.push_str(&format!(
                "      <Interval>{}</Interval>\n",
                self.restart_interval()
            ));
            out.push_str(&format!("      <Count>{}</Count>\n", self.restart_count));
            out.push_str("    </RestartOnFailure>\n");
        }
        out.push_str("  </Settings>\n");
        out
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

impl TaskDefinitionSpec {
    /// 用当前本地日期作为 StartBoundary 的锚定日期生成 XML。
    pub fn to_xml(&self) -> String {
        self.to_xml_at(&local_date_string())
    }

    /// 指定锚定日期生成任务 XML（纯函数，便于测试）。
    pub fn to_xml_at(&self, anchor_date: &str) -> String {
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n");
        out.push_str(
            "<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n",
        );
        out.push_str("  <RegistrationInfo>\n");
        out.push_str(&format!(
            "    <Description>{}</Description>\n",
            xml_escape(&self.description)
        ));
        out.push_str("  </RegistrationInfo>\n");
        out.push_str("  <Triggers>\n");
        for trigger in &self.calendar_triggers {
            out.push_str(&trigger.to_xml(anchor_date));
        }
        if let Some(logon) = &self.logon_trigger {
            out.push_str(&logon.to_xml());
        }
        out.push_str("  </Triggers>\n");
        out.push_str("  <Principals>\n");
        out.push_str("    <Principal id=\"Author\">\n");
        out.push_str("      <LogonType>InteractiveToken</LogonType>\n");
        out.push_str("      <RunLevel>LeastPrivilege</RunLevel>\n");
        out.push_str("    </Principal>\n");
        out.push_str("  </Principals>\n");
        out.push_str(&self.settings.to_xml());
        out.push_str("  <Actions Context=\"Author\">\n");
        out.push_str("    <Exec>\n");
        out.push_str(&format!(
            "      <Command>{}</Command>\n",
            xml_escape(&self.action.exe)
        ));
        out.push_str(&format!(
            "      <Arguments>{}</Arguments>\n",
            xml_escape(&self.action.arguments)
        ));
        out.push_str("    </Exec>\n");
        out.push_str("  </Actions>\n");
        out.push_str("</Task>\n");
        out
    }
}

fn bool_xml(value: bool) -> &'static str {
    if value {
        "true"
    } else {
        "false"
    }
}

fn variant_bool(value: bool) -> VARIANT_BOOL {
    if value {
        VARIANT_TRUE
    } else {
        VARIANT_FALSE
    }
}

fn local_date_string() -> String {
    let now = crate::local_now();
    format!("{:04}-{:02}-{:02}", now.year, now.month, now.day)
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn html_unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if let Some(after_amp) = rest.strip_prefix('&') {
            if let Some(semi) = after_amp.find(';') {
                let entity = &after_amp[..semi];
                let decoded = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => {
                        if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                        } else if let Some(dec) = entity.strip_prefix('#') {
                            dec.parse::<u32>().ok().and_then(char::from_u32)
                        } else {
                            None
                        }
                    }
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i += 1 + semi + 1;
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// ============================================================
// 纯逻辑：归属判据 / 路径比较
// ============================================================

fn normalize_abs_path(path: &str) -> String {
    let raw = path.trim().trim_matches('"');
    let candidate = std::path::Path::new(raw);
    let abs = std::path::absolute(candidate).unwrap_or_else(|_| candidate.to_path_buf());
    let mut text = abs.to_string_lossy().replace('/', "\\");
    // 去掉可能出现的扩展长度前缀，统一成普通路径再比较
    if let Some(rest) = text.strip_prefix("\\\\?\\UNC\\") {
        text = format!("\\\\{}", rest);
    } else if let Some(rest) = text.strip_prefix("\\\\?\\") {
        text = rest.to_string();
    }
    text.to_lowercase()
}

/// 路径比较（Windows 口径：绝对化 + 大小写不敏感 + 去引号）。
pub fn same_path(a: &str, b: &str) -> bool {
    normalize_abs_path(a) == normalize_abs_path(b)
}

/// 归属判据（与 PowerShell `Is-Mine` 同口径）。
///
/// 冻结态：比 Execute；源码态：Execute 通常是同一个 pythonw.exe，
/// 必须再比 Arguments 里的脚本路径。
pub fn is_owner_match(owner_exe: &str, owner_script: &str, command: &str, arguments: &str) -> bool {
    if command.is_empty() || !same_path(command, owner_exe) {
        return false;
    }
    if !owner_script.is_empty() && !arguments.to_lowercase().contains(&owner_script.to_lowercase()) {
        return false;
    }
    true
}

/// 接管判据（与 PowerShell `Test-CanTake` 同口径）。
///
/// 允许接管：本安装的任务，或旧 action 路径已不存在（升级后残留）。
/// 路径仍存在的别家任务不碰。
pub fn can_take(
    owner_exe: &str,
    owner_script: &str,
    command: &str,
    arguments: &str,
    path_exists: impl Fn(&str) -> bool,
) -> bool {
    if is_owner_match(owner_exe, owner_script, command, arguments) {
        return true;
    }
    let path = command.trim().trim_matches('"');
    if path.is_empty() {
        return true;
    }
    !path_exists(path)
}

fn real_path_exists(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

// ============================================================
// 纯逻辑：任务 XML 解析 / 触发器指纹 / 报告文本
// ============================================================

/// 触发器指纹：`(当日分钟, 星期集合)` 有序列表；星期空集 = 每天。
pub type TriggerFingerprint = Vec<(u32, Vec<u8>)>;

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return Some(0);
    }
    if h.len() < n.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| {
        h[i..i + n.len()]
            .iter()
            .zip(n)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
    })
}

/// 取 `<tag>...</tag>` 内容（大小写不敏感，只取第一段）。
fn tag_block_ci<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = find_ci(text, &open)? + open.len();
    let rel_end = find_ci(&text[start..], &close)?;
    Some(&text[start..start + rel_end])
}

/// 取所有 `<tag>...</tag>` 内容（大小写敏感，非嵌套）。
fn all_tag_blocks<'a>(text: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        let content_start = start + open.len();
        let Some(rel_end) = rest[content_start..].find(&close) else {
            break;
        };
        out.push(&rest[content_start..content_start + rel_end]);
        rest = &rest[content_start + rel_end + close.len()..];
    }
    out
}

/// 取带属性的元素 `<tag ...>...</tag>`（如 `<Actions Context="Author">`）。
fn element_with_attrs<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let prefix = format!("<{tag}");
    let mut rest = text;
    while let Some(start) = rest.find(&prefix) {
        let after_name = start + prefix.len();
        let first = rest[after_name..].chars().next()?;
        if first == '>' || first.is_whitespace() {
            let gt = rest[after_name..].find('>')?;
            let content_start = after_name + gt + 1;
            let close = format!("</{tag}>");
            let rel_end = rest[content_start..].find(&close)?;
            return Some(&rest[content_start..content_start + rel_end]);
        }
        rest = &rest[after_name..];
    }
    None
}

/// 从 XML 片段里取布尔标记；取不到返回 None。
pub fn xml_flag(block: &str, tag: &str) -> Option<bool> {
    let value = tag_block_ci(block, tag)?.trim();
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// 只取 `<Settings>…</Settings>`：`<Enabled>` 在触发器里也有，必须限定作用域。
pub fn settings_block(xml_text: &str) -> &str {
    tag_block_ci(xml_text, "Settings").unwrap_or("")
}

/// 从任务 XML 取 `(Command, Arguments)`。
pub fn task_definition(xml_text: &str) -> (String, String) {
    let actions = element_with_attrs(xml_text, "Actions").unwrap_or("");
    let command = tag_block_ci(actions, "Command")
        .map(|v| html_unescape(v.trim()))
        .unwrap_or_default();
    let arguments = tag_block_ci(actions, "Arguments")
        .map(|v| html_unescape(v.trim()))
        .unwrap_or_default();
    (command, arguments)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// `'2026-11-27T08:30:00'` → 510（当日分钟）；解析失败返回 None。
///
/// 注：Python 版对 `Z` 后缀会按 UTC 转本地时区；平台层当前只解析字段本身
/// （Task Scheduler 写入的 StartBoundary 都是本地时间、不带 Z）。
pub fn boundary_to_minutes(boundary: &str) -> Option<u32> {
    let text = boundary.trim();
    let text = text.strip_suffix('Z').unwrap_or(text);
    let bytes = text.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let digits_ok = |range: std::ops::Range<usize>| {
        bytes[range].iter().all(|b| b.is_ascii_digit())
    };
    if !digits_ok(0..4) || !digits_ok(5..7) || !digits_ok(8..10) || !digits_ok(11..13)
        || !digits_ok(14..16) || !digits_ok(17..19)
    {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    let month: u32 = text[5..7].parse().ok()?;
    let day: u32 = text[8..10].parse().ok()?;
    let hour: u32 = text[11..13].parse().ok()?;
    let minute: u32 = text[14..16].parse().ok()?;
    let second: u32 = text[17..19].parse().ok()?;
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    if day == 0 || day > days_in_month(year, month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(hour * 60 + minute)
}

/// 任务 XML 里全部触发器的 StartBoundary（本地当日分钟列表）。
pub fn boundary_minutes_all(xml_text: &str) -> Vec<u32> {
    all_tag_blocks(xml_text, "StartBoundary")
        .into_iter()
        .filter_map(boundary_to_minutes)
        .collect()
}

/// 配置侧触发器指纹：`[(当日分钟, 星期)]`，全 7 天归成空集。
pub fn slot_trigger_fingerprint(triggers: &[CalendarTrigger]) -> TriggerFingerprint {
    let mut out: TriggerFingerprint = triggers
        .iter()
        .map(|t| {
            (
                parse_hhmm(&t.time, (0, 0)),
                normalize_days(&t.days),
            )
        })
        .collect();
    out.sort();
    out
}

fn contains_self_closing_tag(content: &str, name: &str) -> bool {
    let mut rest = content;
    let open = format!("<{name}");
    while let Some(pos) = rest.find(&open) {
        let after = &rest[pos + open.len()..];
        let trimmed = after.trim_start();
        if trimmed.starts_with("/>") {
            return true;
        }
        rest = after;
    }
    false
}

/// 任务 XML 侧触发器指纹。
///
/// 一个 `<CalendarTrigger>` 里若有 `<DaysOfWeek>` 就是 Weekly，否则是 Daily（空集）。
/// 选满 7 天与“每天”等价，统一归成空集，避免每次启动都误判要重建。
pub fn xml_trigger_fingerprint(xml_text: &str) -> TriggerFingerprint {
    let mut out: TriggerFingerprint = Vec::new();
    for body in all_tag_blocks(xml_text, "CalendarTrigger") {
        let Some(boundary) = tag_block_ci(body, "StartBoundary") else {
            continue;
        };
        let Some(mins) = boundary_to_minutes(boundary.trim()) else {
            continue;
        };
        let mut days: Vec<u8> = Vec::new();
        if let Some(dw) = tag_block_ci(body, "DaysOfWeek") {
            for (idx, name) in WEEKDAY_NAMES_PS.iter().enumerate() {
                if contains_self_closing_tag(dw, name) {
                    days.push(idx as u8 + 1);
                }
            }
        }
        days = normalize_days(&days);
        out.push((mins, days));
    }
    out.sort();
    out
}

/// 指纹 → 人话，只用于不一致时的事件/状态文案。
pub fn fp_text(fp: &TriggerFingerprint) -> String {
    if fp.is_empty() {
        return "无触发器".to_string();
    }
    let mut parts = Vec::new();
    for (mins, days) in fp {
        let days_text = if days.is_empty() {
            "每天".to_string()
        } else {
            let labels: Vec<&str> = days
                .iter()
                .filter(|d| (1..=7).contains(*d))
                .map(|d| WEEKDAY_LABELS[(*d - 1) as usize])
                .collect();
            format!("周{}", labels.join(","))
        };
        parts.push(format!(
            "{:02}:{:02}({})",
            mins / 60,
            mins % 60,
            days_text
        ));
    }
    parts.join(" ")
}

/// 指纹列表 → `{分钟: 星期集合}`；"每天"给空集合。
pub fn days_by_min_from_fp(fp: &TriggerFingerprint) -> BTreeMap<u32, BTreeSet<u8>> {
    let mut out: BTreeMap<u32, BTreeSet<u8>> = BTreeMap::new();
    for (mins, days) in fp {
        let entry = out.entry(*mins).or_default();
        entry.extend(days.iter().copied());
    }
    out
}

/// 多触发器取「离现在最近的下一次」。
///
/// `days_by_min` 为空集合 = 每天；给了就按真实星期推算。
pub fn next_run_text(
    minutes_list: &[u32],
    today_weekday: u8,
    now_minute: u32,
    days_by_min: &BTreeMap<u32, BTreeSet<u8>>,
) -> String {
    if minutes_list.is_empty() {
        return String::new();
    }
    let today = today_weekday as i64;
    let now_min = now_minute as i64;
    let mut best: Option<(i64, u32)> = None;
    for m in minutes_list {
        let days = days_by_min.get(m);
        for delta in 0..8i64 {
            let wd = ((today - 1 + delta) % 7 + 1) as u8;
            if let Some(d) = days {
                if !d.is_empty() && !d.contains(&wd) {
                    continue;
                }
            }
            if delta == 0 && i64::from(*m) <= now_min {
                continue;
            }
            let candidate = (delta, *m);
            if best.is_none_or(|b| candidate < b) {
                best = Some(candidate);
            }
            break;
        }
    }
    let Some((delta, m)) = best else {
        return String::new();
    };
    let day = if delta == 0 {
        "今天".to_string()
    } else if delta == 1 {
        "明天".to_string()
    } else {
        let idx = ((today - 1 + delta) % 7) as usize;
        format!("周{}", WEEKDAY_LABELS[idx])
    };
    format!("{} {:02}:{:02}", day, m / 60, m % 60)
}

/// 档位任务一致性检查：一致返回空串，否则返回人话原因。
///
/// 对应 `schedule.task_match_reason`。
pub fn task_match_reason(xml_text: &str, expected_action: &TaskAction, triggers: &[CalendarTrigger]) -> String {
    if xml_text.is_empty() {
        return "任务未注册".to_string();
    }
    let (command, arguments) = task_definition(xml_text);
    if command.is_empty() {
        return "任务定义里没有 action".to_string();
    }
    if !same_path(&command, &expected_action.exe) {
        return format!("程序路径不一致（任务：{}，当前：{}）", command, expected_action.exe);
    }
    if arguments.trim() != expected_action.arguments.trim() {
        return format!("启动参数不一致（任务：{}，当前：{}）", arguments, expected_action.arguments);
    }
    let block = settings_block(xml_text);
    if xml_flag(block, "Enabled") == Some(false) {
        return "任务已被禁用".to_string();
    }
    if xml_flag(block, "StartWhenAvailable") == Some(false) {
        return "未开启「错过补跑」(StartWhenAvailable)".to_string();
    }
    let mut bounds = boundary_minutes_all(xml_text);
    bounds.sort_unstable();
    bounds.dedup();
    let mut wanted: Vec<u32> = triggers.iter().map(|t| parse_hhmm(&t.time, (0, 0))).collect();
    wanted.sort_unstable();
    wanted.dedup();
    if bounds != wanted {
        let have = if bounds.is_empty() {
            "无".to_string()
        } else {
            bounds.iter().map(|m| format_minutes(*m)).collect::<Vec<_>>().join(",")
        };
        let want = if wanted.is_empty() {
            "无".to_string()
        } else {
            wanted.iter().map(|m| format_minutes(*m)).collect::<Vec<_>>().join(",")
        };
        return format!("触发时间不一致（任务：{}，配置：{}）", have, want);
    }
    let have_fp = xml_trigger_fingerprint(xml_text);
    let want_fp = slot_trigger_fingerprint(triggers);
    if have_fp != want_fp {
        return format!(
            "触发星期不一致（任务：{}，配置：{}）",
            fp_text(&have_fp),
            fp_text(&want_fp)
        );
    }
    String::new()
}

fn tag_text_ci<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    tag_block_ci(text, tag).map(str::trim)
}

/// 快照/对账任务定义与期望差异；一致返回空串。
///
/// 对应 `snapshot_schedule._task_mismatch`：只比对影响执行结果/可靠性的字段。
pub fn snapshot_task_mismatch(
    xml_text: &str,
    expected_action: &TaskAction,
    expected_fp: &TriggerFingerprint,
) -> String {
    let (command, arguments) = task_definition(xml_text);
    if !same_path(&command, &expected_action.exe) {
        return "程序路径不一致".to_string();
    }
    if arguments.trim() != expected_action.arguments.trim() {
        return "启动参数不一致".to_string();
    }
    let block = settings_block(xml_text);
    // Task Scheduler 对默认值 true 的 Enabled 会省略节点，缺省即视为启用
    if xml_flag(block, "Enabled") == Some(false) {
        return "任务未启用".to_string();
    }
    if xml_flag(block, "StartWhenAvailable") != Some(true) {
        return "未开启「错过补跑」".to_string();
    }
    if xml_flag(block, "DisallowStartIfOnBatteries") != Some(false) {
        return "电池启动策略不一致".to_string();
    }
    if xml_flag(block, "StopIfGoingOnBatteries") != Some(false) {
        return "电池停止策略不一致".to_string();
    }
    let multiple = tag_text_ci(block, "MultipleInstancesPolicy").unwrap_or("");
    if !multiple.eq_ignore_ascii_case("ignorenew") {
        return "多实例策略不一致".to_string();
    }
    let limit = tag_text_ci(block, "ExecutionTimeLimit").unwrap_or("");
    if !limit.eq_ignore_ascii_case(SNAPSHOT_EXEC_LIMIT) {
        return "执行时限不一致".to_string();
    }
    let Some(restart) = tag_block_ci(block, "RestartOnFailure") else {
        return "未设置失败重试".to_string();
    };
    let interval = tag_text_ci(restart, "Interval").unwrap_or("");
    let count = tag_text_ci(restart, "Count").and_then(|v| v.parse::<u32>().ok());
    if !interval.eq_ignore_ascii_case(SNAPSHOT_RESTART_INTERVAL)
        || count != Some(SNAPSHOT_RESTART_COUNT)
    {
        return "失败重试设置不一致".to_string();
    }
    let have_fp = xml_trigger_fingerprint(xml_text);
    if &have_fp != expected_fp {
        return format!(
            "触发时间/星期不一致（任务：{}，配置：{}）",
            fp_text(&have_fp),
            fp_text(expected_fp)
        );
    }
    String::new()
}

// ============================================================
// 纯逻辑：报告解析（schedule_report / snapshot_schedule）
// ============================================================

/// 脚本输出的 `PRUNED=<任务名>` → 名单（保序去重）。
pub fn parse_pruned(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("PRUNED=") else {
            continue;
        };
        let name = rest.trim();
        if !name.is_empty() && !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    names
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

/// `TASK=名|上次|结果|下次|状态` → `{计划id: 状态}`；坏行跳过。
pub fn parse_status_output(text: &str) -> BTreeMap<String, SnapshotTaskStatus> {
    let mut out = BTreeMap::new();
    let prefix = format!("{TASK_SNAPSHOT_PREFIX}_");
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("TASK=") else {
            continue;
        };
        let parts: Vec<&str> = rest.split('|').collect();
        if parts.len() < 5 {
            continue;
        }
        let name = parts[0];
        let Some(id) = name.strip_prefix(&prefix) else {
            continue;
        };
        let Ok(code) = parts[2].trim().parse::<i64>() else {
            continue;
        };
        out.insert(
            id.to_string(),
            SnapshotTaskStatus {
                name: name.to_string(),
                last_run: if parts[1] == "NEVER" {
                    String::new()
                } else {
                    parts[1].to_string()
                },
                result: code,
                next_run: if parts[3] == "NONE" {
                    String::new()
                } else {
                    parts[3].to_string()
                },
                state: parts[4].to_string(),
            },
        );
    }
    out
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

/// 任务结果码文本 → 人话（`0x41303` = 从未运行）。
pub fn task_result_code_text(code_text: &str) -> String {
    let trimmed = code_text.trim();
    let Ok(n) = trimmed.parse::<i64>() else {
        return code_text.to_string();
    };
    match n {
        0 => "成功".to_string(),
        0x41303 => "从未运行".to_string(),
        0x41301 => "正在运行".to_string(),
        0x41302 => "被用户终止".to_string(),
        _ => format!("0x{:X}", (n as u64) & 0xFFFF_FFFF),
    }
}

/// 从 `register_tasks` 的 `TaskInfo=` 行取下次运行时间；没有返回空串。
pub fn task_info_next(out: &str) -> String {
    for line in out.lines() {
        let stripped = line.trim();
        let Some(rest) = stripped.strip_prefix("TaskInfo=") else {
            continue;
        };
        let bits: Vec<&str> = rest.split('|').collect();
        let next = bits.get(2).map(|v| v.trim()).unwrap_or("");
        if next.is_empty() || matches!(next, "NONE" | "MISSING" | "NEVER") {
            return String::new();
        }
        return next.to_string();
    }
    String::new()
}

fn runtime_fields(text: &str) -> (String, String, String, String) {
    for line in text.lines() {
        let stripped = line.trim();
        if let Some(rest) = stripped.strip_prefix("RUNTIME=") {
            let mut bits: Vec<String> = rest.split('|').map(str::to_string).collect();
            while bits.len() < 4 {
                bits.push(String::new());
            }
            bits.truncate(4);
            return (bits[0].clone(), bits[1].clone(), bits[2].clone(), bits[3].clone());
        }
    }
    (String::new(), String::new(), String::new(), String::new())
}

/// 界面任务状态结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSummary {
    /// ok / warn / error / loading
    pub state: String,
    pub title: String,
    pub next: String,
    pub detail: String,
}

/// 把任务状态 / 运行时间原始文本变成界面结论（对应 `schedule_report.task_summary`）。
pub fn task_summary(text: &str, slots_times: &[String], runtime: &str) -> TaskSummary {
    let mut by_name: BTreeMap<&str, &str> = BTreeMap::new();
    for line in text.lines() {
        let stripped = line.trim();
        if let Some((name, rest)) = stripped.split_once('=') {
            if name == TASK_SCHEDULE || name == TASK_CATCHUP {
                by_name.insert(name, rest);
            }
        }
    }
    let Some(sched) = by_name.get(TASK_SCHEDULE).copied() else {
        return TaskSummary {
            state: "error".to_string(),
            title: "任务计划：读不到状态".to_string(),
            next: String::new(),
            detail: "点「检测」重试；仍失败请用 --diag 排查".to_string(),
        };
    };
    if sched == "MISSING" {
        return TaskSummary {
            state: "warn".to_string(),
            title: "任务计划：未注册".to_string(),
            next: String::new(),
            detail: "打开「启用每日定时」开关即可注册".to_string(),
        };
    }
    let catch = by_name.get(TASK_CATCHUP).copied();
    let (last_run, last_code, rt_next, rt_state) = runtime_fields(runtime);
    let bits: Vec<&str> = sched.split('|').collect();
    let mut state = if bits[0] == "Ready" {
        "已启用".to_string()
    } else {
        bits[0].to_string()
    };
    if !rt_state.is_empty() {
        state = match rt_state.as_str() {
            "Ready" => "已启用".to_string(),
            "Running" => "运行中".to_string(),
            "Disabled" => "已禁用".to_string(),
            other => other.to_string(),
        };
    }
    let mut nxt = bits.get(1).map(|v| v.trim()).unwrap_or("").to_string();
    if !rt_next.is_empty() && !matches!(rt_next.as_str(), "NONE" | "MISSING") {
        nxt = rt_next;
    }
    let swa = if bits.iter().skip(2).any(|b| b.contains("True")) {
        "补跑已开"
    } else {
        "补跑未开"
    };
    let mut trig = "";
    for b in &bits {
        if let Some(rest) = b.strip_prefix("TRIG=") {
            trig = rest;
        }
    }
    let mut times: Vec<u32> = trig
        .split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()))
        .filter_map(|v| v.parse::<u32>().ok())
        .collect();
    times.sort_unstable();
    let extra: Vec<u32> = times
        .iter()
        .copied()
        .filter(|t| {
            let text = format_minutes(*t);
            !slots_times.iter().any(|s| s == &text)
        })
        .collect();
    let mut detail = format!(
        "{} 个触发点 · {} · 登录校准{}",
        if times.is_empty() { slots_times.len() } else { times.len() },
        swa,
        if catch.is_some_and(|c| c != "MISSING") {
            "已注册"
        } else {
            "未注册"
        }
    );
    if !extra.is_empty() {
        detail.push_str(&format!(" · {} 个触发点不在当前配置", extra.len()));
    }
    if !last_run.is_empty() {
        let last = if last_run == "NEVER" {
            "从未运行".to_string()
        } else {
            format!(
                "上次 {}（{}）",
                short_dt(&last_run),
                task_result_code_text(&last_code)
            )
        };
        detail.push_str(" · ");
        detail.push_str(&last);
    }
    TaskSummary {
        state: if state == "已启用" && swa == "补跑已开" {
            "ok".to_string()
        } else {
            "warn".to_string()
        },
        title: format!("任务计划：{state}"),
        next: if nxt.is_empty() {
            String::new()
        } else {
            format!("下次 {}", short_dt(&nxt))
        },
        detail,
    }
}

// ============================================================
// COM：任务记录与客户端
// ============================================================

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

    pub fn trigger_fingerprint(&self) -> TriggerFingerprint {
        xml_trigger_fingerprint(&self.xml)
    }

    pub fn start_when_available(&self) -> Option<bool> {
        xml_flag(settings_block(&self.xml), "StartWhenAvailable")
    }

    /// 触发器数量（日历 + 登录；本应用只会注册这两类）。
    pub fn trigger_count(&self) -> usize {
        self.xml.matches("<CalendarTrigger").count() + self.xml.matches("<LogonTrigger").count()
    }
}

fn is_not_found_error(err: &windows::core::Error) -> bool {
    (err.code().0 as u32) == 0x8007_0002
}

fn ole_date_to_string(value: f64) -> Option<String> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let mut st = windows::Win32::Foundation::SYSTEMTIME::default();
    let ok = unsafe { VariantTimeToSystemTime(value, &mut st) };
    if ok == 0 || st.wYear < 2000 {
        return None;
    }
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute
    ))
}

fn state_name(state: TASK_STATE) -> &'static str {
    match state {
        windows::Win32::System::TaskScheduler::TASK_STATE_DISABLED => "Disabled",
        windows::Win32::System::TaskScheduler::TASK_STATE_QUEUED => "Queued",
        windows::Win32::System::TaskScheduler::TASK_STATE_READY => "Ready",
        windows::Win32::System::TaskScheduler::TASK_STATE_RUNNING => "Running",
        _ => "Unknown",
    }
}

fn record_from_task(task: &IRegisteredTask) -> Result<TaskRecord, TaskError> {
    let (name, path, xml, state, enabled, last_run_time, last_result, next_run_time) = unsafe {
        let name = bstr_text(&task.Name().map_err(|e| com_err("读取任务名", e))?);
        let path = bstr_text(&task.Path().map_err(|e| com_err("读取任务路径", e))?);
        let xml = task
            .Xml()
            .map(|v| bstr_text(&v))
            .map_err(|e| com_err("读取任务 XML", e))?;
        let state = task
            .State()
            .map(state_name)
            .unwrap_or("Unknown")
            .to_string();
        let enabled = task.Enabled().map(|v| v.0 != 0).unwrap_or(true);
        let last_run_time = task.LastRunTime().ok().and_then(ole_date_to_string);
        let last_result = task.LastTaskResult().map(|v| v as u32).unwrap_or(0);
        let next_run_time = task.NextRunTime().ok().and_then(ole_date_to_string);
        (name, path, xml, state, enabled, last_run_time, last_result, next_run_time)
    };
    Ok(TaskRecord {
        name,
        path,
        xml,
        state,
        enabled,
        last_run_time,
        last_result,
        next_run_time,
    })
}

fn create_service() -> Result<ITaskService, TaskError> {
    init_mta().map_err(|e| com_err("初始化 COM", e))?;
    let service: ITaskService = unsafe {
        CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| com_err("创建任务计划 COM 服务", e))?
    };
    let empty = VARIANT::default();
    unsafe {
        service
            .Connect(&empty, &empty, &empty, &empty)
            .map_err(|e| com_err("连接任务计划服务", e))?;
    }
    Ok(service)
}

fn root_folder(service: &ITaskService) -> Result<ITaskFolder, TaskError> {
    unsafe {
        service
            .GetFolder(&BSTR::from("\\"))
            .map_err(|e| com_err("打开任务计划根目录", e))
    }
}

fn i32_variant(value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    unsafe {
        let slot: &mut windows::Win32::System::Variant::VARIANT_0 = &mut variant.Anonymous;
        let inner: &mut windows::Win32::System::Variant::VARIANT_0_0 = &mut slot.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = value;
    }
    variant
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

/// 登录补跑任务的注册/清理结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatchUpOutcome {
    /// 已注册或原地更新成功。
    Ok,
    /// 关闭补跑时清理了残留任务。
    DisabledRemoved,
    /// 关闭补跑时本来就没有本安装的任务。
    DisabledNoop,
    /// 别家安装的任务，未接管（开启时）/未删除（关闭时）。
    SkippedForeign,
    /// 注册/更新失败（不影响主任务）。
    Failed(String),
}

/// 档位族注册报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRegisterReport {
    pub main: UpsertOutcome,
    pub catchup: CatchUpOutcome,
    pub legacy_removed: Vec<String>,
    /// 回读的主任务（若存在且可读）。
    pub task: Option<TaskRecord>,
    /// 回读的登录补跑任务。
    pub catchup_task: Option<TaskRecord>,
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

    pub fn schedule_name(&self) -> String {
        self.prefixed(TASK_SCHEDULE)
    }

    pub fn catchup_name(&self) -> String {
        self.prefixed(TASK_CATCHUP)
    }

    /// 快照任务名：`<prefix>MonitorBrightness_Snapshot_<计划id>`。
    pub fn snapshot_name(&self, schedule_id: &str) -> String {
        self.prefixed(&format!("{TASK_SNAPSHOT_PREFIX}_{schedule_id}"))
    }

    pub fn selfcheck_name(&self) -> String {
        self.prefixed(TASK_SELF_CHECK)
    }

    /// 历史遗留任务名（Day / Night）。
    pub fn legacy_names(&self) -> Vec<String> {
        LEGACY_TASKS.iter().map(|n| self.prefixed(n)).collect()
    }

    /// 档位族关注的全部任务名：主任务 + 登录补跑 + 历史遗留。
    pub fn schedule_watch_names(&self) -> Vec<String> {
        let mut names = vec![self.schedule_name(), self.catchup_name()];
        names.extend(self.legacy_names());
        names
    }

    fn current_username() -> Option<String> {
        std::env::var("USERNAME")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                std::env::var("USERDOMAIN")
                    .ok()
                    .zip(std::env::var("USERNAME").ok())
                    .map(|(d, u)| format!("{d}\\{u}"))
            })
    }

    /// 档位主任务定义。
    pub fn schedule_definition(&self, triggers: &[CalendarTrigger]) -> TaskDefinitionSpec {
        TaskDefinitionSpec {
            name: self.schedule_name(),
            description: format!(
                "MonitorBrightness · {} 个时间段（到点切换亮度）",
                triggers.len()
            ),
            action: schedule_action(&self.owner),
            calendar_triggers: triggers.to_vec(),
            logon_trigger: None,
            settings: TaskSettingsSpec::schedule_default(),
        }
    }

    /// 登录补跑任务定义（登录触发 + PT30S 延迟）。
    pub fn catchup_definition(&self) -> TaskDefinitionSpec {
        TaskDefinitionSpec {
            name: self.catchup_name(),
            description: "MonitorBrightness: 登录后按当前时间校准亮度（补上错过的切换点）".to_string(),
            action: schedule_action(&self.owner),
            calendar_triggers: Vec::new(),
            logon_trigger: Some(LogonTrigger::catch_up(Self::current_username())),
            settings: TaskSettingsSpec::schedule_default(),
        }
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

    fn build_com_definition(
        service: &ITaskService,
        def: &TaskDefinitionSpec,
    ) -> Result<ITaskDefinition, TaskError> {
        let anchor_date = local_date_string();
        unsafe {
            let com_def = service
                .NewTask(0)
                .map_err(|e| com_err("创建任务定义", e))?;
            if let Ok(info) = com_def.RegistrationInfo() {
                if let Err(err) = info.SetDescription(&BSTR::from(def.description.as_str())) {
                    return Err(com_err("设置任务描述", err));
                }
            }
            let settings = com_def
                .Settings()
                .map_err(|e| com_err("读取任务设置对象", e))?;
            settings
                .SetEnabled(variant_bool(def.settings.enabled))
                .map_err(|e| com_err("设置任务启用状态", e))?;
            settings
                .SetStartWhenAvailable(variant_bool(def.settings.start_when_available))
                .map_err(|e| com_err("设置错过补跑", e))?;
            settings
                .SetDisallowStartIfOnBatteries(variant_bool(!def.settings.allow_start_if_on_batteries))
                .map_err(|e| com_err("设置电池启动策略", e))?;
            settings
                .SetStopIfGoingOnBatteries(variant_bool(def.settings.stop_if_going_on_batteries))
                .map_err(|e| com_err("设置电池停止策略", e))?;
            settings
                .SetMultipleInstances(if def.settings.multiple_instances_ignore_new {
                    TASK_INSTANCES_IGNORE_NEW
                } else {
                    TASK_INSTANCES_PARALLEL
                })
                .map_err(|e| com_err("设置多实例策略", e))?;
            settings
                .SetExecutionTimeLimit(&BSTR::from(def.settings.execution_time_limit().as_str()))
                .map_err(|e| com_err("设置执行时限", e))?;
            if def.settings.restart_count > 0 {
                settings
                    .SetRestartCount(def.settings.restart_count as i32)
                    .map_err(|e| com_err("设置失败重试次数", e))?;
                settings
                    .SetRestartInterval(&BSTR::from(def.settings.restart_interval().as_str()))
                    .map_err(|e| com_err("设置失败重试间隔", e))?;
            }

            let triggers = com_def
                .Triggers()
                .map_err(|e| com_err("读取触发器集合", e))?;
            for spec in &def.calendar_triggers {
                let days = spec.normalized_days();
                let trigger = if days.is_empty() {
                    let trigger = triggers
                        .Create(TASK_TRIGGER_DAILY)
                        .map_err(|e| com_err("创建每日触发器", e))?;
                    let daily: IDailyTrigger = trigger.cast().map_err(|e| com_err("转换每日触发器", e))?;
                    daily
                        .SetDaysInterval(1)
                        .map_err(|e| com_err("设置每日间隔", e))?;
                    trigger
                } else {
                    let trigger = triggers
                        .Create(TASK_TRIGGER_WEEKLY)
                        .map_err(|e| com_err("创建每周触发器", e))?;
                    let weekly: IWeeklyTrigger = trigger.cast().map_err(|e| com_err("转换每周触发器", e))?;
                    weekly
                        .SetWeeksInterval(1)
                        .map_err(|e| com_err("设置周间隔", e))?;
                    weekly
                        .SetDaysOfWeek(days_bitmask(&days))
                        .map_err(|e| com_err("设置星期", e))?;
                    trigger
                };
                trigger
                    .SetStartBoundary(&BSTR::from(spec.start_boundary(&anchor_date).as_str()))
                    .map_err(|e| com_err("设置触发器开始时间", e))?;
                trigger
                    .SetEnabled(VARIANT_TRUE)
                    .map_err(|e| com_err("启用触发器", e))?;
            }
            if let Some(logon) = &def.logon_trigger {
                let trigger = triggers
                    .Create(TASK_TRIGGER_LOGON)
                    .map_err(|e| com_err("创建登录触发器", e))?;
                let logon_iface: ILogonTrigger = trigger.cast().map_err(|e| com_err("转换登录触发器", e))?;
                if let Some(delay) = &logon.delay {
                    if !delay.is_empty() {
                        logon_iface
                            .SetDelay(&BSTR::from(delay.as_str()))
                            .map_err(|e| com_err("设置登录延迟", e))?;
                    }
                }
                if let Some(user) = &logon.user {
                    if !user.is_empty() {
                        logon_iface
                            .SetUserId(&BSTR::from(user.as_str()))
                            .map_err(|e| com_err("设置登录用户", e))?;
                    }
                }
                trigger
                    .SetEnabled(VARIANT_TRUE)
                    .map_err(|e| com_err("启用登录触发器", e))?;
            }

            let actions = com_def
                .Actions()
                .map_err(|e| com_err("读取动作集合", e))?;
            let action = actions
                .Create(TASK_ACTION_EXEC)
                .map_err(|e| com_err("创建执行动作", e))?;
            let exec: IExecAction = action.cast().map_err(|e| com_err("转换执行动作", e))?;
            exec.SetPath(&BSTR::from(def.action.exe.as_str()))
                .map_err(|e| com_err("设置执行程序", e))?;
            exec.SetArguments(&BSTR::from(def.action.arguments.as_str()))
                .map_err(|e| com_err("设置执行参数", e))?;

            let principal = com_def
                .Principal()
                .map_err(|e| com_err("读取任务主体", e))?;
            principal
                .SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)
                .map_err(|e| com_err("设置登录类型", e))?;
            principal
                .SetRunLevel(TASK_RUNLEVEL_LUA)
                .map_err(|e| com_err("设置运行级别", e))?;
            Ok(com_def)
        }
    }

    fn register_com(&self, def: &TaskDefinitionSpec, flags: i32) -> Result<(), TaskError> {
        let service = create_service()?;
        let folder = root_folder(&service)?;
        let com_def = Self::build_com_definition(&service, def)?;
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

    fn remove_takeable_tasks(&self, names: &[String]) -> Result<Vec<String>, TaskError> {
        let mut removed = Vec::new();
        for name in names {
            let Some(record) = self.get_task(name)? else {
                continue;
            };
            let (command, arguments) = record.command_and_arguments();
            if !can_take(
                &self.owner.exe,
                &self.owner.script,
                &command,
                &arguments,
                real_path_exists,
            ) {
                continue;
            }
            self.delete_task(name)?;
            removed.push(name.clone());
        }
        Ok(removed)
    }

    /// 注册/更新档位主任务与登录补跑任务（对应 `schedule.register_tasks`）。
    pub fn register_schedule(
        &self,
        triggers: &[CalendarTrigger],
        catch_up_on_logon: bool,
    ) -> Result<ScheduleRegisterReport, TaskError> {
        // 1) 清理历史遗留任务（只在归属/接管校验通过时）
        let legacy_removed = self.remove_takeable_tasks(&self.legacy_names())?;

        // 2) 主任务：原地更新优先，失败回退删后建
        let main_def = self.schedule_definition(triggers);
        let main = self.register_task(&main_def)?;

        // 3) 登录补跑：独立处理，失败不影响主任务；别家任务不接管
        let catchup_name = self.catchup_name();
        let catchup = if catch_up_on_logon {
            match self.register_task(&self.catchup_definition()) {
                Ok(UpsertOutcome::New | UpsertOutcome::Updated | UpsertOutcome::Fallback(_)) => {
                    CatchUpOutcome::Ok
                }
                Ok(UpsertOutcome::SkippedForeign) => CatchUpOutcome::SkippedForeign,
                Err(err) => CatchUpOutcome::Failed(err.to_string()),
            }
        } else {
            match self.get_task(&catchup_name)? {
                Some(record) => {
                    let (command, arguments) = record.command_and_arguments();
                    if can_take(
                        &self.owner.exe,
                        &self.owner.script,
                        &command,
                        &arguments,
                        real_path_exists,
                    ) {
                        self.delete_task(&catchup_name)?;
                        CatchUpOutcome::DisabledRemoved
                    } else {
                        CatchUpOutcome::SkippedForeign
                    }
                }
                None => CatchUpOutcome::DisabledNoop,
            }
        };

        let task = self.get_task(&self.schedule_name())?;
        let catchup_task = self.get_task(&catchup_name)?;
        Ok(ScheduleRegisterReport {
            main,
            catchup,
            legacy_removed,
            task,
            catchup_task,
        })
    }

    /// 归属受限地清理档位族任务（主任务 + 登录补跑 + 历史遗留）。
    pub fn unregister_schedule(&self) -> Result<Vec<String>, TaskError> {
        self.remove_takeable_tasks(&self.schedule_watch_names())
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
                message: "还没有定时计划，启动不做任何改动".to_string(),
                report: None,
            });
        }
        if !enabled {
            return Ok(SyncResult {
                ok: true,
                wrote: false,
                message: format!("定时恢复未启用（已有 {} 条计划），启动不做任何改动", plans.len()),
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

    /// 返回一行 `RUNTIME=上次运行|上次结果|下次运行|状态`；任务不存在返回 `RUNTIME=MISSING`。
    pub fn query_task_runtime(&self, name: &str) -> Result<String, TaskError> {
        match self.get_task(name)? {
            None => Ok("RUNTIME=MISSING".to_string()),
            Some(record) => Ok(format!(
                "RUNTIME={}|{}|{}|{}",
                record.last_run_time.as_deref().unwrap_or("NEVER"),
                record.last_result,
                record.next_run_time.as_deref().unwrap_or("NONE"),
                record.state
            )),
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
