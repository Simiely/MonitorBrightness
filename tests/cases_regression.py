# -*- coding: utf-8 -*-
"""P1-8 拆分出的测试用例；由 tests/test_core.py 聚合运行。"""

import core.config_store as cfg_store_mod
from domain.result import OpResult
from schedule_report import as_ok_errs
from tests.support import setUpModule, tearDownModule  # noqa: F401  模块级夹具必须挂在本模块上
from tests.support import (  # noqa: F401
    _FakeU32, _PATCH_MODULES, _TopoFixture, _UNSET, _row_button_texts,
    TempConfigCase, cfg_mod, json, mb, os, patch_any, types, unittest,
)


class OpResultContractTest(TempConfigCase):
    """P2c：核心服务返回值改为 OpResult dataclass，字段语义固定且旧调用兼容。"""

    def test_screen_off_returns_opresult_with_fields(self):
        cfg = mb.default_config()
        with patch_any("topology_off",
                       return_value=([0], [(1, "断开失败")])):
            res = mb.screen_off_cfg(cfg, [0, 1])
        self.assertIsInstance(res, OpResult)
        self.assertEqual(res.ok, [0])
        self.assertEqual(res.errs, [(1, "断开失败")])
        self.assertEqual(res.restored, [])

    def test_screen_on_returns_opresult_with_restored_anchors(self):
        cfg = mb.default_config()
        with patch_any("topology_wanted_anchors", return_value=["A1"]), \
                patch_any("topology_on", return_value=([], [], ["A1"])), \
                patch_any("ccd_probe_topology", return_value=[]), \
                patch_any("topology_indices_for_anchors", return_value=[0]), \
                patch_any("set_brightness_many", return_value=([0], [])):
            res = mb.screen_on_cfg(cfg, [0])
        self.assertIsInstance(res, OpResult)
        self.assertEqual(res.ok, [0])
        self.assertEqual(res.errs, [])
        self.assertEqual(res.restored, ["A1"])

    def test_topology_enable_empty_anchor_is_opresult_error(self):
        res = mb.topology_enable_anchor(mb.default_config(), "")
        self.assertIsInstance(res, OpResult)
        self.assertEqual(res.ok, [])
        self.assertEqual(res.errs[0][0], -1)
        self.assertIn("锚点", res.errs[0][1])

    def test_as_ok_errs_accepts_opresult_exception_and_legacy_tuple(self):
        self.assertEqual(as_ok_errs(OpResult(ok=[1], errs=[(2, "x")])),
                         ([1], [(2, "x")]))
        self.assertEqual(as_ok_errs(ValueError("boom")), ([], [(-1, "boom")]))
        self.assertEqual(as_ok_errs(([3], [])), ([3], []))


