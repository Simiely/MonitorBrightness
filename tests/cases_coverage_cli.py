# -*- coding: utf-8 -*-
"""R6 批次 C：CLI 纯逻辑补强（不碰硬件、不碰 Tk）。"""

import ctypes
import json
import unittest
from unittest import mock

import app.cli_entry as app_cli_entry_mod
import hw.ccd_structs as hw_structs
from domain.result import OpResult
from tests.support import setUpModule, tearDownModule  # noqa: F401  模块级夹具必须挂在本模块上
from tests.support import TempConfigCase, cli_mod


def _exit(code=0):
    """替代 sys.exit 并保留退出码，便于断言任务计划的成败判据。"""
    raise SystemExit(code)


class CliParserTest(unittest.TestCase):
    """三个解析器都是纯函数，参数写错时绝不能退化成「全部显示器」。"""

    def test_parse_level_arg(self):
        self.assertEqual(cli_mod.parse_level_arg(" 50 "), 50)
        self.assertEqual(cli_mod.parse_level_arg(0), 0)
        self.assertEqual(cli_mod.parse_level_arg(100), 100)
        for bad in ("abc", "", "-1", "101", "50.5", None):
            self.assertIsNone(cli_mod.parse_level_arg(bad), bad)

    def test_parse_index_arg(self):
        self.assertEqual(cli_mod.parse_index_arg("all"), [])
        self.assertEqual(cli_mod.parse_index_arg("*"), [])
        self.assertEqual(cli_mod.parse_index_arg("0,1"), [0, 1])
        self.assertEqual(cli_mod.parse_index_arg(" 2, 2,0 "), [0, 2])
        for bad in ("", "-1", "a", "0,x", ","):
            self.assertIsNone(cli_mod.parse_index_arg(bad), bad)

    def test_parse_screen_action(self):
        self.assertEqual(cli_mod.parse_screen_action(" OFF "), "off")
        self.assertEqual(cli_mod.parse_screen_action("on"), "on")
        self.assertIsNone(cli_mod.parse_screen_action("toggle"))

    def test_parse_hz_arg(self):
        self.assertEqual(cli_mod.parse_hz_arg(" 144 "), 144)
        self.assertEqual(cli_mod.parse_hz_arg(60), 60)
        for bad in ("abc", "", "0", "-1", "1001", "144.5", None):
            self.assertIsNone(cli_mod.parse_hz_arg(bad), bad)


