# -*- coding: utf-8 -*-
"""在线更新用例（v2.16.0）：版本比较 / 清单解析 / 下载校验 / 解压防护 / 替换脚本。

两条硬约束：
- 不联网：`core.updater._open` 全部打桩；
- 不执行真实 PowerShell：`apply()` 只断言脚本内容与 Popen 参数。
"""
import hashlib
import io
import json
import os
import shutil
import tempfile
import unittest
import unittest.mock
import zipfile

import cli as cli_mod
import app.update_actions as update_actions
import core.updater as updater
import monitor_brightness as mb
import types
import ui.sheets as ui_sheets_mod


def _sha(data):
    return hashlib.sha256(data).hexdigest()


def _manifest(data, **over):
    """造一份 schema 2 清单；over 覆盖 platforms 里的字段。"""
    entry = {"url": "https://example.com/mb.zip", "size": len(data),
             "sha256": _sha(data)}
    entry.update(over)
    return {"schema": 2, "app": "monitor-brightness", "version": "2.16.1",
            "notes": "修复若干问题", "pub_date": "2026-12-15T00:00:00Z",
            "platforms": {updater.PLATFORM: entry}}


class _Resp:
    """最小 urlopen 替身：只需 read() 与上下文管理器。"""

    def __init__(self, data):
        self._buf = io.BytesIO(data)

    def read(self, n=-1):
        return self._buf.read(n)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


class _Tmp(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="mb-update-")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _zip(self, files, name="pkg.zip"):
        path = os.path.join(self.tmp, name)
        with zipfile.ZipFile(path, "w") as zf:
            for member, text in files.items():
                zf.writestr(member, text)
        return path


class VersionCompareTest(unittest.TestCase):
    def test_numeric_segments_not_string_order(self):
        # 字符串序会把 "2.9" 判成比 "2.10" 新，这里必须按数字分段比
        self.assertTrue(updater.is_newer("2.10", "2.9"))
        self.assertFalse(updater.is_newer("2.9", "2.10"))

    def test_minor_and_patch(self):
        self.assertTrue(updater.is_newer("2.16.1", "2.16.0"))
        self.assertTrue(updater.is_newer("3.0", "2.99.99"))
        self.assertFalse(updater.is_newer("2.16.0", "2.16.0"))

    def test_trailing_zero_equals(self):
        self.assertFalse(updater.is_newer("2.16", "2.16.0"))
        self.assertTrue(updater.is_newer("2.16.0.1", "2.16"))

    def test_unparsable_sides_never_offer_update(self):
        self.assertFalse(updater.is_newer("", "2.16.0"))
        self.assertFalse(updater.is_newer("2.16.0", "unknown"))
        self.assertFalse(updater.is_newer("2.16.0-beta", "2.15.0"))
        self.assertIsNone(updater.version_parts("2.16.0-beta"))

    def test_v_prefix_accepted(self):
        self.assertEqual(updater.version_parts("v2.15.1"), (2, 15, 1))


