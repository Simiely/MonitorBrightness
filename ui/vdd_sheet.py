# -*- coding: utf-8 -*-
"""虚拟显示器状态/安装弹层。"""
import tkinter as tk

from ui.sheets import Sheet
from ui.theme import UI
from ui.widgets import Button, Label


class VddSheet(Sheet):
    def __init__(self, app):
        st = app.vdd_status()
        super().__init__(
            app, "虚拟显示器",
            "没有它时，Windows 不允许把最后一块物理屏从桌面移除。"
            "安装后本程序会跳过重复安装，sunshine-lan-streaming 也能识别。",
            width=500)
        self.app = app
        self._st = st
        self._build_status(st)
        self._build_actions(st)
        self.show()

    def _build_status(self, st):
        sec = self.section("检测结果")
        self.row(sec, "安装状态", "", right_text=self.app.vdd_status_text(st))
        self.row(sec, "驱动版本", "",
                 right_text=st.get("driver_version") or "未读到")
        instances = st.get("device_instances") or []
        self.row(sec, "设备实例", "",
                 right_text=("、".join(instances) if instances else "无"))
        self.row(sec, "配置文件", "",
                 right_text=st.get("config_path") or "")
        modes = st.get("resolutions") or []
        self.row(sec, "已声明分辨率", "",
                 right_text=("%d 个" % len(modes)) if modes else "无")
        pkg = st.get("package_path") or "未找到"
        helper = st.get("helper_path") or "未找到"
        self.row(sec, "离线安装包", "", right_text=pkg)
        self.row(sec, "安装脚本", "", right_text=helper)

    def _build_actions(self, st):
        sec = self.section("操作")
        bg = sec.cget("bg")
        box = tk.Frame(sec, bg=bg)
        box.pack(fill="x", padx=14, pady=10)
        if not st.get("installed"):
            Button(box, "安装虚拟显示器", self._install,
                   kind="primary", height=32, pad_bg=bg).pack(side="left")
        elif st.get("issues"):
            Button(box, "修复 / 写配置", self._repair,
                   kind="primary", height=32, pad_bg=bg).pack(side="left")
        else:
            Label(box, "已就绪，无需操作", size=9, bg=bg).pack(side="left")
        Button(box, "重新检测", self._refresh,
               kind="link", height=32, pad_bg=bg).pack(side="left", padx=(10, 0))

        if st.get("issues") and "third_party_idd" in st["issues"]:
            Label(sec, "检测到其它虚拟屏（向日葵/RayLink 等）；本程序只使用 MTT VDD。",
                  size=8, color=UI["text3"], bg=bg,
                  wraplength=440, justify="left").pack(anchor="w", padx=14, pady=(0, 8))

    def _install(self):
        self.close()
        self.app.install_vdd(force=False)

    def _repair(self):
        self.close()
        self.app.install_vdd(force=True)

    def _refresh(self):
        self.close()
        self.app.after(60, self.app.manage_vdd)
