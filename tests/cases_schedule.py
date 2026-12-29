# -*- coding: utf-8 -*-
"""P1-8 拆分出的测试用例；由 tests/test_core.py 聚合运行。"""

from tests.support import setUpModule, tearDownModule  # noqa: F401  模块级夹具必须挂在本模块上
import snapshot_schedule as snap_mod
import app.snapshot_actions as snap_actions
import core.task_scheduler as task_sched_mod
from tests.support import (  # noqa: F401
    _FakeU32, _PATCH_MODULES, _TopoFixture, _UNSET, _row_button_texts,
    TempConfigCase, app_base_mod, app_cli_entry_mod, datetime, html, mb,
    os, pump_ui, schedule_mod, sys, types, unittest,
)


class TaskTest(TempConfigCase):
    def _xml(self, cfg, command=None, arguments=None, times=None):
        exe, arg = mb._task_action(cfg)
        command = command if command is not None else exe
        arguments = arguments if arguments is not None else arg
        times = times or [s["time"] for s in cfg["slots"]]
        trig = "".join(
            "<CalendarTrigger><StartBoundary>2026-11-04T%s:00</StartBoundary>"
            "<Enabled>true</Enabled></CalendarTrigger>" % t for t in times)
        return (
            '<?xml version="1.0" encoding="UTF-16"?>'
            "<Task><Actions Context=\"Author\"><Exec>"
            "<Command>%s</Command><Arguments>%s</Arguments>"
            "</Exec></Actions>"
            "<Triggers>%s</Triggers>"
            "<Settings><Enabled>true</Enabled><StartWhenAvailable>true</StartWhenAvailable>"
            "</Settings></Task>" % (html.escape(command), html.escape(arguments), trig))

    def test_action_and_signature(self):
        cfg = mb.default_config()
        exe, arg = mb._task_action(cfg)
        self.assertTrue(exe)
        self.assertIn("--apply-schedule", arg)
        sig = mb.task_signature(cfg)
        self.assertIn(os.path.normcase(os.path.abspath(exe)), sig)

    def test_definition_parses_quoted_arguments(self):
        xml = ('<Actions><Exec><Command>C:\\Program Files\\x.exe</Command>'
               '<Arguments>&quot;D:\\a b\\s.py&quot; --apply-schedule</Arguments>'
               "</Exec></Actions>")
        cmd, args = mb._task_definition(xml)
        self.assertEqual(cmd, "C:\\Program Files\\x.exe")
        self.assertEqual(args, '"D:\\a b\\s.py" --apply-schedule')

    def test_match_ok_and_mismatches(self):
        cfg = mb.default_config()
        cfg["enabled"] = True
        xml = self._xml(cfg)
        self.assertEqual(mb.task_match_reason(cfg, xml), "")

        bad_path = self._xml(cfg, command=r"D:\old\MonitorBrightness.exe")
        self.assertIn("程序路径不一致", mb.task_match_reason(cfg, bad_path))

        bad_arg = self._xml(cfg, arguments="--minimized")
        self.assertIn("启动参数不一致", mb.task_match_reason(cfg, bad_arg))

        bad_time = self._xml(cfg, times=["09:15"])
        self.assertIn("触发时间不一致", mb.task_match_reason(cfg, bad_time))

        no_task = ""
        self.assertIn("未注册", mb.task_match_reason(cfg, no_task))

    def test_summary_shows_last_result(self):
        text = ("MonitorBrightness_Schedule=Ready|2026-11-04 13:30|SWA=True"
                "|TRIG=%d,%d" % (510, 1260))
        runtime = "RUNTIME=NEVER|-2147483645|2026-11-04 13:30|Ready"
        info = mb.task_summary(text, [{"time": "08:30"}, {"time": "21:00"}], runtime)
        self.assertIn("从未运行", info["detail"])
        self.assertEqual(info["next"], "下次 11-04 13:30")

        runtime2 = "RUNTIME=2026-11-04 08:30|0|2026-11-04 21:00|Ready"
        info2 = mb.task_summary(text, [{"time": "08:30"}, {"time": "21:00"}], runtime2)
        self.assertIn("上次 11-04 08:30（成功）", info2["detail"])
        self.assertEqual(info2["next"], "下次 11-04 21:00")

    def test_read_task_xml_reexport(self):
        """R3-2 把 _read_task_xml 搬进 schedule.py 后，主文件 GUI 仍要能取到它。

        这个回归锁专门防「逐字搬移但漏了再导出」：单测靠 patch_any 能过，
        但真实点击「启用每日定时」会在 mb._read_task_xml 上 NameError。
        """
        self.assertIs(mb._read_task_xml, schedule_mod._read_task_xml)


class RegisterScriptTest(unittest.TestCase):
    """v2.03.0 P0：build_register_script 原为零覆盖。

    这是"定时到点没执行"类故障的唯一源头，重构前必须钉住生成结果。
    """

    def _cfg(self, **kw):
        cfg = mb.default_config()
        cfg["enabled"] = True
        cfg["slots"] = mb._coerce_slots([{"time": "08:30", "level": 80},
                                         {"time": "21:00", "level": 0}])
        cfg.update(kw)
        return cfg

    def test_one_trigger_per_slot(self):
        script = mb.build_register_script(self._cfg())
        for t in ("'08:30'", "'21:00'"):
            self.assertIn(t, script)
        # 两档 = 两条 -Daily 触发器（登录校准的 -AtLogOn 是另一类，不计入）
        self.assertEqual(script.count("New-ScheduledTaskTrigger -Daily"), 2)

    def test_start_when_available_is_set(self):
        """错过补跑（关机/睡眠）是 v1.0.0 定时漏跑的根本原因，不能丢。"""
        script = mb.build_register_script(self._cfg())
        self.assertIn("-StartWhenAvailable", script)

    def test_weekly_trigger_for_weekday_slots(self):
        cfg = self._cfg()
        cfg["slots"] = mb._coerce_slots([{"time": "08:30", "level": 80,
                                          "days": [1, 3, 5]}])
        script = mb.build_register_script(cfg)
        self.assertIn("-Weekly", script)
        self.assertIn("Monday,Wednesday,Friday", script)

    def test_catch_up_task_registered_and_removed(self):
        on = mb.build_register_script(self._cfg(catch_up_on_logon=True))
        self.assertIn("-AtLogOn", on)
        self.assertIn("CATCHUP=OK", on)
        # 关掉时不是"不管它"，而是**主动清掉**残留的登录校准任务
        off = mb.build_register_script(self._cfg(catch_up_on_logon=False))
        self.assertNotIn("-AtLogOn", off)
        self.assertIn("Unregister-ScheduledTask -TaskName '%s'" % mb.TASK_CATCHUP, off)

    def test_single_quote_in_path_is_escaped(self):
        """PowerShell 单引号字符串里 ' 要写成 ''，否则路径带引号时脚本语法错误。"""
        self.assertEqual(mb._ps_quote("C:\\a'b\\x.exe"), "'C:\\a''b\\x.exe'")
        self.assertIn("--apply-schedule", mb.build_register_script(self._cfg()))

    def test_uses_set_scheduled_task_when_exists(self):
        """已存在的任务优先原地更新（保留上次运行记录），失败才重建。"""
        script = mb.build_register_script(self._cfg())
        self.assertIn("Set-ScheduledTask", script)
        self.assertIn("REBUILT=FALLBACK", script)