class ManifestParseTest(unittest.TestCase):
    def test_schema2_entry(self):
        data = b"zip-bytes"
        info = updater.parse_manifest(_manifest(data))
        self.assertEqual(info["version"], "2.16.1")
        self.assertEqual(info["size"], len(data))
        self.assertEqual(info["sha256"], _sha(data))
        self.assertEqual(info["notes"], "修复若干问题")

    def test_digest_with_prefix(self):
        data = b"zip-bytes"
        info = updater.parse_manifest(_manifest(data, sha256="sha256:" + _sha(data)))
        self.assertEqual(info["sha256"], _sha(data))

    def test_assets_fallback(self):
        data = b"zip-bytes"
        raw = {"version": "2.16.1",
               "assets": [{"browser_download_url": "https://example.com/a.zip",
                           "size": len(data), "digest": "sha256:" + _sha(data)}]}
        info = updater.parse_manifest(raw)
        self.assertEqual(info["url"], "https://example.com/a.zip")

    def test_http_url_rejected(self):
        with self.assertRaises(updater.UpdateError):
            updater.parse_manifest(_manifest(b"x", url="http://example.com/mb.zip"))

    def test_missing_sha_rejected(self):
        with self.assertRaises(updater.UpdateError):
            updater.parse_manifest(_manifest(b"x", sha256="not-a-digest"))

    def test_bad_size_rejected(self):
        with self.assertRaises(updater.UpdateError):
            updater.parse_manifest(_manifest(b"x", size=0))

    def test_oversize_rejected(self):
        with self.assertRaises(updater.UpdateError):
            updater.parse_manifest(
                _manifest(b"x", size=updater.MAX_ZIP_BYTES + 1))

    def test_future_schema_rejected(self):
        raw = _manifest(b"x")
        raw["schema"] = 3
        with self.assertRaises(updater.UpdateError):
            updater.parse_manifest(raw)

    def test_non_dict_rejected(self):
        with self.assertRaises(updater.UpdateError):
            updater.parse_manifest([1, 2, 3])

    def test_fetch_manifest_cache_buster_and_json(self):
        seen = {}

        def fake_open(url, timeout):
            seen["url"] = url
            return _Resp(json.dumps(_manifest(b"zip-bytes")).encode("utf-8"))

        with unittest.mock.patch.object(updater, "_open", side_effect=fake_open):
            info = updater.fetch_manifest()
        self.assertIn("?t=", seen["url"])
        self.assertEqual(info["version"], "2.16.1")

    def test_fetch_manifest_network_error_wrapped(self):
        def boom(url, timeout):
            raise OSError("no route")

        with unittest.mock.patch.object(updater, "_open", side_effect=boom):
            with self.assertRaises(updater.UpdateError) as ctx:
                updater.fetch_manifest()
        self.assertIn("连不上更新服务器", str(ctx.exception))


class DownloadTest(_Tmp):
    def _info(self, data, **over):
        return updater.parse_manifest(_manifest(data, **over))

    def test_ok_and_progress(self):
        data = b"a" * (200 * 1024)
        dest = os.path.join(self.tmp, "u.zip")
        seen = []
        with unittest.mock.patch.object(updater, "_open",
                                        return_value=_Resp(data)):
            updater.download(self._info(data), dest,
                             progress=lambda d, t: seen.append((d, t)))
        with open(dest, "rb") as f:
            self.assertEqual(f.read(), data)
        self.assertTrue(seen)
        self.assertEqual(seen[-1], (len(data), len(data)))
        self.assertEqual([d for d, _ in seen], sorted(d for d, _ in seen))

    def test_size_mismatch(self):
        data = b"abc"
        dest = os.path.join(self.tmp, "u.zip")
        with unittest.mock.patch.object(updater, "_open",
                                        return_value=_Resp(data)):
            with self.assertRaises(updater.UpdateError) as ctx:
                updater.download(self._info(data, size=len(data) + 5), dest)
        self.assertIn("下载不完整", str(ctx.exception))

    def test_sha_mismatch(self):
        data = b"abc"
        dest = os.path.join(self.tmp, "u.zip")
        with unittest.mock.patch.object(updater, "_open",
                                        return_value=_Resp(data)):
            with self.assertRaises(updater.UpdateError) as ctx:
                updater.download(self._info(data, sha256="0" * 64), dest)
        self.assertIn("校验失败", str(ctx.exception))

    def test_cancel_stops_early(self):
        data = b"a" * (256 * 1024)
        dest = os.path.join(self.tmp, "u.zip")
        with unittest.mock.patch.object(updater, "_open",
                                        return_value=_Resp(data)):
            with self.assertRaises(updater.UpdateCancelled):
                updater.download(self._info(data), dest, cancelled=lambda: True)
        self.assertFalse(os.path.exists(dest) and os.path.getsize(dest) == len(data))

    def test_oversize_stream_aborted(self):
        data = b"a" * 4096
        dest = os.path.join(self.tmp, "u.zip")
        info = self._info(data)          # 先按正常上限解析，再压低上限模拟异常流
        with unittest.mock.patch.object(updater, "_open",
                                        return_value=_Resp(data)), \
                unittest.mock.patch.object(updater, "MAX_ZIP_BYTES", 1024):
            with self.assertRaises(updater.UpdateError) as ctx:
                updater.download(info, dest)
        self.assertIn("超过大小上限", str(ctx.exception))


