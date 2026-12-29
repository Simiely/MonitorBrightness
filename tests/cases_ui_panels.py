# -*- coding: utf-8 -*-
"""界面面板/图标/布局测试（从 cases_ui.py 按行为域拆出）；由 tests/test_core.py 聚合运行。"""

from tests.support import setUpModule, tearDownModule  # noqa: F401  模块级夹具必须挂在本模块上
from tests.support import (  # noqa: F401
    _FakeU32, _PATCH_MODULES, _TopoFixture, _UNSET, _row_button_texts,
    TempConfigCase, app_base_mod, app_bright_mod, app_common_mod, app_diag_mod,
    app_layout_mod, app_power_mod, app_schedule_mod, app_settings_mod,
    mb, os, patch_any, restore_any, set_any, types, ui_sheets_mod,
    unittest,
)

import inspect

import core.paths as paths_mod


def _walk_widgets(widget):
    """深度遍历 Tk 控件树，供「找到某个 Spinbox」这类断言用。"""
    yield widget
    for child in widget.winfo_children():
        yield from _walk_widgets(child)

class SingleInstanceStateTest(unittest.TestCase):
    """R6 批次 B：互斥体句柄由 app.runtime_state 保活，且注入名不碰真实实例。"""

    @unittest.skipUnless(os.name == "nt", "Windows 互斥体专属")
    def test_mutex_handle_kept_in_runtime_state(self):
        import ctypes as _ctypes
        from app.base import acquire_single_instance
        from app.runtime_state import RUNTIME_STATE

        before = RUNTIME_STATE.mutex_handle
        handle = None
        try:
            self.assertTrue(acquire_single_instance("MonitorBrightness_R6_UnitTest"))
            handle = RUNTIME_STATE.mutex_handle
            self.assertIsNotNone(handle)
        finally:
            RUNTIME_STATE.mutex_handle = before
            if handle:
                _ctypes.windll.kernel32.CloseHandle(handle)

