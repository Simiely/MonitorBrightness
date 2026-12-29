# -*- coding: utf-8 -*-
"""P1-8 拆分出的测试用例；由 tests/test_core.py 聚合运行。"""
import ctypes
from datetime import datetime
from unittest import mock

import app.snapshot_actions as snap_actions_mod
import snapshots
from app.serial_queue import SerialQueue
from core.config import (
    _coerce_snapshot_schedules, _coerce_snapshot_templates,
    _migrate_snapshot_tasks,
)
from tests.support import setUpModule, tearDownModule  # noqa: F401  模块级夹具必须挂在本模块上
from tests.support import (  # noqa: F401
    _FakeU32, _PATCH_MODULES, _TopoFixture, _UNSET, _row_button_texts,
    TempConfigCase, app_layout_mod, json, mb, os, patch_any, restore_any,
    set_any, types, unittest,
)


class BusyQueueTest(TempConfigCase):
    """v1.9.5：忙时点击/热键不再静默丢弃，改为提示 + 结束后补执行一次。"""

    class _Var:
        def __init__(self):
            self._v = ""

        def set(self, v):
            self._v = v

        def get(self):
            return self._v

    def test_busy_click_is_queued_with_visible_hint(self):
        fake = type("F", (), {})()
        fake._queue_screen_action = types.MethodType(mb.ScreenPowerActions._queue_screen_action, fake)
        fake.status_var = self._Var()
        fake._busy = True
        fake._busy_action = "on"          # 当前正在唤醒（约 4s 窗口）
        fake._pending_actions = SerialQueue()
        fake.selected_indices = lambda: [0]
        fake.run_bg = lambda *a, **k: self.fail("忙时不得启动新的屏幕任务")

        mb.ScreenPowerActions.screen_on(fake)
        text = fake.status_var.get()
        self.assertIn("正在唤醒中", text)
        self.assertIn("点亮请求已排队", text)
        self.assertEqual(fake._pending_actions.peek(), ("on", None))

        with open(mb.EVENTS_FILE, "r", encoding="utf-8") as f:
            log = f.read()
        self.assertIn("忙时点亮请求已排队", log)

        # 连点两次只保留最后一次意图
        mb.ScreenPowerActions.screen_off(fake)
        self.assertEqual(fake._pending_actions.peek(), ("off", None))
        self.assertIn("熄灭请求已排队", fake.status_var.get())

    def test_pending_is_replayed_once_after_busy_done(self):
        fake = type("F", (), {})()
        fake._busy = False
        fake._pending_actions = SerialQueue()
        fake._pending_actions.put(("on", None))
        fake.screen_on = lambda: calls.append("on")

        calls = []
        self.assertTrue(mb.ScreenPowerActions._dispatch_pending_screen(fake))
        self.assertEqual(calls, ["on"])
        self.assertIsNone(fake._pending_actions.peek())
        self.assertFalse(mb.ScreenPowerActions._dispatch_pending_screen(fake), "只能补执行一次")
        self.assertEqual(calls, ["on"])

        with open(mb.EVENTS_FILE, "r", encoding="utf-8") as f:
            self.assertIn("补执行忙时排队的点亮请求", f.read())

    def test_poll_dispatches_pending_after_on_done(self):
        order = []
        fake = type("F", (), {})()
        fake._dispatch_pending_screen = types.MethodType(mb.ScreenPowerActions._dispatch_pending_screen, fake)
        fake._poll_read_queue_inner = types.MethodType(mb.App._poll_read_queue_inner, fake)
        fake._read_queue = __import__("queue").Queue()
        fake._bg_tasks = 1
        fake._busy = True
        fake._busy_action = "on"
        fake._pending_actions = SerialQueue()
        fake._pending_actions.put(("off", None))
        fake.root = type("R", (), {"after": lambda *a, **k: None})()
        fake._set_actions_enabled = lambda enabled: None
        fake.screen_off = lambda: order.append("replay-off")
        fake._read_queue.put(("done", (lambda r: order.append("on_done"), None, True), None))

        mb.App._poll_read_queue(fake)
        self.assertEqual(order, ["on_done", "replay-off"], "补执行必须在当前动作回调之后")
        self.assertFalse(fake._busy)
        self.assertIsNone(fake._busy_action)
        self.assertIsNone(fake._pending_actions.peek())

    def test_queued_enable_keeps_anchor(self):
        """断开行的「显示」在忙时排队，必须记住是哪一块屏。"""
        fake = type("F", (), {})()
        fake._queue_screen_action = types.MethodType(mb.ScreenPowerActions._queue_screen_action, fake)
        fake.status_var = self._Var()
        fake._busy = True
        fake._busy_action = "off"
        fake._pending_actions = SerialQueue()
        mb.TopologyActions.topology_enable(fake, "A9")
        self.assertEqual(fake._pending_actions.peek(), ("on", "A9"))

    def test_pending_enable_replays_anchor(self):
        calls = []
        fake = type("F", (), {})()
        fake._busy = False
        fake._pending_actions = SerialQueue()
        fake._pending_actions.put(("on", "A9"))
        fake.topology_enable = lambda a: calls.append(a)
        self.assertTrue(mb.ScreenPowerActions._dispatch_pending_screen(fake))
        self.assertEqual(calls, ["A9"])
        self.assertIsNone(fake._pending_actions.peek())

    def test_serial_queue_keeps_only_last_and_drains_once(self):
        q = SerialQueue()
        self.assertFalse(bool(q))
        q.put(("off", None))
        q.put(("on", "A9"))
        self.assertTrue(bool(q))
        self.assertEqual(q.peek(), ("on", "A9"), "新请求覆盖未执行的旧请求")
        self.assertEqual(q.take(), ("on", "A9"))
        self.assertIsNone(q.take(), "取出即空，只补执行一次")
        self.assertFalse(bool(q))

    def test_idle_click_sets_busy_action_and_runs(self):
        seen = []
        fake = type("F", (), {})()
        fake.status_var = self._Var()
        fake._busy = False
        fake._busy_action = None
        fake.selected_indices = lambda: [0]
        fake._finish_screen_on = lambda result: None
        fake.run_bg = lambda job, on_done, busy: seen.append(busy)

        mb.ScreenPowerActions.screen_on(fake)
        self.assertEqual(fake._busy_action, "on")
        self.assertEqual(seen, [True])
        self.assertIn("正在点亮显示器", fake.status_var.get())


class TopologyVerdictTest(unittest.TestCase):
    """E1 只读层：拓扑模式用 ACTIVE 当结论；非拓扑模式不再假装知道亮灭。"""

    def _cfg(self, anchors=None, **kw):
        cfg = mb.default_config()
        cfg["monitor_anchors"] = anchors or []
        cfg.update(kw)
        return cfg

    @staticmethod
    def _row(anchor, active, vdd=False):
        return {"anchor": anchor, "active": active, "connected": True,
                "inUse": active, "vdd": vdd, "friendly": "Fake", "gdi": "\\\\.\\DISPLAY9"}

    def test_topology_active_is_the_only_verdict(self):
        """拓扑 ACTIVE=1 是系统事实：不管配置里残留什么，结论都只能是它。"""
        row = self._row("LUID/0001/0002/1", True)
        with patch_any("ccd_probe_topology", return_value=[row]):
            v = mb.screen_verdict(self._cfg(anchors=[row["anchor"]]))
        self.assertEqual(v["state"], "on")
        self.assertIn("拓扑", v["text"])
        # 结论里不许出现"记账/上次操作"这类旧依据
        self.assertNotIn("记账", v["detail"])

    def test_topology_inactive_wins_over_bookkeeping(self):
        row = self._row("LUID/0001/0002/1", False)
        with patch_any("ccd_probe_topology", return_value=[row]):
            v = mb.screen_verdict(self._cfg(anchors=[row["anchor"]]))
        self.assertEqual(v["state"], "off")
        self.assertIn("已断开", v["text"])

    def test_vdd_never_counts_as_selected_display(self):
        row = self._row("VDD/ANCHOR", True, vdd=True)
        with patch_any("ccd_probe_topology", return_value=[row]):
            v = mb.screen_verdict(self._cfg())
        self.assertEqual(v["state"], "unknown")


    def test_topology_verdict_carries_evidence(self):
        row = self._row("LUID/0001/0002/1", True)
        with patch_any("ccd_probe_topology", return_value=[row]):
            v = mb.screen_verdict(self._cfg(anchors=[row["anchor"]]))
        self.assertEqual(v["state"], "on")
        self.assertTrue(v["evidence"])