class PowerShellGuardTest(unittest.TestCase):
    """护栏自检（2026-11-30）：单测进程内不许启动真实 PowerShell。

    有这个类，是因为“护栏失效”本身是静默的：删掉 support.py 里那行赋值，
    所有用例照样全绿，保护却没了 —— 2026-11-28 的 `setUpModule` 就是这么失灵的。
    """

    def test_powershell_is_blocked(self):
        import subprocess
        with self.assertRaises(AssertionError) as ctx:
            subprocess.run(["powershell.exe", "-Command", "Write-Output x"])
        self.assertIn("禁止调用真实 PowerShell", str(ctx.exception))

    def test_normal_subprocess_still_works(self):
        """只拦 PowerShell，跑 python 子进程的用例（CLI 冒烟）不能被误伤。"""
        import subprocess
        import sys
        got = subprocess.run([sys.executable, "-c", "print(1)"],
                             capture_output=True, text=True)
        self.assertEqual(got.stdout.strip(), "1")


class ScheduleSubprocessTest(unittest.TestCase):
    """P0-2：PowerShell 被卡住/缺失时要返回可读错误，不能 traceback。"""

    def test_timeout_returns_124(self):
        import subprocess
        with unittest.mock.patch.object(
                task_sched_mod.subprocess, "run",
                side_effect=subprocess.TimeoutExpired("powershell", 90)):
            code, out = schedule_mod._ps("Write-Output ok", timeout=90)
        self.assertEqual(code, 124)
        self.assertIn("超时", out)

    def test_missing_powershell_returns_127(self):
        with unittest.mock.patch.object(
                task_sched_mod.subprocess, "run",
                side_effect=OSError("access denied")):
            code, out = schedule_mod._ps("Write-Output ok")
        self.assertEqual(code, 127)
        self.assertIn("无法启动 PowerShell", out)

    def test_register_tasks_turns_timeout_into_false(self):
        cfg = mb.default_config()
        with unittest.mock.patch.object(
                schedule_mod, "_ps", return_value=(124, "PowerShell 超时（90s）")):
            ok, out = schedule_mod.register_tasks(cfg)
        self.assertFalse(ok)
        self.assertIn("超时", out)


class WeekdayScheduleTest(unittest.TestCase):
    """v2.02.0：定时档位可以只在指定星期生效（days：1=周一 … 7=周日，空=每天）。"""

    def test_normalize_days(self):
        self.assertEqual(mb.normalize_days(None), [])
        self.assertEqual(mb.normalize_days([1, 3, 5]), [1, 3, 5])
        self.assertEqual(mb.normalize_days([7, 1, 1, 9]), [1, 7])   # 去重排序丢非法
        self.assertEqual(mb.normalize_days([1, 2, 3, 4, 5, 6, 7]), [])  # 全 7 天=每天
        self.assertEqual(mb.normalize_days("bad"), [])

    def test_days_label(self):
        self.assertEqual(mb.days_label([]), "每天")
        self.assertEqual(mb.days_label([1, 2, 3, 4, 5]), "工作日")
        self.assertEqual(mb.days_label([6, 7]), "周末")
        self.assertEqual(mb.days_label([1, 3, 5]), "周一,三,五")

    def test_slots_for_weekday_filters(self):
        slots = [{"time": "08:30", "level": 80, "screen": "", "days": [1, 2, 3, 4, 5]},
                 {"time": "20:00", "level": 30, "screen": "", "days": []}]
        sat = mb.slots_for_weekday(slots, 6)
        self.assertEqual([s["time"] for s in sat], ["20:00"])   # 周六只有每天档
        wed = mb.slots_for_weekday(slots, 3)
        self.assertEqual([s["time"] for s in wed], ["08:30", "20:00"])
        # 全都不生效时退回全部，避免无档可判
        only_work = [s for s in slots if s["days"]]
        self.assertEqual(len(mb.slots_for_weekday(only_work, 6)), 1)

    def test_trigger_line_daily_vs_weekly(self):
        daily = mb._ps_trigger_line({"time": "08:30", "days": []})
        self.assertIn("-Daily", daily)
        self.assertNotIn("DaysOfWeek", daily)
        weekly = mb._ps_trigger_line({"time": "08:30", "days": [1, 3, 5]})
        self.assertIn("-Weekly", weekly)
        self.assertIn("Monday,Wednesday,Friday", weekly)
        self.assertIn("-WeeksInterval 1", weekly)
        # 全 7 天按每天注册，与旧版注册结果一致
        all_days = mb._ps_trigger_line({"time": "08:30", "days": [1, 2, 3, 4, 5, 6, 7]})
        self.assertIn("-Daily", all_days)

    def test_xml_fingerprint_parses_daily_and_weekly(self):
        xml = """
        <Triggers>
          <CalendarTrigger>
            <StartBoundary>2026-11-27T08:30:00</StartBoundary>
            <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
          </CalendarTrigger>
          <CalendarTrigger>
            <StartBoundary>2026-11-27T20:00:00</StartBoundary>
            <ScheduleByWeek>
              <DaysOfWeek><Saturday /><Sunday /></DaysOfWeek>
              <WeeksInterval>1</WeeksInterval>
            </ScheduleByWeek>
          </CalendarTrigger>
        </Triggers>
        """
        fp = mb._xml_trigger_fingerprint(xml)
        self.assertEqual(fp, [(510, frozenset()), (1200, frozenset({6, 7}))])

    def test_config_fingerprint_matches_equivalent_xml(self):
        """配置"每天"与任务的 Daily 触发器必须判为一致，否则每次启动都重建。"""
        slots = [{"time": "08:30", "level": 80, "screen": "", "days": []}]
        xml = """<CalendarTrigger>
          <StartBoundary>2026-11-27T08:30:00</StartBoundary>
          <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
        </CalendarTrigger>"""
        self.assertEqual(mb._slot_trigger_fingerprint(slots),
                         mb._xml_trigger_fingerprint(xml))

    def test_next_run_respects_weekday(self):
        """周五 20:30 时，"仅周一"的档不能报成"明天"。"""
        now = datetime(2026, 11, 27, 20, 30)          # 周五
        self.assertEqual(
            mb._next_run_text([510], now=now, days_by_min={510: frozenset({1})}),
            "周一 08:30")
        self.assertEqual(
            mb._next_run_text([510], now=now,
                              days_by_min={510: frozenset({1, 2, 3, 4, 5})}),
            "周一 08:30")
        # 每天的行为与旧版一致
        self.assertEqual(
            mb._next_run_text([510], now=now, days_by_min={510: frozenset()}),
            "明天 08:30")
        self.assertEqual(mb._next_run_text([1260], now=now), "今天 21:00")
        # 周六的档 = 明天
        self.assertEqual(
            mb._next_run_text([540], now=now, days_by_min={540: frozenset({6})}),
            "明天 09:00")

    def test_days_by_min_from_fp(self):
        fp = [(510, frozenset({1, 2})), (510, frozenset({3})), (1260, frozenset())]
        got = mb._days_by_min_from_fp(fp)
        self.assertEqual(got[510], frozenset({1, 2, 3}))
        self.assertEqual(got[1260], frozenset())