class SnapshotPanelStatusTest(unittest.TestCase):
    """v2.07.0：计划行要能看出"这条到底正常不正常"，并且能立即执行。"""

    @classmethod
    def setUpClass(cls):
        import tkinter as tk
        try:
            cls.root = tk.Tk()
            cls.root.withdraw()
        except Exception as e:                        # pragma: no cover
            raise unittest.SkipTest("无可用显示：%s" % e) from e

    @classmethod
    def tearDownClass(cls):
        try:
            cls.root.destroy()
        except Exception:
            pass

    def _panel(self, **over):
        import tkinter as tk
        from ui.snapshot_panel import SnapshotPanel

        def noop(*_a, **_k):
            return None

        cfg = {"snapshot_templates": [{"id": "t1", "name": "双屏", "screens": []}],
               "snapshot_schedules": [{"id": "ab12cd34", "template": "t1",
                                       "time": "21:00", "days": [1, 2]}],
               "restore_seconds": 3}
        cfg.update(over)
        saved = []
        app = types.SimpleNamespace(
            body=tk.Frame(self.root), cfg=cfg,
            apply_setting=lambda k, v: saved.append((k, v)),
            new_snapshot_schedule=noop, new_snapshot_template=noop,
            toggle_snapshot_tasks=noop, delete_snapshot_template=noop,
            edit_snapshot_template=noop, apply_snapshot_now=noop,
            restore_snapshot_with_countdown=noop,
            delete_snapshot_schedule=noop, edit_snapshot_schedule=noop)
        panel = SnapshotPanel(app, cfg)
        panel.saved = saved
        return panel

    def _status(self, panel):
        return panel._plan_status_lbls["ab12cd34"].cget("text")

    def test_loading_then_status_text(self):
        panel = self._panel()
        panel.set_plan_status_loading()
        self.assertIn("读取中", self._status(panel))
        panel.set_plan_status(
            {"ab12cd34": "上次 11-30 21:00 成功 · 下次 12-01 21:00"})
        self.assertEqual(self._status(panel),
                         "上次 11-30 21:00 成功 · 下次 12-01 21:00")

    def test_query_failure_is_explicit(self):
        """读取失败必须说"读取失败"，不能伪装成"没有这条任务"。"""
        panel = self._panel()
        panel.set_plan_status(None)
        text = self._status(panel)
        self.assertIn("读取失败", text)
        self.assertNotIn("没有这条任务", text)

    def test_missing_task_hint(self):
        panel = self._panel()
        panel.set_plan_status({})          # 查到了，但系统里没有这条任务
        self.assertIn("未注册", self._status(panel))

    def test_plan_row_has_no_execute_button(self):
        """定时恢复行只显示运行状态，不提供「立即执行」。"""
        panel = self._panel()
        texts, queue = [], list(panel.plan_box.winfo_children())
        while queue:
            w = queue.pop(0)
            if getattr(w, "_text", None):
                texts.append(w._text)
            queue.extend(w.winfo_children())
        self.assertNotIn("立即执行", texts)
        self.assertIn("编辑", texts)
        self.assertIn("删除", texts)

    def test_restore_picker_in_header(self):
        """恢复 = 标题行下拉选模板 + 秒数 + 单独按钮。"""
        panel = self._panel()
        self.assertTrue(panel.restore_btn._enabled)
        self.assertEqual(panel.restore_btn._text, "倒计时恢复")
        self.assertEqual(panel.sec_spin.get(), "3")
        self.assertEqual(list(panel.tpl_box.cget("values")), ["双屏"])

    def test_restore_seconds_loaded_from_config(self):
        """v2.16.6：秒数框显示配置值，不再写死 3（用户：改了重启就变回去）。"""
        panel = self._panel(restore_seconds=7)
        self.assertEqual(panel.sec_spin.get(), "7")

    def test_restore_seconds_saved_on_edit(self):
        panel = self._panel()
        panel.sec_spin.set("12")
        panel._save_sec()
        self.assertEqual(panel.saved[-1], ("restore_seconds", 12))
        panel.sec_spin.set("99")            # 越界夹到 60
        panel._save_sec()
        self.assertEqual(panel.saved[-1], ("restore_seconds", 60))

    def test_restore_seconds_blank_does_not_write(self):
        """清空重打途中不能先存一个默认值。"""
        panel = self._panel()
        panel.sec_spin.set("")
        panel._save_sec()
        self.assertEqual(panel.saved, [])

    def test_restore_seconds_save_shows_hint(self):
        """v2.16.8：反馈位上显示「已保存✓」，1.5s 后回到「秒」。"""
        panel = self._panel()
        panel.sec_spin.set("9")
        panel._save_sec()
        self.assertEqual(panel.save_label.cget("text"), "已保存✓")
        panel._clear_saved()
        self.assertEqual(panel.save_label.cget("text"), "秒")

    def test_restore_seconds_unchanged_does_not_flash(self):
        """值没变时不该闪提示（点进点出、重复回车都不算保存）。"""
        panel = self._panel()               # 配置默认 3，框里也是 3
        panel._save_sec()
        self.assertEqual(panel.save_label.cget("text"), "秒")
        self.assertEqual(panel.saved, [])

    def test_head_row_uses_fixed_feedback_width(self):
        """v2.16.8：反馈位固定像素宽，切文本不能让整行变宽（标题行只有 301px）。"""
        panel = self._panel()
        panel.save_label.configure(text="秒")
        before = panel.save_label.master.winfo_reqwidth()
        panel.save_label.configure(text="已保存✓")
        after = panel.save_label.master.winfo_reqwidth()
        self.assertEqual(before, after)
        self.assertLessEqual(panel.save_label.winfo_reqwidth(), 60,
                             "提示文字必须塞得进 60px 的反馈位")

    def test_do_restore_persists_seconds(self):
        panel = self._panel()
        panel.tpl_box.current(0)
        panel.sec_spin.set("5")
        panel._do_restore()
        self.assertEqual(panel.saved[-1], ("restore_seconds", 5))

    def test_template_card_keeps_height_after_render(self):
        """v2.11.1：render() 先清空再重建后，卡片不能停在中间高度。

        旧守卫拿 winfo_height() 比，configure 还没生效时是旧值，最后一次放大
        被跳过，列表底部的「＋ 新建模板」会被 Canvas 裁掉、点不到。
        """
        panel = self._panel()
        panel.app.cfg["snapshot_templates"] = [
            {"id": "t1", "name": "双屏", "screens": []},
            {"id": "t2", "name": "单屏", "screens": []},
            {"id": "t3", "name": "虚拟屏", "screens": []},
        ]
        panel.render()
        panel.render()                     # 模拟保存模板后的重建
        self.root.update()
        card = panel.inner.master
        # 用 reqheight：测试里 root 是 withdraw 的，winfo_height 不会分配真实尺寸
        self.assertGreaterEqual(card.winfo_reqheight(),
                                panel.inner.winfo_reqheight() + card._pad * 2)

    def test_template_health_shows_failed_marker_on_row(self):
        """v2.12.1：失效只在模板行右侧显示「失效」，不做横幅/弹窗。"""
        panel = self._panel()
        panel.set_template_health(
            [{"id": "t1", "name": "双屏", "missing": ["AE30/68C7/2"]}])
        self.root.update()
        texts = [str(w.cget("text")) for w in _walk_widgets(panel.list_box)
                 if w.winfo_class() == "Label"]
        self.assertIn("失效", texts)
        self.assertFalse(hasattr(panel, "health_box"),
                         "v2.12.1 起不再有横幅控件")

    def test_enable_switch_lives_in_schedule_area(self):
        """「启用定时恢复」开关属于定时区域，不在模板卡标题行。"""
        panel = self._panel()
        self.assertIs(panel.switch.master.master, panel.plan_inner)

    def test_new_template_entry_exists(self):
        """新建模板入口不能丢：否则模板删空后无法再创建。"""
        panel = self._panel()
        self.assertEqual(panel.add_tpl_btn._text, "＋ 新建模板")

    def test_each_template_row_has_execute_button(self):
        """模板行保留「执行」，用户不必先去标题行选模板。"""
        panel = self._panel()
        texts, queue = [], list(panel.list_box.winfo_children())
        while queue:
            w = queue.pop(0)
            if getattr(w, "_text", None):
                texts.append(w._text)
            queue.extend(w.winfo_children())
        self.assertIn("执行", texts)
        self.assertIn("编辑", texts)
        self.assertIn("删除", texts)