class MonitorIdentityTest(unittest.TestCase):
    """E2：monitor_anchors 优先于旧 monitor_ids / 下标；任一层没命中就往下兜。"""

    TARGETS = [{"index": 0, "dev": "DISPLAY1"}, {"index": 1, "dev": "DISPLAY2"}]
    ROWS = [
        {"anchor": "A1", "gdi": "\\\\.\\DISPLAY2", "aliases": ["\\\\.\\DISPLAY3"],
         "vdd": False, "active": True},
        {"anchor": "VDD1", "gdi": "\\\\.\\DISPLAY9", "aliases": [],
         "vdd": True, "active": True},
    ]

    def _cfg(self, **kw):
        cfg = mb.default_config()
        cfg.update(kw)
        return cfg

    def _patch(self):
        return (patch_any("enumerate_targets",
                                           return_value=list(self.TARGETS)),
                patch_any("release_targets"),
                patch_any("ccd_probe_topology",
                                           return_value=list(self.ROWS)))

    def test_anchor_wins_over_old_ids_and_indices(self):
        a, b, c = self._patch()
        with a, b, c:
            cfg = self._cfg(monitor_anchors=["A1"], monitor_ids=["DISPLAY1"], monitors=[0])
            self.assertEqual(mb.resolve_monitors(cfg), [1])

    def test_unmatched_anchor_falls_back_to_ids(self):
        a, b, c = self._patch()
        with a, b, c:
            cfg = self._cfg(monitor_anchors=["NOPE"], monitor_ids=["DISPLAY1"], monitors=[1])
            self.assertEqual(mb.resolve_monitors(cfg), [0])

    def test_vdd_anchor_never_resolves(self):
        a, b, c = self._patch()
        with a, b, c:
            cfg = self._cfg(monitor_anchors=["VDD1"], monitors=[0])
            self.assertEqual(mb.resolve_monitors(cfg), [0])

    def test_legacy_config_without_anchors(self):
        a, b, c = self._patch()
        with a, b, c:
            cfg = self._cfg(monitor_ids=["DISPLAY2"], monitors=[0])
            self.assertEqual(mb.resolve_monitors(cfg), [1])

    def test_selection_anchors_and_empty_selection(self):
        a, b, c = self._patch()
        with a, b, c:
            self.assertEqual(mb.selection_anchors([1]), ["A1"])
            self.assertEqual(mb.selection_anchors([]), [])


class TopologyGuiTest(TempConfigCase):
    """拓扑模式 GUI：断开的屏要列出来且可「启用」；VDD 永不显示。"""

    def test_inactive_rows_include_vdd_with_flag(self):
        """对齐 Windows 设置→屏幕：断开的屏全列出来，虚拟屏也列（只带标记）。

        VDD 仍然永不作**断开目标**（topology_plan_off 的护栏），
        "能不能看见"和"能不能动它"是两件事。
        """
        rows = [
            {"anchor": "A1", "active": True, "vdd": False, "friendly": "P1", "gdi": "DISPLAY1"},
            {"anchor": "A2", "active": False, "vdd": False, "friendly": "P2", "gdi": "DISPLAY2"},
            {"anchor": "V1", "active": False, "vdd": True, "friendly": "VDD", "gdi": "DISPLAY9"},
            {"anchor": "", "active": False, "vdd": False, "friendly": "?", "gdi": ""},
        ]
        got = mb.topology_inactive_rows(rows)
        self.assertEqual([r["anchor"] for r in got], ["A2", "V1"])
        self.assertFalse(got[0]["vdd"])
        self.assertTrue(got[1]["vdd"])

    def test_inactive_rows_skip_unplugged(self):
        """真拔了线的（connected=False）不列——那不是"断开"，是没了。"""
        rows = [{"anchor": "A3", "active": False, "connected": False,
                 "vdd": False, "friendly": "P3", "gdi": ""}]
        self.assertEqual(mb.topology_inactive_rows(rows), [])

    def test_enable_passes_anchor_to_current_topology(self):
        """v2.01.0：启用不再查历史快照，直接把这块屏交给「现读现算」的接回。"""
        cfg = mb.default_config()
        with patch_any("screen_on_cfg",
                                        return_value=([1], [])) as on:
            ok, errs = mb.topology_enable_anchor(cfg, "A2")
        self.assertEqual((ok, errs), ([1], []))
        on.assert_called_once_with(cfg, [], anchors=["A2"], allow_vdd=True)

    def test_enable_rejects_empty_anchor(self):
        cfg = mb.default_config()
        with patch_any("screen_on_cfg") as on:
            ok, errs = mb.topology_enable_anchor(cfg, "")
        self.assertEqual(ok, [])
        self.assertIn("锚点", errs[0][1])
        on.assert_not_called()

    def test_panel_renders_disconnected_rows_like_windows_settings(self):
        """断开的物理屏给「显示」；虚拟屏也列出来，v2.05.2 起同样给「显示」。"""
        try:
            import tkinter as tk
        except Exception as e:                       # pragma: no cover
            self.skipTest("没有 tkinter：%s" % e)
        try:
            root = tk.Tk()
            root.withdraw()
        except Exception as e:                       # pragma: no cover
            self.skipTest("没有可用显示：%s" % e)
        try:
            fake = types.SimpleNamespace(
                body=tk.Frame(root), cfg=mb.default_config(),
                monitors=[{"index": 0, "dev": "DISPLAY1"}],
                mon_info=[("DISPLAY1", 2560, 1440, True)], mon_models={},
                topo_inactive=[
                    {"anchor": "A2", "friendly": "R27qe Gen2", "gdi": "DISPLAY2",
                     "vdd": False},
                    {"anchor": "V1", "friendly": "VDD by MTT", "gdi": "DISPLAY92",
                     "vdd": True},
                ],
                refresh_monitors=lambda silent=False: None,
                read_current=lambda: None,
                on_monitor_toggle=lambda: None,
                select_none=lambda: None, select_all=lambda: None,
                monitor_off=lambda i: None, monitor_on=lambda i: None,
                topology_enable=lambda anchor: None)
            panel = mb.MonitorPanel(fake)
            fake.mon_panel = panel
            panel.rebuild([])
            texts = []
            for row in panel.inner.winfo_children():
                for w in row.winfo_children():
                    for sub in w.winfo_children():
                        if hasattr(sub, "cget"):
                            try:
                                texts.append(str(sub.cget("text")))
                            except Exception:
                                pass
            self.assertTrue(any("已断开" in t for t in texts), texts)
            self.assertTrue(any("R27qe Gen2" in t for t in texts), texts)
            # 第三块屏（虚拟显示器）也要出现在列表里
            self.assertTrue(any("VDD by MTT" in t for t in texts), texts)
            self.assertTrue(any("虚拟显示器" in t for t in texts), texts)
            btns = [_row_button_texts(row) for row in panel.inner.winfo_children()]
            # 亮着的行只有一个「熄灭」；断开的物理屏和虚拟屏都给「显示」
            # （v2.05.2：虚拟屏已能进快照，控制板上也必须能接回来）
            self.assertEqual(btns[0], ["熄灭"], btns)
            self.assertEqual(btns[1], ["显示"], btns)
            self.assertEqual(btns[2], ["显示"], btns)
        finally:
            root.destroy()


    def test_active_rows_always_offer_off_button(self):
        """活动行只给「熄灭」；外部待机的 DDC 状态不再伪造「显示」按钮。

        拓扑模式移不走主屏，但「熄灭」可点：点了会解释并给交接方案。
        v2.04 已删 DDC 唤醒，`_screen_states` 不能再影响按钮。
        """
        try:
            import tkinter as tk
            root = tk.Tk()
            root.withdraw()
        except Exception as e:                       # pragma: no cover
            self.skipTest("没有可用显示：%s" % e)
        try:
            cfg = mb.default_config()
            fake = types.SimpleNamespace(
                body=tk.Frame(root), cfg=cfg,
                monitors=[{"index": 0, "dev": "DISPLAY1"},
                          {"index": 1, "dev": "DISPLAY2"}],
                mon_info=[("DISPLAY1", 2560, 1440, True),
                          ("DISPLAY2", 2560, 1440, False)], mon_models={},
                topo_inactive=[], _screen_states={1: "off"},
                refresh_monitors=lambda silent=False: None,
                read_current=lambda: None, on_monitor_toggle=lambda: None,
                select_none=lambda: None, select_all=lambda: None,
                monitor_off=lambda i: None, monitor_on=lambda i: None,
                topology_enable=lambda anchor: None)
            panel = mb.MonitorPanel(fake)
            fake.mon_panel = panel
            panel.rebuild([])
            rows = list(panel.inner.winfo_children())
            self.assertEqual(_row_button_texts(rows[0]), ["熄灭"])
            self.assertEqual(_row_button_texts(rows[1]), ["熄灭"])

            def off_enabled(row):
                queue = list(row.winfo_children())
                while queue:
                    w = queue.pop(0)
                    if getattr(w, "_text", None) == "熄灭":
                        return bool(getattr(w, "_enabled", True))
                    queue.extend(w.winfo_children())
                return None

            # 主屏也能点（点了会问是否改用待机），不再是灰的
            self.assertTrue(off_enabled(rows[0]))
            self.assertTrue(off_enabled(rows[1]))
        finally:
            root.destroy()