class MainDispatchTest(unittest.TestCase):
    """R4-5：main() 拆成 _run_cli/_start_gui 后，CLI 分流不能变形。"""

    def test_base_reexports(self):
        self.assertIs(mb.App, app_base_mod.App)
        self.assertIs(mb.main, app_base_mod.main)
        self.assertIs(mb._route_wheel, app_base_mod._route_wheel)

    def test_unknown_or_empty_falls_through(self):
        self.assertFalse(app_base_mod._run_cli([]))
        self.assertFalse(app_base_mod._run_cli(["--not-a-command"]))

    def test_list_dispatches_and_returns_true(self):
        with unittest.mock.patch.object(app_cli_entry_mod, "cli_list") as fn:
            self.assertTrue(app_base_mod._run_cli(["--list"]))
            fn.assert_called_once_with()

    def test_screen_status_uses_live_verdict(self):
        with unittest.mock.patch.object(
                app_cli_entry_mod, "load_config", return_value={"x": 1}), \
                unittest.mock.patch.object(
                    app_cli_entry_mod, "screen_verdict",
                    return_value={"text": "亮着", "detail": ""}) as verdict, \
                unittest.mock.patch.object(app_cli_entry_mod, "_out"):
            self.assertTrue(app_base_mod._run_cli(["--screen", "status"]))
            verdict.assert_called_once_with({"x": 1})


class CliSmokeTest(unittest.TestCase):
    """v2.03.0 P0：把三条只读 CLI 的"能跑通 + 有该有的字段"钉住。

    刻意**不比对具体数值**：`--selftest` 含当前时间点，`--list`/`--diag`
    含本机显示器与路径。逐字基线跨机器必挂，维护成本高于收益；
    这里只保证"重构后命令还能跑、输出结构没塌"。
    """

    @classmethod
    def setUpClass(cls):
        cls.py = sys.executable
        cls.script = os.path.join(os.path.dirname(os.path.dirname(
            os.path.abspath(__file__))), "monitor_brightness.py")

    def _run(self, *args, env=None):
        import subprocess
        return subprocess.run([self.py, self.script, *args],
                              capture_output=True, text=True, timeout=60,
                              encoding="utf-8", errors="replace",
                              env=env)

    def test_selftest_runs(self):
        r = self._run("--selftest")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("配置：", r.stdout)
        self.assertIn("当前档：", r.stdout)
        # 判定表至少有时刻行
        self.assertRegex(r.stdout, r"\d{2}:\d{2} -> \d+%")

    def test_selftest_survives_non_utf8_code_page(self):
        """v2.06.1：输出被重定向时子进程继承系统代码页（CI runner 是 cp1252）。

        以前 `_out` 里 `except Exception: pass` 把 UnicodeEncodeError 吞掉，
        含中文的行**整行消失**：`--selftest` 只剩纯 ASCII 的档位表，
        `--diag` 只剩几行英文。GitHub Actions 的 repo-check 从 v2.04.6
        起一直红在这里。现在入口把 stdio 固定成 UTF-8，中文行必须还在。
        """
        env = dict(os.environ, PYTHONIOENCODING="cp1252")
        r = self._run("--selftest", env=env)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("配置：", r.stdout)
        self.assertIn("当前档：", r.stdout)

    def test_list_runs(self):
        r = self._run("--list")
        self.assertEqual(r.returncode, 0, r.stderr)
        # 无显示器的机器允许输出为空，但不能崩
        if r.stdout.strip():
            self.assertRegex(r.stdout, r"^\d+: \d+×\d+")

    def test_diag_runs(self):
        r = self._run("--diag")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("诊断报告", r.stdout)
        self.assertIn("Python " + ".".join(str(v) for v in sys.version_info[:3])[:4],
                      r.stdout)


