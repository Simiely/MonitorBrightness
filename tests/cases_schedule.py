# -*- coding: utf-8 -*-
"""档位计划任务测试（P3 按行为域拆分）；由 tests/test_core.py 聚合运行。"""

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
        exe, arg = mb.task_action_for(cfg)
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
        exe, arg = mb.task_action_for(cfg)
        self.assertTrue(exe)
        self.assertIn("--apply-schedule", arg)
        sig = mb.task_signature(cfg)
        self.assertIn(os.path.normcase(os.path.abspath(exe)), sig)

    def test_definition_parses_quoted_arguments(self):
        xml = ('<Actions><Exec><Command>C:\\Program Files\\x.exe</Command>'
               '<Arguments>&quot;D:\\a b\\s.py&quot; --apply-schedule</Arguments>'
               "</Exec></Actions>")
        cmd, args = mb.task_definition(xml)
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
        """R3-2 把 read_task_xml 搬进 schedule.py 后，主文件 GUI 仍要能取到它。

        这个回归锁专门防「逐字搬移但漏了再导出」：单测靠 patch_any 能过，
        但真实点击「启用每日定时」会在 mb.read_task_xml 上 NameError。
        """
        self.assertIs(mb.read_task_xml, schedule_mod.read_task_xml)

class RegisterScriptTest(unittest.TestCase):
    """v2.03.0 P0：build_register_script 原为零覆盖。

    这是"定时到点没执行"类故障的唯一源头，重构前必须钉住生成结果。
    """

    def _cfg(self, **kw):
        cfg = mb.default_config()
        cfg["enabled"] = True
        cfg["slots"] = mb.coerce_slots([{"time": "08:30", "level": 80},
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
        cfg["slots"] = mb.coerce_slots([{"time": "08:30", "level": 80,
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
        self.assertEqual(mb.ps_quote("C:\\a'b\\x.exe"), "'C:\\a''b\\x.exe'")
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
            code, out = schedule_mod.run_ps("Write-Output ok", timeout=90)
        self.assertEqual(code, 124)
        self.assertIn("超时", out)

    def test_missing_powershell_returns_127(self):
        with unittest.mock.patch.object(
                task_sched_mod.subprocess, "run",
                side_effect=OSError("access denied")):
            code, out = schedule_mod.run_ps("Write-Output ok")
        self.assertEqual(code, 127)
        self.assertIn("无法启动 PowerShell", out)

    def test_register_tasks_turns_timeout_into_false(self):
        cfg = mb.default_config()
        with unittest.mock.patch.object(
                schedule_mod, "run_ps", return_value=(124, "PowerShell 超时（90s）")):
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
        daily = mb.ps_trigger_line({"time": "08:30", "days": []})
        self.assertIn("-Daily", daily)
        self.assertNotIn("DaysOfWeek", daily)
        weekly = mb.ps_trigger_line({"time": "08:30", "days": [1, 3, 5]})
        self.assertIn("-Weekly", weekly)
        self.assertIn("Monday,Wednesday,Friday", weekly)
        self.assertIn("-WeeksInterval 1", weekly)
        # 全 7 天按每天注册，与旧版注册结果一致
        all_days = mb.ps_trigger_line({"time": "08:30", "days": [1, 2, 3, 4, 5, 6, 7]})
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
        fp = mb.xml_trigger_fingerprint(xml)
        self.assertEqual(fp, [(510, frozenset()), (1200, frozenset({6, 7}))])

    def test_config_fingerprint_matches_equivalent_xml(self):
        """配置"每天"与任务的 Daily 触发器必须判为一致，否则每次启动都重建。"""
        slots = [{"time": "08:30", "level": 80, "screen": "", "days": []}]
        xml = """<CalendarTrigger>
          <StartBoundary>2026-11-27T08:30:00</StartBoundary>
          <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
        </CalendarTrigger>"""
        self.assertEqual(mb.slot_trigger_fingerprint(slots),
                         mb.xml_trigger_fingerprint(xml))

    def test_next_run_respects_weekday(self):
        """周五 20:30 时，"仅周一"的档不能报成"明天"。"""
        now = datetime(2026, 11, 27, 20, 30)          # 周五
        self.assertEqual(
            mb.next_run_text([510], now=now, days_by_min={510: frozenset({1})}),
            "周一 08:30")
        self.assertEqual(
            mb.next_run_text([510], now=now,
                              days_by_min={510: frozenset({1, 2, 3, 4, 5})}),
            "周一 08:30")
        # 每天的行为与旧版一致
        self.assertEqual(
            mb.next_run_text([510], now=now, days_by_min={510: frozenset()}),
            "明天 08:30")
        self.assertEqual(mb.next_run_text([1260], now=now), "今天 21:00")
        # 周六的档 = 明天
        self.assertEqual(
            mb.next_run_text([540], now=now, days_by_min={540: frozenset({6})}),
            "明天 09:00")

    def test_days_by_min_from_fp(self):
        fp = [(510, frozenset({1, 2})), (510, frozenset({3})), (1260, frozenset())]
        got = mb.days_by_min_from_fp(fp)
        self.assertEqual(got[510], frozenset({1, 2, 3}))
        self.assertEqual(got[1260], frozenset())

class MainDispatchTest(unittest.TestCase):
    """R4-5：main() 拆成 run_cli/_start_gui 后，CLI 分流不能变形。"""

    def test_base_reexports(self):
        self.assertIs(mb.App, app_base_mod.App)
        self.assertIs(mb.main, app_base_mod.main)
        self.assertIs(mb.route_wheel, app_base_mod.route_wheel)

    def test_unknown_or_empty_falls_through(self):
        self.assertFalse(app_base_mod.run_cli([]))
        self.assertFalse(app_base_mod.run_cli(["--not-a-command"]))

    def test_list_dispatches_and_returns_true(self):
        with unittest.mock.patch.object(app_cli_entry_mod, "cli_list") as fn:
            self.assertTrue(app_base_mod.run_cli(["--list"]))
            fn.assert_called_once_with()

    def test_screen_status_uses_live_verdict(self):
        with unittest.mock.patch.object(
                app_cli_entry_mod, "load_config", return_value={"x": 1}), \
                unittest.mock.patch.object(
                    app_cli_entry_mod, "screen_verdict",
                    return_value={"text": "亮着", "detail": ""}) as verdict, \
                unittest.mock.patch.object(app_cli_entry_mod, "write_out"):
            self.assertTrue(app_base_mod.run_cli(["--screen", "status"]))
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

        以前 `write_out` 里 `except Exception: pass` 把 UnicodeEncodeError 吞掉，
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