class ExtractTest(_Tmp):
    def test_zip_slip_rejected(self):
        pkg = self._zip({"../evil.txt": "x"})
        with self.assertRaises(updater.UpdateError):
            updater.extract_zip(pkg, os.path.join(self.tmp, "out"))
        self.assertFalse(os.path.exists(os.path.join(self.tmp, "evil.txt")))

    def test_absolute_member_rejected(self):
        pkg = self._zip({"/abs.txt": "x"})
        with self.assertRaises(updater.UpdateError):
            updater.extract_zip(pkg, os.path.join(self.tmp, "out"))

    def test_drive_letter_member_rejected(self):
        pkg = self._zip({"C:/win.txt": "x"})
        with self.assertRaises(updater.UpdateError):
            updater.extract_zip(pkg, os.path.join(self.tmp, "out"))

    def test_flat_layout_is_staging_root(self):
        pkg = self._zip({"MonitorBrightness.exe": "exe",
                         "_internal/base.dll": "dll"})
        root = updater.prepare_staging(pkg, self.tmp)
        self.assertTrue(os.path.isfile(os.path.join(root, "MonitorBrightness.exe")))
        self.assertTrue(os.path.isdir(os.path.join(root, "_internal")))

    def test_nested_folder_unwrapped(self):
        pkg = self._zip({"MonitorBrightness/MonitorBrightness.exe": "exe",
                         "MonitorBrightness/_internal/base.dll": "dll"})
        root = updater.prepare_staging(pkg, self.tmp)
        self.assertEqual(os.path.basename(root), "MonitorBrightness")

    def test_missing_internal_rejected(self):
        pkg = self._zip({"MonitorBrightness.exe": "exe"})
        with self.assertRaises(updater.UpdateError) as ctx:
            updater.prepare_staging(pkg, self.tmp)
        self.assertIn("_internal", str(ctx.exception))

    def test_stale_staging_cleared(self):
        stale = os.path.join(self.tmp, "staging")
        os.makedirs(stale)
        with open(os.path.join(stale, "leftover.bin"), "w", encoding="utf-8") as f:
            f.write("old")
        pkg = self._zip({"MonitorBrightness.exe": "exe", "_internal/a.dll": "d"})
        root = updater.prepare_staging(pkg, self.tmp)
        self.assertFalse(os.path.exists(os.path.join(root, "leftover.bin")))


class ApplyScriptTest(_Tmp):
    APP = r"D:\Tool\Monitor Brightness"
    STAGING = r"D:\Tool\Monitor Brightness\update\staging"

    def test_key_steps_present(self):
        text = updater.build_apply_script(self.APP, self.STAGING, 4321, "2.16.1")
        for must in ("Local\\MonitorBrightness.UpdateApply", "WaitOne",
                     "$ExeOld", "'_internal.old'", "Undo-Update", "Clear-Temp",
                     "--update-ready", "Test-Path -LiteralPath $ReadyFile",
                     "Stop-Process -Id $proc.Id", "exit 7", "exit 8", "exit 0",
                     "$proc.HasExited", "Add-Content -LiteralPath $LogFile"):
            self.assertIn(must, text)
        self.assertNotIn("Start-Sleep -Milliseconds 1500", text,
                         "P3：就绪判定不得再依赖固定 1.5s 观察")
        self.assertIn("4321", text)
        self.assertIn("'2.16.1'", text)
        self.assertIn("'D:\\Tool\\Monitor Brightness'", text)

    def test_single_quote_escaped(self):
        text = updater.build_apply_script("D:\\a'b", self.STAGING, 1, "2.16.1")
        self.assertIn("'D:\\a''b'", text)

    def test_apply_writes_bom_and_spawns(self):
        app = os.path.join(self.tmp, "app")
        os.makedirs(app)
        with unittest.mock.patch.object(updater.subprocess, "Popen") as popen:
            script = updater.apply(app, os.path.join(app, "update", "staging"),
                                   123, "2.16.1")
        with open(script, "rb") as f:
            raw = f.read()
        self.assertTrue(raw.startswith(b"\xef\xbb\xbf"), "PowerShell 5.1 需要 UTF-8 BOM")
        self.assertIn(b"MonitorBrightness.exe", raw)
        args = popen.call_args[0][0]
        self.assertEqual(args[0], "powershell")
        self.assertIn("-File", args)
        self.assertEqual(args[-1], script)
        self.assertTrue(popen.call_args[1]["close_fds"])
        # 2.16.0 用 DETACHED_PROCESS 时 powershell 静默退出、脚本没执行；
        # 必须是 CREATE_NO_WINDOW（实测见 core/updater.py apply 注释）。
        self.assertEqual(popen.call_args[1]["creationflags"],
                         getattr(updater.subprocess, "CREATE_NO_WINDOW", 0))


