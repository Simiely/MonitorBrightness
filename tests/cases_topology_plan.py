# -*- coding: utf-8 -*-
"""拓扑布局/计划/点亮测试（从 cases_topology.py 按行为域拆出）；由 tests/test_core.py 聚合运行。"""

from tests.support import setUpModule, tearDownModule  # noqa: F401  模块级夹具必须挂在本模块上
from tests.support import (  # noqa: F401
    _FakeU32, _PATCH_MODULES, _TopoFixture, _UNSET, _row_button_texts,
    ctypes, mb, patch_any, types, unittest,
)

from domain.result import OpResult

class TopologyPositionTest(_TopoFixture):
    """v2.01.3：接回要摆回**原位置**，不能每次都跳到最右边。

    断开之后 Windows 会把该屏的 mode 项摘掉，位置就再也读不到，所以只能在
    断开前抓一次（`monitor_positions`）。这不是状态账：每次断开前都按当下
    真实值重写，用户挪过屏这里就跟着变。
    """

    def _raw_with_pos(self):
        (paths, modes, pc, mc, rows), _ = self._raw()
        paths[1].sourceInfo.modeInfoIdx = (3 << 16) | 0xFFFF
        modes[3].sourceMode.width = 1920
        modes[3].sourceMode.height = 1080
        modes[3].sourceMode.position.x = -1920
        modes[3].sourceMode.position.y = 0
        return paths, modes, pc, mc, rows

    def test_coerce_positions_drops_bad_entries(self):
        got = mb.coerce_positions({
            "A": [1, 2, 3, 4], "B": [0, 0, 0, 100], "C": "x",
            "D": [1, 2, 3], "E": [1.4, 2.6, 100, 200]})
        self.assertEqual(sorted(got), ["A", "E"])
        self.assertEqual(got["E"], [1, 3, 100, 200])
        self.assertEqual(mb.coerce_positions(None), {})
        self.assertEqual(mb.default_config()["monitor_positions"], {})

    def test_place_prefers_saved_position_when_free(self):
        rects = [(0, 0, 2560, 1440)]
        self.assertEqual(mb.ccd_place((-1920, 0), 1920, 1080, rects), (-1920, 0))

    def test_place_falls_back_to_right_edge_on_overlap(self):
        """重叠必须避开：实测把新屏放在主屏位置，SetDisplayConfig 直接 rc=87。"""
        rects = [(0, 0, 2560, 1440)]
        self.assertEqual(mb.ccd_place((0, 0), 1920, 1080, rects), (2560, 0))

    def test_place_without_saved_goes_right(self):
        self.assertEqual(mb.ccd_place(None, 1920, 1080, [(0, 0, 2560, 1440)]),
                         (2560, 0))

    def test_off_captures_position_before_disconnecting(self):
        cfg = self._cfg()
        patches = self._base_patches(lambda *a, **k: self._raw_with_pos())
        with patches[0], patches[1], patches[2], patches[3], patches[4], patches[5]:
            ok, errs = mb.topology_off([1], cfg)
        self.assertEqual(errs, [])
        self.assertEqual(cfg["monitor_positions"],
                         {"A2": [-1920, 0, 1920, 1080]})

    def test_off_without_cfg_does_not_write_config(self):
        """没给 cfg 时不能顺手往配置里塞东西（CLI 不该有副作用）。"""
        patches = self._base_patches(lambda *a, **k: self._raw_with_pos())
        with patches[0], patches[1], patches[2], patches[3], patches[4], patches[5]:
            ok, errs = mb.topology_off([1])
        self.assertEqual(errs, [])
        self.assertEqual(mb.load_config().get("monitor_positions"), {})

    def test_on_reuses_saved_position_when_synthesizing(self):
        cfg = self._cfg()
        cfg["monitor_positions"] = {"A2": [-1920, 0, 1920, 1080]}
        seen = {}

        def fake_apply(u32, paths, modes, pc, mc):
            sm = modes[6].sourceMode
            seen["rect"] = (int(sm.position.x), int(sm.position.y),
                            int(sm.width), int(sm.height))
            return 0

        with patch_any("ccd_api", return_value=object()), \
                patch_any("ccd_query_raw",
                                           side_effect=lambda *a, **k: self._off_raw()), \
                patch_any("ccd_mode_entries", return_value=[]), \
                patch_any("ccd_preferred_size",
                                           return_value=(2560, 1440)), \
                patch_any("ccd_apply", side_effect=fake_apply), \
                patch_any("ccd_wait_state", return_value=True), \
                patch_any("topology_indices_for_anchors",
                                           return_value=[1]), \
                patch_any("current_level", return_value=80), \
                patch_any("set_brightness_many",
                                           return_value=([1], [])), \
                patch_any("write_event_log"):
            _res = mb.screen_on_cfg(cfg, [1])
            ok, errs = _res.ok, _res.errs
        self.assertEqual(errs, [])
        # 记过位置就用记的（连尺寸一起），不去问首选分辨率
        self.assertEqual(seen["rect"], (-1920, 0, 1920, 1080))

    def test_on_without_saved_position_uses_preferred_and_right_edge(self):
        cfg = self._cfg()
        seen = {}

        def fake_apply(u32, paths, modes, pc, mc):
            sm = modes[6].sourceMode
            seen["rect"] = (int(sm.position.x), int(sm.position.y),
                            int(sm.width), int(sm.height))
            return 0

        with patch_any("ccd_api", return_value=object()), \
                patch_any("ccd_query_raw",
                                           side_effect=lambda *a, **k: self._off_raw()), \
                patch_any("ccd_mode_entries", return_value=[]), \
                patch_any("ccd_preferred_size",
                                           return_value=(2560, 1440)), \
                patch_any("ccd_apply", side_effect=fake_apply), \
                patch_any("ccd_wait_state", return_value=True), \
                patch_any("topology_indices_for_anchors",
                                           return_value=[1]), \
                patch_any("current_level", return_value=80), \
                patch_any("set_brightness_many",
                                           return_value=([1], [])), \
                patch_any("write_event_log"):
            mb.screen_on_cfg(cfg, [1])
        self.assertEqual(seen["rect"], (0, 0, 2560, 1440))