class SnapshotScheduleTest(TempConfigCase):
    """v2.05.1：一条快照一个计划任务，任务名与 action 都带 id（走查 K-01/K-02）。"""

    def _cfg(self):
        return {"enabled": True,
                "snapshot_templates": [
                    {"id": "t1", "name": "串流", "screens": [{"anchor": "a"}]},
                    {"id": "t2", "name": "工作", "screens": [{"anchor": "a"}]}],
                "snapshot_schedules": [
                    {"id": "ab12cd34", "template": "t1", "time": "22:00", "days": []},
                    {"id": "ef56ab78", "template": "t2", "time": "09:00", "days": [1, 2]},
                ]}

    def test_each_task_gets_its_own_windows_task_and_action(self):
        script = snap_mod.build_register_script(self._cfg())
        self.assertIn("MonitorBrightness_Snapshot_ab12cd34", script)
        self.assertIn("MonitorBrightness_Snapshot_ef56ab78", script)
        self.assertIn("--apply-snapshot-schedule ab12cd34", script)
        self.assertIn("--apply-snapshot-schedule ef56ab78", script)
        self.assertIn("REGISTER_OK", script)

    def test_trigger_kind_follows_days(self):
        script = snap_mod.build_register_script(self._cfg())
        self.assertIn("-Daily", script)
        self.assertIn("-Weekly", script)

    def test_register_script_removes_tasks_not_in_config(self):
        script = snap_mod.build_register_script(self._cfg())
        self.assertIn("$keep", script)
        self.assertIn("-like 'MonitorBrightness_Snapshot_*'", script)
        self.assertIn("Is-Mine", script)

    def test_unregister_script_matches_prefix(self):
        script = snap_mod.build_unregister_script()
        self.assertIn("Is-Mine", script)
        self.assertIn("UNREGISTER_OK", script)
        # v2.08.2：通配注销已删除 —— 它会连对账任务、档位任务、别的安装的任务一起删
        self.assertNotIn("-like 'MonitorBrightness*'", script)
        self.assertNotIn("-like 'MonitorBrightness_Snapshot*'", script)

    def test_status_text_respects_days(self):
        cfg = {"enabled": True,
               "snapshot_templates": [{"id": "t1", "name": "只在周一",
                                       "screens": [{"anchor": "a"}]}],
               "snapshot_schedules": [{"id": "x1", "template": "t1",
                                       "time": "08:00", "days": [1]}]}
        now = datetime(2026, 11, 30, 12, 0)          # 周一 12:00，今天 08:00 已过
        text = snap_mod.task_status_text(cfg, now)
        self.assertIn("12-07 08:00", text)
        self.assertIn("只在周一", text)

    def test_status_text_disabled_and_empty(self):
        self.assertEqual(snap_mod.task_status_text({"enabled": False}), "快照任务未启用")
        self.assertEqual(snap_mod.task_status_text({"enabled": True,
                                                    "snapshot_schedules": []}),
                         "还没有定时恢复")


class SnapshotTaskStatusTest(unittest.TestCase):
    """v2.07.0：每条计划的真实执行状态 —— 查询、解析、结果码翻译。

    这一组的价值在于：Windows 的"任务成功完成"**不代表** action 成功，
    唯一可信的是 action 返回码；`0x41303` 是"尚未运行"而不是失败。
    把这两条钉住，界面才不会撒谎。
    """

    def test_status_query_script_shape(self):
        script = snap_mod.build_status_query_script()
        self.assertIn("Get-ScheduledTaskInfo", script)
        self.assertIn("LastTaskResult", script)
        self.assertIn("TASK=", script)

    def test_parse_status_output(self):
        text = "\n".join([
            "TASK=MonitorBrightness_Snapshot_ab12cd34|2026-11-30 21:00|0|"
            "2026-12-01 21:00|Ready",
            "TASK=MonitorBrightness_Snapshot_deadbeef|NEVER|267011|NONE|Ready",
            "TASK=MonitorBrightness_SelfCheck|NEVER|267011|2026-12-01 03:10|Ready",
            "TASK=MonitorBrightness_Snapshot_yyy|2026-11-30 21:00|oops|NONE|Ready",
            "无关输出",
        ])
        got = snap_mod.parse_status_output(text)
        self.assertEqual(sorted(got), ["ab12cd34", "deadbeef"])
        self.assertEqual(got["ab12cd34"]["last_run"], "2026-11-30 21:00")
        self.assertEqual(got["ab12cd34"]["result"], 0)
        self.assertEqual(got["ab12cd34"]["state"], "Ready")
        self.assertEqual(got["deadbeef"]["last_run"], "")      # NEVER → 空
        self.assertEqual(got["deadbeef"]["next_run"], "")      # NONE  → 空

    def test_result_text_translation(self):
        self.assertEqual(snap_mod.result_text(0), "成功")
        self.assertEqual(snap_mod.result_text(0x41303), "尚未运行")
        self.assertEqual(snap_mod.result_text(267011), "尚未运行")   # 同一码的十进制写法
        self.assertEqual(snap_mod.result_text(1), "失败（程序返回 1）")
        self.assertEqual(snap_mod.result_text(0x80070005), "拒绝访问")

    def test_describe_status(self):
        self.assertIn("未注册", snap_mod.describe_status(None))
        self.assertIn("已禁用", snap_mod.describe_status(
            {"state": "Disabled", "result": 0, "last_run": "", "next_run": ""}))
        self.assertEqual(
            snap_mod.describe_status({"state": "Ready", "result": 267011,
                                      "last_run": "", "next_run": "2026-12-01 21:00"}),
            "正常运行，等待首次执行 · 计划中：12-01 21:00")
        self.assertEqual(
            snap_mod.describe_status({"state": "Ready", "result": 0,
                                      "last_run": "2026-11-30 21:00",
                                      "next_run": "2026-12-01 21:00"}),
            "正常运行 · 上次 11-30 21:00 成功 · 计划中：12-01 21:00")
        self.assertEqual(
            snap_mod.describe_status({"state": "Ready", "result": 1,
                                      "last_run": "2026-11-30 21:00",
                                      "next_run": ""}),
            "上次 11-30 21:00 失败（程序返回 1） · 没有后续计划")

    def test_register_script_has_retry_and_daily_selfcheck(self):
        cfg = {"snapshot_templates": [{"id": "t1", "name": "双屏", "screens": []}],
               "snapshot_schedules": [{"id": "ab12cd34", "template": "t1",
                                       "time": "21:00", "days": []}]}
        script = snap_mod.build_register_script(cfg)
        self.assertIn("-RestartCount 3", script)
        self.assertIn("-RestartInterval", script)
        self.assertIn("MonitorBrightness_SelfCheck", script)
        self.assertIn("--ensure-snapshot-schedule", script)

    def test_unregister_script_removes_selfcheck(self):
        self.assertIn("MonitorBrightness_SelfCheck",
                      snap_mod.build_unregister_script())


