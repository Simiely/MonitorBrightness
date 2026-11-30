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
from core.util import _short_dt
from schedule import (
    TASK_CATCHUP, TASK_SCHEDULE, _LEGACY_TASKS, _ps, _ps_quote, _ps_script,
    _ps_trigger_expr,
)

TASK_PREFIX = "MonitorBrightness_Snapshot"
TASK_SNAPSHOT = TASK_PREFIX          # v2.05.0 的单任务名：只用于清理，不再创建

# v2.07.0：每日对账任务。到点由它自己跑一次 `--ensure-snapshot-schedule`，
# 把「配置」和「Windows 里真实存在的任务」重新对齐。程序不常驻，只能靠系统拉起。
SELF_CHECK = "MonitorBrightness_SelfCheck"
SELF_CHECK_TIME = "03:10"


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


def _action_for(arg):
    """(可执行文件, 参数) —— 源码态必须把脚本路径写进参数，否则任务只会启动 pythonw。"""
    if getattr(sys, "frozen", False):
        return sys.executable, arg
    root = os.path.dirname(os.path.abspath(__file__))
    script = os.path.join(root, "monitor_brightness.py")
    pyw = os.path.join(os.path.dirname(sys.executable), "pythonw.exe")
    runner = pyw if os.path.exists(pyw) else sys.executable
    return runner, '"%s" %s' % (script, arg)


def _action_arg(task_id=None):
    """计划任务的执行命令；每个任务一条 action，参数里带自己的 id。"""
    arg = "--apply-snapshot-schedule"
    if task_id:
        arg += " " + str(task_id)
    return _action_for(arg)


def _settings_line():
    return ("$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable "
            "-AllowStartIfOnBatteries -DontStopIfGoingOnBatteries "
            "-MultipleInstances IgnoreNew "
            # v2.07.0：失败重试。只给 RestartCount 不生效，必须同时给 RestartInterval。
            # 亮度/拓扑本身幂等，失败多是瞬时原因（屏刚从睡眠醒、DDC 没就绪），
            # 重试 3 次 × 1 分钟能把"偶发失败等下一个计划点"变成 1 分钟内自愈。
            "-RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) "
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
        # 3) 每日对账任务（v2.07.0）：到点自己跑一次 --ensure-snapshot-schedule。
        #    它失败不影响主任务注册，所以整段用 SilentlyContinue，且不计入 TASKS。
        "$sca = New-ScheduledTaskAction -Execute %s -Argument %s"
        % (_ps_quote(_action_for("--ensure-snapshot-schedule")[0]),
           _ps_quote(_action_for("--ensure-snapshot-schedule")[1])),
        "$sct = New-ScheduledTaskTrigger -Daily -At %s" % _ps_quote(SELF_CHECK_TIME),
        "$scold = Get-ScheduledTask -TaskName %s -ErrorAction SilentlyContinue"
        % _ps_quote(SELF_CHECK),
        "if ($scold) {",
        "  Set-ScheduledTask -TaskName %s -Action $sca -Trigger $sct "
        "-Settings $settings -ErrorAction SilentlyContinue | Out-Null"
        % _ps_quote(SELF_CHECK),
        "} else {",
        "  Register-ScheduledTask -TaskName %s -Action $sca -Trigger $sct "
        "-Settings $settings -Description %s -ErrorAction SilentlyContinue | Out-Null"
        % (_ps_quote(SELF_CHECK),
           _ps_quote("MonitorBrightness 每日对账：把计划任务与配置对齐")),
        "}",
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
                    tuple(_LEGACY_TASKS) + (TASK_SCHEDULE, TASK_CATCHUP, SELF_CHECK)),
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
    """对齐：未启用/没有计划 → 全部注销；否则按当前配置逐条注册。

    ⚠️ **破坏性**：注销按前缀 `MonitorBrightness*` 匹配，会连别的安装注册的任务
    一起清掉。只允许在"用户明确表达了意图"的路径上调用（关开关、删计划、
    保存配置）；**启动自检必须用 `sync_snapshot_tasks`**，见 v2.08.1。
    """
    tasks = [s for s in (cfg.get("snapshot_schedules") or []) if s.get("id")]
    if not cfg.get("enabled") or not tasks:
        ok, out = unregister_snapshot_tasks()
        return ok, ("快照任务未启用，已清理旧任务" if ok else
                    "清理任务失败：%s" % (out or "")[-200:])
    return register_snapshot_tasks(cfg)


def sync_snapshot_tasks(cfg):
    """启动对齐：**只补不缺，绝不注销**（v2.08.1）。

    以前启动自检也走 `ensure_snapshot_tasks`，规则是"未启用/没有计划 → 注销全部"。
    于是同一台机器上任何一份**空配置的便携拷贝**（例如把 exe 单独复制到
    `D:\\Tool\\` 下双击），一启动就把另一份安装注册的计划任务连根删掉，
    用户在任务计划程序里只会看到"什么都没有了"，而配置其实完好。

    启动不是用户意图的表达：没计划就什么都不做。注销只能由显式动作触发
    （关开关 / 删计划 / 清空），走 `ensure_snapshot_tasks`。
    见 `docs/问题记录/startup-selfcheck-wipes-other-install.md`。
    """
    tasks = [s for s in (cfg.get("snapshot_schedules") or []) if s.get("id")]
    if not cfg.get("enabled") or not tasks:
        return True, "未启用或没有计划，启动不做任何改动"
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


