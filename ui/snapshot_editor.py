# -*- coding: utf-8 -*-
"""快照任务编辑器（v2.05.2 从 ui/sheets.py 拆出）。

两个原因：
1. `ui/sheets.py` 已经涨到 700+ 行，触发架构红线（单文件上限 700）；
2. 编辑器要展示虚拟屏支持的分辨率，而 **ui 层不许 import hw** ——
   模式清单由 app 层（可以 import hw）查好，按 `{锚点: [(w,h,hz)]}` 注入。
"""
import re
import tkinter as tk
from tkinter import ttk

from ui.sheets import Sheet
from ui.theme import UI
from ui.widgets import Label, Segmented, TimeField, WeekdayPicker


def _display_no(dev):
    """`\\.\\DISPLAY2` → 2；取不到返回 None。"""
    m = re.search(r"(?i)DISPLAY\s*(\d+)", str(dev or ""))
    return int(m.group(1)) if m else None


def _screen_title(s):
    """编辑弹窗里每块屏的标题：`显示器2 · R27qe Gen2`。

    两块同型号显示器在 CCD 里 friendly 完全一样，只写型号根本分不清是哪一块；
    Windows 自己的「标识」给的就是这个编号，用户能直接对上。
    虚拟屏编号是 DISPLAY92 这种，写出来反而更糊涂，统一显示「虚拟屏」。
    """
    label = str(s.get("label") or "").strip()
    if s.get("vdd"):
        return "虚拟屏 · %s" % label if label else "虚拟屏"
    no = _display_no(s.get("dev"))
    if no is not None:
        return "显示器%d · %s" % (no, label) if label else "显示器%d" % no
    return label or str(s.get("anchor") or "显示器")


def _mode_text(w, h, hz=0):
    """`2560×1440 @60`：纯展示，不依赖 hw 层。"""
    return "%d×%d%s" % (int(w), int(h), " @%d" % int(hz) if hz else "")


