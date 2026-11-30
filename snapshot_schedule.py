# -*- coding: utf-8 -*-
"""快照任务的 Windows 计划任务注册/清理。

v2.05.1 起**一条快照一个计划任务**：`MonitorBrightness_Snapshot_<id>`，
action 参数带 `--apply-snapshot-schedule <id>`。这样做是为了消掉两个老问题
（走查 K-01/K-02）：
  - 同分钟多个快照：以前一个任务挂多条触发器，到点后程序按 HH:MM 反查，
    只会命中配置里第一个 —— 第二条永远不执行；
  - 睡眠错过触发点：`StartWhenAvailable` 补跑时已经不是原 HH:MM，
    按分钟反查必然落空。
带 id 之后，"哪条任务该跑"由 Windows 自己指定，不再需要猜。

旧单任务 `MonitorBrightness_Snapshot`（v2.05.0 及更早）在每次注册时清掉。
"""
import os
import sys
from datetime import datetime, timedelta

from domain.timeutil import parse_hhmm
from schedule import (
    TASK_CATCHUP, TASK_SCHEDULE, _LEGACY_TASKS, _ps, _ps_quote, _ps_script,
    _ps_trigger_expr,
)

TASK_PREFIX = "MonitorBrightness_Snapshot"
TASK_SNAPSHOT = TASK_PREFIX          # v2.05.0 的单任务名：只用于清理，不再创建


def task_name(schedule):
    """计划 → Windows 任务名（id 由 core.config 保证是 8 位十六进制）。"""
    return "%s_%s" % (TASK_PREFIX, schedule.get("id"))


def _template_name(cfg, schedule):
    """计划引用的模板名；缺了就写占位，注册脚本不能因为名字缺失而失败。"""
    tid = str(schedule.get("template") or "")
    for t in cfg.get("snapshot_templates") or []:
        if str(t.get("id") or "") == tid:
            return str(t.get("name") or "布局模板")
    return "布局模板"


def _action_arg(task_id=None):
    """计划任务的执行命令；每个任务一条 action，参数里带自己的 id。"""
    arg = "--apply-snapshot-schedule"
    if task_id:
        arg += " " + str(task_id)
    if getattr(sys, "frozen", False):
        return sys.executable, arg
    root = os.path.dirname(os.path.abspath(__file__))
    script = os.path.join(root, "monitor_brightness.py")
    pyw = os.path.join(os.path.dirname(sys.executable), "pythonw.exe")
    runner = pyw if os.path.exists(pyw) else sys.executable
    return runner, '"%s" %s' % (script, arg)


def _settings_line():
    return ("$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable "
            "-AllowStartIfOnBatteries -DontStopIfGoingOnBatteries "
            "-MultipleInstances IgnoreNew "
            "-ExecutionTimeLimit (New-TimeSpan -Minutes 10)")