class SnapshotStatusGlueTest(unittest.TestCase):
    """v2.07.0：查询结果 → 界面文字这一步，两条容易撒谎的路径必须钉住。"""

    def test_missing_task_and_query_failure(self):
        from app.snapshot_actions import _SnapshotActions

        calls = []
        panel = types.SimpleNamespace(set_plan_status=calls.append)
        rows = [{"id": "aa", "template": "t1", "time": "21:00"},
                {"id": "bb", "template": "t1", "time": "22:00"}]
        fake = types.SimpleNamespace(
            cfg={"snapshot_schedules": rows},
            _schedules=lambda: rows,
            sch_panel=panel, _task_status_busy=True)

        _SnapshotActions._finish_task_status(
            fake, {"aa": {"state": "Ready", "result": 0,
                          "last_run": "2026-11-30 21:00",
                          "next_run": "2026-12-01 21:00"}}, allow_reconcile=False)
        texts = calls[-1]
        self.assertIn("成功", texts["aa"])
        self.assertIn("未注册", texts["bb"])           # 配置里有、Windows 里没有
        self.assertFalse(fake._task_status_busy)

        _SnapshotActions._finish_task_status(fake, None, allow_reconcile=False)
        self.assertIsNone(calls[-1])


class SnapshotAutoReconcileTest(unittest.TestCase):
    """v2.07.1：刷新即对账 —— 但只在真的不一致时才写系统。

    每次刷新都全量重建会让 5 条计划 + 对账任务各跑一次 Set-ScheduledTask，
    既慢又可能撞上正在运行的那条；所以先比对，一致就一个写操作都不做。
    """

    def _fake(self, cfg, calls, checked=True):
        fake = types.SimpleNamespace(
            cfg=cfg,
            _schedules=lambda: list(cfg.get("snapshot_schedules") or []),
            status_var=types.SimpleNamespace(set=lambda t: calls.append(t)),
            run_bg=lambda job, cb: calls.append("bg"),
            _snapshot_checked=checked,
            _finish_auto_reconcile=lambda r: calls.append("done"))
        # 把被测方法挂上去：_maybe_reconcile 内部会调 self._reconcile_gap
        fake._reconcile_gap = lambda m: snap_actions._SnapshotActions._reconcile_gap(
            fake, m)
        return fake

    def test_gap_aligned_is_empty(self):
        cfg = {"enabled": True, "snapshot_schedules": [{"id": "aa"}]}
        fake = self._fake(cfg, [])
        self.assertEqual(
            snap_actions._SnapshotActions._reconcile_gap(fake, {"aa": {}}),
            (set(), set()))

    def test_gap_missing_and_orphan(self):
        cfg = {"enabled": True, "snapshot_schedules": [{"id": "aa"}, {"id": "bb"}]}
        fake = self._fake(cfg, [])
        missing, orphans = snap_actions._SnapshotActions._reconcile_gap(
            fake, {"bb": {}, "cc": {}})
        self.assertEqual(missing, {"aa"})
        self.assertEqual(orphans, {"cc"})

    def test_gap_disabled_means_no_reconcile(self):
        """关闭状态不维护也不清理：以前这里返回"全部都是多余"，一次刷新就删空。"""
        cfg = {"enabled": False, "snapshot_schedules": [{"id": "aa"}]}
        fake = self._fake(cfg, [])
        self.assertEqual(
            snap_actions._SnapshotActions._reconcile_gap(fake, {"aa": {}}),
            (set(), set()))

    def test_disabled_never_writes(self):
        cfg = {"enabled": False, "snapshot_schedules": [{"id": "aa"}]}
        calls = []
        fake = self._fake(cfg, calls)
        snap_actions._SnapshotActions._maybe_reconcile(fake, {"aa": {}, "bb": {}})
        self.assertEqual(calls, [])

    def test_orphans_are_reported_not_deleted(self):
        """系统里多出来的任务只报告：刷新一下不替用户做删除决定。"""
        cfg = {"enabled": True, "snapshot_schedules": [{"id": "aa"}]}
        calls = []
        fake = self._fake(cfg, calls)
        with unittest.mock.patch.object(snap_actions, "_write_event_log") as log:
            snap_actions._SnapshotActions._maybe_reconcile(fake, {"aa": {}, "zz": {}})
        self.assertEqual(calls.count("bg"), 0, "只有多余项时不许写系统")
        self.assertTrue(any("未删除" in c for c in calls), calls)
        self.assertIn("未删除", log.call_args[0][0])

    def test_no_write_when_aligned(self):
        cfg = {"enabled": True, "snapshot_schedules": [{"id": "aa"}]}
        calls = []
        fake = self._fake(cfg, calls)
        snap_actions._SnapshotActions._maybe_reconcile(fake, {"aa": {}})
        self.assertEqual(calls, [])          # 一致就什么都不做

    def test_write_once_on_drift(self):
        cfg = {"enabled": True, "snapshot_schedules": [{"id": "aa"}]}
        calls = []
        fake = self._fake(cfg, calls)
        snap_actions._SnapshotActions._maybe_reconcile(fake, {})   # 缺 aa
        self.assertEqual(calls.count("bg"), 1)
        self.assertIn("正在自动对齐", calls[0])
        # 正在进行时不重复触发
        snap_actions._SnapshotActions._maybe_reconcile(fake, {})
        self.assertEqual(calls.count("bg"), 1)

    def test_skips_before_startup_check(self):
        """启动自检还没跑之前不对账：两路同时 Set 同一批任务纯属浪费。"""
        cfg = {"enabled": True, "snapshot_schedules": [{"id": "aa"}]}
        calls = []
        fake = self._fake(cfg, calls, checked=False)
        snap_actions._SnapshotActions._maybe_reconcile(fake, {})      # 缺 aa 也不动
        self.assertEqual(calls, [])

    def test_skips_while_autocheck_busy(self):
        """启动自检还在跑时，刷新对账也让路，避免两路同时写。"""
        cfg = {"enabled": True, "snapshot_schedules": [{"id": "aa"}]}
        calls = []
        fake = self._fake(cfg, calls)
        fake._autocheck_busy = True
        snap_actions._SnapshotActions._maybe_reconcile(fake, {})
        self.assertEqual(calls, [])


