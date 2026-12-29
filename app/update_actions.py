# -*- coding: utf-8 -*-
"""在线更新（v2.16.0）：检查 → 确认 → 下载 → 退出并交给 PowerShell 换文件。

只碰运行态，不写配置、不记"待安装"标记：换没换成功，看 exe 的版本号本身。
"""
import os
import sys

from app.controller import Controller
from core.config import APP_VERSION
from core.logging import dlog
from core.updater import (
    RELEASES_URL, UpdateCancelled, UpdateError, apply, download,
    ensure_update_dir, fetch_manifest, human_size, is_newer, prepare_staging,
    running_from_install,
)
from ui.sheets import UpdateSheet


class UpdateActions(Controller):
    """设置页「检查更新」与启动静默检查共用一套流程。"""

    # ---------- 检查 ----------
    def check_update_manual(self):
        if not running_from_install():
            self.msg.showinfo(
                "在线更新", "源码运行不支持在线更新。\n打包版请到 Releases 下载：\n%s"
                % RELEASES_URL)
            return
        if self._update_busy:
            self.status_var.set("正在检查更新，请稍候…")
            return
        self._update_busy = True
        self.status_var.set("正在检查更新…")
        self.run_bg(fetch_manifest, self._on_manifest_manual)

    def _on_manifest_manual(self, result):
        self._update_busy = False
        if isinstance(result, Exception):
            self.status_var.set("检查更新失败")
            self.msg.showerror("检查更新失败",
                               "%s\n\n可手动下载：\n%s" % (result, RELEASES_URL))
            return
        if not is_newer(result["version"], APP_VERSION):
            self.status_var.set("已是最新版本 v%s" % APP_VERSION)
            self.msg.showinfo("检查更新", "已是最新版本 v%s。" % APP_VERSION)
            return
        if self.msg.askyesno("发现新版本", self._update_prompt(result),
                             yes="下载并更新", no="以后再说"):
            self._start_update_download(result)

    def _update_prompt(self, info):
        notes = " ".join(str(info.get("notes") or "").split())
        text = "当前 v%s → 最新 v%s（更新包 %s）" % (
            APP_VERSION, info["version"], human_size(info["size"]))
        if notes:
            text += "\n\n" + notes[:300]
        return text + "\n\n下载完成后程序会自动关闭、替换文件并重新启动。"

    def _start_update_check(self):
        """启动 8s 后的静默检查：只在打包态跑，失败只记 dlog，不弹任何窗。"""
        if not running_from_install() or self._update_busy:
            return
        self._update_busy = True
        self.run_bg(fetch_manifest, self._on_manifest_silent)

    def _on_manifest_silent(self, result):
        self._update_busy = False
        if isinstance(result, Exception):
            dlog("update.check_failed", err=str(result))
            return
        if not is_newer(result["version"], APP_VERSION):
            return
        dlog("update.available", version=result["version"])
        self.status_var.set("发现新版本 v%s，点右上角「更新」即可升级"
                            % result["version"])

    # ---------- 下载 ----------
    def _start_update_download(self, info):
        app_dir = os.path.dirname(os.path.abspath(sys.executable))
        try:
            workdir = ensure_update_dir(app_dir)
        except UpdateError as e:
            self.msg.showerror("无法在线更新", "%s\n\n可手动下载：\n%s"
                               % (e, RELEASES_URL))
            return
        self._update_info = info
        self._update_dl = {"done": 0, "total": info["size"]}
        self._update_cancel = False
        self._update_busy = True
        self._update_sheet = UpdateSheet(self, info, self._cancel_update)
        self._update_sheet.start_poll()
        self.run_bg(lambda: self._download_and_stage(info, workdir),
                    self._on_download_done)

    def _download_and_stage(self, info, workdir):
        """后台线程：下载（带进度/取消）→ 解压成 staging，返回 staging 目录。"""
        dest = os.path.join(workdir, "update.zip")
        try:
            download(info, dest, progress=self._on_update_progress,
                     cancelled=lambda: self._update_cancel)
            return prepare_staging(dest, workdir)
        except UpdateError:
            try:
                os.remove(dest)
            except OSError:
                pass
            raise

    def _on_update_progress(self, done, total):
        """后台线程回调：只写共享变量，Tk 由主线程在进度窗里轮询。"""
        self._update_dl["done"] = done
        if total:
            self._update_dl["total"] = total

    def _cancel_update(self):
        self._update_cancel = True

    def _on_download_done(self, result):
        self._update_busy = False
        self._close_update_sheet()
        if isinstance(result, UpdateCancelled):
            self.status_var.set("已取消更新")
            return
        if isinstance(result, Exception):
            self.status_var.set("更新失败")
            self.msg.showerror("更新失败", "%s\n\n可手动下载：\n%s"
                               % (result, RELEASES_URL))
            return
        self._replace_and_restart(result)

    # ---------- 替换 ----------
    def _replace_and_restart(self, staging):
        """拉起替换脚本后立刻退出：脚本要等本进程退干净才能换 exe。"""
        app_dir = os.path.dirname(os.path.abspath(sys.executable))
        version = self._update_info["version"]
        try:
            apply(app_dir, staging, os.getpid(), version)
        except Exception as e:
            self.status_var.set("更新失败")
            self.msg.showerror("更新失败", "无法启动替换脚本：%s\n\n可手动下载：\n%s"
                               % (e, RELEASES_URL))
            return
        dlog("update.apply", version=version)
        self.status_var.set("正在更新到 v%s，程序会自动重启…" % version)
        # 留一帧把这个提示画出来；脚本会等本 PID 退出后再动手
        self.root.after(600, self._exit_for_update)

    def _close_update_sheet(self):
        sheet, self._update_sheet = self._update_sheet, None
        if sheet is not None:
            try:
                sheet.finish()
            except Exception:
                pass

    def _exit_for_update(self):
        self._stop_tray()
        self.root.destroy()
