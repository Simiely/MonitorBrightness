# -*- coding: utf-8 -*-
"""P4：PowerShell 任务注册脚本 golden 快照测试。

脚本正文是把「配置 + 当前安装路径」编译成 Windows 计划任务定义的唯一出口，
一旦改错可能静默删掉别家的任务或触发器失效。这里把路径依赖打桩成固定值，
把生成结果逐字钉在 tests/golden/ 下：非预期改动会在 diff 里一眼看见。

确属有意修改脚本时：置环境变量 MB_UPDATE_GOLDEN=1 重新生成并审阅 diff。
"""
import os
import unittest
from unittest import mock

import schedule as schedule_mod
import snapshot_schedule as snapshot_mod
from tests.support import setUpModule, tearDownModule  # noqa: F401  模块级夹具必须挂在本模块上

GOLDEN_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "golden")
FIXED_EXE = r"C:\MB\pythonw.exe"
FIXED_MAIN = r"C:\MB\monitor_brightness.py"
FIXED_SCHEDULE = r"C:\MB\schedule.py"

FIXTURE_CFG = {
    "enabled": True,
    "catch_up_on_logon": True,
    "slots": [
        {"time": "08:30", "level": 80, "screen": "", "days": [1, 2, 3, 4, 5]},
        {"time": "21:00", "level": 0, "screen": "off", "days": []},
    ],
    "snapshot_templates": [{
        "id": "abcdef01", "name": "夜间布局",
        "screens": [{
            "anchor": "AE30/68C7/1", "label": "P1", "dev": "DISPLAY1", "vdd": False,
            "hz": 60, "active": True, "level": 70, "primary": True,
            "side": "left", "align": "top", "w": 1920, "h": 1080,
        }],
    }],
    "snapshot_schedules": [
        {"id": "a1b2c3d4", "template": "abcdef01", "time": "22:00", "days": []},
        {"id": "a1b2c3d5", "template": "abcdef01", "time": "07:30",
         "days": [1, 2, 3, 4, 5]},
    ],
}


def _fake_action(arg):
    return FIXED_EXE, '"%s" %s' % (FIXED_MAIN, arg)


class TaskScriptGoldenTest(unittest.TestCase):
    def setUp(self):
        self._patches = [
            mock.patch.object(schedule_mod, "task_action_for",
                              lambda _cfg: (FIXED_EXE, "--apply-schedule")),
            mock.patch.object(schedule_mod, "owner_signature",
                              lambda *_a: (FIXED_EXE, FIXED_SCHEDULE)),
            mock.patch.object(snapshot_mod, "_action_for", _fake_action),
            mock.patch.object(snapshot_mod, "owner_signature",
                              lambda: (FIXED_EXE, FIXED_MAIN)),
        ]
        for p in self._patches:
            p.start()
        self.addCleanup(lambda: [p.stop() for p in reversed(self._patches)])

    def _assert_golden(self, name, actual):
        actual = actual.replace("\r\n", "\n")
        path = os.path.join(GOLDEN_DIR, name)
        if os.environ.get("MB_UPDATE_GOLDEN") == "1":
            os.makedirs(GOLDEN_DIR, exist_ok=True)
            with open(path, "w", encoding="utf-8", newline="\n") as f:
                f.write(actual)
        with open(path, encoding="utf-8") as f:
            expected = f.read()
        self.assertEqual(
            actual, expected,
            "脚本 golden 漂移：%s（确属有意修改时置 MB_UPDATE_GOLDEN=1 重新生成并审 diff）" % name)

    def test_schedule_register_script_golden(self):
        self._assert_golden(
            "schedule_register.ps1", schedule_mod.build_register_script(FIXTURE_CFG))

    def test_schedule_unregister_script_golden(self):
        self._assert_golden(
            "schedule_unregister.ps1", schedule_mod.build_unregister_script())

    def test_snapshot_register_prune_script_golden(self):
        self._assert_golden(
            "snapshot_register_prune.ps1",
            snapshot_mod.build_register_script(FIXTURE_CFG, prune=True))

    def test_snapshot_register_keep_script_golden(self):
        text = snapshot_mod.build_register_script(FIXTURE_CFG, prune=False)
        self.assertNotIn("Unregister-ScheduledTask", text,
                         "prune=False 的启动自检脚本里不得出现 Unregister")
        self._assert_golden("snapshot_register_keep.ps1", text)