class ProgramIconTest(unittest.TestCase):
    """v2.08.0：程序图标 —— exe 资源 / 窗口 / 托盘共用同一份 ICO。

    这块没有 Tk 也能测：路径解析、ICO 内容、托盘取图与兜底、窗口设图标。
    """

    _NO_SUCH = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                            "no-such-icon.ico")

    def test_icon_file_lives_in_assets(self):
        self.assertTrue(os.path.isfile(paths_mod.ICON_FILE), paths_mod.ICON_FILE)
        self.assertEqual(os.path.basename(paths_mod.ICON_FILE),
                         "MonitorBrightness.ico")
        self.assertEqual(os.path.basename(os.path.dirname(paths_mod.ICON_FILE)),
                         "assets")

    def test_icon_has_every_needed_size(self):
        """16/24 给托盘和标题栏，32/48 给任务栏与资源管理器，256 给大图标视图。"""
        from PIL import Image
        with Image.open(paths_mod.ICON_FILE) as img:
            sizes = set(img.info.get("sizes") or [])
        want = {(16, 16), (24, 24), (32, 32), (48, 48), (64, 64),
                (128, 128), (256, 256)}
        self.assertTrue(want <= sizes, "缺尺寸: %s" % sorted(want - sizes))

    def test_svg_source_is_kept(self):
        """矢量源要入库：以后改大尺寸/印刷还得从它改，不能只留位图。"""
        svg = os.path.join(os.path.dirname(paths_mod.ICON_FILE), "icon.svg")
        self.assertTrue(os.path.isfile(svg), svg)
        with open(svg, encoding="utf-8") as f:
            text = f.read()
        self.assertIn("<svg", text)
        self.assertIn("viewBox=\"0 0 256 256\"", text)

    def test_tray_icon_scaled_from_ico(self):
        img = app_settings_mod.load_tray_icon(64)
        self.assertIsNotNone(img)
        self.assertEqual(img.size, (64, 64))
        self.assertEqual(img.mode, "RGBA")

    def test_tray_icon_missing_asset_returns_none(self):
        with unittest.mock.patch.object(paths_mod, "ICON_FILE", self._NO_SUCH):
            with patch_any("dlog") as dlog:
                self.assertIsNone(app_settings_mod.load_tray_icon(64))
        # 资源丢了要留证据，否则"图标悄悄没了"无从查起
        self.assertEqual(dlog.call_args[0][0], "icon.missing")

    def test_tray_image_has_fallback_drawing(self):
        """资源丢了托盘也必须还有图（关窗口就收进托盘，没有图标就找不回来了）。"""
        import app.settings as s
        with unittest.mock.patch.object(paths_mod, "ICON_FILE", self._NO_SUCH):
            img = s.SettingsActions._tray_image(object())
        self.assertEqual(img.size, (64, 64))
        self.assertEqual(img.mode, "RGBA")

    def test_window_icon_sets_default_for_toplevels(self):
        """走 `-default` 形态：之后弹出的 Toplevel 也继承同一个图标。"""
        calls = []
        root = types.SimpleNamespace(
            iconbitmap=lambda *a, **k: calls.append((a, k)))
        app_base_mod._apply_window_icon(root)
        self.assertEqual(len(calls), 1)
        self.assertNotIn("bitmap", calls[0][1])        # 不能传成 positional bitmap
        self.assertEqual(calls[0][1].get("default"), paths_mod.ICON_FILE)

    def test_window_icon_survives_missing_asset(self):
        calls = []
        root = types.SimpleNamespace(
            iconbitmap=lambda *a, **k: calls.append((a, k)))
        with unittest.mock.patch.object(app_base_mod, "ICON_FILE", self._NO_SUCH):
            with patch_any("dlog") as dlog:
                app_base_mod._apply_window_icon(root)      # 不抛
        self.assertEqual(calls, [])
        self.assertEqual(dlog.call_args[0][0], "icon.missing")

    def test_window_icon_survives_tcl_error(self):
        """Tk 在某些主题/远程会话下会拒 .ico，这时只降级，不许拦住启动。"""
        def boom(*a, **k):
            raise RuntimeError("bad icon")
        app_base_mod._apply_window_icon(types.SimpleNamespace(iconbitmap=boom))

    def test_start_gui_actually_applies_icon(self):
        """防"写了函数忘了调用"：_start_gui 里必须真的调一次。"""
        self.assertIn("_apply_window_icon(root)",
                      inspect.getsource(app_base_mod._start_gui))

