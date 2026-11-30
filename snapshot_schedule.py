# -*- coding: utf-8 -*-
"""快照任务的 Windows 计划任务注册/清理。

与旧 schedule.py 分开：旧任务名全部注销，只保留一个
`MonitorBrightness_Snapshot`，触发器来自 cfg["snapshot_tasks"]。
"""
import os
import sys

from schedule import (
    TASK_CATCHUP, TASK_SCHEDULE, _LEGACY_TASKS, _ps, _ps_quote, _ps_script,
    _ps_trigger_line,
)

TASK_SNAPSHOT = "MonitorBrightness_Snapshot"


def _action_arg():
    """源码模式必须指向 monitor_brightness.py，不能复用旧 schedule.py 的 task_target。"""
    if getattr(sys, "frozen", False):
        return sys.executable, "--apply-snapshot-schedule"
    root = os.path.dirname(os.path.abspath(__file__))
    script = os.path.join(root, "monitor_brightness.py")
    pyw = os.path.join(os.path.dirname(sys.executable), "pythonw.exe")
    runner = pyw if os.path.exists(pyw) else sys.executable
    return runner, '"%s" --apply-snapshot-schedule' % script


def build_register_script(cfg):
    exe, arg = _action_arg()
    tasks = cfg.get("snapshot_tasks") or []
    lines = [
        "$ErrorActionPreference = 'Stop'",
        "$action = New-ScheduledTaskAction -Execute %s -Argument %s"
        % (_ps_quote(exe), _ps_quote(arg)),
        "$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable "
        "-AllowStartIfOnBatteries -DontStopIfGoingOnBatteries "
        "-MultipleInstances IgnoreNew -ExecutionTimeLimit (New-TimeSpan -Minutes 10)",
        "foreach ($n in @(%s)) { Unregister-ScheduledTask -TaskName $n "
        "-Confirm:$false -ErrorAction SilentlyContinue }"
        % ", ".join(_ps_quote(x) for x in
                    (TASK_SCHEDULE, TASK_CATCHUP) + tuple(_LEGACY_TASKS)),
        "$triggers = @(",
    ]
    for t in tasks:
        lines.append(_ps_trigger_line(t))
    lines += [
        ")",
        "$old = Get-ScheduledTask -TaskName '%s' -ErrorAction SilentlyContinue" % TASK_SNAPSHOT,
        "if ($old) {",
        "  Set-ScheduledTask -TaskName '%s' -Action $action -Trigger $triggers "
        "-Settings $settings -Description %s -ErrorAction Stop | Out-Null"
        % (TASK_SNAPSHOT, _ps_quote("MonitorBrightness: %d 个快照任务" % len(tasks))),
        "} else {",
        "  Register-ScheduledTask -TaskName '%s' -Action $action -Trigger $triggers "
        "-Settings $settings -Description %s | Out-Null"
        % (TASK_SNAPSHOT, _ps_quote("MonitorBrightness: %d 个快照任务" % len(tasks))),
        "}",
        "$t = Get-ScheduledTask -TaskName '%s'" % TASK_SNAPSHOT,
        "Write-Output ('Triggers=' + $t.Triggers.Count)",
        "Write-Output 'REGISTER_OK'",
    ]
    return _ps_script(lines)


def build_unregister_script():
    names = (TASK_SNAPSHOT, TASK_SCHEDULE, TASK_CATCHUP) + tuple(_LEGACY_TASKS)
    return _ps_script([
        "$ErrorActionPreference = 'SilentlyContinue'",
        "foreach ($n in @(%s)) { Unregister-ScheduledTask -TaskName $n "
        "-Confirm:$false -ErrorAction SilentlyContinue }"
        % ", ".join(_ps_quote(x) for x in names),
        "Write-Output 'UNREGISTER_OK'",
    ])


def register_snapshot_tasks(cfg):
    code, out = _ps(build_register_script(cfg))
    return code == 0 and "REGISTER_OK" in out, out


def unregister_snapshot_tasks():
    code, out = _ps(build_unregister_script())
    return code == 0 and "UNREGISTER_OK" in out, out


def ensure_snapshot_tasks(cfg, force=False):
    """对齐快照任务；disabled/无任务时把新旧任务全部清掉。"""
    tasks = cfg.get("snapshot_tasks") or []
    if not cfg.get("enabled") or not tasks:
        ok, out = unregister_snapshot_tasks()
        return ok, ("快照任务未启用，已清理旧任务" if ok else
                    "清理任务失败：%s" % (out or "")[-200:])
    return register_snapshot_tasks(cfg)


def task_status_text(cfg):
    tasks = cfg.get("snapshot_tasks") or []
    if not cfg.get("enabled"):
        return "快照任务未启用"
    if not tasks:
        return "还没有快照任务"
    nxt = min(tasks, key=lambda t: t.get("time", "99:99"))
    return "已启用 %d 个快照任务，最近触发 %s" % (len(tasks), nxt.get("time", "—"))
