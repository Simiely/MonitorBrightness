# -*- coding: utf-8 -*-
"""P1-8 拆分出的测试用例；由 tests/test_core.py 聚合运行。"""

from tests.support import setUpModule, tearDownModule  # noqa: F401  模块级夹具必须挂在本模块上
import snapshot_schedule as snap_mod
import app.snapshot_actions as snap_actions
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


class AddButtonRegression(TempConfigCase):
    """点击「＋ 添加时间段」→ 立即创建弹窗、跑事件循环即可见 → 在弹窗里完成一次添加。

    用隐藏的 Tk 构建真实的 SchedulePanel 和真实 SlotEditor，全程不显示窗口、
    不碰显示器。v1.9.0 的教训：只断言列表 +1 不够，必须断言弹窗真的可见。
    """

    def setUp(self):
        super().setUp()
        try:
            import tkinter as tk
        except Exception as e:               # pragma: no cover
            self.skipTest("没有 tkinter：%s" % e)
        try:
            self.root = tk.Tk()
            self.root.withdraw()
        except Exception as e:               # pragma: no cover
            self.skipTest("没有可用显示：%s" % e)

    def tearDown(self):
        try:
            self.root.destroy()
        except Exception:
            pass
        super().tearDown()

    def test_add_click_opens_visible_dialog_and_saves(self):
        import tkinter as tk

        cfg = mb.default_config()
        cfg["enabled"] = False
        cfg["slots"] = [{"time": "08:30", "level": 80, "screen": ""}]
        written = {}

        class Msg:
            def showerror(self, *a): raise AssertionError("不该报错：%s" % (a,))
            def showinfo(self, *a): pass

        class FakeApp:
            msg = Msg()

        fake = FakeApp()
        fake.root = self.root
        fake.body = tk.Frame(self.root, bg=mb.UI["bg"])
        fake.body.pack(fill="both", expand=True)
        fake.status_var = tk.StringVar()
        fake.slots_saved = []
        fake.refresh_task_status = lambda: None
        fake.schedule_toggled = lambda value: None
        fake.rebuild_schedule_tasks = lambda: None

        def on_slots_changed(slots):
            fake.slots_saved = list(slots)
            c = mb.default_config()
            c["slots"] = list(slots)
            ok, msg = mb.save_config(c)
            written["ok"], written["msg"] = ok, msg

        fake.on_slots_changed = on_slots_changed
        panel = mb.SchedulePanel(fake, cfg)
        self.root.update()
        self.assertTrue(panel.add_btn._enabled,
                        "定时未启用时「添加」也必须可点（v1.8.5 的回归）")
        # 按钮真正绑到 add_row，不是绑到别的空 handler
        self.assertIs(panel.add_btn._command.__func__, mb.SchedulePanel.add_row)

        self.assertEqual(len(panel.slots), 1)
        panel.add_btn._command()              # 等价于一次完整点击的最终出口
        pump_ui(self.root)                    # 同步创建的弹窗：跑事件循环即可见

        dialog = next((w for w in self.root.winfo_children()
                       if isinstance(w, tk.Toplevel) and w.winfo_exists()), None)
        self.assertIsNotNone(dialog, "点击后没有创建 Toplevel 弹窗")
        self.assertTrue(dialog.winfo_ismapped(), "弹窗存在但不可见")
        self.assertGreater(dialog.winfo_width(), 0, "弹窗宽度为 0")
        self.assertGreater(dialog.winfo_height(), 0, "弹窗高度为 0")

        editor = panel._editor
        self.assertIsNotNone(editor, "弹窗没有挂到 panel._editor")
        editor.time_field.set_time("07:15")
        editor.level_spin.set(40)
        editor.ok_btn._command()              # 弹窗里的「保存」
        self.root.update()

        self.assertEqual(len(panel.slots), 2, "保存后列表必须多一条")
        self.assertIn("07:15", [s["time"] for s in panel.slots])
        self.assertFalse(dialog.winfo_exists(), "保存后弹窗应关闭")
        self.assertTrue(written.get("ok"), written.get("msg"))
        disk = mb.load_config()
        self.assertEqual(len(disk["slots"]), 2, "必须落盘")
        self.assertIn("07:15", [s["time"] for s in disk["slots"]])