class TwoColumnLayoutTest(unittest.TestCase):
    """v2.09.0：双栏护栏 —— 左栏控制、右栏模板计划，parent 可注入且默认回退。"""

    @classmethod
    def setUpClass(cls):
        import tkinter as tk
        try:
            cls.root = tk.Tk()
            cls.root.withdraw()
        except Exception as e:                        # pragma: no cover
            raise unittest.SkipTest("无可用显示：%s" % e) from e

    @classmethod
    def tearDownClass(cls):
        try:
            cls.root.destroy()
        except Exception:
            pass

    @staticmethod
    def _noop(*_a, **_k):
        return None

    def _fake_app(self, body):
        return types.SimpleNamespace(
            body=body,
            cfg={"snapshot_templates": [], "snapshot_schedules": []},
            refresh_monitors=self._noop, select_none=self._noop,
            select_all=self._noop, on_monitor_toggle=self._noop,
            screen_off=self._noop, screen_on=self._noop, probe_screens=self._noop,
            new_snapshot_schedule=self._noop,
            new_snapshot_template=self._noop,
            toggle_snapshot_tasks=self._noop, delete_snapshot_template=self._noop,
            edit_snapshot_template=self._noop, apply_snapshot_now=self._noop,
            restore_snapshot_with_countdown=self._noop,
            delete_snapshot_schedule=self._noop, edit_snapshot_schedule=self._noop)

    def test_build_ui_wires_two_columns(self):
        """防回归：_build_ui 必须建两栏并给四个面板传 parent。"""
        src = inspect.getsource(app_base_mod.App._build_ui)
        for needle in ('left = tk.Frame(cols', 'right = tk.Frame(cols',
                       'MonitorPanel(self, parent=left)',
                       'StatusCard(self, parent=left)',
                       'BrightnessPanel(self, current_level(self.cfg)',
                       'SnapshotPanel(self, self.cfg, parent=right)'):
            self.assertIn(needle, src)

    def test_update_button_sits_next_to_help(self):
        """v2.16.5：检查更新入口在主界面顶部、说明旁边；设置页不再重复一行。"""
        src = inspect.getsource(app_base_mod.App._build_ui)
        self.assertIn('"更新", self.check_update_manual', src)
        self.assertIn('"说明", self.open_help', src)
        sheet_src = inspect.getsource(ui_sheets_mod.SettingsSheet._build_about)
        self.assertNotIn("check_update_manual", sheet_src)

    def test_panels_honor_parent(self):
        """parent 注入后控件必须真的挂到对应栏，不是仍回退到 app.body。"""
        import tkinter as tk
        from ui.panels import BrightnessPanel, MonitorPanel, StatusCard
        from ui.snapshot_panel import SnapshotPanel

        body = tk.Frame(self.root)
        left = tk.Frame(self.root)
        right = tk.Frame(self.root)
        app = self._fake_app(body)
        ids = {id(body): "body", id(left): "left", id(right): "right"}

        def owner(w):
            seen = set()
            while w is not None and id(w) not in seen:
                seen.add(id(w))
                if id(w) in ids:
                    return ids[id(w)]
                w = w.master
            return None

        self.assertEqual(owner(MonitorPanel(app, parent=left).inner), "left")
        self.assertEqual(owner(StatusCard(app, parent=left).inner), "left")
        self.assertEqual(owner(BrightnessPanel(app, 50, parent=left).presets), "left")
        self.assertEqual(owner(SnapshotPanel(app, app.cfg, parent=right).inner), "right")

    def test_panels_default_to_app_body(self):
        """不传 parent 时必须回退到 app.body —— 老调用方与单测不受影响。"""
        import tkinter as tk
        from ui.panels import MonitorPanel, StatusCard

        body = tk.Frame(self.root)
        app = self._fake_app(body)
        self.assertIs(MonitorPanel(app).inner.master.master, body)
        self.assertIs(StatusCard(app).master, body)