# ---------------------------------------------------------------------------
# 每条计划的真实执行状态（v2.07.0）
#
# 只回答"Windows 现在是什么样"，不记账、不推测：
#   - 任务在不在、有没有被禁用 → Get-ScheduledTask
#   - 上次什么时候跑的、结果码、下次什么时候 → Get-ScheduledTaskInfo
# 注意：任务计划程序"成功完成"(事件 102) **不代表** action 成功，
# 唯一可信的是 action 返回码（也就是我们 exe 的退出码），所以这里展示的是结果码。
# ---------------------------------------------------------------------------

# SCHED_S_* / 常见失败码：翻成中文，别把 0x41303 甩给用户（它不是错误）
_RESULT_TEXT = {
    0x00041300: "待触发",
    0x00041301: "正在运行",
    0x00041302: "任务被禁用",
    0x00041303: "尚未运行",
    0x00041304: "无后续触发",
    0x00041306: "被中止",
    0x8004131F: "已有实例在运行",
    0x80070005: "拒绝访问",
    0x800704DD: "账户未登录",
}


def result_text(code):
    """结果码 → 人话。0 = 成功；已知 SCHED_S_* 按语义；其它按失败展示。"""
    code = int(code) & 0xFFFFFFFF
    if code == 0:
        return "成功"
    if code in _RESULT_TEXT:
        return _RESULT_TEXT[code]
    if code & 0x80000000:                   # HRESULT 失败
        return "失败（0x%08X）" % code
    return "失败（程序返回 %d）" % code


def build_status_query_script():
    """一次 PowerShell 取回所有 Snapshot 任务的状态，每行一条 TASK=...。

    界面上要逐条显示，所以不能只查一个任务名；用前缀过滤一次拿全，
    避免 N 条计划起 N 个子进程（每条 2~3 秒）。
    """
    return _ps_script([
        "$ErrorActionPreference = 'SilentlyContinue'",
        "Get-ScheduledTask | Where-Object { $_.TaskName -like '%s_*' } | "
        "ForEach-Object {" % TASK_PREFIX,
        "  $i = Get-ScheduledTaskInfo -TaskName $_.TaskName",
        "  if ($i.LastRunTime.Year -lt 2000) { $lr = 'NEVER' } "
        "else { $lr = $i.LastRunTime.ToString('yyyy-MM-dd HH:mm') }",
        "  if ($i.NextRunTime) { $nx = $i.NextRunTime.ToString('yyyy-MM-dd HH:mm') } "
        "else { $nx = 'NONE' }",
        "  Write-Output ('TASK=' + $_.TaskName + '|' + $lr + '|' "
        "+ [int64]$i.LastTaskResult + '|' + $nx + '|' + $_.State)",
        "}",
    ])


def parse_status_output(text):
    """`TASK=名|上次|结果|下次|状态` → {计划id: {...}}；坏行直接跳过。"""
    out = {}
    for line in (text or "").splitlines():
        line = line.strip()
        if not line.startswith("TASK="):
            continue
        parts = line[5:].split("|")
        if len(parts) < 5:
            continue
        name, last, code, nxt, state = parts[0], parts[1], parts[2], parts[3], parts[4]
        if not name.startswith(TASK_PREFIX + "_"):
            continue
        try:
            code = int(code)
        except (TypeError, ValueError):
            continue
        out[name[len(TASK_PREFIX) + 1:]] = {
            "name": name,
            "last_run": "" if last == "NEVER" else last,
            "result": code,
            "next_run": "" if nxt == "NONE" else nxt,
            "state": state,
        }
    return out


def query_task_status_map():
    """{计划id: 状态}；查询失败返回 None（和"查到 0 条"区分开，别误报成没有任务）。"""
    code, out = _ps(build_status_query_script())
    if code != 0:
        return None
    return parse_status_output(out)


def describe_status(entry):
    """状态条目 → 一行给用户看的话。entry 为 None = 系统里没有这条任务。"""
    if not entry:
        return "系统里没有这条任务（保存一次或点开关会重建）"
    if str(entry.get("state") or "").lower() == "disabled":
        return "任务已被禁用，到点不会执行"
    code = int(entry.get("result") or 0) & 0xFFFFFFFF
    last = entry.get("last_run") or ""
    if not last:
        head = "尚未运行"
    elif code == 0:
        head = "上次 %s 成功" % _short_dt(last)
    else:
        head = "上次 %s %s" % (_short_dt(last), result_text(code))
    nxt = entry.get("next_run") or ""
    return head + (" · 下次 %s" % _short_dt(nxt) if nxt else " · 无后续触发")