class TopologyScheduleTest(_TopoFixture):
    """D3：档位层与拓扑接回的边界——亮度只能由 screen_on_cfg 在接回**之后**写。"""

    def test_schedule_off_skips_brightness_in_topology_mode(self):
        cfg = self._cfg()
        with patch_any("active_slot_dict",
                                        return_value={"level": 0, "screen": "off"}), \
                patch_any("resolve_monitors", return_value=[1]), \
                patch_any("set_brightness_many") as bright, \
                patch_any("screen_off_cfg", return_value=OpResult(ok=[1])):
            level, screen, ok, errs = mb.apply_schedule(cfg)
        self.assertEqual((level, screen, ok, errs), (0, "off", [1], []))
        bright.assert_not_called()

    def test_screen_on_noop_still_writes_brightness(self):
        """拓扑已全亮（noop）时也必须写亮度：定时 on 档位靠这里。"""
        cfg = self._cfg(monitor_anchors=["A1", "A2"])

        def _idx(anchors):
            return [i for i, a in enumerate(("A1", "A2")) if a in (anchors or [])]

        with patch_any("topology_wanted_anchors", return_value=["A1", "A2"]), \
                patch_any("topology_on", return_value=([], [], [])), \
                patch_any("topology_indices_for_anchors", side_effect=_idx), \
                patch_any("set_brightness_many", return_value=([0, 1], [])) as bright:
            _res = mb.screen_on_cfg(cfg, [])
            ok, errs = _res.ok, _res.errs
        self.assertEqual((ok, errs), ([0, 1], []))
        self.assertEqual(bright.call_args[0][0], [0, 1])

    def test_screen_on_without_monitors_reports_error(self):
        cfg = self._cfg()
        with patch_any("topology_wanted_anchors", return_value=[]), \
                patch_any("topology_on", return_value=([], [], [])), \
                patch_any("topology_indices_for_anchors", return_value=[]), \
                patch_any("ccd_probe_topology", return_value=[]):
            _res = mb.screen_on_cfg(cfg, [])
            ok, errs = _res.ok, _res.errs
        self.assertEqual(ok, [])
        self.assertIn("没有可点亮的显示器", errs[0][1])

    def test_schedule_on_defers_brightness_to_screen_on_cfg(self):
        """D3：档位层不能在接回拓扑之前写亮度；写亮度归 screen_on_cfg。"""
        cfg = self._cfg()
        with patch_any("active_slot_dict",
                                        return_value={"level": 75, "screen": "on"}), \
                patch_any("resolve_monitors", return_value=[1]), \
                patch_any("set_brightness_many") as bright, \
                patch_any("screen_on_cfg",
                                           return_value=OpResult(ok=[1])):
            level, screen, ok, errs = mb.apply_schedule(cfg)
        self.assertEqual((level, screen, ok, errs), (75, "on", [1], []))
        bright.assert_not_called()

