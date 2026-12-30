# -*- coding: utf-8 -*-
"""屏幕/拓扑/窗口行为测试（P3 按行为域拆分）；由 tests/test_core.py 聚合运行。"""

from unittest import mock

import app.snapshot_actions as snap_actions_mod
import snapshots
from app.serial_queue import SerialQueue
from domain.result import OpResult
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
                                        return_value=OpResult(ok=[1])) as on:
            _res = mb.topology_enable_anchor(cfg, "A2")
            ok, errs = _res.ok, _res.errs
        self.assertEqual((ok, errs), ([1], []))
        on.assert_called_once_with(cfg, [], anchors=["A2"], allow_vdd=True)

    def test_enable_rejects_empty_anchor(self):
        cfg = mb.default_config()
        with patch_any("screen_on_cfg") as on:
            _res = mb.topology_enable_anchor(cfg, "")
            ok, errs = _res.ok, _res.errs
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
