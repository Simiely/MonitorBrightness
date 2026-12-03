# -*- coding: utf-8 -*-
"""快照编辑弹层：布局模板 + 计划（v2.06 起两者分开）。

- `TemplateEditor`：一组显示器状态（谁亮、亮度、主屏、左右/上下、虚拟屏分辨率），
  可被任意多个计划复用。
- `ScheduleEditor`：时间 + 星期 + 选哪个模板。

拆在 ui 层的原因是 `ui/sheets.py` 已到 700 行红线；且 ui 不许 import hw，
虚拟屏的模式清单由 app 层查好后注入（见 `app/snapshot_actions.py`）。
"""
import re
import tkinter as tk
from tkinter import ttk

from core.util import _safe_int
from ui.sheets import Sheet
from ui.theme import UI
from ui.widgets import Label, Segmented, TimeField, WeekdayPicker


def _display_no(dev):
    """`\\\\.\\DISPLAY2` → 2；取不到返回 None。"""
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


class TemplateEditor(Sheet):
    """布局模板：名称 + 每块屏的亮灭、亮度、主屏、左右上下、虚拟屏分辨率。"""

    def __init__(self, app, template, on_save, modes=None):
        super().__init__(app, "编辑布局模板",
                         "记住的布局只描述“屏幕应该长什么样”，可以被多个定时恢复复用。",
                         width=500)
        self.template = dict(template)
        self._on_save = on_save
        # {锚点: [(宽, 高, 刷新率)]} 由 app 层查好后注入（ui 层不许 import hw）
        self._modes = modes or {}
        box = tk.Frame(self.body, bg=UI["card"])
        box.pack(fill="x", pady=(4, 0))

        Label(box, "名称", size=9, color=UI["text2"], bg=UI["card"]).pack(anchor="w")
        self.name_var = tk.StringVar(value=template.get("name", "布局模板"))
        tk.Entry(box, textvariable=self.name_var, bg=UI["fill"], fg=UI["text"],
                 insertbackground=UI["text"], relief="flat").pack(
                     fill="x", pady=(4, 10), ipady=4)

        Label(box, "显示器状态", size=9, color=UI["text2"],
              bg=UI["card"]).pack(anchor="w")
        Label(box, "主屏固定在 (0,0)；其它屏选左/右和上/下对齐。",
              size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w", pady=(2, 4))
        self.primary_var = tk.StringVar(
            value=next((s.get("anchor") for s in template.get("screens", [])
                        if s.get("primary")), ""))
        self.screen_rows = []
        for s in template.get("screens", []):
            self._build_screen_row(box, s)

        if not template.get("screens"):
            Label(box, "这份布局没有显示器（请重新记住）。", size=8,
                  color=UI["text3"], bg=UI["card"]).pack(anchor="w")

        self.ok_btn.set_text("保存模板")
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
            self.app.msg.showerror("至少点亮一块屏", "模板里至少要有一块启用的显示器。")
            return
        if not any(s["primary"] for s in active):
            active[0]["primary"] = True
        self._on_save({"id": self.template.get("id"),
                       "name": self.name_var.get().strip() or "布局模板",
                       "screens": screens})
        self.close()


class RestoreSheet(Sheet):
    """恢复布局：选模板 + 倒计时秒数（0 = 立即）。"""

    def __init__(self, app, templates, on_confirm):
        super().__init__(app, "恢复布局",
                         "选一份布局模板，倒计时结束后自动恢复。", width=420)
        self._on_confirm = on_confirm
        box = tk.Frame(self.body, bg=UI["card"])
        box.pack(fill="x", pady=(4, 0))
        Label(box, "布局模板", size=9, color=UI["text2"],
              bg=UI["card"]).pack(anchor="w")
        self.tpl_box = ttk.Combobox(
            box, state="readonly",
            values=[t.get("name") or "布局模板" for t in templates])
        self.tpl_box.current(0)
        self.tpl_box.pack(fill="x", pady=(4, 10), ipady=3)
        Label(box, "倒计时（秒）", size=9, color=UI["text2"],
              bg=UI["card"]).pack(anchor="w")
        self.sec_spin = ttk.Spinbox(box, from_=0, to=60, width=8,
                                    justify="center")
        self.sec_spin.set(3)
        self.sec_spin.pack(anchor="w", pady=(4, 0))
        Label(box, "0 = 立即恢复；倒计时期间状态栏显示剩余秒数。",
              size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w", pady=(4, 0))
        self.ok_btn.set_text("开始倒计时")
        self.ok_btn.configure(command=self._submit)

    def _submit(self):
        idx = self.tpl_box.current()
        if idx < 0:
            return
        sec = max(0, min(60, _safe_int(self.sec_spin.get(), 3)))
        self.close()
        self._on_confirm(idx, sec)


class ScheduleEditor(Sheet):
    """定时恢复：选模板 + 时间 + 重复星期。"""

    def __init__(self, app, schedule, templates, on_save):
        super().__init__(app, "编辑定时恢复",
                         "定时恢复只决定“什么时候执行”，执行内容来自所选模板。",
                         width=430)
        self.schedule = dict(schedule)
        self._templates = list(templates or [])
        self._on_save = on_save
        box = tk.Frame(self.body, bg=UI["card"])
        box.pack(fill="x", pady=(4, 0))

        Label(box, "使用模板", size=9, color=UI["text2"], bg=UI["card"]).pack(anchor="w")
        names = [t.get("name") or "布局模板" for t in self._templates]
        self.tpl_box = ttk.Combobox(box, values=names, state="readonly")
        cur = next((i for i, t in enumerate(self._templates)
                    if t.get("id") == schedule.get("template")), None)
        if names:
            self.tpl_box.current(0 if cur is None else cur)
        else:
            self.tpl_box.set("还没有布局模板")
            self.tpl_box.state(["disabled"])
        self.tpl_box.pack(fill="x", pady=(4, 10), ipady=3)

        Label(box, "时间", size=9, color=UI["text2"], bg=UI["card"]).pack(anchor="w")
        self.time_field = TimeField(box, schedule.get("time", "22:00"),
                                    bg=UI["card"])
        self.time_field.pack(anchor="w", pady=(4, 10))

        Label(box, "重复", size=9, color=UI["text2"], bg=UI["card"]).pack(anchor="w")
        self.days_picker = WeekdayPicker(box, schedule.get("days"))
        self.days_picker.pack(anchor="w", pady=(4, 10))

        self.ok_btn.set_text("保存定时恢复")
        self.ok_btn._command = self._do_save
        self.show()

    def _do_save(self):
        if not self._templates:
            self.app.msg.showerror("没有可用模板", "先记住一个布局，再建定时恢复。")
            return
        t = self.time_field.get_time()
        if not t:
            self.app.msg.showerror("格式不对", "时间需要写成 HH:MM，例如 22:00。")
            return
        i = self.tpl_box.current()
        if not (0 <= i < len(self._templates)):
            i = 0
        self._on_save({"id": self.schedule.get("id"),
                       "template": self._templates[i].get("id"),
                       "time": t, "days": self.days_picker.get()})
        self.close()