class WalkthroughRound2Test(TempConfigCase):
    """场景走查第 2 轮：探索会话 E1-01~E2-03 的回归测试。"""

    def test_schedule_never_writes_screen_state(self):
        """v2.01.0：定时任务只做动作，不往配置里记屏幕状态。

        （原 E1-01 的问题是"亮度成功也算熄屏成功 → 记成 off"。状态账整个
        取消了，这条回归改成：无论成败，apply_schedule 都不许写配置。）
        """
        cfg = mb.default_config()
        # 走 screen_off_cfg 这条路时也不写状态（v2.04 起它固定走拓扑）。
        cfg["slots"] = mb.coerce_slots([{"time": "08:30", "level": 80, "screen": "off"}])
        with patch_any("active_slot_dict",
                                        return_value={"level": 80, "screen": "off"}), \
                patch_any("set_brightness_many", return_value=([0], [])), \
                patch_any("screen_off_cfg",
                                           return_value=OpResult(errs=[(-1, "拓扑断开失败")])), \
                patch_any("save_config") as save:
            level, screen, ok, errs = mb.apply_schedule(cfg)
        save.assert_not_called()
        self.assertNotIn("screen_state", cfg)
        # v2.04：off 档跳过这里的亮度写入，返回值只反映拓扑动作
        self.assertEqual(ok, [])
        self.assertTrue(errs)                    # 屏幕动作错误必须上报

    def test_save_failure_is_logged(self):
        """v2.03.0 P1：18 处调用里 7 处丢弃返回值，失败必须自己留痕。"""
        logged = []
        with unittest.mock.patch.object(cfg_store_mod, "atomic_write_text",
                                        side_effect=OSError("磁盘只读")), \
                unittest.mock.patch.object(cfg_store_mod, "write_event_log",
                                           side_effect=lambda m: logged.append(m)):
            ok, err = mb.save_config(mb.default_config())
        self.assertFalse(ok)
        self.assertIn("磁盘只读", err)
        self.assertEqual(len(logged), 1)
        self.assertIn("配置保存失败", logged[0])

    def test_save_failure_never_raises_when_log_also_fails(self):
        """"保存失败"不能升级成"程序崩溃"——日志再失败也要吞掉。"""
        with unittest.mock.patch.object(cfg_store_mod, "atomic_write_text",
                                        side_effect=OSError("磁盘只读")), \
                unittest.mock.patch.object(cfg_store_mod, "write_event_log",
                                           side_effect=OSError("日志也写不了")):
            ok, err = mb.save_config(mb.default_config())
        self.assertFalse(ok)
        self.assertIn("磁盘只读", err)

    def test_save_config_does_not_touch_legacy_dir(self):
        """v2.01.20（用户决策）：不迁移、不镜像，旧 APPDATA 目录一个字节不动。"""
        cfg = mb.default_config()
        cfg["tray_enabled"] = False
        self.assertTrue(mb.save_config(cfg)[0])
        self.assertFalse(os.path.exists(mb.LEGACY_CONFIG_DIR),
                         "不迁移策略下不能创建/写入旧目录")

    def test_old_config_present_detects_but_does_not_copy(self):
        """旧配置只在存在时被报告，绝不自动拷到程序目录。"""
        os.makedirs(mb.LEGACY_CONFIG_DIR, exist_ok=True)
        old = os.path.join(mb.LEGACY_CONFIG_DIR, "config.json")
        with open(old, "w", encoding="utf-8") as f:
            f.write('{"legacy": true}')
        self.assertEqual(mb.old_config_present(), old)
        self.assertFalse(os.path.exists(mb.CONFIG_FILE), "不能自动复制")
        # 程序目录已有配置时，不再提示
        self.assertTrue(mb.save_config(mb.default_config())[0])
        self.assertEqual(mb.old_config_present(), "")

    def test_save_config_is_pure_write(self):
        """v2.01.0：保存就是整份写盘，不再与磁盘合并运行态（已经没有运行态字段）。"""
        cfg = mb.default_config()
        self.assertTrue(mb.save_config(cfg)[0])
        with open(mb.CONFIG_FILE, "w", encoding="utf-8") as f:
            json.dump(dict(cfg, legacy_note="disk"), f)
        stale = dict(cfg)
        stale["tray_enabled"] = False            # 用户刚改的设置
        self.assertTrue(mb.save_config(stale)[0])
        with open(mb.CONFIG_FILE, encoding="utf-8") as f:
            saved = json.load(f)
        self.assertFalse(saved["tray_enabled"])              # 内存值生效
        self.assertNotIn("legacy_note", saved)               # 磁盘杂项不带进来
        self.assertNotIn("screen_state", saved)              # 不再写状态账

    def test_caps_type_error_does_not_wipe_config(self):
        """E2-02：caps 类型写错不应把整份配置判为读坏。"""
        with open(mb.CONFIG_FILE, "w", encoding="utf-8") as f:
            json.dump({"caps": ["bad"], "monitors": [1], "enabled": True}, f)
        cfg = mb.load_config()
        self.assertEqual(cfg_mod.CONFIG_LOAD_ERROR, "")
        self.assertEqual(cfg["monitors"], [1])   # 设置没被重置
        self.assertTrue(cfg["enabled"])

    def test_models_bad_key_is_skipped(self):
        """E2-03：models 非数字键不得让 GUI 构造崩溃。"""
        with open(mb.CONFIG_FILE, "w", encoding="utf-8") as f:
            json.dump({"models": {"abc": "Dell", "1": "OK"}}, f)
        cfg = mb.load_config()
        parsed = {}
        for k, v in cfg.get("models", {}).items():
            try:
                parsed[int(k)] = v
            except (TypeError, ValueError):
                continue
        self.assertEqual(parsed, {1: "OK"})

    def test_poll_reentry_guard(self):
        """E1-03：重复轮询不得重入内层，避免累积 after 链。"""
        calls = []
        fake = type("F", (), {})()
        fake._polling = True
        fake._poll_read_queue_inner = lambda: calls.append("inner")
        mb.App._poll_read_queue(fake)
        self.assertEqual(calls, [])              # 重入被挡住
        fake._polling = False
        mb.App._poll_read_queue(fake)
        self.assertEqual(calls, ["inner"])       # 正常调用放行

    def test_force_realigns_tasks_when_disabled(self):
        """E2-04：enabled=False 时 --force 不许被吞掉，要做反向对齐（清残留任务）。"""
        cfg = mb.default_config()
        cfg["enabled"] = False
        with patch_any("unregister_tasks",
                                       return_value=(True, "OK")) as un, \
                patch_any("register_tasks") as reg:
            ok, msg = mb.ensure_task_registration(cfg, force=True)
        self.assertTrue(ok)
        self.assertIn("已清理", msg)
        un.assert_called_once()
        reg.assert_not_called()

    def test_disabled_without_force_touches_nothing(self):
        cfg = mb.default_config()
        cfg["enabled"] = False
        with patch_any("unregister_tasks") as un:
            ok, msg = mb.ensure_task_registration(cfg, force=False)
        self.assertTrue(ok)
        self.assertIn("跳过", msg)
        un.assert_not_called()

    def test_force_failure_is_reported_not_swallowed(self):
        cfg = mb.default_config()
        cfg["enabled"] = False
        with patch_any("unregister_tasks",
                                       return_value=(False, "Access denied")):
            ok, msg = mb.ensure_task_registration(cfg, force=True)
        self.assertFalse(ok)
        self.assertIn("清理失败", msg)