class SelectionAnchorsTest(unittest.TestCase):
    """勾选 → 锚点。aliases 是陷阱：每块屏的 aliases 都含 DISPLAY1~4。"""

    def test_aliases_do_not_leak_other_screens(self):
        targets = [{"index": 0, "dev": "DISPLAY1", "primary": True},
                   {"index": 1, "dev": "DISPLAY2", "primary": False}]
        rows = [
            {"anchor": "A1", "gdi": "\\\\.\\DISPLAY1", "vdd": False, "active": True,
             "aliases": ["\\\\.\\DISPLAY1", "\\\\.\\DISPLAY2"]},
            {"anchor": "A2", "gdi": "\\\\.\\DISPLAY2", "vdd": False, "active": True,
             "aliases": ["\\\\.\\DISPLAY2", "\\\\.\\DISPLAY1"]},
            {"anchor": "V1", "gdi": "\\\\.\\DISPLAY92", "vdd": True, "active": False,
             "aliases": []},
        ]
        with patch_any("ccd_probe_topology", return_value=rows):
            self.assertEqual(mb.selection_anchors([0], targets), ["A1"])
            self.assertEqual(mb.selection_anchors([1], targets), ["A2"])
            self.assertEqual(mb.selection_anchors([0, 1], targets), ["A1", "A2"])
            self.assertEqual(mb.selection_anchors([], targets), [])   # 空=全部，不锚死

    def test_inactive_screen_with_same_gdi_does_not_steal_anchor(self):
        """v2.01.18：断开屏 gdi 撞名主屏时，不能把它一起命中。

        用户 19:46 截图实证：主屏 active DISPLAY1，断开屏 inactive 也残留
        DISPLAY1。selection_anchors 若按 gdi 匹配不排除 inactive，会把两块
        都命中 → 交接弹窗 skip 掉两块 → 候选只剩 VDD（该有 2 个却只有 1 个）。
        """
        targets = [{"index": 0, "dev": "DISPLAY1", "primary": True}]
        rows = [
            {"anchor": "A1", "gdi": "\\\\.\\DISPLAY1", "vdd": False,
             "active": True, "connected": True},
            {"anchor": "A2", "gdi": "\\\\.\\DISPLAY1", "vdd": False,
             "active": False, "connected": True},
            {"anchor": "VDD", "gdi": "\\\\.\\DISPLAY92", "vdd": True,
             "active": False, "connected": True},
        ]
        with patch_any("ccd_probe_topology", return_value=rows):
            anchors = mb.selection_anchors([0], targets)
        self.assertEqual(anchors, ["A1"])          # 只命中主屏，不带 A2
        cands = mb.topology_heir_candidates(anchors, rows=rows)
        self.assertEqual([c["anchor"] for c in cands], ["A2", "VDD"])  # 候选 2 个


class WindowFollowTest(unittest.TestCase):
    """v2.01.9：交接主屏会让所有屏平移，窗口必须跟着自己那块屏走。

    不做的话用户看到的是"一改显示器设置，所有窗口挤成一堆" —— Windows 在
    拓扑变化时会把窗口挪走，而且不会在拓扑恢复后搬回来。
    """

    LAYOUT = {"A1": (0, 0, 2560, 1440), "A2": (-2560, 0, 2560, 1440)}

    def test_snapshot_maps_window_to_its_screen(self):
        u32 = _FakeU32({101: (100, 100, 800, 600),      # 中心 (500,400) → A1
                        202: (-2000, 50, 800, 600)})    # 中心 (-1600,350) → A2
        snap = mb.win_snapshot(self.LAYOUT, u32)
        self.assertEqual({s["hwnd"]: s["anchor"] for s in snap},
                         {101: "A1", 202: "A2"})

    def test_follow_moves_only_windows_on_surviving_screens(self):
        u32 = _FakeU32({101: (100, 100, 800, 600),
                        202: (-2000, 50, 800, 600)})
        snap = mb.win_snapshot(self.LAYOUT, u32)
        # 主屏 A1 被摘掉、其余屏平移 +2560（A2 挪到桌面原点）
        moved = mb.win_follow(snap, (2560, 0), {"A1"}, u32)
        self.assertEqual(moved, 1)
        self.assertEqual(u32.moved, [(202, 560, 50)])   # -2000+2560
        self.assertEqual(u32._r[101][0], 100)           # 被摘屏上的窗口不动

    def test_follow_skips_windows_already_in_place(self):
        """Windows 已经把它放到目标位置了就别再动 —— 否则是我们在制造抖动。"""
        u32 = _FakeU32({202: (560 + 2560, 50, 800, 600)})
        snap = [{"hwnd": 202, "rect": (560, 50, 800, 600), "anchor": "A2"}]
        self.assertEqual(mb.win_follow(snap, (2560, 0), set(), u32), 0)
        self.assertEqual(u32.moved, [])

    def test_no_shift_means_no_work(self):
        u32 = _FakeU32({101: (100, 100, 800, 600)})
        snap = [{"hwnd": 101, "rect": (100, 100, 800, 600), "anchor": "A1"}]
        self.assertEqual(mb.win_follow(snap, (0, 0), set(), u32), 0)
        self.assertEqual(u32.moved, [])

    def test_dead_window_is_skipped(self):
        u32 = _FakeU32({})
        snap = [{"hwnd": 777, "rect": (0, 0, 10, 10), "anchor": "A2"}]
        self.assertEqual(mb.win_follow(snap, (10, 0), set(), u32), 0)

    def test_switch_defaults_on_and_is_declared(self):
        self.assertTrue(mb.default_config()["window_follow"])
        self.assertEqual(mb.coerce_setting("window_follow", 0), False)