class CliDiagLinesTest(TempConfigCase):
    """诊断报告四个拼装函数：喂固定数据，断言逐字片段。"""

    def test_header_lines(self):
        cfg = {"presets": [0, 75, 100],
               "monitors": [1], "monitor_ids": ["DISPLAY1"],
               "monitor_anchors": [], "monitor_positions": {}}
        with mock.patch.object(cli_mod, "load_config", return_value=cfg), \
             mock.patch.object(cli_mod, "resolve_monitors", return_value=[1]), \
             mock.patch.object(cli_mod, "diag_enabled", return_value=False):
            got_cfg, lines = cli_mod._diag_header_lines()
        self.assertIs(got_cfg, cfg)
        joined = "\n".join(lines)
        self.assertIn("诊断报告", joined)
        self.assertIn("presets=[0, 75, 100]", joined)
        self.assertIn("锚点优先解析结果：[1]", joined)
        self.assertIn("（已关闭，用 --diag-log 看内容）", joined)

    def test_target_lines(self):
        targets = [{"handle": 7, "index": 0, "dev": r"\\.\DISPLAY1",
                    "w": 1920, "h": 1080, "primary": True, "desc": "物理屏"}]
        with mock.patch.object(cli_mod, "read_vcp", return_value=(2,)), \
             mock.patch.object(cli_mod, "capabilities", return_value=b"caps"), \
             mock.patch.object(cli_mod, "caps_model", return_value="MODEL-X"), \
             mock.patch.object(cli_mod, "caps_inputs", return_value=[1]), \
             mock.patch.object(cli_mod, "caps_power", return_value=[2]), \
             mock.patch.object(cli_mod.display_mode, "current_mode",
                               return_value=(1920, 1080, 120)), \
             mock.patch.object(cli_mod.display_mode, "list_refresh_rates",
                               return_value=[60, 120]):
            lines = cli_mod._diag_target_lines(targets)
        joined = "\n".join(lines)
        self.assertIn("共 1 个输出", joined)
        self.assertIn("主屏", joined)
        self.assertIn("电源 0xD6=2", joined)
        self.assertIn("MODEL-X", joined)
        self.assertIn("当前模式=1920×1080 @120Hz", joined)
        self.assertIn("可选刷新率=60/120", joined)

    def test_selection_lines(self):
        cfg = {}
        states = [{"index": 0, "dev": "DISPLAY1", "state": "off", "why": "0xD6=2"}]
        rows = [{"gdi": "DISPLAY1", "friendly": "主屏", "active": True,
                 "vdd": False, "anchor": "a1", "aliases": ["DISPLAY2"]}]
        with mock.patch.object(cli_mod, "resolve_monitors", return_value=[0]), \
             mock.patch.object(cli_mod, "probe_states", return_value=states), \
             mock.patch.object(cli_mod, "ccd_probe_topology", return_value=rows), \
             mock.patch.object(cli_mod, "topology_state_for",
                               return_value={"detail": "折叠正常"}):
            lines = cli_mod._diag_selection_lines(cfg)
        joined = "\n".join(lines)
        self.assertIn("resolve_monitors() -> [0]", joined)
        self.assertIn("亮灭判定", joined)
        self.assertIn("同源: DISPLAY2", joined)
        self.assertIn("折叠正常", joined)

    def test_selection_lines_without_ccd_rows(self):
        with mock.patch.object(cli_mod, "resolve_monitors", return_value=[]), \
             mock.patch.object(cli_mod, "probe_states", return_value=[]), \
             mock.patch.object(cli_mod, "ccd_probe_topology", return_value=[]), \
             mock.patch.object(cli_mod, "topology_state_for",
                               return_value={"detail": "无拓扑"}):
            joined = "\n".join(cli_mod._diag_selection_lines({}))
        self.assertIn("未取到 CCD 拓扑", joined)
        self.assertIn("[]（= 全部）", joined)

    def test_schedule_lines(self):
        cfg = {"enabled": True, "slots": []}
        with mock.patch.object(cli_mod, "query_task_status",
                               return_value="任务已注册\n下一跑 08:30"), \
             mock.patch.object(cli_mod, "query_task_runtime", return_value=""), \
             mock.patch.object(cli_mod, "task_match_reason", return_value="task.exe"), \
             mock.patch.object(cli_mod, "task_action_for", return_value=("exe", "arg")):
            lines = cli_mod._diag_schedule_lines(cfg)
        joined = "\n".join(lines)
        self.assertIn("下一跑 08:30", joined)
        self.assertIn("task.exe", joined)
        self.assertIn("exe | arg", joined)


class CliExitCodeTest(TempConfigCase):
    """退出码是任务计划判断成败的唯一依据，必须逐条锁住。"""

    def test_cli_set_exit_codes(self):
        with mock.patch.object(cli_mod, "set_brightness_many",
                               return_value=(True, [])), \
             mock.patch.object(cli_mod, "write_err"), \
             mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as good:
                cli_mod.cli_set("0", "50")
            self.assertEqual(good.exception.code, 0)

        with mock.patch.object(cli_mod, "set_brightness_many") as setter, \
             mock.patch.object(cli_mod, "write_err"), \
             mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as bad:
                cli_mod.cli_set("0", "abc")
            self.assertEqual(bad.exception.code, 2)
            setter.assert_not_called()

    def test_apply_schedule_disabled_is_noop(self):
        with mock.patch.object(cli_mod, "load_config", return_value={"enabled": False}), \
             mock.patch.object(cli_mod, "write_out") as out, \
             mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                cli_mod.cli_apply_schedule()
        self.assertEqual(done.exception.code, 0)
        self.assertIn("定时已关闭", out.call_args[0][0])

    def test_cli_screen_noop_is_success(self):
        """拓扑本来就没有可断开的屏：不应打印失败，也不应非零退出。"""
        with mock.patch.object(cli_mod, "load_config", return_value={}), \
             mock.patch.object(cli_mod, "resolve_monitors", return_value=[0]), \
             mock.patch.object(cli_mod, "screen_off_cfg", return_value=OpResult()), \
             mock.patch.object(cli_mod, "write_out") as out:
            cli_mod.cli_screen("off")       # 正常返回 = 进程退出码 0
        self.assertIn("已熄灭显示器", out.call_args_list[0][0][0])

    def test_apply_schedule_noop_is_success(self):
        """档位目标态已经是当前态：无错误即成功，不能把任务标失败。"""
        with mock.patch.object(cli_mod, "load_config", return_value={"enabled": True}), \
             mock.patch.object(cli_mod, "apply_schedule",
                               return_value=(0, "off", [], [])), \
             mock.patch.object(cli_mod, "write_out"), \
             mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                cli_mod.cli_apply_schedule()
        self.assertEqual(done.exception.code, 0)

    def test_selftest_is_hardware_free(self):
        cfg = {"slots": [{"time": "08:30", "level": 80, "screen": "", "days": []},
                         {"time": "21:00", "level": 0, "screen": "", "days": []}]}
        with mock.patch.object(cli_mod, "load_config", return_value=cfg), \
             mock.patch.object(cli_mod, "write_out") as out, \
             mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                cli_mod.cli_selftest()
        self.assertEqual(done.exception.code, 0)
        self.assertEqual(out.call_count, 11)   # 配置 + 当前档 + 9 个固定时刻