class SnapshotTaskMatchTest(TempConfigCase):
    """v2.15.x：启动前读本地 XML 对账，一致就零写入。"""

    def _cfg(self):
        return {
            "enabled": True,
            "snapshot_schedules": [{"id": "aa", "time": "08:30", "days": []}],
            "snapshot_templates": [],
        }

    def _xml(self, command, arguments, minutes, days=None):
        days = days or []
        day_xml = ""
        if days:
            names = ("Monday", "Tuesday", "Wednesday", "Thursday",
                     "Friday", "Saturday", "Sunday")
            day_xml = "<DaysOfWeek>%s</DaysOfWeek>" % "".join(
                "<%s />" % names[d - 1] for d in days)
        hh, mm = divmod(minutes, 60)
        return (
            '<?xml version="1.0" encoding="UTF-16"?>'
            "<Task><Triggers><CalendarTrigger>"
            "<StartBoundary>2026-12-15T%02d:%02d:00</StartBoundary>%s"
            "<Enabled>true</Enabled></CalendarTrigger></Triggers>"
            "<Settings><Enabled>true</Enabled>"
            "<StartWhenAvailable>true</StartWhenAvailable>"
            "<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"
            "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"
            "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>"
            "<ExecutionTimeLimit>PT10M</ExecutionTimeLimit>"
            "<RestartOnFailure><Interval>PT1M</Interval><Count>3</Count>"
            "</RestartOnFailure></Settings>"
            "<Actions Context=\"Author\"><Exec><Command>%s</Command>"
            "<Arguments>%s</Arguments></Exec></Actions></Task>"
            % (hh, mm, day_xml, html.escape(command), html.escape(arguments)))

    def _xml_map(self, cfg):
        s = cfg["snapshot_schedules"][0]
        exe, arg = snap_mod._action_for("--apply-snapshot-schedule %s" % s["id"])
        xmls = {snap_mod.task_name(s): self._xml(exe, arg, 8 * 60 + 30)}
        exe, arg = snap_mod._action_for("--ensure-snapshot-schedule")
        xmls[snap_mod.SELF_CHECK] = self._xml(exe, arg, 3 * 60 + 10)
        return xmls

    def _inspect(self, cfg, xmls):
        with unittest.mock.patch.object(
                snap_mod, "_read_task_xml",
                side_effect=lambda name: xmls.get(name, "")):
            return snap_mod.inspect_snapshot_tasks(cfg)

    def test_all_match(self):
        cfg = self._cfg()
        matched, problems, foreign = self._inspect(cfg, self._xml_map(cfg))
        self.assertTrue(matched, problems)
        self.assertEqual(problems, [])
        self.assertEqual(foreign, [])

    def test_missing_selfcheck_is_problem(self):
        cfg = self._cfg()
        xmls = self._xml_map(cfg)
        xmls.pop(snap_mod.SELF_CHECK)
        matched, problems, foreign = self._inspect(cfg, xmls)
        self.assertFalse(matched)
        self.assertTrue(problems)
        self.assertEqual(foreign, [])

    def test_foreign_action_is_not_touched(self):
        cfg = self._cfg()
        xmls = self._xml_map(cfg)
        name = snap_mod.task_name(cfg["snapshot_schedules"][0])
        xmls[name] = self._xml(
            sys.executable, "--apply-snapshot-schedule aa", 8 * 60 + 30)
        matched, problems, foreign = self._inspect(cfg, xmls)
        self.assertFalse(matched)
        self.assertIn(name, foreign)

    def test_missing_action_path_is_takeover(self):
        cfg = self._cfg()
        xmls = self._xml_map(cfg)
        name = snap_mod.task_name(cfg["snapshot_schedules"][0])
        xmls[name] = self._xml(
            r"C:\__mb_missing_4f3a__\MonitorBrightness.exe",
            "--apply-snapshot-schedule aa", 8 * 60 + 30)
        matched, problems, foreign = self._inspect(cfg, xmls)
        self.assertFalse(matched)
        self.assertEqual(foreign, [])
        self.assertTrue(problems)


class SnapshotStartupNoWipeTest(unittest.TestCase):
    """v2.08.1：启动自检绝不能注销任务。

    实测事故：exe 单独复制到 `D://Tool//` 双击（旁边没有 config.json，程序就地建了
    一份空配置），900ms 后的启动自检按"未启用 → 注销全部"的规则，把另一份安装
    注册的 5 条计划任务连同对账任务一起删了 —— 用户在任务计划程序里只看到空白，
    而配置其实一条没丢。
    """

    def _patch(self):
        return (unittest.mock.patch.object(snap_mod, "unregister_snapshot_tasks"),
                unittest.mock.patch.object(snap_mod, "register_snapshot_tasks"))

    def test_disabled_config_deletes_nothing(self):
        with self._patch()[0] as un, self._patch()[1] as reg:
            ok, msg = snap_mod.sync_snapshot_tasks(
                {"enabled": False, "snapshot_schedules": [{"id": "aa"}]})
        self.assertTrue(ok)
        un.assert_not_called()
        reg.assert_not_called()
        self.assertIn("不做任何改动", msg)

    def test_no_plans_deletes_nothing(self):
        with self._patch()[0] as un, self._patch()[1] as reg:
            ok, _msg = snap_mod.sync_snapshot_tasks(
                {"enabled": True, "snapshot_schedules": []})
        self.assertTrue(ok)
        un.assert_not_called()
        reg.assert_not_called()

    def test_enabled_config_registers(self):
        with self._patch()[0] as un, self._patch()[1] as reg, \
                unittest.mock.patch.object(
                    snap_mod, "inspect_snapshot_tasks",
                    return_value=(False, ["缺任务"], [])):
            reg.return_value = (True, "REGISTER_OK")
            ok, out = snap_mod.sync_snapshot_tasks(
                {"enabled": True, "snapshot_schedules": [{"id": "aa"}]})
        self.assertTrue(ok)
        self.assertEqual(out, "REGISTER_OK")
        reg.assert_called_once()
        un.assert_not_called()

    def test_matched_config_skips_registration(self):
        """v2.15.x：XML 对账一致 → 启动零写入，不启动 PowerShell。"""
        with self._patch()[0] as un, self._patch()[1] as reg, \
                unittest.mock.patch.object(
                    snap_mod, "inspect_snapshot_tasks",
                    return_value=(True, [], [])):
            ok, out = snap_mod.sync_snapshot_tasks(
                {"enabled": True, "snapshot_schedules": [{"id": "aa"}]})
        self.assertTrue(ok)
        self.assertTrue(out.startswith(snap_mod.SYNC_SKIP_PREFIX))
        self.assertIn("一致", out)
        reg.assert_not_called()
        un.assert_not_called()

    def test_foreign_tasks_skip_registration(self):
        """另一份安装的任务（action 路径仍存在）一律不 Set。"""
        with self._patch()[0] as un, self._patch()[1] as reg, \
                unittest.mock.patch.object(
                    snap_mod, "inspect_snapshot_tasks",
                    return_value=(False, [], ["MonitorBrightness_Snapshot_aa"])):
            ok, out = snap_mod.sync_snapshot_tasks(
                {"enabled": True, "snapshot_schedules": [{"id": "aa"}]})
        self.assertTrue(ok)
        self.assertIn("不属于本安装", out)
        reg.assert_not_called()
        un.assert_not_called()

    def test_startup_check_goes_through_sync(self):
        """接线防呆：启动自检走的是 sync（只补），不是能回收的 apply。"""
        calls = []
        fake = types.SimpleNamespace(
            cfg={"enabled": False, "snapshot_schedules": []},
            _snapshot_checked=False,
            status_var=types.SimpleNamespace(set=lambda t: calls.append(t)),
            sch_panel=types.SimpleNamespace(set_task_status=lambda t: None),
            refresh_snapshot_task_status=lambda: calls.append("refresh"),
            _finish_snapshot_autocheck=lambda r: calls.append("done"),
            run_bg=lambda job, done, busy=False: done(job()))
        with unittest.mock.patch.object(
                snap_actions, "sync_snapshot_tasks", return_value=(True, "ok")) as syn, \
                unittest.mock.patch.object(
                    snap_actions, "apply_snapshot_tasks") as ens:
            snap_actions._SnapshotActions._start_snapshot_auto_checks(fake)
        syn.assert_called_once()
        ens.assert_not_called()