class RestoreSelectionTest(unittest.TestCase):
    """启动时默认勾选**全部**显示器（v2.01.10）。

    用户："打开的时候，应该默认勾选两个显示器，这样我可以方便的，一起调节亮度。"
    之前启动会沿用 `cfg["monitors"]`（只剩一块），每次都得先手动补勾。
    """

    def _app(self, n):
        return types.SimpleNamespace(monitors=[{"index": i} for i in range(n)],
                                     cfg={})

    def test_startup_selects_everything(self):
        self.assertEqual(mb.LayoutActions._restore_selection(self._app(2), []), [0, 1])
        self.assertEqual(mb.LayoutActions._restore_selection(self._app(3), []), [0, 1, 2])

    def test_refresh_keeps_current_selection(self):
        """刷新（改分辨率/插拔）不该把用户正在用的勾选洗掉。"""
        self.assertEqual(mb.LayoutActions._restore_selection(self._app(2), [1]), [1])
        self.assertEqual(mb.LayoutActions._restore_selection(self._app(3), [0, 2]), [0, 2])

    def test_stale_index_is_dropped(self):
        self.assertEqual(mb.LayoutActions._restore_selection(self._app(2), [5]), [0, 1])


class VddNameTest(unittest.TestCase):
    """v2.01.12：VDD 当主屏时是 index 0，不能套用物理屏的型号名。

    日志实证：18:38:43 `topo.off.handover heir=1589A778.../VDD`，之后 VDD
    成为主屏（index 0），而 mon_models["0"]="Legion R27qe Gen2"（物理屏型号）
    —— 界面就把虚拟显示器显示成物理显示器名，这就是用户报的"名称会错误"。
    """

    def test_vdd_uses_friendly_not_model(self):
        name, is_vdd = mb.display_name_for_row(
            0, {"vdd": True, "friendly": "VDD by MTT"},
            {0: "Legion R27qe Gen2"})
        self.assertEqual(name, "VDD by MTT")
        self.assertTrue(is_vdd)

    def test_vdd_without_friendly_has_own_label(self):
        name, is_vdd = mb.display_name_for_row(
            0, {"vdd": True, "friendly": ""}, {0: "Legion R27qe Gen2"})
        self.assertEqual(name, "虚拟显示器")
        self.assertTrue(is_vdd)

    def test_physical_still_uses_model(self):
        name, is_vdd = mb.display_name_for_row(
            0, {"vdd": False, "friendly": "P1"}, {0: "Legion R27qe Gen2"})
        self.assertEqual(name, "Legion R27qe Gen2")
        self.assertFalse(is_vdd)

    def test_physical_without_model_falls_back(self):
        name, is_vdd = mb.display_name_for_row(2, {"vdd": False}, {})
        self.assertEqual(name, "显示器 2")
        self.assertFalse(is_vdd)

    def test_physical_uses_ccd_friendly_before_model_arrives(self):
        """v2.01.21：DDC 读型号要 6.2 秒，期间用 CCD friendly 顶上。"""
        name, is_vdd = mb.display_name_for_row(
            2, {"vdd": False, "friendly": "R27qe Gen2"}, {})
        self.assertEqual(name, "R27qe Gen2")     # 不是"显示器 2"
        self.assertFalse(is_vdd)
        # 型号缓存到位后仍以完整型号为准
        name2, _ = mb.display_name_for_row(
            2, {"vdd": False, "friendly": "R27qe Gen2"}, {2: "Legion R27qe Gen2"})
        self.assertEqual(name2, "Legion R27qe Gen2")

    def test_generic_pnp_desc_is_not_a_name(self):
        """v2.01.22（P-28）：desc 恒为 "Generic PnP Monitor"，不能当名字显示。"""
        name, _ = mb.display_name_for_row(
            2, {"vdd": False, "friendly": "Generic PnP Monitor"}, {})
        self.assertEqual(name, "显示器 2")
        name2, _ = mb.display_name_for_row(
            2, {"vdd": False, "friendly": "generic pnp monitor  "}, {})
        self.assertEqual(name2, "显示器 2")


class SnapshotTaskTest(unittest.TestCase):
    def test_relative_layout(self):
        task = {"screens": [
            {"anchor": "P", "active": True, "primary": True,
             "side": "right", "align": "top", "w": 2560, "h": 1440},
            {"anchor": "L", "active": True, "primary": False,
             "side": "left", "align": "bottom", "w": 1920, "h": 1080},
            {"anchor": "R", "active": True, "primary": False,
             "side": "right", "align": "top", "w": 1280, "h": 1024},
        ]}
        got = snapshots.layout_positions(task)
        self.assertEqual(got["P"], (0, 0, 2560, 1440))
        self.assertEqual(got["L"], (-1920, 1440 - 1080, 1920, 1080))
        self.assertEqual(got["R"], (2560, 0, 1280, 1024))

    def test_task_coercion_keeps_one_primary(self):
        tasks = _coerce_snapshot_templates([{
            "name": "x",
            "screens": [
                {"anchor": "a", "primary": True, "active": True},
                {"anchor": "b", "primary": True, "active": True},
            ]}])
        self.assertEqual(len(tasks), 1)
        self.assertEqual(sum(s["primary"] for s in tasks[0]["screens"]), 1)

    def test_find_due_task_by_weekday_and_minute(self):
        tasks = [{"time": "22:00", "days": [1]},
                 {"time": "22:00", "days": [2]}]
        self.assertIs(snapshots.find_due_task(tasks, datetime(2026, 11, 30, 22, 0)),
                      tasks[0])
        self.assertIsNone(snapshots.find_due_task(tasks, datetime(2026, 12, 1, 22, 1)))

    def _capture_with(self, bright):
        """抓取一块物理屏；bright 用来模拟 DDC 读到 / 读不到。"""
        rows = [{"anchor": "A1", "active": True, "connected": True, "vdd": False,
                 "friendly": "P1", "gdi": "DISPLAY1", "primary": True,
                 "pathIndex": 0}]
        with mock.patch.object(snapshots, "ccd_api", return_value=object()), \
                mock.patch.object(snapshots, "ccd_query_raw",
                                  return_value=([], [], 0, 0, rows)), \
                mock.patch.object(snapshots, "ccd_layout_by_anchor",
                                  return_value={"A1": (0, 0, 1920, 1080)}), \
                mock.patch.object(snapshots, "topology_index_map",
                                  return_value={"A1": 0}), \
                mock.patch.object(snapshots, "get_brightness_many",
                                  return_value=(bright, [])):
            return snapshots.capture_snapshot()

    def test_capture_uses_neutral_level_when_brightness_unreadable(self):
        """走查 P-31：读不到亮度必须记 50。记 0 会让到点执行把这块屏写黑。"""
        task, err = self._capture_with({0: None})
        self.assertIsNone(err)
        self.assertEqual(task["screens"][0]["level"], 50)

    def test_capture_keeps_real_brightness(self):
        task, err = self._capture_with({0: 30})
        self.assertIsNone(err)
        self.assertEqual(task["screens"][0]["level"], 30)