class BrightnessSliderSyncTest(unittest.TestCase):
    """P0：读到亮度后滑块要跟着动，不能只改文字。"""

    def test_render_states_moves_slider(self):
        calls = []
        fake = types.SimpleNamespace(
            _probing=True, _brighting=True, _busy=False,
            bright_values={}, mon_panel=None,
            bri_panel=types.SimpleNamespace(
                set_level=lambda v: calls.append(v)),
            selected_indices=lambda: [0],
            _slider_level_from_bright=lambda bright: bright.get(0),
            _last_verdict=None,
        )
        app_layout_mod.LayoutActions._render_states(fake, ([], {0: 42}))
        self.assertEqual(calls, [42])
        self.assertEqual(fake.bright_values, {0: 42})

    def test_slider_prefers_selected(self):
        fake = types.SimpleNamespace(selected_indices=lambda: [1, 0])
        self.assertEqual(
            app_layout_mod.LayoutActions._slider_level_from_bright(
                fake, {0: 40, 1: 60}), 60)

    def test_slider_falls_back_to_all(self):
        fake = types.SimpleNamespace(selected_indices=lambda: [])
        self.assertEqual(
            app_layout_mod.LayoutActions._slider_level_from_bright(
                fake, {1: 30, 0: 20}), 20)

    def test_slider_set_ignores_readback_while_dragging(self):
        """P-07：拖动中后台读回不许把滑块拽回去，松手后以用户值为准。"""
        from ui.widgets import Slider
        fake = types.SimpleNamespace(_dragging=True, _value=30, _draw=lambda: None)
        Slider.set(fake, 70)
        self.assertEqual(fake._value, 30)
        fake._dragging = False
        Slider.set(fake, 70)
        self.assertEqual(fake._value, 70)