class SnapshotEditor(Sheet):
    """快照任务编辑：时间/重复 + 每块屏的亮灭、亮度、主屏、左右/上下。"""

    def __init__(self, app, task, on_save, modes=None):
        super().__init__(app, "编辑快照任务",
                         "先抓取当前状态，再改哪些屏亮、亮度与相对位置。", width=500)
        self.task = dict(task)
        self._on_save = on_save
        # {锚点: [(宽, 高, 刷新率)]} 由 app 层查好后注入（ui 层不许 import hw）
        self._modes = modes or {}
        box = tk.Frame(self.body, bg=UI["card"])
        box.pack(fill="x", pady=(4, 0))

        Label(box, "名称", size=9, color=UI["text2"], bg=UI["card"]).pack(anchor="w")
        self.name_var = tk.StringVar(value=task.get("name", "快照任务"))
        tk.Entry(box, textvariable=self.name_var, bg=UI["fill"], fg=UI["text"],
                 insertbackground=UI["text"], relief="flat").pack(
                     fill="x", pady=(4, 10), ipady=4)

        Label(box, "时间", size=9, color=UI["text2"], bg=UI["card"]).pack(anchor="w")
        self.time_field = TimeField(box, task.get("time", "22:00"),
                                    bg=UI["card"])
        self.time_field.pack(anchor="w", pady=(4, 10))

        Label(box, "重复", size=9, color=UI["text2"], bg=UI["card"]).pack(anchor="w")
        self.days_picker = WeekdayPicker(box, task.get("days"))
        self.days_picker.pack(anchor="w", pady=(4, 10))

        Label(box, "显示器状态", size=9, color=UI["text2"],
              bg=UI["card"]).pack(anchor="w")
        Label(box, "主屏固定在 (0,0)；其它屏选左/右和上/下对齐。",
              size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w", pady=(2, 4))
        self.primary_var = tk.StringVar(
            value=next((s.get("anchor") for s in task.get("screens", [])
                        if s.get("primary")), ""))
        self.screen_rows = []
        for s in task.get("screens", []):
            self._build_screen_row(box, s)

        if not task.get("screens"):
            Label(box, "当前任务没有显示器（请重新抓取）。", size=8,
                  color=UI["text3"], bg=UI["card"]).pack(anchor="w")

        self.ok_btn.set_text("保存快照")
        self.ok_btn._command = self._do_save
        self.show()

    def _build_screen_row(self, parent, s):
        row = tk.Frame(parent, bg=UI["card"])
        row.pack(fill="x", pady=3)
        active = tk.BooleanVar(value=bool(s.get("active", True)))
        ttk.Checkbutton(row, variable=active, text="").pack(side="left")
        Label(row, _screen_title(s),
              size=9, bg=UI["card"]).pack(side="left", padx=(4, 8))
        ttk.Radiobutton(row, variable=self.primary_var,
                        value=s.get("anchor"), text="主屏").pack(side="left")
        vdd = bool(s.get("vdd"))
        lv = None
        if not vdd:                     # 虚拟屏没有 DDC 背光，不给亮度输入
            lv = ttk.Spinbox(row, from_=0, to=100, width=5, justify="center")
            lv.set(s.get("level", 50))
            lv.pack(side="right")
            Label(row, "%", size=8, color=UI["text3"],
                  bg=UI["card"]).pack(side="right", padx=(0, 2))
            Label(row, "亮度", size=8, color=UI["text3"],
                  bg=UI["card"]).pack(side="right", padx=(0, 3))
        else:
            Label(row, "虚拟屏", size=8, color=UI["text3"],
                  bg=UI["card"]).pack(side="right")

        rel = tk.Frame(parent, bg=UI["card"])
        rel.pack(fill="x", pady=(0, 3), padx=(24, 0))
        side = Segmented(rel, ["左", "右"],
                         index=0 if s.get("side") == "left" else 1)
        side.pack(side="left")
        align = Segmented(rel, ["上对齐", "下对齐"],
                          index=0 if s.get("align", "top") == "top" else 1)
        align.pack(side="left", padx=(8, 0))
        mode_box, modes = None, []
        if vdd:
            modes = self._modes.get(s.get("anchor")) or []
            labels = [_mode_text(*m) for m in modes]
            mode_box = ttk.Combobox(rel, values=labels, state="readonly",
                                    width=16)
            cur = (int(s.get("w") or 0), int(s.get("h") or 0),
                   int(s.get("hz") or 0))
            idx = next((i for i, m in enumerate(modes)
                        if m[0] == cur[0] and m[1] == cur[1]
                        and (not cur[2] or m[2] == cur[2])), None)
            if idx is None:
                idx = next((i for i, m in enumerate(modes)
                            if m[0] == cur[0] and m[1] == cur[1]), None)
            if labels:
                mode_box.current(0 if idx is None else idx)
            else:
                mode_box.set("无可用模式")
                mode_box.state(["disabled"])
            mode_box.pack(side="left", padx=(8, 0))
        self.screen_rows.append({"screen": s, "active": active, "level": lv,
                                 "side": side, "align": align,
                                 "mode": mode_box, "modes": modes})

    def _do_save(self):
        t = self.time_field.get_time()
        if not t:
            self.app.msg.showerror("格式不对", "时间需要写成 HH:MM，例如 22:00。")
            return
        screens = []
        for item in self.screen_rows:
            s = dict(item["screen"])
            if item.get("level") is not None:
                try:
                    s["level"] = max(0, min(100, int(float(item["level"].get()))))
                except Exception:
                    s["level"] = 50
            if item.get("mode") is not None and item.get("modes"):
                i = item["mode"].current()
                if 0 <= i < len(item["modes"]):
                    w, h, hz = item["modes"][i]
                    s["w"], s["h"], s["hz"] = int(w), int(h), int(hz)
            s["active"] = bool(item["active"].get())
            s["side"] = "left" if item["side"].get() == 0 else "right"
            s["align"] = "top" if item["align"].get() == 0 else "bottom"
            s["primary"] = s.get("anchor") == self.primary_var.get()
            screens.append(s)
        active = [s for s in screens if s["active"]]
        if not active:
            self.app.msg.showerror("至少点亮一块屏", "快照里至少要有一块启用的显示器。")
            return
        if not any(s["primary"] for s in active):
            active[0]["primary"] = True
        self._on_save({"name": self.name_var.get().strip() or "快照任务",
                       "time": t, "days": self.days_picker.get(),
                       "screens": screens})
        self.close()