class WalkthroughFixTest(TempConfigCase):
    """场景走查第 1 轮 P-01/P-02/P-03/P-04/P-05 的回归测试。"""

    class _Var:
        def __init__(self):
            self._v = ""

        def set(self, v):
            self._v = v

        def get(self):
            return self._v

    def _app_stub(self, enabled=True, save_ok=True):
        fake = type("F", (), {})()
        fake.cfg = mb.default_config()
        fake.cfg["enabled"] = enabled
        fake.status_var = self._Var()
        fake.flags = []
        fake.sch_panel = types.SimpleNamespace(
            set_enabled_flag=lambda v: fake.flags.append(v))
        saved = []

        def fake_save(cfg):
            saved.append(dict(cfg))
            return (True, "") if save_ok else (False, "disk fail")

        fake.msg = types.SimpleNamespace(
            showerror=lambda *a: None, showinfo=lambda *a: None,
            showwarning=lambda *a: None)
        return fake, fake_save, saved

    def test_cli_apply_schedule_skips_when_disabled(self):
        cfg = mb.default_config()
        cfg["enabled"] = False
        with patch_any("load_config", return_value=cfg), \
                patch_any("apply_schedule") as apply:
            with self.assertRaises(SystemExit) as cm:
                mb.cli_apply_schedule()
        self.assertEqual(cm.exception.code, 0)
        apply.assert_not_called()               # P-02 护栏：残留任务不执行

    def test_probe_result_never_written_back_to_config(self):
        """v2.01.0：检测结果只用来渲染，不回写配置（程序不维护屏幕状态）。"""
        fake, fake_save, saved = self._app_stub()
        fake._probing = True
        fake._brighting = True
        fake.monitors = [{"index": 0}]
        fake.sch_panel = types.SimpleNamespace(
            set_enabled_flag=lambda v: None,
            set_hint_default=lambda t: None)
        fake.status_card = types.SimpleNamespace(
            render=lambda p: None, set_actions_enabled=lambda e: None)
        fake._last_verdict = {}
        fake._fit_window = lambda: None
        fake._status_payload = lambda s, h: {"state": s, "hint": h}
        with patch_any("screen_verdict",
                                        return_value={"state": "on",
                                                      "text": "t", "detail": "d"}), \
                patch_any("save_config", side_effect=fake_save):
            mb.LayoutActions._render_states(fake, ([{"index": 0}], {}))
        self.assertNotIn("screen_state", fake.cfg)
        self.assertEqual(saved, [])              # 一次都不许落盘

class CliOutputEncodingTest(unittest.TestCase):
    """v2.06.1：输出编码 —— 编不下也不许整行消失。

    GitHub Actions 的 repo-check 从 v2.04.6 起一直红在 `--selftest`/`--diag`：
    runner 的代码页是 cp1252，`write_out` 里 `sys.stdout.write` 抛 UnicodeEncodeError，
    被 `except Exception: pass` 吞掉，含中文的行**整行不见**，断言找不到「配置：」。
    """

    def test_out_degrades_instead_of_dropping_line(self):
        import io
        import sys as _sys
        from core.util import write_out

        raw = io.BytesIO()
        stream = io.TextIOWrapper(raw, encoding="cp1252", errors="strict")
        old = _sys.stdout
        _sys.stdout = stream
        try:
            write_out("配置：中文行")
        finally:
            _sys.stdout = old
        text = raw.getvalue().decode("cp1252")
        # 6 个汉字 → 6 个 '?'，重点是"行还在"，不是内容正确
        self.assertEqual(text.strip(), "??????")

    def test_ensure_utf8_stdio_switches_encoding(self):
        import io
        import sys as _sys
        from core.util import ensure_utf8_stdio

        raw = io.BytesIO()
        stream = io.TextIOWrapper(raw, encoding="cp1252", errors="strict")
        old = _sys.stdout
        _sys.stdout = stream
        try:
            ensure_utf8_stdio()
            self.assertEqual(stream.encoding.lower().replace("-", ""), "utf8")
        finally:
            _sys.stdout = old
