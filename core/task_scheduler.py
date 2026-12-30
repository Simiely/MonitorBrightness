# -*- coding: utf-8 -*-
"""Windows 计划任务（PowerShell）通用原语（架构治理 P1）。

从 `schedule.py`（档位族）与 `snapshot_schedule.py`（快照族）收口而来：
  - PowerShell 执行 / 引号 / 语句拼装、触发器表达式、settings 语句；
  - 任务动作（源码态 / 冻结态）、属主签名与归属判据（Is-Mine / Test-CanTake）；
  - 任务 XML 解析与触发器指纹。

**不包含**任务名、参数与策略 —— 那些留在各调度模块（schedule / snapshot_schedule）。
本模块属于 core 层，只依赖 domain/ 与标准库。
"""
import html
import os
import re
import subprocess
import sys
from datetime import datetime, timezone

from domain.timeutil import (
    WEEKDAY_LABELS, WEEKDAY_NAMES_PS, normalize_days, parse_hhmm,
)

# 创建子进程时不弹黑框（非 Windows 下无此标志）
NO_WINDOW = 0x08000000 if os.name == "nt" else 0

TASKS_DIR = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"),
                         "System32", "Tasks")

__all__ = [
    "NO_WINDOW", "TASKS_DIR", "run_ps", "ps_quote", "ps_script",
    "ps_trigger_expr", "ps_trigger_line", "settings_command", "source_runner",
    "task_action", "owner_signature", "is_owner_match", "can_take",
    "ownership_lines", "takeover_lines", "boundary_to_minutes",
    "boundary_minutes_all", "read_task_xml", "task_definition", "same_path",
    "slot_trigger_fingerprint", "xml_trigger_fingerprint", "fp_text",
    "xml_flag", "settings_block",
]

# ============================================================
# PowerShell 执行与拼装
# ============================================================


def run_ps(script, timeout=90):
    """执行一段 PowerShell，返回 (returncode, 输出文本)。"""
    exe = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"),
                       "System32", "WindowsPowerShell", "v1.0", "powershell.exe")
    if not os.path.exists(exe):
        exe = "powershell"
    try:
        proc = subprocess.run(
            [exe, "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-Command", script],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=timeout,
            creationflags=NO_WINDOW,
        )
    except subprocess.TimeoutExpired:
        # 计划任务被安全软件/组策略卡住时，不能让 TimeoutExpired 冒到 CLI
        # 入口变成 traceback；返回统一的 124（与 timeout(1) 同口径）。
        return 124, "PowerShell 超时（%ss）" % timeout
    except OSError as e:
        return 127, "无法启动 PowerShell：%s" % e
    out = proc.stdout.decode("mbcs", "replace") if proc.stdout else ""
    return proc.returncode, out.strip()


def ps_quote(text):
    return "'" + str(text).replace("'", "''") + "'"


def ps_script(lines):
    """把 PowerShell 语句拼成一段脚本。

    ⚠️ 必须用**换行**拼接，绝不能用 '; '：
    `foreach (...) { ... ; else { ... } }` 这种把分号插在 `}` 和 `else` 之间的写法
    在 PowerShell 里是**语法错误**（实测报「无法将"else"项识别为 cmdlet」），
    整段解析失败 → 退出码非 0 → 界面显示「任务计划状态：读取失败」。
    """
    return "\n".join(lines)


def ps_trigger_expr(slot):
    """一档 → 一条 `New-ScheduledTaskTrigger` 表达式（不带外层括号）。

    v2.02.0：`days` 非空且不是全 7 天时用 `-Weekly`（任务计划程序里能直接看到
    "只在周一、三、五"）；空 = 每天，仍用 `-Daily`，与旧版注册结果完全一致。
    v2.05.1 拆出 expr：快照任务要逐条 `$t0 = <expr>`，旧的 `@( (expr), ...)`
    写法带括号，不能直接赋值。
    """
    days = normalize_days(slot.get("days"))
    at = ps_quote(slot["time"])
    if not days:
        return "New-ScheduledTaskTrigger -Daily -At %s" % at
    names = ",".join(WEEKDAY_NAMES_PS[d - 1] for d in days)
    return ("New-ScheduledTaskTrigger -Weekly -WeeksInterval 1 "
            "-DaysOfWeek %s -At %s" % (names, at))


def ps_trigger_line(slot):
    """一档 → 触发器数组里的一行（带缩进与外层括号，保持旧输出逐字不变）。"""
    return "  (%s)" % ps_trigger_expr(slot)