class SnapshotIdentityTest(unittest.TestCase):
    """v2.05.1：快照任务 id —— Windows 任务名与 CLI 参数的唯一桥梁。"""

    def test_coercion_assigns_stable_id(self):
        tasks = _coerce_snapshot_templates([{"screens": [{"anchor": "a"}]}])
        tid = tasks[0]["id"]
        self.assertEqual(len(tid), 8)
        again = _coerce_snapshot_templates(tasks)
        self.assertEqual(again[0]["id"], tid, "已有 id 必须原样保留，否则任务名会漂移")

    def test_coercion_replaces_bad_id_and_dedups(self):
        tasks = _coerce_snapshot_templates([
            {"id": "bad!", "screens": [{"anchor": "a"}]},
            {"id": "bad!", "screens": [{"anchor": "b"}]}])
        ids = [t["id"] for t in tasks]
        self.assertEqual(len(set(ids)), 2, "撞 id 会撞 Windows 任务名")
        self.assertTrue(all(len(i) == 8 for i in ids))

    def test_apply_due_snapshot_prefers_id_over_clock(self):
        """带 id 时按 id 认领，不看当前分钟 —— 跨分钟补跑靠它（K-02）。"""
        cfg = {"enabled": True,
               "snapshot_templates": [
                   {"id": "t1", "name": "A", "screens": [{"anchor": "x"}]},
                   {"id": "t2", "name": "B", "screens": [{"anchor": "y"}]}],
               "snapshot_schedules": [
                   {"id": "aaaa1111", "template": "t1", "time": "22:00", "days": []},
                   {"id": "bbbb2222", "template": "t2", "time": "22:00", "days": []}]}
        got = []
        with mock.patch.object(snapshots, "apply_snapshot_task",
                               side_effect=lambda tpl, c: got.append(tpl["name"]) or ([], [])):
            snapshots.apply_due_snapshot(cfg, "bbbb2222")
        self.assertEqual(got, ["B"], "按计划 id 找到它引用的模板")

    def test_apply_due_snapshot_unknown_id_does_nothing(self):
        cfg = {"enabled": True, "snapshot_templates": [], "snapshot_schedules": []}
        ok, msg = snapshots.apply_due_snapshot(cfg, "nope")
        self.assertIsNone(ok)
        self.assertIn("已不存在", msg)


class SnapshotRegisterCallbackTest(TempConfigCase):
    """走查 P-32/P-34：启动自检不弹窗；开关注册失败要回滚。"""

    class _Msg:
        def __init__(self):
            self.errors = []

        def showerror(self, *a, **kw):
            self.errors.append(a)

    class _Fake(snap_actions_mod.SnapshotActions):
        """真继承：要测的正是 _register_snapshot_async / _revert_enabled 的协作。"""

    def _fake(self):
        fake = self._Fake()
        fake.cfg = mb.default_config()
        fake.cfg["enabled"] = False          # 从"关"开始，才测得出开启失败的回滚
        fake.cfg["snapshot_templates"] = [{"id": "t1", "name": "n",
                                           "screens": [{"anchor": "a"}]}]
        fake.cfg["snapshot_schedules"] = [{"id": "aaaa1111", "template": "t1",
                                           "time": "22:00", "days": []}]
        fake.msg = self._Msg()
        fake.status_var = types.SimpleNamespace(set=lambda v: None)
        fake.flags = []
        fake.sch_panel = types.SimpleNamespace(
            set_task_status=lambda t: None,
            set_template_health=lambda p: None,
            render=lambda: None,
            set_enabled_flag=lambda v: fake.flags.append(v))
        fake.run_bg = lambda job, done, busy=False: done(job())
        return fake

    def test_startup_check_failure_never_pops_dialog(self):
        fake = self._fake()
        snap_actions_mod.SnapshotActions._finish_snapshot_autocheck(
            fake, (False, "拒绝访问"))
        self.assertEqual(fake.msg.errors, [], "开机自检失败不许弹模态框")

    def test_startup_check_writes_event_log(self):
        fake = self._fake()
        snap_actions_mod.SnapshotActions._finish_snapshot_autocheck(
            fake, (False, "拒绝访问"))
        with open(mb.EVENTS_FILE, "r", encoding="utf-8") as f:
            self.assertIn("计划任务自检失败", f.read())

    def test_startup_skip_does_not_refresh_when_status_ok(self):
        """零写入且初始状态已成功：不再起第二次 PowerShell 查询。"""
        fake = self._fake()
        calls = []
        fake._plan_status_ok = True
        fake.refresh_snapshot_task_status = (
            lambda allow_reconcile=True: calls.append("refresh"))
        snap_actions_mod.SnapshotActions._finish_snapshot_autocheck(
            fake, (True, snap_actions_mod.SYNC_SKIP_PREFIX
                   + "任务与配置一致，跳过写入"))
        self.assertEqual(calls, [])

    def test_toggle_rolls_back_when_register_fails(self):
        fake = self._fake()
        with mock.patch.object(snap_actions_mod, "apply_snapshot_tasks",
                               return_value=(False, "拒绝访问")) as app:
            snap_actions_mod.SnapshotActions.toggle_snapshot_tasks(fake, True)
        self.assertFalse(fake.cfg["enabled"], "注册失败必须回滚开关")
        self.assertEqual(fake.flags[-1], False, "界面开关也要跟着回滚")
        self.assertEqual(len(fake.msg.errors), 1)
        # v2.08.2：开会注册但绝不允许走"清空任务"那一支
        self.assertFalse(app.call_args.kwargs.get("allow_disable"))

    def test_toggle_off_is_the_only_path_allowed_to_clear(self):
        """关开关是唯一表达"把任务删掉"的动作，它必须把 allow_disable 传下去。"""
        fake = self._fake()
        fake.cfg["enabled"] = True
        fake.refresh_snapshot_task_status = lambda: None   # 成功分支会顺手刷状态，别真查
        with mock.patch.object(snap_actions_mod, "apply_snapshot_tasks",
                               return_value=(True, "UNREGISTER_OK")) as app:
            snap_actions_mod.SnapshotActions.toggle_snapshot_tasks(fake, False)
        self.assertTrue(app.call_args.kwargs.get("allow_disable"))

    def test_delete_last_schedule_allows_task_cleanup(self):
        """P-05：删掉最后一条计划后允许回收本安装任务，别在 Windows 里留孤儿。"""
        fake = self._fake()
        fake.cfg["enabled"] = True
        fake.msg.askyesno = lambda *a, **k: True
        fake.refresh_snapshot_task_status = lambda: None
        with mock.patch.object(snap_actions_mod, "apply_snapshot_tasks",
                               return_value=(True, "UNREGISTER_OK")) as app:
            snap_actions_mod.SnapshotActions.delete_snapshot_schedule(fake, 0)
        self.assertTrue(app.call_args.kwargs.get("allow_disable"))
        self.assertEqual(fake.cfg["snapshot_schedules"], [])

    def test_save_path_never_clears_when_disabled(self):
        """保存模板/计划不是删除意图：未启用时一个任务都不许删。"""
        fake = self._fake()
        fake.refresh_snapshot_task_status = lambda: None
        with mock.patch.object(snap_actions_mod, "apply_snapshot_tasks",
                               return_value=(True, "ok")) as app:
            snap_actions_mod.SnapshotActions._register_snapshot_async(fake)
        self.assertFalse(app.call_args.kwargs.get("allow_disable"))