class TopologyPlanOnTest(unittest.TestCase):
    """v2.01.0 声明式接回：不依赖历史快照，全部从**当前**拓扑现读现算。

    设计纠偏背景：快照是"过去某一刻的整份拓扑字节"，恢复它会把用户其后在
    Windows 设置里改过的排布 / 分辨率 / 主屏一起覆盖掉——那是程序在替用户
    维护状态。现算依据（真机实测，scripts/topo-declarative-probe.py --verify）：
      sourceInfo.modeInfoIdx = (sourceModeIdx << 16) | 0xFFFF
      targetInfo.modeInfoIdx = (targetModeIdx << 16) | desktopModeIdx
    """

    ROWS = [
        {"pathIndex": 0, "anchor": "A1", "active": True, "connected": True,
         "vdd": False, "gdi": "\\\\.\\DISPLAY1", "srcId": 0, "tgtId": 100},
        {"pathIndex": 1, "anchor": "A2", "active": False, "connected": True,
         "vdd": False, "gdi": "", "srcId": 1, "tgtId": 200},
        {"pathIndex": 2, "anchor": "A2", "active": False, "connected": True,
         "vdd": False, "gdi": "", "srcId": 3, "tgtId": 200},
        {"pathIndex": 3, "anchor": "V1", "active": False, "connected": True,
         "vdd": True, "gdi": "", "srcId": 2, "tgtId": 300},
    ]
    ENTRIES = [(0, 1, 0), (1, 2, 100), (2, 3, 100),
               (3, 1, 1), (4, 2, 200), (5, 3, 200)]

    def test_plan_picks_free_source_and_computes_mode_indices(self):
        plan, errs, noop = mb.topology_plan_on(["A2"], self.ROWS, self.ENTRIES)
        self.assertEqual(errs, [])
        self.assertFalse(noop)
        self.assertEqual(len(plan), 1)
        item = plan[0]
        self.assertEqual(item["pathIndex"], 1)      # source id 小的胜出
        self.assertEqual(item["sourceModeIdx"], 3)
        self.assertEqual(item["targetModeIdx"], 4)
        self.assertEqual(item["desktopModeIdx"], 5)

    def test_plan_is_idempotent_for_already_active_anchor(self):
        plan, errs, noop = mb.topology_plan_on(["A1"], self.ROWS, self.ENTRIES)
        self.assertEqual((plan, errs), ([], []))
        self.assertTrue(noop)

    def test_plan_refuses_vdd_and_missing_anchor(self):
        plan, errs, _ = mb.topology_plan_on(["V1"], self.ROWS, self.ENTRIES)
        self.assertEqual(plan, [])
        self.assertIn("虚拟屏", errs[0])
        plan, errs, _ = mb.topology_plan_on(["NOPE"], self.ROWS, self.ENTRIES)
        self.assertEqual(plan, [])
        self.assertIn("没有已连接的 path", errs[0])

    def test_plan_skips_source_used_by_another_active_screen(self):
        rows = [dict(r) for r in self.ROWS]
        rows[1]["srcId"] = 0                 # 和主屏抢同一个 source
        rows[2]["srcId"] = 0
        plan, errs, _ = mb.topology_plan_on(["A2"], rows, self.ENTRIES)
        self.assertEqual(plan, [])
        self.assertIn("没有空闲 source", errs[0])

    def test_plan_returns_none_mode_when_mode_gone(self):
        """source mode 缺失 → 标记 makeSourceMode，由接回时现造一条补上。"""
        plan, errs, _ = mb.topology_plan_on(["A2"], self.ROWS, [])
        self.assertEqual(errs, [])
        self.assertEqual(len(plan), 1)
        self.assertIsNone(plan[0]["sourceModeIdx"])
        self.assertTrue(plan[0]["makeSourceMode"])
        self.assertIsNone(plan[0]["targetModeIdx"])
        self.assertIsNone(plan[0]["desktopModeIdx"])

    def test_apply_plan_writes_bitexact_layout(self):
        paths = (mb.CcdPathInfo * 1)()
        plan = [{"pathIndex": 0, "anchor": "A2", "sourceModeIdx": 3,
                 "targetModeIdx": 4, "desktopModeIdx": 5}]
        mb.ccd_apply_plan_on(paths, plan)
        self.assertTrue(paths[0].flags & mb.CCD_PATH_ACTIVE)
        self.assertEqual(int(paths[0].sourceInfo.modeInfoIdx), 0x0003FFFF)
        self.assertEqual(int(paths[0].targetInfo.modeInfoIdx), 0x00040005)

    def test_apply_plan_keeps_source_and_lets_target_be_invalid(self):
        """真机矩阵：source 必须有效，target/desktop 可以 INVALID。"""
        paths = (mb.CcdPathInfo * 1)()
        plan = [{"pathIndex": 0, "anchor": "A2", "sourceModeIdx": 3,
                 "targetModeIdx": None, "desktopModeIdx": None}]
        mb.ccd_apply_plan_on(paths, plan)
        self.assertEqual(int(paths[0].sourceInfo.modeInfoIdx), 0x0003FFFF)
        self.assertEqual(int(paths[0].targetInfo.modeInfoIdx), 0xFFFFFFFF)

    def test_snapshot_helpers_are_memory_only(self):
        """快照只活在内存里：落盘/读盘函数必须不存在，否则又变成"状态账"。"""
        for name in ("_ccd_save_snapshot", "_ccd_load_snapshot",
                     "topology_snapshot_path", "TOPO_SNAPSHOT_FILE"):
            self.assertFalse(hasattr(mb, name), name)
        self.assertTrue(callable(mb.ccd_make_snapshot))
        self.assertTrue(callable(mb.ccd_restore_from_bytes))

    def test_wanted_anchors_prefers_selection_else_all_disconnected(self):
        cfg = mb.default_config()
        cfg["monitor_anchors"] = ["A1", "A2"]
        self.assertEqual(mb.topology_wanted_anchors(cfg, rows=[]), ["A1", "A2"])
        cfg["monitor_anchors"] = []
        got = mb.topology_wanted_anchors(cfg, rows=self.ROWS)
        self.assertEqual(got, ["A2"])        # 只取 disconnected 的非 VDD 物理屏