def settings_command(restart_count=0, restart_interval_minutes=1,
                     exec_limit_minutes=10):
    """`$settings = New-ScheduledTaskSettingsSet ...` 语句（两族共用）。"""
    parts = [
        "$settings = New-ScheduledTaskSettingsSet -StartWhenAvailable "
        "-AllowStartIfOnBatteries -DontStopIfGoingOnBatteries "
        "-MultipleInstances IgnoreNew"
    ]
    if restart_count:
        parts.append("-RestartCount %d -RestartInterval (New-TimeSpan -Minutes %d)"
                     % (restart_count, restart_interval_minutes))
    parts.append("-ExecutionTimeLimit (New-TimeSpan -Minutes %d)" % exec_limit_minutes)
    return " ".join(parts)


# ============================================================
# 任务动作：源码态 / 冻结态
# ============================================================

def source_runner():
    """源码态下任务该用的解释器：优先 pythonw（无黑框）。"""
    pyw = os.path.join(os.path.dirname(sys.executable), "pythonw.exe")
    return pyw if os.path.exists(pyw) else sys.executable


def task_action(arg, script_path):
    """当前进程应写进任务的 (程序路径, 参数)。

    打包态：执行自身 exe；源码态：解释器 + 带引号的入口脚本 + 参数。
    """
    arg = str(arg or "").strip()
    if getattr(sys, "frozen", False):
        return sys.executable, arg
    script = os.path.abspath(script_path)
    return source_runner(), ('"%s" %s' % (script, arg)).strip()


def owner_signature(script_path):
    """(可执行文件, 源码态脚本路径)。冻结态第二个是空串。

    Windows 已经替我们存了"属主指针"：任务的 action 里写着是谁建的。
    归属只认这个，不认任务名前缀 —— 前缀只能说明"名字长得像"。
    """
    if getattr(sys, "frozen", False):
        return sys.executable, ""
    return source_runner(), os.path.abspath(script_path)


def is_owner_match(owner_exe, owner_script, command, arguments):
    """纯 Python 版归属判据（与 PowerShell `Is-Mine` 同口径）。

    冻结态：比 Execute；源码态：Execute 通常是同一个 pythonw.exe，必须再比
    Arguments 里的脚本路径。用于单测语义复刻与自检。
    """
    if not command or not same_path(command, owner_exe):
        return False
    if owner_script and owner_script.lower() not in (arguments or "").lower():
        return False
    return True


def can_take(owner_exe, owner_script, command, arguments, path_exists=None):
    """纯 Python 版接管判据（与 PowerShell `Test-CanTake` 同口径）。

    允许接管：本安装的任务，或旧 action 路径已不存在（升级后残留）。
    路径仍存在的别家任务不碰。
    """
    if is_owner_match(owner_exe, owner_script, command, arguments):
        return True
    path = (command or "").strip().strip('"')
    if not path:
        return True
    exists = os.path.exists if path_exists is None else path_exists
    return not exists(path)


def ownership_lines(exe, script):
    """PowerShell 归属判据：`Is-Mine <task>` 为真 = 这条任务由本安装创建。

    冻结态比 `Execute`；源码态 `Execute` 是 pythonw.exe（同一台机器上多个检出
    会完全一样），必须再比 `Arguments` 里的脚本路径。`Execute` 读回来是注册时
    写入的原样字符串（可能带引号），所以先去引号再比。
    """
    # 变量用 $meExe 而非 $me：档位族脚本后面要用 $me 存登录用户名，不能撞名。
    return [
        "$meExe = %s" % ps_quote(exe),
        "$meScript = %s" % ps_quote(script),
        "$meExeL = $meExe.ToLower()",
        "$scL = $meScript.ToLower()",
        "function Is-Mine($t) {",
        "  if (-not $t) { return $false }",
        "  $a = @($t.Actions)[0]",
        "  if (-not $a) { return $false }",
        "  $ex = ([string]$a.Execute) -replace '\"', ''",
        "  if ($ex.Trim().ToLower() -ne $meExeL) { return $false }",
        "  if ($scL -and -not ([string]$a.Arguments).ToLower().Contains($scL)) "
        "{ return $false }",
        "  return $true",
        "}",
    ]


def takeover_lines():
    """PowerShell 接管判据：`Test-CanTake <task>`。

    允许接管：本安装的任务（Is-Mine），或旧 action 路径已不存在（升级后旧构建
    目录残留）。路径仍存在的别家任务不碰。需与 ownership_lines 一起使用。
    """
    return [
        "function Test-CanTake($t) {",
        "  if (-not $t) { return $true }",
        "  if (Is-Mine $t) { return $true }",
        "  $a = @($t.Actions)[0]",
        "  if (-not $a) { return $true }",
        "  $ex = ([string]$a.Execute) -replace '\"', ''",
        "  if (-not $ex) { return $true }",
        "  return -not (Test-Path -LiteralPath $ex)",
        "}",
    ]