class SnapshotVirtualScreenTest(TempConfigCase):
    """v2.05.2：虚拟屏进快照 —— 不写亮度、可选分辨率/刷新率。"""

    ROWS = [
        {"anchor": "P", "active": True, "connected": True, "vdd": False,
         "friendly": "R27qe", "gdi": "\\\\.\\DISPLAY1", "primary": True},
        {"anchor": "V", "active": False, "connected": True, "vdd": True,
         "friendly": "VDD by MTT", "gdi": "\\\\.\\DISPLAY92"},
    ]

    def test_capture_lists_inactive_vdd(self):
        with mock.patch.object(snapshots, "ccd_api", return_value=object()), \
                mock.patch.object(snapshots, "ccd_query_raw",
                                  return_value=([], [], 0, 0, self.ROWS)), \
                mock.patch.object(snapshots, "ccd_layout_by_anchor",
                                  return_value={"P": (0, 0, 2560, 1440)}), \
                mock.patch.object(snapshots, "topology_index_map",
                                  return_value={"P": 0}), \
                mock.patch.object(snapshots, "get_brightness_many",
                                  return_value=({0: 70}, [])), \
                mock.patch.object(snapshots.display_mode, "current_mode",
                                  return_value=None), \
                mock.patch.object(snapshots.display_mode, "list_modes",
                                  return_value=[(1920, 1080, 60), (3840, 2160, 60)]):
            task, err = snapshots.capture_snapshot()
        self.assertIsNone(err)
        by_anchor = {s["anchor"]: s for s in task["screens"]}
        self.assertIn("V", by_anchor, "断开但连着的虚拟屏必须出现在快照里")
        v = by_anchor["V"]
        self.assertTrue(v["vdd"])
        self.assertFalse(v["active"])
        self.assertEqual(v["level"], 0, "虚拟屏没有 DDC 亮度，不该给 50 或 0 的假值")
        self.assertEqual((v["w"], v["h"], v["hz"]), (3840, 2160, 60))
        self.assertEqual(by_anchor["P"]["level"], 70)

    def test_capture_inactive_physical_gets_neutral_level(self):
        """P-04：熄灭的物理屏记 50；勾选它恢复时不会写 0（黑屏）。"""
        rows = [dict(r) for r in self.ROWS]
        rows.append({"anchor": "P2", "active": False, "connected": True,
                     "vdd": False, "friendly": "Second",
                     "gdi": "\\\\.\\DISPLAY2", "primary": False})
        with mock.patch.object(snapshots, "ccd_api", return_value=object()), \
                mock.patch.object(snapshots, "ccd_query_raw",
                                  return_value=([], [], 0, 0, rows)), \
                mock.patch.object(snapshots, "ccd_layout_by_anchor",
                                  return_value={"P": (0, 0, 2560, 1440)}), \
                mock.patch.object(snapshots, "topology_index_map",
                                  return_value={"P": 0}), \
                mock.patch.object(snapshots, "get_brightness_many",
                                  return_value=({0: 70}, [])), \
                mock.patch.object(snapshots.display_mode, "current_mode",
                                  return_value=None), \
                mock.patch.object(snapshots.display_mode, "list_modes",
                                  return_value=[(1920, 1080, 60)]):
            task, err = snapshots.capture_snapshot()
        self.assertIsNone(err)
        by_anchor = {s["anchor"]: s for s in task["screens"]}
        self.assertEqual(by_anchor["P2"]["level"], 50)
        self.assertFalse(by_anchor["P2"]["active"])

    def test_apply_skips_vdd_brightness_and_writes_mode(self):
        task = {"name": "t", "time": "22:00", "days": [], "screens": [
            {"anchor": "P", "active": True, "primary": True, "vdd": False,
             "level": 60, "dev": "\\\\.\\DISPLAY1", "w": 2560, "h": 1440, "hz": 0},
            {"anchor": "V", "active": True, "primary": False, "vdd": True,
             "level": 0, "dev": "\\\\.\\DISPLAY92", "w": 1920, "h": 1080, "hz": 60},
        ]}
        bright, modes = [], []
        rows = [dict(r) for r in self.ROWS]
        rows[1]["active"] = True
        with mock.patch.object(snapshots, "ccd_probe_topology", return_value=rows), \
                mock.patch.object(snapshots, "topology_off", return_value=([], [])), \
                mock.patch.object(snapshots, "topology_on",
                                  return_value=([0], [], ["P"])), \
                mock.patch.object(snapshots, "topology_indices_for_anchors",
                                  return_value=[0]), \
                mock.patch.object(snapshots, "_apply_positions", return_value=""), \
                mock.patch.object(snapshots, "set_brightness_many",
                                  side_effect=lambda idxs, lv: bright.append((idxs, lv)) or ([], [])), \
                mock.patch.object(snapshots.display_mode, "current_mode",
                                  return_value=(1280, 720, 60)), \
                mock.patch.object(snapshots.display_mode, "set_mode",
                                  side_effect=lambda *a: modes.append(a) or (True, "")):
            _ok, errs = snapshots.apply_snapshot_task(task, mb.default_config())
        self.assertEqual(errs, [])
        self.assertEqual(modes, [("\\\\.\\DISPLAY92", 1920, 1080, 60)],
                         "虚拟屏要按快照写入分辨率/刷新率")
        self.assertEqual(bright, [([0], 60)], "只给物理屏写亮度，虚拟屏必须跳过")

    def test_unmapped_extra_never_off_all_screens(self):
        """P-03：多余屏映射不到下标时，空列表绝不能传给 topology_off（= 全部屏）。"""
        task = {"name": "t", "time": "22:00", "days": [], "screens": [
            {"anchor": "P", "active": True, "primary": True, "vdd": False,
             "level": 60, "dev": "\\\\.\\DISPLAY1", "w": 2560, "h": 1440, "hz": 0},
        ]}
        rows = [dict(r) for r in self.ROWS]
        rows[1]["active"] = True            # 虚拟屏也亮着，且不在模板里
        with mock.patch.object(snapshots, "ccd_probe_topology", return_value=rows), \
                mock.patch.object(snapshots, "topology_off") as off, \
                mock.patch.object(snapshots, "topology_on",
                                  return_value=([0], [], ["P"])), \
                mock.patch.object(snapshots, "topology_indices_for_anchors",
                                  return_value=[]), \
                mock.patch.object(snapshots, "_apply_positions", return_value=""), \
                mock.patch.object(snapshots, "set_brightness_many",
                                  return_value=([], [])):
            _ok, errs = snapshots.apply_snapshot_task(task, mb.default_config())
        off.assert_not_called()
        self.assertTrue(any("未找到对应显示器" in e[1] for e in errs), errs)

class SnapshotRefreshTest(TempConfigCase):
    """v2.14.0：物理屏可写完整模式；hz=0（「不变」）跳过，老模板行为不变。"""

    ROWS = [{"anchor": "P", "active": True, "connected": True, "vdd": False,
             "friendly": "R27qe", "gdi": "\\\\.\\DISPLAY1", "primary": True}]
    SCREEN = {"anchor": "P", "label": "R27qe", "vdd": False,
              "dev": "\\\\.\\DISPLAY1", "w": 2560, "h": 1440, "hz": 144}

    def test_capture_records_physical_refresh(self):
        with mock.patch.object(snapshots, "ccd_api", return_value=object()), \
                mock.patch.object(snapshots, "ccd_query_raw",
                                  return_value=([], [], 0, 0, self.ROWS)), \
                mock.patch.object(snapshots, "ccd_layout_by_anchor",
                                  return_value={"P": (0, 0, 2560, 1440)}), \
                mock.patch.object(snapshots, "topology_index_map",
                                  return_value={"P": 0}), \
                mock.patch.object(snapshots, "get_brightness_many",
                                  return_value=({0: 70}, [])), \
                mock.patch.object(snapshots.display_mode, "current_mode",
                                  return_value=(2560, 1440, 144)):
            task, err = snapshots.capture_snapshot()
        self.assertIsNone(err)
        s = task["screens"][0]
        self.assertEqual((s["w"], s["h"], s["hz"]), (2560, 1440, 144))

    def test_apply_modes_physical_writes_full_mode(self):
        with mock.patch.object(snapshots, "ccd_probe_topology",
                               return_value=self.ROWS), \
                mock.patch.object(snapshots.display_mode, "current_mode",
                                  return_value=(2560, 1440, 120)), \
                mock.patch.object(snapshots.display_mode, "set_mode",
                                  return_value=(True, "")) as sm, \
                mock.patch.object(snapshots.display_mode, "set_refresh") as sr:
            errs = snapshots._apply_modes([dict(self.SCREEN)])
        self.assertEqual(errs, [])
        sm.assert_called_once_with("\\\\.\\DISPLAY1", 2560, 1440, 144)
        sr.assert_not_called()

    def test_apply_modes_physical_zero_or_same_skips(self):
        screen = dict(self.SCREEN, hz=0)
        with mock.patch.object(snapshots, "ccd_probe_topology",
                               return_value=self.ROWS), \
                mock.patch.object(snapshots.display_mode, "current_mode",
                                  return_value=(2560, 1440, 144)), \
                mock.patch.object(snapshots.display_mode, "set_mode") as sm:
            self.assertEqual(snapshots._apply_modes([screen]), [])
            screen["hz"] = 144             # 模式已经一致 → 不触发闪屏
            self.assertEqual(snapshots._apply_modes([screen]), [])
        sm.assert_not_called()

    def test_apply_modes_physical_without_size_falls_back_to_refresh(self):
        screen = dict(self.SCREEN, w=0, h=0)
        with mock.patch.object(snapshots, "ccd_probe_topology",
                               return_value=self.ROWS), \
                mock.patch.object(snapshots.display_mode, "current_mode",
                                  return_value=(2560, 1440, 120)), \
                mock.patch.object(snapshots.display_mode, "set_refresh",
                                  return_value=(True, "", 144)) as sr, \
                mock.patch.object(snapshots.display_mode, "set_mode") as sm:
            errs = snapshots._apply_modes([screen])
        self.assertEqual(errs, [])
        sr.assert_called_once_with("\\\\.\\DISPLAY1", 144)
        sm.assert_not_called()

    def test_apply_modes_physical_failure_is_reported(self):
        with mock.patch.object(snapshots, "ccd_probe_topology",
                               return_value=self.ROWS), \
                mock.patch.object(snapshots.display_mode, "current_mode",
                                  return_value=(2560, 1440, 120)), \
                mock.patch.object(
                    snapshots.display_mode, "set_mode",
                    return_value=(False, "系统拒绝该模式：不支持该显示模式")):
            errs = snapshots._apply_modes([dict(self.SCREEN)])
        self.assertEqual(len(errs), 1)
        self.assertIn("模式未写入", errs[0][1])

    def test_coercion_keeps_vdd_fields_and_clamps_hz(self):
        tasks = _coerce_snapshot_templates([{"screens": [
            {"anchor": "V", "vdd": True, "dev": "\\\\.\\DISPLAY92",
             "hz": 999, "w": 2732, "h": 2048},
            {"anchor": "P", "vdd": False, "dev": "\\\\.\\DISPLAY1",
             "hz": 5000, "w": 2560, "h": 1440}]}])
        s = tasks[0]["screens"][0]
        self.assertTrue(s["vdd"])
        self.assertEqual(s["hz"], 999, "360/500Hz 屏不能被旧的 240 上限截断")
        self.assertEqual(s["dev"], "\\\\.\\DISPLAY92")
        self.assertEqual((s["w"], s["h"]), (2732, 2048))
        self.assertEqual(tasks[0]["screens"][1]["hz"], 1000, "上限仍要防止脏值")


