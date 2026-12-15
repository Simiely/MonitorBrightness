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

**归属（v2.08.2）**：本文件所有删除动作都带归属校验 —— 只删 `Actions[0].Execute`
指向本安装 exe 的任务。任务名前缀只用来**缩小查询范围**，不用来证明归属。
以前是"按前缀查到什么删什么"，一份空配置的便携拷贝启动就能把另一份安装的任务
全部删掉（见 `docs/问题记录/startup-selfcheck-wipes-other-install.md`）。
"""
import os
import re
import sys
from datetime import datetime, timedelta

from domain.timeutil import parse_hhmm
from core.logging import dlog
from core.util import _short_dt
from schedule import (
    _LEGACY_TASKS, _fp_text, _ps, _ps_quote, _ps_script, _ps_trigger_expr,
    _read_task_xml, _same_path, _settings_block, _slot_trigger_fingerprint,
    _task_definition, _xml_flag, _xml_trigger_fingerprint,
)

TASK_PREFIX = "MonitorBrightness_Snapshot"
TASK_SNAPSHOT = TASK_PREFIX          # v2.05.0 的单任务名：只用于清理，不再创建

# 历史名：只可能由本安装的旧版本建过，属于"该清"的范围。
# ⚠️ 档位族（`MonitorBrightness_Schedule` / `_CatchUp`）**不在**这里 —— 它们由
#    `schedule.py` 自己管，快照无权删（v2.08.2 之前会把它们一起删掉，见 D5/D9）。
LEGACY_NAMES = (TASK_SNAPSHOT,) + tuple(_LEGACY_TASKS)

# v2.07.0：每日对账任务。到点由它自己跑一次 `--ensure-snapshot-schedule`，
# 把「配置」和「Windows 里真实存在的任务」重新对齐。程序不常驻，只能靠系统拉起。
SELF_CHECK = "MonitorBrightness_SelfCheck"
SELF_CHECK_TIME = "03:10"

# 启动自检的"零写入"结果前缀：sync 返回它时，调用方知道系统没有被改动。
SYNC_SKIP_PREFIX = "SKIP "
_TASK_EXEC_LIMIT = "PT10M"
_TASK_RESTART_INTERVAL = "PT1M"
_TASK_RESTART_COUNT = 3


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


def owner_signature():
    """(可执行文件, 源码态脚本路径)。冻结态第二个是空串。

    Windows 已经替我们存了"属主指针"：任务的 action 里写着是谁建的。
    归属只认这个，不认任务名前缀 —— 前缀只能说明"名字长得像"。
    """
    exe, _arg = _action_for("")
    if getattr(sys, "frozen", False):
        return exe, ""
    return exe, os.path.join(os.path.dirname(os.path.abspath(__file__)),
                             "monitor_brightness.py")


def _ownership_lines():
    """PowerShell 归属判据：`Is-Mine <task>` 为真 = 这条任务由本安装创建。

    冻结态比 `Execute`；源码态 `Execute` 是 pythonw.exe（同一台机器上多个检出
    会完全一样），必须再比 `Arguments` 里的脚本路径。`Execute` 读回来是注册时
    写入的原样字符串（可能带引号），所以先去引号再比。
    """
    exe, script = owner_signature()
    return [
        "$me = %s" % _ps_quote(exe),
        "$meScript = %s" % _ps_quote(script),
        "$meL = $me.ToLower()",
        "$scL = $meScript.ToLower()",
        "function Is-Mine($t) {",
        "  if (-not $t) { return $false }",
        "  $a = @($t.Actions)[0]",
        "  if (-not $a) { return $false }",
        "  $ex = ([string]$a.Execute) -replace '\"', ''",
        "  if ($ex.Trim().ToLower() -ne $meL) { return $false }",
        "  if ($scL -and -not ([string]$a.Arguments).ToLower().Contains($scL)) "
        "{ return $false }",
        "  return $true",
        "}",
    ]


def _prune_lines(keep, include_selfcheck=False):
    """归属受限回收的 PowerShell 行：删「本安装建的、且不在 keep 里」的任务。

    三段过滤缺一不可：
      1. 名字（`MonitorBrightness_Snapshot_*` + 历史名）—— 只用来缩小查询范围；
      2. `Is-Mine` —— 归属校验，别的安装建的任务在这一步被放过，物理上删不到；
      3. `$keep` —— 本次配置仍然需要的任务不删。

    以前只有 1 和 3，所以"另一份安装的空配置"会把这里全部删光。
    """
    watched = list(LEGACY_NAMES)
    if include_selfcheck:
        watched.append(SELF_CHECK)
    return [
        "$keep = @(%s)" % ", ".join(_ps_quote(x) for x in keep),
        "$watched = @(%s)" % ", ".join(_ps_quote(x) for x in watched),
        "foreach ($t in @(Get-ScheduledTask -ErrorAction SilentlyContinue)) {",
        "  $n = [string]$t.TaskName",
        "  if (-not ($n -like '%s_*' -or $watched -contains $n)) { continue }"
        % TASK_PREFIX,
        "  if (-not (Is-Mine $t)) { continue }",
        "  if ($keep -contains $n) { continue }",
        "  Unregister-ScheduledTask -TaskName $n -Confirm:$false "
        "-ErrorAction SilentlyContinue",
        "  Write-Output ('PRUNED=' + $n)",
        "}",
    ]


def parse_pruned(text):
    """脚本输出的 `PRUNED=<任务名>` → 名单（保序去重）。用来写 events.log。"""
    names = []
    for line in (text or "").splitlines():
        line = line.strip()
        if not line.startswith("PRUNED="):
            continue
        name = line[len("PRUNED="):].strip()
        if name and name not in names:
            names.append(name)
    return names


def build_register_script(cfg, prune=True):
    """注册/更新本配置需要的任务。

    `prune=True`（默认）：顺手做一次**归属受限回收**，清掉本安装建过、但配置里
    已经没有的快照任务（删计划 / 改 id / 清空之后留下的那些）。
    `prune=False`：只补不缺，**脚本里一行 `Unregister` 都没有**。启动自检和
    "刷新即对账"走这条 —— 启动不是用户意图的表达。
    """
    tasks = [s for s in (cfg.get("snapshot_schedules") or []) if s.get("id")]
    exe, _arg = _action_arg()
    keep = [task_name(s) for s in tasks]
    lines = [
        "$ErrorActionPreference = 'Stop'",
        _settings_line(),
        # 1) 归属受限回收（不是"按前缀清空"，见 _prune_lines）
    ]
    if prune:
        lines += _ownership_lines() + _prune_lines(keep)
    lines += [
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
    """关开关：归属受限地清空本安装建的所有快照任务 + 对账任务。

    不再有 `MonitorBrightness*` 通配 —— 那个通配会顺手删掉对账任务、档位任务，
    甚至别的安装的全部任务。现在名字只用来缩小范围，删不删看 `Is-Mine`。
    """
    return _ps_script(
        ["$ErrorActionPreference = 'SilentlyContinue'"]
        + _ownership_lines()
        + _prune_lines([], include_selfcheck=True)
        + ["Write-Output 'UNREGISTER_OK'"])


def register_snapshot_tasks(cfg, prune=True):
    ok, out = _ps(build_register_script(cfg, prune=prune))
    return ok == 0 and "REGISTER_OK" in out, out


def unregister_snapshot_tasks():
    ok, out = _ps(build_unregister_script())
    return ok == 0 and "UNREGISTER_OK" in out, out


def apply_snapshot_tasks(cfg, allow_disable=True):
    """把系统对齐到配置：启用且有计划 → 补齐 + 归属受限回收；否则清空本安装的任务。

    `allow_disable=False`（保存模板/计划这类路径用）：未启用时**什么都不做**。
    因为"改一个模板"不表达"把任务全删掉"这个意思 —— 删不删是开关的事，
    不是保存动作的副作用。

    启动自检和状态刷新对账不能用这个函数，它们只配调 `sync_snapshot_tasks`。
    """
    tasks = [s for s in (cfg.get("snapshot_schedules") or []) if s.get("id")]
    if cfg.get("enabled") and tasks:
        return register_snapshot_tasks(cfg)
    if not allow_disable:
        return True, "快照任务未启用，不做任何改动"
    ok, out = unregister_snapshot_tasks()
    return ok, ("快照任务未启用，已清理本安装的任务" if ok else
                "清理任务失败：%s" % (out or "")[-200:])


def _expected_tasks(cfg):
    """当前配置期望的任务：[(任务名, exe, 参数, 触发器指纹)]。

    最后一条是每日对账任务；它和快照任务用同一套 settings，必须一起比对，
    否则会出现"计划都对齐了、对账任务却还指着旧路径"的半坏状态。
    """
    specs = []
    tasks = [s for s in (cfg.get("snapshot_schedules") or []) if s.get("id")]
    for s in tasks:
        exe, arg = _action_for("--apply-snapshot-schedule %s" % s["id"])
        specs.append((task_name(s), exe, arg, _slot_trigger_fingerprint([s])))
    exe, arg = _action_for("--ensure-snapshot-schedule")
    specs.append((SELF_CHECK, exe, arg,
                  [(parse_hhmm(SELF_CHECK_TIME, (0, 0)), frozenset())]))
    return specs


def _task_is_mine(xml_text):
    """任务 action 是否指向本安装（冻结态比 exe，源码态再比脚本路径）。"""
    exe, script = owner_signature()
    command, arguments = _task_definition(xml_text)
    if not command or not _same_path(command, exe):
        return False
    if script and script.lower() not in (arguments or "").lower():
        return False
    return True


def _task_takeover_ok(xml_text):
    """允许接管的情况：本安装的任务，或旧 action 路径已经不存在。

    后者覆盖"升级后任务还指着旧构建目录"：路径已经不存在，说明是本安装的
    历史残留，可以按当前路径重建（见 docs/pitfalls/task-action-path-stale.md）。
    如果旧路径仍然存在，则可能是另一份安装/源码检出，启动自检不碰它。
    """
    if _task_is_mine(xml_text):
        return True
    command, _arguments = _task_definition(xml_text)
    path = command.strip().strip('"')
    return bool(path) and not os.path.exists(path)


def _task_mismatch(xml_text, exe, arg, expected_fp):
    """任务定义与期望的差异；一致返回空串。

    只比对会影响执行结果/可靠性的字段：action、触发器、Enabled、
    StartWhenAvailable、电池策略、多实例、执行时限、失败重试。
    """
    command, arguments = _task_definition(xml_text)
    if not _same_path(command, exe):
        return "程序路径不一致"
    if arguments.strip() != arg.strip():
        return "启动参数不一致"
    block = _settings_block(xml_text)
    if _xml_flag(block, "Enabled") is not True:
        return "任务未启用"
    if _xml_flag(block, "StartWhenAvailable") is not True:
        return "未开启「错过补跑」"
    if _xml_flag(block, "DisallowStartIfOnBatteries") is not False:
        return "电池启动策略不一致"
    if _xml_flag(block, "StopIfGoingOnBatteries") is not False:
        return "电池停止策略不一致"
    m = re.search(r"<MultipleInstancesPolicy>([^<]+)</MultipleInstancesPolicy>",
                  block, re.I)
    if not m or m.group(1).strip().lower() != "ignorenew":
        return "多实例策略不一致"
    m = re.search(r"<ExecutionTimeLimit>([^<]+)</ExecutionTimeLimit>", block, re.I)
    if not m or m.group(1).strip().upper() != _TASK_EXEC_LIMIT:
        return "执行时限不一致"
    m = re.search(r"<RestartOnFailure>(.*?)</RestartOnFailure>", block, re.S | re.I)
    if not m:
        return "未设置失败重试"
    body = m.group(1)
    im = re.search(r"<Interval>([^<]+)</Interval>", body, re.I)
    cm = re.search(r"<Count>(\d+)</Count>", body, re.I)
    if (not im or im.group(1).strip().upper() != _TASK_RESTART_INTERVAL
            or not cm or int(cm.group(1)) != _TASK_RESTART_COUNT):
        return "失败重试设置不一致"
    have_fp = _xml_trigger_fingerprint(xml_text)
    if have_fp != expected_fp:
        return "触发时间/星期不一致（任务：%s，配置：%s）" % (
            _fp_text(have_fp), _fp_text(expected_fp))
    return ""


def inspect_snapshot_tasks(cfg):
    """只读比对所有期望任务；返回 (matched, problems, foreign)。

    - matched：全部存在、属于本安装、且定义一致 → 启动可以零写入；
    - problems：缺任务/被禁用/触发器漂移等，可以安全重建；
    - foreign：action 指向另一份仍然存在的安装/源码检出，启动自检不碰。
    """
    matched = True
    problems = []
    foreign = []
    for name, exe, arg, expected_fp in _expected_tasks(cfg):
        xml = _read_task_xml(name)
        if not xml:
            matched = False
            problems.append("%s 未注册或读不到" % name)
            continue
        command, _arguments = _task_definition(xml)
        if not command:
            matched = False
            problems.append("%s 任务定义里没有 action" % name)
            continue
        if not _task_takeover_ok(xml):
            matched = False
            foreign.append(name)
            continue
        reason = _task_mismatch(xml, exe, arg, expected_fp)
        if reason:
            matched = False
            problems.append("%s %s" % (name, reason))
    return matched, problems, foreign


def sync_snapshot_tasks(cfg):
    """启动对齐：**只补不缺，绝不注销**。

    以前启动自检走的是"未启用/没有计划 → 注销全部"的规则。于是同一台机器上
    任何一份**空配置的便携拷贝**（例如把 exe 单独复制到 `D:\\Tool\\` 下双击），
    一启动就把另一份安装注册的计划任务连根删掉，用户在任务计划程序里只会看到
    "什么都没有了"，而配置其实完好。

    启动不是用户意图的表达：没计划就什么都不做。注销只能由显式动作触发
    （关开关 / 删计划 / 每日对账），走 `apply_snapshot_tasks`。
    见 `docs/问题记录/startup-selfcheck-wipes-other-install.md`。

    v2.15.x：启动前先读本地任务 XML 对账。全部一致 → 零 PowerShell 写入；
    只有缺任务/定义漂移才走注册。另一份安装的任务（action 路径仍存在）
    一律不动，避免源码态/便携拷贝把别人的任务改指到自己。
    """
    tasks = [s for s in (cfg.get("snapshot_schedules") or []) if s.get("id")]
    if not cfg.get("enabled") or not tasks:
        return True, "未启用或没有计划，启动不做任何改动"
    matched, problems, foreign = inspect_snapshot_tasks(cfg)
    if foreign:
        names = "、".join(foreign)
        dlog("snapshot.tasks.foreign", names=foreign)
        return True, SYNC_SKIP_PREFIX + "检测到不属于本安装的任务，未写入：%s" % names
    if matched:
        return True, SYNC_SKIP_PREFIX + "任务与配置一致，跳过写入"
    dlog("snapshot.tasks.mismatch", problems=problems)
    return register_snapshot_tasks(cfg, prune=False)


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
        return "还没有定时恢复"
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
    """状态条目 → 一行给用户看的话：是否正常运行 + 是否有计划在准备运行。"""
    if not entry:
        return "未注册（保存一次或点开关会重建）"
    nxt = entry.get("next_run") or ""
    tail = (" · 计划中：%s" % _short_dt(nxt)) if nxt else " · 没有后续计划"
    if str(entry.get("state") or "").lower() == "disabled":
        return "已禁用，到点不会执行" + tail
    code = int(entry.get("result") or 0) & 0xFFFFFFFF
    last = entry.get("last_run") or ""
    if not last:
        return "正常运行，等待首次执行" + tail
    if code == 0:
        return "正常运行 · 上次 %s 成功" % _short_dt(last) + tail
    return "上次 %s %s" % (_short_dt(last), result_text(code)) + tail