# ============================================================
# 任务 XML 解析与触发器指纹
# ============================================================

def boundary_to_minutes(b):
    """'2026-11-27T08:30:00' → 510（当日分钟）；解析失败返回 None。"""
    b = (b or "").strip()
    parts = re.match(r"(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})", b)
    if not parts:
        return None
    y, mo, d, h, mi, sec = (int(v) for v in parts.groups())
    try:
        dt = (datetime(y, mo, d, h, mi, sec, tzinfo=timezone.utc).astimezone()
              if b.endswith("Z") else datetime(y, mo, d, h, mi, sec))
    except (TypeError, ValueError, OverflowError):
        return None
    return dt.hour * 60 + dt.minute


def boundary_minutes_all(xml_text):
    """任务 XML 里全部触发器的 StartBoundary（本地当日分钟列表）。"""
    out = []
    for m in re.finditer(r"<StartBoundary>([^<]+)</StartBoundary>", xml_text or ""):
        mins = boundary_to_minutes(m.group(1))
        if mins is not None:
            out.append(mins)
    return out


def read_task_xml(name):
    """读任务计划落盘的 XML；读不到返回 ""。"""
    path = os.path.join(TASKS_DIR, name)
    try:
        with open(path, "rb") as f:
            raw = f.read()
    except Exception:
        return ""
    return (raw.decode("utf-16", "replace") if raw[:2] in (b"\xff\xfe", b"\xfe\xff")
            else raw.decode("utf-8", "replace"))


def task_definition(xml_text):
    """从任务 XML 取 (Command, Arguments)。"""
    m = re.search(r"<Actions[^>]*>(.*?)</Actions>", xml_text or "", re.S)
    block = m.group(1) if m else ""
    cm = re.search(r"<Command>(.*?)</Command>", block, re.S)
    am = re.search(r"<Arguments>(.*?)</Arguments>", block, re.S)
    return (html.unescape(cm.group(1).strip()) if cm else "",
            html.unescape(am.group(1).strip()) if am else "")


def same_path(a, b):
    try:
        return os.path.normcase(os.path.abspath(str(a).strip().strip('"'))) == \
            os.path.normcase(os.path.abspath(str(b).strip().strip('"')))
    except Exception:
        return str(a).strip().strip('"').lower() == str(b).strip().strip('"').lower()


def slot_trigger_fingerprint(slots):
    """配置侧触发器指纹：[(当日分钟, 星期frozenset)]，全 7 天归成空集。"""
    out = []
    for s in slots or []:
        days = frozenset(normalize_days(s.get("days")))
        out.append((parse_hhmm(s.get("time"), (0, 0)), days))
    return sorted(out)


def xml_trigger_fingerprint(xml_text):
    """任务 XML 侧触发器指纹。

    一个 `<CalendarTrigger>` 里若有 `<DaysOfWeek>` 就是 Weekly，否则是 Daily
    （空集）。选满 7 天与"每天"等价，统一归成空集，避免每次启动都误判要重建。
    """
    out = []
    for block in re.finditer(r"<CalendarTrigger>(.*?)</CalendarTrigger>",
                             xml_text or "", re.S):
        body = block.group(1)
        m = re.search(r"<StartBoundary>([^<]+)</StartBoundary>", body)
        if not m:
            continue
        mins = boundary_to_minutes(m.group(1).strip())
        if mins is None:
            continue
        days = set()
        dw = re.search(r"<DaysOfWeek>(.*?)</DaysOfWeek>", body, re.S)
        if dw:
            for i, name in enumerate(WEEKDAY_NAMES_PS, start=1):
                if re.search(r"<%s\s*/>" % name, dw.group(1)):
                    days.add(i)
        out.append((mins, frozenset() if len(days) >= 7 else frozenset(days)))
    return sorted(out)


def fp_text(fp):
    """指纹 → 人话，只用于不一致时的事件/状态文案。"""
    if not fp:
        return "无触发器"
    parts = []
    for mins, days in fp:
        d = ("每天" if not days
             else "周" + ",".join(WEEKDAY_LABELS[n - 1] for n in sorted(days)))
        parts.append("%02d:%02d(%s)" % (mins // 60, mins % 60, d))
    return " ".join(parts)


def xml_flag(block, tag):
    """从 XML 片段里取布尔标记；取不到返回 None。"""
    m = re.search(r"<%s>(true|false)</%s>" % (tag, tag), block or "", re.I)
    return (m.group(1).lower() == "true") if m else None


def settings_block(xml_text):
    """只取 <Settings>…</Settings>：<Enabled> 在触发器里也有，必须限定作用域。"""
    m = re.search(r"<Settings>(.*?)</Settings>", xml_text or "", re.S)
    return m.group(1) if m else ""