class SelftestJsonTest(unittest.TestCase):
    """P4：`--selftest --json` 输出结构稳定，含结构体尺寸/枚举摘要。"""

    CFG = {"enabled": True,
           "slots": [{"time": "08:30", "level": 80, "screen": "", "days": []},
                     {"time": "21:00", "level": 0, "screen": "", "days": []}]}

    def _run(self, argv):
        out = []
        with mock.patch.object(cli_mod, "load_config", return_value=dict(self.CFG)), \
             mock.patch.object(cli_mod.sys, "argv", argv), \
             mock.patch.object(cli_mod, "write_out", side_effect=out.append), \
             mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                cli_mod.cli_selftest()
        return done.exception.code, out

    def test_json_output_is_single_stable_object(self):
        code, out = self._run(["MonitorBrightness.py", "--selftest", "--json"])
        self.assertEqual(code, 0)
        self.assertEqual(len(out), 1, "JSON 模式只输出一个对象，不混人读文本")
        data = json.loads(out[0])
        for key in ("app", "version", "ok", "platform", "python", "config",
                    "active_level", "timeline", "structs", "enums"):
            self.assertIn(key, data)
        self.assertTrue(data["ok"])
        self.assertEqual(data["config"]["slots"][0]["time"], "08:30")
        self.assertEqual([p["at"] for p in data["timeline"]],
                         ["00:00", "08:28", "08:30", "08:32", "12:00",
                          "20:58", "21:00", "21:02", "23:59"])
        self.assertEqual(data["active_level"],
                         cli_mod.active_slot(
                             cli_mod.slot_minutes(self.CFG),
                             cli_mod.minutes_of_day())[1])
        self.assertEqual(data["structs"]["CcdPathInfo"],
                         ctypes.sizeof(hw_structs.CcdPathInfo))
        self.assertEqual(data["structs"]["CcdTargetName"],
                         ctypes.sizeof(hw_structs.CcdTargetName))
        self.assertGreater(data["enums"]["ccd_apply_flags"], 0)
        self.assertEqual(data["enums"]["ddc_vcp"]["brightness"], 0x10)

    def test_plain_output_stays_human_table(self):
        code, out = self._run(["MonitorBrightness.py", "--selftest"])
        self.assertEqual(code, 0)
        self.assertEqual(len(out), 11)   # 配置 + 当前档 + 9 个固定时刻
        self.assertTrue(out[0].startswith("配置："))