class TopologyVddTargetTest(unittest.TestCase):
    """v2.05.2：虚拟屏能否作为断开目标，必须显式允许（快照专用）。"""

    ROWS = [
        {"anchor": "P", "vdd": False, "active": True, "connected": True,
         "gdi": "\\\\.\\DISPLAY1", "index": 0},
        {"anchor": "V", "vdd": True, "active": True, "connected": True,
         "gdi": "\\\\.\\DISPLAY92", "index": 2},
    ]
    DEV = {"DISPLAY1": 0, "DISPLAY92": 2}

    def test_vdd_is_not_off_target_by_default(self):
        plan, errs, noop = mb.topology_plan_off([2], self.ROWS, None, self.DEV)
        self.assertEqual(plan["off"], [])
        self.assertTrue(errs, "默认路径不许把虚拟屏当断开目标")
        self.assertIn("VDD", errs[0])

    def test_vdd_can_be_off_target_when_allowed(self):
        plan, errs, noop = mb.topology_plan_off([2], self.ROWS, None, self.DEV,
                                                allow_vdd=True)
        self.assertEqual(errs, [])
        self.assertFalse(noop)
        self.assertEqual(plan["off"], ["V"])

class ScreenOnVddBrightnessTest(unittest.TestCase):
    """v2.05.2：接回虚拟屏不写亮度，物理屏照写 —— 不能因为混在一起就漏掉或写错。"""

    def test_vdd_only_skips_brightness(self):
        cfg = mb.default_config()
        rows = [{"anchor": "V", "vdd": True, "active": False,
                 "connected": True, "gdi": "\\\\.\\DISPLAY92"}]
        with patch_any("topology_on", return_value=([2], [], ["V"])), \
                patch_any("ccd_probe_topology", return_value=rows), \
                patch_any("topology_indices_for_anchors", return_value=[]), \
                patch_any("set_brightness_many") as bright:
            _res = mb.screen_on_cfg(cfg, [], anchors=["V"], allow_vdd=True)
            ok, errs = _res.ok, _res.errs
        self.assertEqual(errs, [])
        self.assertEqual(ok, [2])
        bright.assert_not_called()

    def test_mixed_restore_writes_only_physical(self):
        cfg = mb.default_config()
        rows = [{"anchor": "P", "vdd": False, "active": False,
                 "connected": True, "gdi": "\\\\.\\DISPLAY1"},
                {"anchor": "V", "vdd": True, "active": False,
                 "connected": True, "gdi": "\\\\.\\DISPLAY92"}]

        def idx(anchors, allow_vdd=False):
            return [0] if "P" in list(anchors) else [2]

        with patch_any("topology_on", return_value=([0, 2], [], ["P", "V"])), \
                patch_any("ccd_probe_topology", return_value=rows), \
                patch_any("topology_indices_for_anchors", side_effect=idx), \
                patch_any("current_level", return_value=75), \
                patch_any("set_brightness_many") as bright:
            bright.return_value = ([0], [])
            _res = mb.screen_on_cfg(cfg, [], anchors=["P", "V"],
                                     allow_vdd=True)
            _ok, errs = _res.ok, _res.errs
        self.assertEqual(errs, [])
        bright.assert_called_once_with([0], 75)

