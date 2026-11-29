# -*- coding: utf-8 -*-
"""虚拟显示器（MTT VDD）检测、安装引导与提权 helper 编排。"""
import json
import os
import subprocess
from pathlib import Path

from hw.vdd import detect_vdd


def _result_path():
    base = os.environ.get("ProgramData") or r"C:\ProgramData"
    return Path(base) / "MonitorBrightness" / "vdd-result.json"


def _run_elevated(helper, package, config, resolutions):
    """通过 UAC 启动 PowerShell helper，返回 (exit_code, result_dict)。

    helper 自己把结果写到 %ProgramData%\\MonitorBrightness\\vdd-result.json，
    因为 ShellExecute/Start-Process 的提权子进程 stdout 拿不到。
    """
    rp = _result_path()
    try:
        rp.unlink()
    except OSError:
        pass
    script = (
        "$p=Start-Process -FilePath 'powershell.exe' -Verb RunAs -Wait -PassThru "
        "-ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File',"
        "$env:MB_VDD_HELPER,'-PackagePath',$env:MB_VDD_PACKAGE,"
        "'-ConfigPath',$env:MB_VDD_CONFIG,'-Resolutions',$env:MB_VDD_RESOLUTIONS); "
        "exit $p.ExitCode")
    env = os.environ.copy()
    env.update({
        "MB_VDD_HELPER": str(helper),
        "MB_VDD_PACKAGE": str(package),
        "MB_VDD_CONFIG": str(config),
        "MB_VDD_RESOLUTIONS": str(resolutions),
    })
    try:
        proc = subprocess.run(
            ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass",
             "-Command", script],
            env=env, capture_output=True, text=True, timeout=300,
            creationflags=0x08000000)
        code = int(proc.returncode)
    except Exception as e:
        return 1, {"ok": False, "message": "%s: %s" % (type(e).__name__, e)}
    data = {}
    try:
        data = json.loads(rp.read_text(encoding="utf-8"))
    except Exception:
        pass
    return code, data


class _VddActions:
    """只依赖 App 的 status_var / msg / run_bg / refresh_monitors。"""

    def vdd_status(self):
        return detect_vdd()

    def vdd_status_text(self, st=None):
        st = st or self.vdd_status()
        issues = set(st.get("issues") or [])
        if not st.get("installed"):
            return "未安装（断全部物理屏前需要它）"
        if "disabled" in issues:
            return "已安装，但设备被禁用"
        if "config_missing" in issues:
            return "已安装，配置缺失"
        if "config_bom" in issues:
            return "已安装，配置带 BOM（不会生效）"
        if "config_invalid" in issues:
            return "已安装，配置解析失败"
        if "not_attached" in issues:
            return "已安装，未接入桌面"
        return "已就绪"

    def manage_vdd(self):
        from ui.vdd_sheet import VddSheet
        VddSheet(self)

    def install_vdd(self, force=False):
        st = self.vdd_status()
        if st.get("installed") and not force:
            self.msg.showinfo(
                "虚拟显示器",
                "已检测到 MTT 虚拟显示器，跳过安装。\n\n状态：%s"
                % self.vdd_status_text(st))
            return
        helper = st.get("helper_path") or ""
        package = st.get("package_path") or ""
        if not helper or not package:
            missing = []
            if not package:
                missing.append("离线 VDD 包（VDD.Control.*.zip）")
            if not helper:
                missing.append("安装 helper（vdd-install.ps1）")
            self.msg.showwarning(
                "离线安装文件不完整",
                "缺少：%s\n\n请使用带 VDD 包的离线版 zip，"
                "或把 VDD.Control.25.7.23.zip 放到程序目录。" % "、".join(missing))
            return
        if not self.msg.askyesno(
                "安装虚拟显示器",
                "将调用管理员权限安装 MTT 虚拟显示器（驱动包已随离线包提供，"
                "全程不联网）。\n\n安装期间屏幕可能短暂黑一下，完成后自动恢复。\n"
                "继续吗？", yes="安装", no="取消"):
            return
        self.status_var.set("正在安装虚拟显示器（如弹出 UAC 请允许）…")

        def job():
            return _run_elevated(
                helper, package,
                st.get("config_path") or r"C:\VirtualDisplayDriver\vdd_settings.xml",
                "1920x1080@60,2560x1440@60,3840x2160@60,2560x1600@60")

        self.run_bg(job, self._finish_vdd_install, busy=True)

    def _finish_vdd_install(self, result):
        if isinstance(result, Exception):
            code, data = 1, {"message": str(result)}
        else:
            code, data = result
        msg = (data or {}).get("message") or "未知结果"
        if code == 0 and (data or {}).get("ok"):
            self.status_var.set("虚拟显示器已就绪")
            self.msg.shownotice("虚拟显示器", msg + "\n\n现在可以重试「熄灭全部」了。")
            self.refresh_monitors()
            self.probe_screens()
        else:
            self.status_var.set("虚拟显示器安装失败")
            self.msg.showwarning(
                "虚拟显示器安装失败",
                "%s\n\n日志：%%ProgramData%%\\MonitorBrightness\\vdd-install.log\n"
                "可先手动运行「恢复显示」，或按 Win+P 选「扩展」恢复桌面。" % msg)

    def offer_vdd_after_blackout(self, errs):
        """断开全部物理屏被拒时，引导到 VDD 安装/修复。返回 True 表示已接管提示。"""
        text = "\n".join(str(e) for _, e in (errs or []))
        if "一块屏都不剩" not in text and "虚拟显示器" not in text:
            return False
        st = self.vdd_status()
        if st.get("installed") and st.get("ready"):
            return False
        if not st.get("installed"):
            title = "需要先装虚拟显示器"
            body = ("这台电脑没有可接任的虚拟显示器，Windows 不允许把最后一块屏"
                    "从桌面移除。\n\n安装 MTT 虚拟显示器后，就可以把物理屏全部断开，"
                    "远程/串流仍有画面。")
        else:
            title = "虚拟显示器还没准备好"
            body = "检测到 MTT VDD，但状态是：%s\n\n需要修复/接回后才能断开全部物理屏。" % (
                self.vdd_status_text(st))
        self.msg.showwarning(title, body)
        # 不在回调里直接开模态，等当前收尾跑完
        self.root.after(80, self.manage_vdd)
        return True