class CheckUpdateCliTest(unittest.TestCase):
    def _run(self):
        with unittest.mock.patch.object(cli_mod, "write_out") as out:
            with self.assertRaises(SystemExit) as ctx:
                cli_mod.cli_check_update()
        return ctx.exception.code, out

    def test_newer_exits_3(self):
        with unittest.mock.patch.object(cli_mod, "fetch_manifest",
                                        return_value={"version": "99.0.0",
                                                      "notes": "新版本"}):
            code, out = self._run()
        self.assertEqual(code, 3)
        self.assertTrue(any("有可用更新" in str(c) for c in out.call_args_list))

    def test_latest_exits_0(self):
        with unittest.mock.patch.object(cli_mod, "fetch_manifest",
                                        return_value={"version": "0.0.1"}):
            code, write_out = self._run()
        self.assertEqual(code, 0)

    def test_error_exits_1(self):
        with unittest.mock.patch.object(
                cli_mod, "fetch_manifest",
                side_effect=updater.UpdateError("连不上更新服务器：timeout")):
            code, out = self._run()
        self.assertEqual(code, 1)
        self.assertTrue(any("检查更新失败" in str(c) for c in out.call_args_list))


class UpdateHandshakeTest(unittest.TestCase):
    """P3：更新就绪握手三路径（显式 ready 成功 / 进程退出失败 / 超时）。"""

    def test_script_wires_handshake_and_timeout_constants(self):
        text = updater.build_apply_script("D:\\a", "D:\\a\\staging", 1, "2.16.1")
        self.assertIn("AddMilliseconds(%d)" % updater.READY_TIMEOUT_MS, text)
        self.assertIn("Start-Sleep -Milliseconds %d" % updater.READY_POLL_MS, text)
        self.assertIn("'update-ready.flag'", text)

    def test_ready_signal_wins(self):
        with tempfile.TemporaryDirectory() as tmp:
            ready = os.path.join(tmp, "update-ready.flag")
            self.assertTrue(updater.signal_update_ready(ready, "9.9.9"))
            self.assertFalse(os.path.exists(ready + ".tmp"), "握手文件必须原子落盘")
            with open(ready, encoding="utf-8") as f:
                data = json.load(f)
            self.assertEqual(data["version"], "9.9.9")
            self.assertEqual(data["pid"], os.getpid())
            verdict = updater.wait_update_ready(
                ready, lambda: True, timeout_ms=500,
                clock=lambda: 0.0, sleep=lambda _s: None)
        self.assertEqual(verdict, "ready")

    def test_process_exit_before_ready_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            verdict = updater.wait_update_ready(
                os.path.join(tmp, "update-ready.flag"), lambda: False)
        self.assertEqual(verdict, "exited")

    def test_timeout_without_signal_fails(self):
        now = [0.0]

        def clock():
            return now[0]

        def sleep(sec):
            now[0] += sec

        with tempfile.TemporaryDirectory() as tmp:
            verdict = updater.wait_update_ready(
                os.path.join(tmp, "update-ready.flag"), lambda: True,
                timeout_ms=1000, poll_ms=100, clock=clock, sleep=sleep)
        self.assertEqual(verdict, "timeout")
        self.assertGreaterEqual(now[0], 1.0)

    def test_extract_ready_arg_strips_private_flag(self):
        path, rest = updater.extract_ready_arg(
            ["--minimized", "--update-ready", r"D:\a b\update-ready.flag"])
        self.assertEqual(path, r"D:\a b\update-ready.flag")
        self.assertEqual(rest, ["--minimized"])
        self.assertEqual(updater.extract_ready_arg(["--list"]), ("", ["--list"]))