class SnapshotOwnershipTest(TempConfigCase):
    """v2.08.2：删除必须先证明归属 —— 只删本安装建的任务。

    事故现场：一份空配置的便携拷贝启动，按名字前缀把另一份安装的 5 条任务删干净。
    修法不是"少删"，而是"删之前先读任务 action 里的 exe 路径"：
    Windows 早就替我们存了属主指针，以前我们没用，反而去猜名字。
    """

    CFG = {"enabled": True,
           "snapshot_templates": [{"id": "t1", "name": "串流", "screens": []}],
           "snapshot_schedules": [{"id": "ab12cd34", "template": "t1",
                                   "time": "22:00", "days": []}]}

    def _scripts(self):
        return {
            "register": snap_mod.build_register_script(self.CFG),
            "register_only": snap_mod.build_register_script(self.CFG, prune=False),
            "unregister": snap_mod.build_unregister_script(),
        }

    def test_every_unregister_is_behind_ownership_check(self):
        """反向断言：任何 Unregister 前面都必须先过 Is-Mine，不许只凭名字删。"""
        for name in ("register", "unregister"):
            script = self._scripts()[name]
            pos = 0
            seen = 0
            while True:
                i = script.find("Unregister-ScheduledTask", pos)
                if i < 0:
                    break
                seen += 1
                check = script.rfind("if (-not (Is-Mine $t)) { continue }", 0, i)
                loop = script.rfind("foreach ($t in", 0, i)
                self.assertGreater(check, loop,
                                   "%s 脚本里这条 Unregister 没经过归属校验" % name)
                pos = i + 1
            self.assertEqual(seen, 1, "%s 脚本里应当只有一处删除" % name)

    def test_ownership_check_carries_exe_and_script_path(self):
        exe, script_path = snap_mod.owner_signature()
        self.assertEqual(exe, snap_mod._action_for("")[0])
        text = self._scripts()["register"]
        self.assertIn("function Is-Mine", text)
        self.assertIn(snap_mod._ps_quote(exe), text)
        if not getattr(sys, "frozen", False):
            # 源码态 Execute 是 pythonw.exe，多个检出完全一样 —— 必须再比脚本路径
            self.assertTrue(script_path.endswith("monitor_brightness.py"))
            self.assertIn(snap_mod._ps_quote(script_path), text)

    def test_other_install_task_would_be_skipped(self):
        """语义复刻：Execute 指向别人 → 判定为不属于本安装 → 不删。"""
        exe, script_path = snap_mod.owner_signature()

        def mine(task):
            act = (task.get("Actions") or [None])[0]
            if not act:
                return False
            got = str(act.get("Execute") or "").replace('"', "").strip().lower()
            if got != exe.lower():
                return False
            if script_path:
                return script_path.lower() in str(act.get("Arguments") or "").lower()
            return True

        self.assertTrue(mine({
            "TaskName": "MonitorBrightness_Snapshot_ab12cd34",
            "Actions": [{"Execute": '"%s"' % exe,
                         "Arguments": '"%s" --apply-snapshot-schedule ab12cd34'
                                      % script_path}]}))
        self.assertFalse(mine({
            "TaskName": "MonitorBrightness_Snapshot_deadbeef",
            "Actions": [{"Execute": r"D:\other\Light.exe",
                         "Arguments": "--apply-snapshot-schedule deadbeef"}]}))
        self.assertFalse(mine({"TaskName": "x", "Actions": []}))

    def test_driver_family_is_never_touched(self):
        """档位族是另一套功能，快照不归它管 —— 任何脚本里都不许出现。"""
        for name, script in self._scripts().items():
            self.assertNotIn("MonitorBrightness_Schedule", script, name)
            self.assertNotIn("MonitorBrightness_CatchUp", script, name)

    def test_sync_script_has_no_delete(self):
        self.assertNotIn("Unregister", self._scripts()["register_only"])

    def test_parse_pruned(self):
        out = "\n".join(["REGISTER_OK",
                         "PRUNED=MonitorBrightness_Snapshot_aa",
                         "PRUNED=MonitorBrightness_Snapshot_aa",
                         "PRUNED=MonitorBrightness_Snapshot_bb",
                         "TASKS=2"])
        self.assertEqual(snap_mod.parse_pruned(out),
                         ["MonitorBrightness_Snapshot_aa",
                          "MonitorBrightness_Snapshot_bb"])
        self.assertEqual(snap_mod.parse_pruned(""), [])
        self.assertEqual(snap_mod.parse_pruned(None), [])

    def test_prune_is_written_to_event_log(self):
        """删了哪几条必须留痕 —— 事故当天就是查不到这一行。"""
        fake = types.SimpleNamespace()
        n = snap_actions._SnapshotActions._log_pruned(
            fake, "PRUNED=MonitorBrightness_Snapshot_aa\nPRUNED=MonitorBrightness_Snapshot_bb")
        self.assertEqual(n, 2)
        with open(mb.EVENTS_FILE, "r", encoding="utf-8") as f:
            text = f.read()
        self.assertIn("回收 2 条", text)
        self.assertIn("MonitorBrightness_Snapshot_aa", text)

    def test_apply_without_disable_intent_deletes_nothing(self):
        """保存/删计划这类路径：未启用时什么都不做，不替用户删任务。"""
        with unittest.mock.patch.object(
                snap_mod, "unregister_snapshot_tasks") as un, \
                unittest.mock.patch.object(snap_mod, "register_snapshot_tasks") as reg:
            ok, msg = snap_mod.apply_snapshot_tasks(
                {"enabled": False, "snapshot_schedules": [{"id": "aa"}]},
                allow_disable=False)
        self.assertTrue(ok)
        un.assert_not_called()
        reg.assert_not_called()
        self.assertIn("不做任何改动", msg)

    def test_apply_with_disable_intent_clears(self):
        with unittest.mock.patch.object(
                snap_mod, "unregister_snapshot_tasks",
                return_value=(True, "UNREGISTER_OK")) as un:
            ok, msg = snap_mod.apply_snapshot_tasks(
                {"enabled": False, "snapshot_schedules": []})
        self.assertTrue(ok)
        un.assert_called_once()
        self.assertIn("已清理", msg)

    def test_nothing_pruned_writes_nothing(self):
        fake = types.SimpleNamespace()
        self.assertEqual(
            snap_actions._SnapshotActions._log_pruned(fake, "REGISTER_OK"), 0)


