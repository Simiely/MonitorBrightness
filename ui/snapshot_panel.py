# -*- coding: utf-8 -*-
"""快照任务面板：任务列表 + 抓取 + 启用开关。"""
import tkinter as tk

from ui.theme import UI
from ui.widgets import Button, Card, Label, SectionTitle, Switch


class SnapshotPanel:
    def __init__(self, app, cfg):
        self.app = app
        self._actions_enabled = True
        SectionTitle(app.body, "快照任务").pack(anchor="w", padx=26, pady=(14, 6))
        card = Card(app.body)
        card.pack(fill="x", padx=14)
        self.inner = card.inner
        head = tk.Frame(self.inner, bg=UI["card"])
        head.pack(fill="x")
        self.switch = Switch(head, bool(cfg.get("enabled", False)),
                             self._on_toggle)
        self.switch.pack(side="left")
        Label(head, "启用快照任务", size=9, bg=UI["card"]).pack(
            side="left", padx=(8, 0))
        self.count_lbl = Label(head, "", size=8, color=UI["text3"],
                               bg=UI["card"])
        self.count_lbl.pack(side="right")
        self.add_btn = Button(self.inner, "＋ 抓取当前为新任务",
                              self.app.new_snapshot_task, kind="link",
                              height=26, pad_bg=UI["card"])
        self.add_btn.pack(anchor="w", pady=(6, 0))
        self.list_box = tk.Frame(self.inner, bg=UI["card"])
        self.list_box.pack(fill="x", pady=(4, 0))
        self.status_lbl = Label(self.inner, "", size=8, color=UI["text3"],
                                bg=UI["card"], wraplength=360)
        self.status_lbl.pack(fill="x", pady=(8, 0))
        self.render()

    def _on_toggle(self, value):
        if not self._actions_enabled:
            self.switch.set(not value)
            return
        self.app.toggle_snapshot_tasks(bool(value))

    def render(self):
        for w in self.list_box.winfo_children():
            w.destroy()
        tasks = list(self.app.cfg.get("snapshot_tasks") or [])
        self.count_lbl.config(text="%d 个" % len(tasks))
        if not tasks:
            Label(self.list_box, "还没有快照任务；点上面“抓取当前为新任务”。",
                  size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w", pady=4)
            return
        for i, t in enumerate(tasks):
            row = tk.Frame(self.list_box, bg=UI["card"])
            row.pack(fill="x", pady=2)
            Button(row, "删除", lambda i=i: self.app.delete_snapshot_task(i),
                   kind="link", height=20, width=36, pad_bg=UI["card"],
                   font_size=8).pack(side="right")
            Button(row, "编辑", lambda i=i: self.app.edit_snapshot_task(i),
                   kind="link", height=20, width=36, pad_bg=UI["card"],
                   font_size=8).pack(side="right", padx=(0, 4))
            Button(row, "执行", lambda i=i: self.app.apply_snapshot_now(i),
                   kind="link", height=20, width=36, pad_bg=UI["card"],
                   font_size=8).pack(side="right", padx=(0, 4))
            txt = tk.Frame(row, bg=UI["card"])
            txt.pack(side="left", fill="x", expand=True)
            Label(txt, "%s · %s" % (t.get("time", "--:--"),
                                    t.get("name", "快照任务")),
                  size=9, bg=UI["card"]).pack(anchor="w")
            on = sum(1 for s in t.get("screens", []) if s.get("active"))
            Label(txt, "%d 块点亮 / %d 块记录 · %s" % (
                on, len(t.get("screens", [])),
                "每天" if not t.get("days") else "周" + ",".join(
                    str(d) for d in t.get("days", []))),
                size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w")

    def set_actions_enabled(self, enabled):
        self._actions_enabled = bool(enabled)
        self.add_btn.set_enabled(enabled)

    def set_task_status(self, info):
        if isinstance(info, dict):
            info = info.get("detail") or info.get("title") or ""
        self.status_lbl.config(text=str(info or ""))

    def set_events(self, _events):
        pass

    def schedule_enabled(self):
        return bool(self.app.cfg.get("enabled"))

    def set_enabled_flag(self, value):
        self.switch.set(bool(value))
