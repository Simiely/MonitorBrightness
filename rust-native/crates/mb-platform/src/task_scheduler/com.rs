//! Task Scheduler COM 低层封装：连接服务、读取任务记录、按定义创建 COM 任务。

use windows::core::{init_mta, BSTR, Interface};
use windows::Win32::Foundation::{VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::TaskScheduler::{
    IDailyTrigger, IExecAction, ILogonTrigger, IRegisteredTask, ITaskDefinition, ITaskFolder,
    ITaskService, ITaskSettings, ITrigger, ITriggerCollection, IWeeklyTrigger,
    TaskScheduler, TASK_ACTION_EXEC, TASK_INSTANCES_IGNORE_NEW, TASK_INSTANCES_PARALLEL,
    TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_LUA, TASK_STATE, TASK_TRIGGER_DAILY,
    TASK_TRIGGER_LOGON, TASK_TRIGGER_WEEKLY,
};
use windows::Win32::System::Variant::{VariantTimeToSystemTime, VARIANT, VT_I4};

use super::{
    bstr_text, com_err, days_bitmask, CalendarTrigger, LogonTrigger, TaskAction,
    TaskDefinitionSpec, TaskError, TaskRecord, TaskSettingsSpec,
};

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

pub(super) fn is_not_found_error(err: &windows::core::Error) -> bool {
    (err.code().0 as u32) == 0x8007_0002
}

pub(super) fn ole_date_to_string(value: f64) -> Option<String> {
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

pub(super) fn state_name(state: TASK_STATE) -> &'static str {
    match state {
        windows::Win32::System::TaskScheduler::TASK_STATE_DISABLED => "Disabled",
        windows::Win32::System::TaskScheduler::TASK_STATE_QUEUED => "Queued",
        windows::Win32::System::TaskScheduler::TASK_STATE_READY => "Ready",
        windows::Win32::System::TaskScheduler::TASK_STATE_RUNNING => "Running",
        _ => "Unknown",
    }
}

pub(super) fn record_from_task(task: &IRegisteredTask) -> Result<TaskRecord, TaskError> {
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

pub(super) fn create_service() -> Result<ITaskService, TaskError> {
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

pub(super) fn root_folder(service: &ITaskService) -> Result<ITaskFolder, TaskError> {
    unsafe {
        service
            .GetFolder(&BSTR::from("\\"))
            .map_err(|e| com_err("打开任务计划根目录", e))
    }
}

pub(super) fn i32_variant(value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    unsafe {
        let slot: &mut windows::Win32::System::Variant::VARIANT_0 = &mut variant.Anonymous;
        let inner: &mut windows::Win32::System::Variant::VARIANT_0_0 = &mut slot.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = value;
    }
    variant
}


/// 按定义创建 COM 任务对象（未注册）。
pub(super) fn build_com_definition(
    service: &ITaskService,
    def: &TaskDefinitionSpec,
) -> Result<ITaskDefinition, TaskError> {
    unsafe {
        let com_def = service
            .NewTask(0)
            .map_err(|e| com_err("创建任务定义", e))?;
        describe_task(&com_def, &def.description)?;
        let settings = com_def
            .Settings()
            .map_err(|e| com_err("读取任务设置对象", e))?;
        configure_settings(&settings, &def.settings)?;
        configure_triggers(&com_def, def)?;
        configure_actions_and_principal(&com_def, &def.action)?;
        Ok(com_def)
    }
}

fn describe_task(com_def: &ITaskDefinition, description: &str) -> Result<(), TaskError> {
    unsafe {
        if let Ok(info) = com_def.RegistrationInfo() {
            info.SetDescription(&BSTR::from(description))
                .map_err(|e| com_err("设置任务描述", e))?;
        }
    }
    Ok(())
}

fn configure_settings(settings: &ITaskSettings, s: &TaskSettingsSpec) -> Result<(), TaskError> {
    unsafe {
        settings
            .SetEnabled(variant_bool(s.enabled))
            .map_err(|e| com_err("设置任务启用状态", e))?;
        settings
            .SetStartWhenAvailable(variant_bool(s.start_when_available))
            .map_err(|e| com_err("设置错过补跑", e))?;
        settings
            .SetDisallowStartIfOnBatteries(variant_bool(!s.allow_start_if_on_batteries))
            .map_err(|e| com_err("设置电池启动策略", e))?;
        settings
            .SetStopIfGoingOnBatteries(variant_bool(s.stop_if_going_on_batteries))
            .map_err(|e| com_err("设置电池停止策略", e))?;
        let multiple = if s.multiple_instances_ignore_new {
            TASK_INSTANCES_IGNORE_NEW
        } else {
            TASK_INSTANCES_PARALLEL
        };
        settings
            .SetMultipleInstances(multiple)
            .map_err(|e| com_err("设置多实例策略", e))?;
        settings
            .SetExecutionTimeLimit(&BSTR::from(s.execution_time_limit()))
            .map_err(|e| com_err("设置执行时限", e))?;
        if s.restart_count > 0 {
            settings
                .SetRestartCount(s.restart_count as i32)
                .map_err(|e| com_err("设置失败重试次数", e))?;
            settings
                .SetRestartInterval(&BSTR::from(s.restart_interval()))
                .map_err(|e| com_err("设置失败重试间隔", e))?;
        }
    }
    Ok(())
}

fn configure_triggers(com_def: &ITaskDefinition, def: &TaskDefinitionSpec) -> Result<(), TaskError> {
    unsafe {
        let triggers = com_def
            .Triggers()
            .map_err(|e| com_err("读取触发器集合", e))?;
        for spec in &def.calendar_triggers {
            add_calendar_trigger(&triggers, spec)?;
        }
        if let Some(logon) = &def.logon_trigger {
            add_logon_trigger(&triggers, logon)?;
        }
    }
    Ok(())
}

fn add_calendar_trigger(
    triggers: &ITriggerCollection,
    spec: &CalendarTrigger,
) -> Result<(), TaskError> {
    unsafe {
        let days = spec.normalized_days();
        let trigger: ITrigger = if days.is_empty() {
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
        let anchor_date = local_date_string();
        trigger
            .SetStartBoundary(&BSTR::from(spec.start_boundary(&anchor_date)))
            .map_err(|e| com_err("设置触发器开始时间", e))?;
        trigger
            .SetEnabled(VARIANT_TRUE)
            .map_err(|e| com_err("启用触发器", e))?;
    }
    Ok(())
}

fn add_logon_trigger(triggers: &ITriggerCollection, logon: &LogonTrigger) -> Result<(), TaskError> {
    unsafe {
        let trigger = triggers
            .Create(TASK_TRIGGER_LOGON)
            .map_err(|e| com_err("创建登录触发器", e))?;
        let logon_iface: ILogonTrigger = trigger
            .cast()
            .map_err(|e| com_err("转换登录触发器", e))?;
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
    Ok(())
}

fn configure_actions_and_principal(
    com_def: &ITaskDefinition,
    action: &TaskAction,
) -> Result<(), TaskError> {
    unsafe {
        let actions = com_def
            .Actions()
            .map_err(|e| com_err("读取动作集合", e))?;
        let act = actions
            .Create(TASK_ACTION_EXEC)
            .map_err(|e| com_err("创建执行动作", e))?;
        let exec: IExecAction = act.cast().map_err(|e| com_err("转换执行动作", e))?;
        exec.SetPath(&BSTR::from(action.exe.as_str()))
            .map_err(|e| com_err("设置执行程序", e))?;
        exec.SetArguments(&BSTR::from(action.arguments.as_str()))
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
    }
    Ok(())
}