class SharedTaskAdapterTest(TempConfigCase):
    """架构治理 P1：PowerShell 计划任务原语收口到 core.task_scheduler。"""

    def _register(self, **over):
        cfg = mb.default_config()
        cfg.update(over)
        return mb.build_register_script(cfg)

    def test_both_families_share_one_adapter(self):
        """两族用的引号/触发器/settings 原语必须是同一份实现（DRY）。"""
        self.assertIs(schedule_mod._ps_quote, task_sched_mod._ps_quote)
        self.assertIs(snap_mod._ps_quote, schedule_mod._ps_quote)
        self.assertIs(snap_mod._ps_trigger_expr, schedule_mod._ps_trigger_expr)
        self.assertIs(snap_mod._ps_script, schedule_mod._ps_script)
        self.assertIs(schedule_mod._task_definition, task_sched_mod._task_definition)
        self.assertIs(snap_mod._read_task_xml, task_sched_mod._read_task_xml)

    def test_action_builder_shared(self):
        exe, arg = schedule_mod._task_action(mb.default_config())
        want_exe, want_arg = task_sched_mod.task_action("--apply-schedule", schedule_mod.__file__)
        self.assertEqual(exe, want_exe)
        self.assertEqual(arg, want_arg)
        self.assertIn("--apply-schedule", arg)

    def test_schedule_register_scripts_carry_ownership_guard(self):
        for catch_up in (True, False):
            script = self._register(catch_up_on_logon=catch_up)
            self.assertIn("function Is-Mine", script)
            self.assertIn("function Test-CanTake", script)
            self.assertIn("REBUILT=SKIPPED_FOREIGN", script)
            if catch_up:
                self.assertIn("CATCHUP=SKIPPED_FOREIGN", script)
            self.assertIn("if (-not (Test-CanTake $t)) { continue }", script)

    def test_schedule_unregister_never_deletes_by_name_only(self):
        """档位族清理：每条 Unregister 之前必须有归属/接管判据，不能只凭名字删。"""
        script = schedule_mod.build_unregister_script()
        self.assertIn("function Is-Mine", script)
        self.assertIn("function Test-CanTake", script)
        self.assertIn("UNREGISTER_OK", script)
        pos = 0
        seen = 0
        while True:
            i = script.find("Unregister-ScheduledTask", pos)
            if i < 0:
                break
            seen += 1
            guard = script.rfind("if (-not (Test-CanTake $t)) { continue }", 0, i)
            self.assertGreaterEqual(guard, 0, "unregister 前缺少归属校验")
            pos = i + 1
        self.assertGreaterEqual(seen, 1)
        self.assertNotIn("foreach ($n in @(", script)

    def test_foreign_install_task_is_not_mine(self):
        """语义复刻：action 指向别家 exe → 不属于本安装，注册/清理都会跳过。"""
        exe, script_path = schedule_mod.owner_signature(mb.__file__)
        xml = (
            "<Task><Actions><Exec>"
            "<Command>D:\\OtherInstall\\MonitorBrightness.exe</Command>"
            "<Arguments>--apply-schedule</Arguments>"
            "</Exec></Actions></Task>")
        command, arguments = mb._task_definition(xml)
        self.assertNotEqual(os.path.normcase(command), os.path.normcase(exe))
        self.assertNotIn("OtherInstall", exe)
        self.assertIn("monitor_brightness.py", script_path)
        self.assertFalse(task_sched_mod.is_owner_match(
            exe, script_path, command, arguments))
        # 别家 exe 仍在 → 不可接管（不删、不改注册）
        self.assertFalse(task_sched_mod.can_take(
            exe, script_path, command, arguments,
            path_exists=lambda p: True))
        # 旧构建目录已不存在 → 允许接管本安装历史残留
        self.assertTrue(task_sched_mod.can_take(
            exe, script_path, "D:\\OldBuild\\MonitorBrightness.exe",
            "--apply-schedule", path_exists=lambda p: False))
        # 本安装（同 exe + 同脚本路径）→ 归属本安装
        self.assertTrue(task_sched_mod.is_owner_match(
            exe, script_path, exe, '"%s" --apply-schedule' % script_path))