class SelectionAnchorsVddTest(unittest.TestCase):
    """v2.05.4：逐台动作点名虚拟屏时必须拿得到它的锚点，否则按钮点了没反应。"""

    ROWS = [
        {"anchor": "P", "vdd": False, "active": True, "connected": True,
         "gdi": "\\\\.\\DISPLAY1"},
        {"anchor": "V", "vdd": True, "active": True, "connected": True,
         "gdi": "\\\\.\\DISPLAY92"},
    ]
    TARGETS = [{"dev": "\\\\.\\DISPLAY1", "index": 0},
               {"dev": "\\\\.\\DISPLAY92", "index": 2}]

    def test_vdd_anchor_requires_opt_in(self):
        with patch_any("ccd_probe_topology", return_value=self.ROWS), \
                patch_any("enumerate_targets", return_value=self.TARGETS):
            self.assertEqual(mb.selection_anchors([2]), [],
                             "默认不把虚拟屏卷进勾选/批量动作")
            self.assertEqual(mb.selection_anchors([2], allow_vdd=True), ["V"])

    def test_physical_anchor_unaffected(self):
        with patch_any("ccd_probe_topology", return_value=self.ROWS), \
                patch_any("enumerate_targets", return_value=self.TARGETS):
            self.assertEqual(mb.selection_anchors([0]), ["P"])