class _FakeUpdateApp(update_actions.UpdateActions):
    """假 App：继承更新 mixin（方法之间互调要走真实现），其余全部记录不执行。"""

    def __init__(self, **kw):
        self.status = []
        self.infos = []
        self.errors = []
        self.asks = []
        self.jobs = []
        self.after_ms = []
        base = {
            "root": types.SimpleNamespace(after=self._after),
            "status_var": types.SimpleNamespace(set=self.status.append),
            "run_bg": self._run_bg,
            "msg": types.SimpleNamespace(showinfo=self._showinfo,
                                         showerror=self._showerror,
                                         askyesno=self._askyesno),
            "_update_busy": False,
            "_update_sheet": None,
            "_update_info": {},
            "_update_dl": {"done": 0, "total": 0},
            "_update_cancel": False,
            "_stop_tray": lambda: None,
        }
        base.update(kw)
        self.__dict__.update(base)

    def _after(self, ms, fn):
        self.after_ms.append(ms)

    def _run_bg(self, job, on_done=None, busy=False):
        self.jobs.append((job, on_done))

    def _showinfo(self, title, message):
        self.infos.append((title, message))

    def _showerror(self, title, message):
        self.errors.append((title, message))

    def _askyesno(self, title, message, yes="", no=""):
        self.asks.append((title, message))
        return True