def build_register_script(cfg):
    tasks = [s for s in (cfg.get("snapshot_schedules") or []) if s.get("id")]
    exe, _arg = _action_arg()
    keep = [task_name(s) for s in tasks]
    lines = [
        "$ErrorActionPreference = 'Stop'",
        _settings_line(),
        # 1) 清历史：v2.05.0 的单任务 + 旧档位任务 + 已删除/改 id 的快照子任务
        "foreach ($n in @(%s)) { Unregister-ScheduledTask -TaskName $n "
        "-Confirm:$false -ErrorAction SilentlyContinue }"
        % ", ".join(_ps_quote(x) for x in
                    (TASK_SNAPSHOT, TASK_SCHEDULE, TASK_CATCHUP) + tuple(_LEGACY_TASKS)),
        "$keep = @(%s)" % ", ".join(_ps_quote(x) for x in keep),
        "Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object { "
        "$_.TaskName -like '%s_*' -and $keep -notcontains $_.TaskName } | "
        "Unregister-ScheduledTask -Confirm:$false -ErrorAction SilentlyContinue"
        % TASK_PREFIX,
        # 2) 逐条注册/原地更新（Set 保留上次运行记录）
    ]
    for i, t in enumerate(tasks):
        _exe, arg = _action_arg(t["id"])
        name = task_name(t)
        lines += [
            "$a%d = New-ScheduledTaskAction -Execute %s -Argument %s"
            % (i, _ps_quote(exe), _ps_quote(arg)),
            "$t%d = %s" % (i, _ps_trigger_expr(t)),
            "$old%d = Get-ScheduledTask -TaskName %s -ErrorAction SilentlyContinue"
            % (i, _ps_quote(name)),
            "if ($old%d) {" % i,
            "  Set-ScheduledTask -TaskName %s -Action $a%d -Trigger $t%d "
            "-Settings $settings -ErrorAction Stop | Out-Null" % (_ps_quote(name), i, i),
            "} else {",
            "  Register-ScheduledTask -TaskName %s -Action $a%d -Trigger $t%d "
            "-Settings $settings -Description %s | Out-Null"
            % (_ps_quote(name), i, i,
               _ps_quote("MonitorBrightness 布局：%s" % _template_name(cfg, t))),
            "}",
        ]
    lines += [
        "$n = @(Get-ScheduledTask -ErrorAction SilentlyContinue | "
        "Where-Object { $_.TaskName -like '%s_*' }).Count" % TASK_PREFIX,
        "Write-Output ('TASKS=' + $n)",
        "Write-Output 'REGISTER_OK'",
    ]
    return _ps_script(lines)


def build_unregister_script():
    return _ps_script([
        "$ErrorActionPreference = 'SilentlyContinue'",
        "foreach ($n in @(%s)) { Unregister-ScheduledTask -TaskName $n "
        "-Confirm:$false -ErrorAction SilentlyContinue }"
        % ", ".join(_ps_quote(x) for x in
                    tuple(_LEGACY_TASKS) + (TASK_SCHEDULE, TASK_CATCHUP)),
        "Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object { "
        "$_.TaskName -like '%s*' } | Unregister-ScheduledTask "
        "-Confirm:$false -ErrorAction SilentlyContinue" % TASK_PREFIX,
        "Write-Output 'UNREGISTER_OK'",
    ])


def register_snapshot_tasks(cfg):
    ok, out = _ps(build_register_script(cfg))
    return ok == 0 and "REGISTER_OK" in out, out


def unregister_snapshot_tasks():
    ok, out = _ps(build_unregister_script())
    return ok == 0 and "UNREGISTER_OK" in out, out


def ensure_snapshot_tasks(cfg):
    """对齐：未启用/没有计划 → 全部注销；否则按当前配置逐条注册。"""
    tasks = [s for s in (cfg.get("snapshot_schedules") or []) if s.get("id")]
    if not cfg.get("enabled") or not tasks:
        ok, out = unregister_snapshot_tasks()
        return ok, ("快照任务未启用，已清理旧任务" if ok else
                    "清理任务失败：%s" % (out or "")[-200:])
    return register_snapshot_tasks(cfg)


def _next_trigger(tasks, now=None):
    """最近的 (任务, 触发时间)：按 days + HH:MM 往后找 8 天。纯函数，便于测试。"""
    now = now or datetime.now()
    best = None
    for t in tasks:
        hh, mm = divmod(parse_hhmm(t.get("time"), (0, 0)), 60)
        days = t.get("days") or []
        for delta in range(8):
            day = now + timedelta(days=delta)
            if days and day.isoweekday() not in days:
                continue
            when = day.replace(hour=hh, minute=mm, second=0, microsecond=0)
            if when < now:
                continue
            if best is None or when < best[1]:
                best = (t, when)
            break
    return best


def task_status_text(cfg, now=None):
    tasks = [s for s in (cfg.get("snapshot_schedules") or []) if s.get("id")]
    if not cfg.get("enabled"):
        return "快照任务未启用"
    if not tasks:
        return "还没有计划"
    nxt = _next_trigger(tasks, now)
    if nxt is None:
        return "已启用 %d 个计划，暂无下次触发" % len(tasks)
    task, when = nxt
    return "已启用 %d 个计划，下次触发 %s（%s）" % (
        len(tasks), when.strftime("%m-%d %H:%M"), _template_name(cfg, task))
