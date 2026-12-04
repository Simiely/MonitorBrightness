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


def _unique_pairs(modes):
    """去重分辨率，按面积从大到小排；常用的大分辨率在前，少滚动。"""
    pairs = []
    for w, h, _hz in modes:
        if (w, h) not in pairs:
            pairs.append((w, h))
    return sorted(pairs, key=lambda p: (-p[0] * p[1], -p[0], -p[1]))


def _rates_for(modes, w, h):
    return sorted({hz for mw, mh, hz in modes
                   if mw == w and mh == h and hz > 0})


class TemplateEditor(Sheet):
    """布局模板：亮灭、亮度、主屏、左右上下，以及每块屏的分辨率/刷新率。"""

    def __init__(self, app, template, on_save, modes=None, live=None):
        super().__init__(app, "编辑布局模板",
                         "记住的布局只描述“屏幕应该长什么样”，可以被多个定时恢复复用。",
                         width=660)
        self.template = dict(template)
        self._on_save = on_save
        # {锚点: [(宽, 高, 刷新率)]} 由 app 层按当前锚点查好后注入
        # （ui 层不许 import hw）
        self._modes = modes or {}
        # {锚点: {"mode": 当前模式, "active": 是否点亮, "present": 是否连着}}
        self._live = live or {}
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
        mode_row = tk.Frame(parent, bg=UI["card"])
        mode_row.pack(fill="x", pady=(0, 3), padx=(24, 0))
        item = self._build_mode_controls(mode_row, s, not vdd)
        item.update({"screen": s, "active": active, "level": lv,
                     "side": side, "align": align})
        self.screen_rows.append(item)
        hint = self._live_hint(s)
        if hint:
            Label(parent, hint, size=8, color=UI["text3"],
                  bg=UI["card"]).pack(anchor="w", padx=(24, 0), pady=(0, 4))

    def _build_mode_controls(self, parent, s, allow_unchanged=False):
        """分辨率 + 刷新率两个独立下拉；物理屏分辨率首项「不变」。"""
        modes = self._modes.get(s.get("anchor")) or []
        cur = (int(s.get("w") or 0), int(s.get("h") or 0),
               int(s.get("hz") or 0))
        pairs = _unique_pairs(modes)
        if cur[0] and cur[1] in pairs:      # 模板记录的分辨率排最前，方便回看
            pairs.remove((cur[0], cur[1]))
            pairs.insert(0, (cur[0], cur[1]))
        rates = {p: _rates_for(modes, p[0], p[1]) for p in pairs}
        labels = ["%d × %d" % p for p in pairs]
        res = ttk.Combobox(parent, state="readonly", width=16,
                           values=(["不变"] + labels) if allow_unchanged
                           else labels)
        self._mode_label(parent, "分辨率")
        res.pack(side="left", padx=(4, 12))
        self._mode_label(parent, "刷新率")
        hz = ttk.Combobox(parent, state="readonly", width=10)
        hz.pack(side="left", padx=(4, 0))
        live_mode = (self._live.get(s.get("anchor")) or {}).get("mode") or (0, 0, 0)
        item = {"res": res, "hz": hz, "pairs": pairs, "rates": rates,
                "allow_unchanged": allow_unchanged, "stored": cur,
                "prefer_hz": cur[2] or live_mode[2]}
        if not modes:
            self._show_unavailable(item, cur, allow_unchanged)
            return item
        if allow_unchanged and cur[2] <= 0:
            res.current(0)                  # 「不变」：老模板默认行为
            self._fill_rates(item, 0)
        elif (cur[0], cur[1]) in pairs:
            res.current(pairs.index((cur[0], cur[1]))
                        + (1 if allow_unchanged else 0))
            self._fill_rates(item, cur[2] or None)
        else:
            self._show_unavailable(item, cur, allow_unchanged)
        res.bind("<<ComboboxSelected>>",
                 lambda e, it=item: self._fill_rates(it))
        return item

    @staticmethod
    def _mode_label(parent, text):
        Label(parent, text, size=8, color=UI["text3"],
              bg=UI["card"]).pack(side="left")

    def _show_unavailable(self, item, cur, allow_unchanged):
        """设备不可枚举 / 记录值不在清单：显示原值并禁用，保存时不动。"""
        res, hz = item["res"], item["hz"]
        if cur[0] and cur[1]:
            res.set("记录值 %d × %d（不可用）" % (cur[0], cur[1]))
            hz.set("记录值 %d Hz（不可用）" % cur[2] if cur[2] else "保持记录值")
        elif allow_unchanged:
            res.set("保持记录值")
            hz.set("保持记录值")
        else:
            res.set("无可用模式")
            hz.set("无可用模式")
        res.state(["disabled"])
        hz.state(["disabled"])

    def _fill_rates(self, item, prefer_hz=None):
        """按当前选中的分辨率重建刷新率清单。"""
        res, hz = item["res"], item["hz"]
        offset = 1 if item["allow_unchanged"] else 0
        ri = res.current()
        if item["allow_unchanged"] and ri == 0:
            hz.configure(values=["不变"])
            hz.current(0)
            hz.state(["disabled"])
            return
        if ri < offset or ri - offset >= len(item["pairs"]):
            hz.state(["disabled"])
            return
        pair = item["pairs"][ri - offset]
        rates = item["rates"].get(pair) or []
        if not rates:
            hz.configure(values=["不变"])
            hz.current(0)
            hz.state(["disabled"])
            return
        hz.state(["!disabled"])
        hz.configure(values=["%d Hz" % r for r in rates])
        want = prefer_hz if prefer_hz is not None else item.get("prefer_hz", 0)
        if want in rates:
            hz.current(rates.index(want))
        elif prefer_hz is not None:
            # 记录值在当前分辨率不可用：显示出来并保留，主动选别的才改
            hz.current(0)
            hz.set("记录值 %d Hz（不可用）" % want if want else "保持记录值")
        else:
            hz.current(rates.index(60) if 60 in rates else 0)

    def _live_hint(self, s):
        live = self._live.get(s.get("anchor")) or {}
        if not live:
            return ""
        if not live.get("present", True):
            return "当前：未连接"
        cur = live.get("mode")
        if cur:
            text = _mode_text(*cur)
            if cur[2]:
                text += "Hz"
            return "当前：%s%s" % (
                text, "" if live.get("active") else "（未点亮）")
        return "当前：%s" % ("读不到" if live.get("active") else "未点亮")

    def _do_save(self):
        screens = []
        for item in self.screen_rows:
            s = dict(item["screen"])
            if item.get("level") is not None:
                try:
                    s["level"] = max(0, min(100, int(float(item["level"].get()))))
                except Exception:
                    s["level"] = 50
            res = item.get("res")
            if res is not None:
                ri = res.current()
                offset = 1 if item.get("allow_unchanged") else 0
                pairs = item.get("pairs") or []
                if ri == 0 and offset:
                    s["hz"] = 0           # 「不变」：分辨率/刷新率都不动
                elif ri >= offset and ri - offset < len(pairs):
                    pair = pairs[ri - offset]
                    rates = (item.get("rates") or {}).get(pair) or []
                    hi = item["hz"].current() if item.get("hz") else -1
                    old = (int(s.get("w") or 0), int(s.get("h") or 0))
                    if 0 <= hi < len(rates):
                        hz = rates[hi]
                    elif pair == old and int(s.get("hz") or 0):
                        hz = int(s["hz"])   # 记录值不可用：保留，不静默改档
                    else:
                        hz = rates[0] if rates else 0
                    s["w"], s["h"], s["hz"] = int(pair[0]), int(pair[1]), int(hz)
                # ri == -1：记录值不可用，整组保持原样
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
