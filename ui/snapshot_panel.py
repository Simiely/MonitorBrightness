# -*- coding: utf-8 -*-
"""快照面板（v2.06）：上半是「布局模板」，下半是「定时恢复」。

模板 = 屏幕状态（可复用）；定时恢复 = 时间 + 星期 + 选一个模板。
以前一条任务同时绑定"布局 + 时间"，换个时间要重抓一次；现在一个模板可以挂多个时间。
"""
import tkinter as tk

from ui.theme import UI
from ui.widgets import Button, Card, Label, SectionTitle, Switch


def _days_text(days):
    if not days:
        return "每天"
    return "周" + ",".join(str(d) for d in days)


class SnapshotPanel:
    def __init__(self, app, cfg, parent=None):
        self.app = app
        parent = parent or app.body
        self._actions_enabled = True
        # v2.07.0：每条计划的真实执行状态由 app 层查 Windows 后回填文字，
        # 面板只负责显示（不在 ui 层导入任务查询，保持分层）。
        self._plan_texts = {}
        self._plan_loading = False
        self._plan_status_lbls = {}
        SectionTitle(parent, "快照：布局模板 + 定时恢复").pack(
            anchor="w", padx=26, pady=(14, 6))

        # ---- 布局模板 ----
        card = Card(parent)
        card.pack(fill="x", padx=14)
        self.inner = card.inner
        head = tk.Frame(self.inner, bg=UI["card"])
        head.pack(fill="x")
        self.switch = Switch(head, bool(cfg.get("enabled", False)),
                             self._on_toggle)
        self.switch.pack(side="left")
        Label(head, "启用定时恢复", size=9, bg=UI["card"]).pack(
            side="left", padx=(8, 0))
        self.count_lbl = Label(head, "", size=8, color=UI["text3"],
                               bg=UI["card"])
        self.count_lbl.pack(side="right")
        self.add_btn = Button(self.inner, "＋ 抓取当前为新模板",
                              self.app.new_snapshot_template, kind="link",
                              height=26, pad_bg=UI["card"])
        self.add_btn.pack(anchor="w", pady=(6, 0))
        self.list_box = tk.Frame(self.inner, bg=UI["card"])
        self.list_box.pack(fill="x", pady=(4, 0))

        # ---- 定时恢复 ----
        SectionTitle(parent, "定时恢复").pack(anchor="w", padx=26, pady=(14, 6))
        plan = Card(parent)
        plan.pack(fill="x", padx=14)
        self.plan_inner = plan.inner
        self.add_plan_btn = Button(self.plan_inner, "＋ 新建定时恢复",
                                   self.app.new_snapshot_schedule, kind="link",
                                   height=26, pad_bg=UI["card"])
        self.add_plan_btn.pack(anchor="w")
        self.plan_box = tk.Frame(self.plan_inner, bg=UI["card"])
        self.plan_box.pack(fill="x", pady=(4, 0))

        self.status_lbl = Label(parent, "", size=8, color=UI["text3"],
                                bg=UI["card"], wraplength=420)
        self.status_lbl.pack(fill="x", padx=26, pady=(10, 0))
        self.render()

    def _on_toggle(self, value):
        if not self._actions_enabled:
            self.switch.set(not value)
            return
        self.app.toggle_snapshot_tasks(bool(value))

    def render(self):
        for box in (self.list_box, self.plan_box):
            for w in box.winfo_children():
                w.destroy()
        templates = list(self.app.cfg.get("snapshot_templates") or [])
        schedules = list(self.app.cfg.get("snapshot_schedules") or [])
        self.count_lbl.config(
            text="%d 模板 / %d 条定时恢复" % (len(templates), len(schedules)))
        self._render_templates(templates)
        self._render_schedules(schedules, templates)

    def _render_templates(self, templates):
        if not templates:
            Label(self.list_box, "还没有模板；点上面“抓取当前为新模板”。",
                  size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w", pady=4)
            return
        for i, t in enumerate(templates):
            row = tk.Frame(self.list_box, bg=UI["card"])
            row.pack(fill="x", pady=2)
            Button(row, "删除", lambda i=i: self.app.delete_snapshot_template(i),
                   kind="link", height=20, width=36, pad_bg=UI["card"],
                   font_size=8).pack(side="right")
            Button(row, "编辑", lambda i=i: self.app.edit_snapshot_template(i),
                   kind="link", height=20, width=36, pad_bg=UI["card"],
                   font_size=8).pack(side="right", padx=(0, 4))
            Button(row, "立即恢复", lambda i=i: self.app.apply_snapshot_now(i),
                   kind="link", height=20, width=64, pad_bg=UI["card"],
                   font_size=8).pack(side="right", padx=(0, 4))
            txt = tk.Frame(row, bg=UI["card"])
            txt.pack(side="left", fill="x", expand=True)
            Label(txt, t.get("name") or "布局模板", size=9,
                  bg=UI["card"]).pack(anchor="w")
            on = sum(1 for s in t.get("screens", []) if s.get("active"))
            Label(txt, "%d 块点亮 / %d 块记录" % (on, len(t.get("screens", []))),
                  size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w")

    def _render_schedules(self, schedules, templates):
        self._plan_status_lbls = {}
        if not schedules:
            Label(self.plan_box, "还没有定时恢复；点上面“新建定时恢复”选个模板和时间。",
                  size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w", pady=4)
            return
        names = {t.get("id"): (t.get("name") or "布局模板") for t in templates}
        for i, s in enumerate(schedules):
            row = tk.Frame(self.plan_box, bg=UI["card"])
            row.pack(fill="x", pady=2)
            Button(row, "删除", lambda i=i: self.app.delete_snapshot_schedule(i),
                   kind="link", height=20, width=36, pad_bg=UI["card"],
                   font_size=8).pack(side="right")
            Button(row, "编辑", lambda i=i: self.app.edit_snapshot_schedule(i),
                   kind="link", height=20, width=36, pad_bg=UI["card"],
                   font_size=8).pack(side="right", padx=(0, 4))
            Button(row, "立即执行", lambda i=i: self.app.apply_snapshot_schedule_now(i),
                   kind="link", height=20, width=64, pad_bg=UI["card"],
                   font_size=8).pack(side="right", padx=(0, 4))
            txt = tk.Frame(row, bg=UI["card"])
            txt.pack(side="left", fill="x", expand=True)
            Label(txt, "%s · %s" % (s.get("time", "--:--"),
                                    _days_text(s.get("days"))),
                  size=9, bg=UI["card"]).pack(anchor="w")
            Label(txt, "使用模板：%s" % names.get(s.get("template"), "（已丢失）"),
                  size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w")
            lbl = Label(txt, self._plan_status_text(s), size=8,
                        color=UI["text3"], bg=UI["card"], wraplength=380)
            lbl.pack(anchor="w")
            self._plan_status_lbls[s.get("id")] = lbl

    def _plan_status_text(self, sch):
        sid = sch.get("id")
        if sid in self._plan_texts:
            return self._plan_texts[sid]
        return "状态读取中…" if self._plan_loading else ""

    def set_plan_status_loading(self):
        """开始查询时先占位，别让上一轮的文字看起来像最新状态。"""
        self._plan_loading = True
        for lbl in (self._plan_status_lbls or {}).values():
            lbl.config(text="状态读取中…")

    def set_plan_status(self, texts):
        """回填每条计划的状态文字；`texts` 为 None = 查询失败。

        只改状态那一行，不整块重建 —— 重建会打断滚动位置和按钮状态。
        """
        self._plan_loading = False
        failed = texts is None
        self._plan_texts = {} if failed else dict(texts)
        for sid, lbl in (self._plan_status_lbls or {}).items():
            if failed:
                lbl.config(text="状态读取失败（保存一次或重开程序可重试）")
            else:
                lbl.config(text=self._plan_texts.get(
                    sid, "系统里没有这条任务（保存一次会重建）"))

    def set_actions_enabled(self, enabled):
        self._actions_enabled = bool(enabled)
        self.add_btn.set_enabled(enabled)
        self.add_plan_btn.set_enabled(enabled)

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