class UpdateActionsTest(unittest.TestCase):
    """App 侧流程：源码态拒绝、有新版才提示、取消/失败不误报、替换后退出。"""

    INFO = {"version": "99.0.0", "notes": "修复若干问题", "url": "https://e/x.zip",
            "size": 100, "sha256": "0" * 64}

    def test_source_run_refuses_online_update(self):
        app = _FakeUpdateApp()
        with unittest.mock.patch.object(update_actions, "running_from_install",
                                        return_value=False):
            update_actions.UpdateActions.check_update_manual(app)
        self.assertTrue(app.infos)
        self.assertIn("Releases", app.infos[0][1])
        self.assertEqual(app.jobs, [])

    def test_manual_check_starts_background_fetch(self):
        app = _FakeUpdateApp()
        with unittest.mock.patch.object(update_actions, "running_from_install",
                                        return_value=True):
            update_actions.UpdateActions.check_update_manual(app)
        self.assertEqual(len(app.jobs), 1)
        self.assertTrue(app._update_busy)
        app.jobs[0][1](updater.UpdateError("boom"))
        self.assertFalse(app._update_busy)
        self.assertTrue(app.errors, "检查失败要给出兜底下载入口")

    def test_latest_version_does_not_prompt(self):
        app = _FakeUpdateApp()
        update_actions.UpdateActions._on_manifest_manual(app, {"version": "0.0.1"})
        self.assertEqual(app.asks, [])
        self.assertIn("已是最新版本", app.status[-1])

    def test_newer_version_prompts_then_downloads(self):
        app = _FakeUpdateApp()
        sheet_calls = []

        class _Sheet:
            def __init__(self, _app, info, on_cancel):
                sheet_calls.append(info)
                self._cancel = on_cancel

            def start_poll(self):
                pass

        with unittest.mock.patch.object(update_actions, "ensure_update_dir",
                                        return_value=self.tmp_dir()), \
                unittest.mock.patch.object(update_actions, "UpdateSheet", _Sheet):
            update_actions.UpdateActions._on_manifest_manual(app, self.INFO)
        self.assertEqual(len(app.asks), 1)
        self.assertIn("100 B", app.asks[0][1], "确认框要显示更新包大小")
        self.assertEqual(len(sheet_calls), 1)
        self.assertEqual(app._update_dl["total"], 100)
        self.assertTrue(app._update_busy)
        self.assertEqual(len(app.jobs), 1, "确认后应起下载任务")

    def tmp_dir(self):
        path = tempfile.mkdtemp(prefix="mb-update-ui-")
        self.addCleanup(shutil.rmtree, path, True)
        return path

    def test_cancel_marks_status_without_error(self):
        app = _FakeUpdateApp()
        update_actions.UpdateActions._on_download_done(app, updater.UpdateCancelled("已取消下载"))
        self.assertEqual(app.errors, [])
        self.assertIn("已取消更新", app.status[-1])

    def test_download_failure_offers_manual_link(self):
        app = _FakeUpdateApp()
        update_actions.UpdateActions._on_download_done(app, updater.UpdateError("校验失败"))
        self.assertTrue(app.errors)
        self.assertIn("github.com/Simiely/MonitorBrightness/releases",
                      app.errors[0][1])

    def test_replace_script_then_exit(self):
        app = _FakeUpdateApp(_update_info={"version": "99.0.0"})
        seen = {}
        with unittest.mock.patch.object(update_actions, "apply",
                                        side_effect=lambda *a: seen.setdefault("args", a)):
            update_actions.UpdateActions._replace_and_restart(app, r"D:\app\update\staging")
        self.assertEqual(seen["args"][1], r"D:\app\update\staging")
        self.assertEqual(seen["args"][3], "99.0.0")
        self.assertIn("正在更新到 v99.0.0", app.status[-1])
        self.assertIn(600, app.after_ms)

    def test_silent_check_reports_available_only_when_newer(self):
        app = _FakeUpdateApp()
        update_actions.UpdateActions._on_manifest_silent(app, self.INFO)
        self.assertIn("发现新版本 v99.0.0", app.status[-1])
        app2 = _FakeUpdateApp()
        update_actions.UpdateActions._on_manifest_silent(app2, {"version": "0.0.1"})
        self.assertEqual(app2.status, [])
        app3 = _FakeUpdateApp()
        update_actions.UpdateActions._on_manifest_silent(app3, updater.UpdateError("offline"))
        self.assertEqual(app3.status, [])


class UpdateSheetTest(unittest.TestCase):
    """进度窗：轮询只读共享状态、取消回调只触发一次。"""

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

    def _sheet(self, on_cancel=None):
        app = types.SimpleNamespace(root=self.root,
                                    _update_dl={"done": 50, "total": 100})
        with unittest.mock.patch.object(ui_sheets_mod.UpdateSheet, "show",
                                        lambda self: None):
            sheet = ui_sheets_mod.UpdateSheet(
                app, {"version": "99.0.0", "size": 100}, on_cancel or (lambda: None))
        self.addCleanup(self._safe_destroy, sheet)
        return sheet

    @staticmethod
    def _safe_destroy(sheet):
        try:
            sheet.destroy()
        except Exception:
            pass

    def test_poll_draws_percentage(self):
        sheet = self._sheet()
        sheet._poll()
        sheet._stop_poll()
        self.assertIn("50%", sheet._tip.cget("text"))
        self.assertIn("100 B", sheet._tip.cget("text"))

    def test_cancel_reports_once(self):
        hits = []
        sheet = self._sheet(lambda: hits.append(1))
        sheet.close()
        sheet.close()
        self.assertEqual(hits, [1])

    def test_finish_does_not_cancel(self):
        hits = []
        sheet = self._sheet(lambda: hits.append(1))
        sheet.finish()
        self.assertEqual(hits, [])