class SnapshotEditorDeviceTest(unittest.TestCase):
    """v2.14.0：编辑器按锚点解析当前设备名，熄灭/换号也能编辑全部模式。"""

    def test_modes_resolved_by_anchor_and_stale_dev_healed(self):
        tpl = {"id": "t", "name": "布局", "screens": [
            {"anchor": "V", "dev": "\\\\.\\DISPLAY103", "label": "VDD by MTT",
             "vdd": True, "active": False, "w": 3840, "h": 2160, "hz": 60},
            {"anchor": "P", "dev": "\\\\.\\DISPLAY103", "label": "R27qe",
             "vdd": False, "active": False, "w": 2560, "h": 1440, "hz": 0},
        ]}
        rows = [
            {"anchor": "V", "gdi": "\\\\.\\DISPLAY19",
             "friendly": "VDD by MTT", "vdd": True, "active": False},
            {"anchor": "P", "gdi": "\\\\.\\DISPLAY2",
             "friendly": "R27qe Gen2", "vdd": False, "active": False},
        ]
        table = {"\\\\.\\DISPLAY19": [(1920, 1080, 60), (3840, 2160, 60)],
                 "\\\\.\\DISPLAY2": [(2560, 1440, 120), (2560, 1440, 144)]}
        captured = {}

        class _FakeEditor:
            def __init__(self, app, tpl2, on_save, modes, live):
                captured["tpl"] = tpl2
                captured["modes"] = modes
                captured["live"] = live

        fake_app = types.SimpleNamespace(_editor=None)
        with mock.patch("hw.ccd.ccd_probe_topology", return_value=rows), \
                mock.patch("hw.display_mode.list_modes",
                           side_effect=lambda dev: table.get(dev, [])), \
                mock.patch("hw.display_mode.current_mode",
                           return_value=(2560, 1440, 120)), \
                mock.patch("ui.snapshot_editor.TemplateEditor", _FakeEditor):
            snap_actions_mod.SnapshotActions._open_template_editor(
                fake_app, tpl, 0)
        self.assertEqual(captured["tpl"]["screens"][0]["dev"],
                         "\\\\.\\DISPLAY19")
        self.assertEqual(captured["tpl"]["screens"][1]["dev"],
                         "\\\\.\\DISPLAY2")
        self.assertEqual(captured["modes"]["V"], table["\\\\.\\DISPLAY19"])
        self.assertEqual(captured["modes"]["P"], table["\\\\.\\DISPLAY2"])
        self.assertEqual(captured["live"]["V"]["mode"], (2560, 1440, 120))
        self.assertFalse(captured["live"]["V"]["active"])
        # 深拷贝：取消编辑不能改到内存里的原模板
        self.assertEqual(tpl["screens"][0]["dev"], "\\\\.\\DISPLAY103")

    def test_missing_anchor_falls_back_to_stored_dev(self):
        tpl = {"screens": [{"anchor": "X", "dev": "\\\\.\\DISPLAY9",
                            "vdd": True, "w": 1920, "h": 1080, "hz": 60}]}
        captured = {}

        class _FakeEditor:
            def __init__(self, app, tpl2, on_save, modes, live):
                captured["modes"] = modes

        with mock.patch("hw.ccd.ccd_probe_topology", return_value=[]), \
                mock.patch("hw.display_mode.list_modes",
                           return_value=[(1920, 1080, 60)]), \
                mock.patch("hw.display_mode.current_mode", return_value=None), \
                mock.patch("ui.snapshot_editor.TemplateEditor", _FakeEditor):
            snap_actions_mod.SnapshotActions._open_template_editor(
                types.SimpleNamespace(), tpl, 0)
        self.assertEqual(captured["modes"]["X"], [(1920, 1080, 60)])


class SnapshotEditorModeSaveTest(unittest.TestCase):
    """v2.15.0：分辨率/刷新率分开选；「不变」写 hz=0，记录值不可用不覆盖。"""

    class _Var:
        def __init__(self, value):
            self.value = value

        def get(self):
            return self.value

    class _Box:
        def __init__(self, index):
            self.index = index

        def current(self):
            return self.index

    def _save(self, res_index, hz_index=0, hz=120):
        from ui.snapshot_editor import TemplateEditor
        captured = []
        fake = types.SimpleNamespace(
            template={"id": "t"},
            name_var=self._Var("布局"),
            primary_var=self._Var("P"),
            _on_save=lambda tpl: captured.append(tpl),
            close=lambda: None,
            app=types.SimpleNamespace(msg=mock.Mock()),
            screen_rows=[{
                "screen": {"anchor": "P", "dev": "\\\\.\\DISPLAY1",
                           "vdd": False, "w": 2560, "h": 1440, "hz": hz},
                "active": self._Var(True), "level": None,
                "side": self._Var(1), "align": self._Var(0),
                "res": self._Box(res_index), "hz": self._Box(hz_index),
                "pairs": [(2560, 1440), (1920, 1080)],
                "rates": {(2560, 1440): [120, 144], (1920, 1080): [60]},
                "allow_unchanged": True,
            }])
        TemplateEditor._do_save(fake)
        self.assertEqual(len(captured), 1)
        return captured[0]["screens"][0]

    def test_unchanged_keeps_mode_untouched(self):
        s = self._save(0)
        self.assertEqual(s["hz"], 0)
        self.assertEqual((s["w"], s["h"]), (2560, 1440))

    def test_selected_resolution_and_rate_are_written(self):
        s = self._save(2, 0)
        self.assertEqual((s["w"], s["h"], s["hz"]), (1920, 1080, 60))

    def test_same_resolution_can_change_rate(self):
        s = self._save(1, 1)
        self.assertEqual((s["w"], s["h"], s["hz"]), (2560, 1440, 144))

    def test_unavailable_recorded_value_is_preserved(self):
        s = self._save(-1, -1, hz=100)
        self.assertEqual(s["hz"], 100)

    def test_unavailable_rate_kept_when_resolution_unchanged(self):
        s = self._save(1, -1, hz=100)
        self.assertEqual((s["w"], s["h"], s["hz"]), (2560, 1440, 100))