class CliRefreshTest(TempConfigCase):
    """v2.13.0：--set-refresh 只改刷新率；非法参数退出码 2，部分失败 1。"""

    TARGETS = [{"index": 0, "dev": "DISPLAY1"},
               {"index": 1, "dev": "DISPLAY2"}]

    def _run(self, args, targets=None, refresh=None):
        with mock.patch.object(cli_mod, "enumerate_targets",
                               return_value=(self.TARGETS if targets is None
                                             else targets)), \
             mock.patch.object(cli_mod, "release_targets") as release, \
             mock.patch.object(cli_mod.display_mode, "set_refresh",
                               side_effect=refresh or (lambda dev, hz: (True, "", hz))), \
             mock.patch.object(cli_mod, "write_out"), \
             mock.patch.object(cli_mod, "write_err"), \
             mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                cli_mod.cli_set_refresh(*args)
        return done.exception.code, release

    def test_invalid_hz_and_index_exit_2(self):
        code, release = self._run(("all", "abc"))
        self.assertEqual(code, 2)
        release.assert_not_called()
        code, _ = self._run(("0,x", "144"))
        self.assertEqual(code, 2)

    def test_all_success_exit_0(self):
        code, release = self._run(("all", "144"))
        self.assertEqual(code, 0)
        release.assert_called_once()

    def test_partial_failure_exit_1(self):
        results = [(True, "", 144), (False, "拒绝", 0)]
        code, _ = self._run(("all", "144"), refresh=results)
        self.assertEqual(code, 1)

    def test_unknown_index_exit_2(self):
        code, _ = self._run(("5", "144"))
        self.assertEqual(code, 2)

    def test_no_monitor_exit_1(self):
        code, _ = self._run(("all", "144"), targets=[])
        self.assertEqual(code, 1)

    def test_cli_list_appends_refresh_rate(self):
        targets = [{"index": 0, "dev": "DISPLAY1", "w": 2560, "h": 1440,
                    "primary": True, "handle": 7}]
        with mock.patch.object(cli_mod, "enumerate_targets",
                               return_value=targets), \
             mock.patch.object(cli_mod, "release_targets"), \
             mock.patch.object(cli_mod, "read_vcp", return_value=None), \
             mock.patch.object(cli_mod.display_mode, "current_mode",
                               return_value=(2560, 1440, 120)), \
             mock.patch.object(cli_mod, "write_out") as out, \
             mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                cli_mod.cli_list()
        self.assertEqual(done.exception.code, 0)
        self.assertIn("@120Hz", out.call_args[0][0])

    def test_cli_entry_dispatches_set_refresh(self):
        with mock.patch.object(app_cli_entry_mod, "cli_set_refresh") as fn:
            self.assertTrue(app_cli_entry_mod.run_cli(
                ["--set-refresh", "0", "144"]))
        fn.assert_called_once_with("0", "144")

    def test_cli_entry_missing_args_exit_2(self):
        with mock.patch.object(app_cli_entry_mod, "write_out"), \
             mock.patch.object(app_cli_entry_mod.sys, "exit",
                               side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                app_cli_entry_mod.run_cli(["--set-refresh"])
        self.assertEqual(done.exception.code, 2)


class SnapshotCliExitCodeTest(TempConfigCase):
    """v2.07.0：计划执行入口的退出码 —— 任务计划程序的"上次结果"就取自这里。"""

    def test_missing_plan_exits_3_and_logs(self):
        """计划被删了但 Windows 任务还在：不能记成"成功（什么都没做）"。"""
        with mock.patch.object(cli_mod, "load_config",
                               return_value={"enabled": True}), \
                mock.patch.object(cli_mod, "apply_due_snapshot",
                                  return_value=(None, "计划 abcd 已不存在（可能被删了）")), \
                mock.patch.object(cli_mod, "write_out"), \
                mock.patch.object(cli_mod, "write_event_log") as log, \
                mock.patch.object(cli_mod, "dlog"), \
                mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                cli_mod.cli_apply_snapshot_schedule("abcd")
        self.assertEqual(done.exception.code, 3)
        self.assertIn("未执行", log.call_args[0][0])

    def test_apply_failure_exits_1_and_logs(self):
        with mock.patch.object(cli_mod, "load_config",
                               return_value={"enabled": True}), \
                mock.patch.object(cli_mod, "apply_due_snapshot",
                                  return_value=(True, [(0, "写入失败")])), \
                mock.patch.object(cli_mod, "write_err"), \
                mock.patch.object(cli_mod, "write_event_log") as log, \
                mock.patch.object(cli_mod, "dlog"), \
                mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                cli_mod.cli_apply_snapshot_schedule("abcd")
        self.assertEqual(done.exception.code, 1)
        self.assertIn("执行失败", log.call_args[0][0])

    def test_success_writes_no_failure_event(self):
        with mock.patch.object(cli_mod, "load_config",
                               return_value={"enabled": True}), \
                mock.patch.object(cli_mod, "apply_due_snapshot",
                                  return_value=(True, [])), \
                mock.patch.object(cli_mod, "write_event_log") as log, \
                mock.patch.object(cli_mod, "dlog"), \
                mock.patch.object(cli_mod.sys, "exit", side_effect=_exit):
            with self.assertRaises(SystemExit) as done:
                cli_mod.cli_apply_snapshot_schedule("abcd")
        self.assertEqual(done.exception.code, 0)
        log.assert_not_called()