class RebuildNoticeRegression(TempConfigCase):
    """v1.9.2：重建成功 → after(0) 投递的「确认」窗在事件循环里可见 → 点确认销毁。

    失败路径不得弹成功窗（只走 showerror）；启动自动重建也不弹（状态/事件反馈）。
    """

    def setUp(self):
        super().setUp()
        try:
            import tkinter as tk
        except Exception as e:               # pragma: no cover
            self.skipTest("没有 tkinter：%s" % e)
        try:
            self.root = tk.Tk()
            self.root.withdraw()
        except Exception as e:               # pragma: no cover
            self.skipTest("没有可用显示：%s" % e)

    def tearDown(self):
        try:
            self.root.destroy()
        except Exception:
            pass
        super().tearDown()

    def _fake(self):
        import tkinter as tk

        class Msg:
            def __init__(self, root):
                self.box = mb.DarkBox(root)
                self.errors = []
                self.notices = []

            def showerror(self, title, message):
                self.errors.append((title, message))

            def showinfo(self, *a):
                pass

            def shownotice(self, title, message):
                self.notices.append((title, message))
                return self.box.shownotice(title, message)

        class Panel:
            def set_enabled_flag(self, value):
                self.flag = bool(value)

        class FakeApp:
            pass

        cfg = mb.default_config()
        cfg["enabled"] = True
        cfg["slots"] = mb._coerce_slots([
            {"time": "08:30", "level": 80},
            {"time": "21:00", "level": 0},
        ])
        fake = FakeApp()
        fake.root = self.root
        fake.msg = Msg(self.root)
        fake.status_var = tk.StringVar()
        fake.cfg = cfg
        fake.sch_panel = Panel()
        fake.refresh_task_status = lambda: None
        fake._refresh_events = lambda: None
        fake.run_bg = lambda *a, **k: None
        fake._finish_auto_checks = lambda result: None
        fake._announce_rebuilt = lambda *a: mb.App._announce_rebuilt(fake, *a)
        # 走查修复：失败回滚统一走真方法，FakeApp 需提供 save_config 依赖
        fake._set_schedule_enabled = types.MethodType(mb.App._set_schedule_enabled, fake)
        fake._rollback_schedule = types.MethodType(mb.App._rollback_schedule, fake)
        return fake, cfg

    @staticmethod
    def _walk(widget):
        for child in widget.winfo_children():
            yield child
            for sub in RebuildNoticeRegression._walk(child):
                yield sub

    def _top_levels(self):
        import tkinter as tk
        return [w for w in self.root.winfo_children()
                if isinstance(w, tk.Toplevel) and w.winfo_exists()]

    def _stale_xml(self):
        return ('<Task><Actions><Exec><Command>D:\\old\\MonitorBrightness.exe</Command>'
                '<Arguments>--apply-schedule</Arguments></Exec></Actions>'
                '<Triggers><CalendarTrigger>'
                '<StartBoundary>2026-11-04T09:15:00</StartBoundary>'
                '</CalendarTrigger></Triggers>'
                '<Settings><Enabled>true</Enabled>'
                '<StartWhenAvailable>true</StartWhenAvailable></Settings></Task>')

    def test_success_notice_visible_then_confirm_destroys(self):
        fake, cfg = self._fake()
        part = {"slots": cfg["slots"], "enabled": True, "catch_up_on_logon": True}
        out = "TaskInfo=NEVER|0|2026-11-04 21:00|Ready\nCatchUpTask=Ready\nREGISTER_OK"

        mb.App._finish_register(fake, (True, out), part, self._stale_xml())
        pump_ui(self.root)                    # after(0) 投递的确认窗：下一轮事件可见

        tops = self._top_levels()
        self.assertTrue(tops, "重建成功后没有创建确认 Toplevel")
        dialog = tops[-1]
        self.assertTrue(dialog.winfo_ismapped(), "确认窗存在但不可见")
        self.assertGreater(dialog.winfo_width(), 0, "确认窗宽度为 0")

        labels = [w.cget("text") for w in self._walk(dialog)
                  if isinstance(w, mb.tk.Label)]
        text = "\n".join(str(x) for x in labels)
        self.assertIn("2 档", text)
        self.assertIn("08:30", text)
        self.assertIn("下次运行：11-04 21:00", text)
        self.assertIn("已更新任务路径/触发点", text, "路径+触发点都变了必须写明")

        confirm = [w for w in self._walk(dialog)
                   if isinstance(w, mb.Button) and w.text() == "确认"]
        self.assertEqual(len(confirm), 1, "确认窗里必须只有一个「确认」按钮")
        confirm[0]._command()                 # 等价于一次点击
        self.root.update()
        self.assertFalse(dialog.winfo_exists(), "点「确认」后弹窗必须销毁")
        self.assertEqual(fake.msg.errors, [])

    def test_failure_does_not_show_success_notice(self):
        fake, cfg = self._fake()
        part = {"slots": cfg["slots"], "enabled": True, "catch_up_on_logon": True}

        mb.App._finish_register(fake, (False, "注册子进程退出码 1"), part, "")

        self.root.update()
        self.assertEqual(self._top_levels(), [], "失败时不能弹成功确认窗")
        self.assertEqual(len(fake.msg.errors), 1)
        self.assertFalse(cfg["enabled"], "注册失败要把开关拨回去")
        self.assertFalse(fake.sch_panel.flag)

    def test_startup_auto_rebuild_does_not_pop_notice(self):
        fake, _cfg = self._fake()
        mb.App._finish_auto_checks(fake, {
            "task": (True, "计划任务已按当前程序重建（程序路径不一致），2 档，下次 11-04 21:00"),
        })
        self.root.update()
        self.assertEqual(self._top_levels(), [], "启动自动重建成功不应弹窗")
        self.assertIn("重建", fake.status_var.get())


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
                schedule_mod.subprocess, "run",
                side_effect=subprocess.TimeoutExpired("powershell", 90)):
            code, out = schedule_mod._ps("Write-Output ok", timeout=90)
        self.assertEqual(code, 124)
        self.assertIn("超时", out)

    def test_missing_powershell_returns_127(self):
        with unittest.mock.patch.object(
                schedule_mod.subprocess, "run",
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
        with self._patch()[0] as un, self._patch()[1] as reg:
            reg.return_value = (True, "REGISTER_OK")
            ok, out = snap_mod.sync_snapshot_tasks(
                {"enabled": True, "snapshot_schedules": [{"id": "aa"}]})
        self.assertTrue(ok)
        self.assertEqual(out, "REGISTER_OK")
        reg.assert_called_once()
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