class SnapshotEditorTitleTest(unittest.TestCase):
    """v2.05.5：同型号两块屏在编辑器里必须分得清是哪一块。"""

    def test_same_model_screens_get_different_titles(self):
        from ui.snapshot_editor import _screen_title
        a = _screen_title({"label": "R27qe Gen2", "dev": "\\\\.\\DISPLAY1"})
        b = _screen_title({"label": "R27qe Gen2", "dev": "\\\\.\\DISPLAY2"})
        self.assertNotEqual(a, b)
        self.assertIn("显示器1", a)
        self.assertIn("显示器2", b)
        self.assertIn("R27qe Gen2", a)

    def test_virtual_screen_has_its_own_title(self):
        from ui.snapshot_editor import _screen_title
        self.assertEqual(_screen_title({"label": "VDD by MTT", "vdd": True}),
                         "虚拟屏 · VDD by MTT")

    def test_missing_dev_falls_back_to_label(self):
        from ui.snapshot_editor import _screen_title
        self.assertEqual(_screen_title({"label": "X"}), "X")


class SnapshotMigrationTest(unittest.TestCase):
    """v2.06：旧 snapshot_tasks 迁移成「模板 + 计划」，相同布局自动合并。"""

    def _raw(self):
        bright = [{"anchor": "a", "active": True, "level": 75,
                   "primary": True, "side": "right", "align": "top",
                   "w": 2560, "h": 1440},
                  {"anchor": "b", "active": False, "level": 0}]
        dim = [dict(s, level=0) for s in bright]
        return {"snapshot_tasks": [
            {"name": "双屏显示", "time": "08:30", "days": [1], "screens": bright},
            {"name": "双屏降亮度", "time": "12:00", "days": [1], "screens": dim},
            {"name": "双屏恢复亮度", "time": "13:30", "days": [1], "screens": bright},
        ]}

    def test_identical_layouts_share_one_template(self):
        out = _migrate_snapshot_tasks(self._raw())
        self.assertEqual(len(out["snapshot_templates"]), 2)
        self.assertEqual(len(out["snapshot_schedules"]), 3)
        by_tpl = {}
        for s in out["snapshot_schedules"]:
            by_tpl.setdefault(s["template"], []).append(s["time"])
        self.assertIn(["08:30", "13:30"], by_tpl.values(),
                      "同样是 75 亮度的两条任务必须指向同一个模板")

    def test_migration_is_idempotent(self):
        raw = self._raw()
        once = _migrate_snapshot_tasks(raw)
        twice = _migrate_snapshot_tasks(once)
        self.assertEqual(twice, once, "已经迁移过就不能再次拆，否则会重复发 id")

    def test_schedule_coercion_assigns_stable_id(self):
        rows = _coerce_snapshot_schedules([
            {"id": "bad!", "template": "t1", "time": "9:5", "days": [1]}])
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["time"], "09:05")
        self.assertEqual(len(rows[0]["id"]), 8)
        again = _coerce_snapshot_schedules(rows)
        self.assertEqual(again[0]["id"], rows[0]["id"])


class SnapshotPositionVerifyTest(unittest.TestCase):
    """锁屏/VDD 下位置回读超时不能把已写回的位置判成失败。"""

    def _call(self, wait_ok):
        with mock.patch.object(snapshots, "ccd_api", return_value=object()), \
                mock.patch.object(snapshots, "ccd_query_raw",
                                  return_value=([], [], 0, 0, [])), \
                mock.patch.object(snapshots, "ccd_apply", return_value=0), \
                mock.patch.object(snapshots, "ccd_wait_state",
                                  return_value=wait_ok) as wait:
            err = snapshots._apply_positions({"V": [0, 0, 1920, 1080]})
        return err, wait

    def test_position_verify_allows_vdd(self):
        err, wait = self._call(True)
        self.assertEqual(err, "")
        wait.assert_called_once_with(["V"], True, allow_vdd=True)

    def test_position_timeout_is_not_error(self):
        err, _wait = self._call(False)
        self.assertEqual(err, "", "位置已写回，回读超时只记日志，不判失败")


class TemplateHealthTest(unittest.TestCase):
    """v2.12.0：模板锚点不在当前拓扑才算失效；inactive 但 connected 不算。"""

    def test_missing_anchor_flagged(self):
        rows = [{"anchor": "A", "connected": True, "active": False}]
        templates = [
            {"id": "t1", "name": "双屏",
             "screens": [{"anchor": "A"}, {"anchor": "B"}]},
            {"id": "t2", "name": "单屏", "screens": [{"anchor": "A"}]},
        ]
        self.assertEqual(
            snapshots.template_problems(templates, rows),
            [{"id": "t1", "name": "双屏", "missing": ["B"]}],
            "只关着但仍在拓扑里的屏不应判失效")

    def test_disconnected_anchor_flagged_and_empty_skipped(self):
        rows = [{"anchor": "A", "connected": False}]
        templates = [
            {"id": "t1", "name": "旧接口",
             "screens": [{"anchor": "A"}]},
            {"id": "t2", "name": "空模板", "screens": []},
        ]
        self.assertEqual(
            snapshots.template_problems(templates, rows),
            [{"id": "t1", "name": "旧接口", "missing": ["A"]}])


class CcdRcHintTest(unittest.TestCase):
    """P2：rc=5 是 Windows 在锁屏/非控制台会话下的真拒绝，提示要能行动。"""

    def test_access_denied_mentions_lock_screen_and_retry(self):
        from hw.ccd import ccd_rc_hint
        text = ccd_rc_hint(5)
        self.assertIn("锁屏", text)
        self.assertIn("解锁", text)

    def test_success_and_unknown_have_no_hint(self):
        from hw.ccd import ccd_rc_hint
        self.assertEqual(ccd_rc_hint(0), "")
        self.assertEqual(ccd_rc_hint(12345), "")

    def test_invalid_parameter_has_hint(self):
        from hw.ccd import ccd_rc_hint
        self.assertIn("参数无效", ccd_rc_hint(87))


class RestoreCountdownTest(unittest.TestCase):
    """恢复布局：选模板后倒计时，到点执行；0 秒立即执行。"""

    def _fake(self, calls):
        fake = types.SimpleNamespace()
        fake.status_var = types.SimpleNamespace(set=lambda text: None)
        fake._templates = lambda: [{"id": "t1"}, {"id": "t2"}]
        fake.apply_snapshot_now = lambda index: calls.append(index)
        fake.root = types.SimpleNamespace(
            after=lambda ms, fn: "job",
            after_cancel=lambda job: None)
        fake._cancel_restore_countdown = lambda: (
            snap_actions_mod.SnapshotActions._cancel_restore_countdown(fake))
        fake._tick_restore_countdown = lambda: (
            snap_actions_mod.SnapshotActions._tick_restore_countdown(fake))
        return fake

    def test_countdown_then_apply(self):
        calls = []
        fake = self._fake(calls)
        snap_actions_mod.SnapshotActions.restore_snapshot_with_countdown(
            fake, 1, 2)
        fake._tick_restore_countdown()
        self.assertEqual(calls, [])
        fake._tick_restore_countdown()
        self.assertEqual(calls, [1])

    def test_zero_seconds_applies_now(self):
        calls = []
        fake = self._fake(calls)
        snap_actions_mod.SnapshotActions.restore_snapshot_with_countdown(
            fake, 0, 0)
        self.assertEqual(calls, [0])
