# -*- coding: utf-8 -*-
"""快照面板（v2.06）：上半是「布局模板」，下半是「定时恢复」。

模板 = 屏幕状态（可复用）；定时恢复 = 时间 + 星期 + 选一个模板。
以前一条任务同时绑定"布局 + 时间"，换个时间要重抓一次；现在一个模板可以挂多个时间。
"""
import tkinter as tk
from tkinter import ttk

from core.util import _safe_int
from ui.theme import UI
from ui.widgets import Button, Card, Label, SectionTitle, Switch, Tooltip


def _days_text(days):
    if not days:
        return "每天"
    return "周" + ",".join(str(d) for d in days)


class SnapshotPanel:
    def __init__(self, app, cfg, parent=None):
        self.app = app
        self.cfg = cfg
        parent = parent or app.body
        self._actions_enabled = True
        # v2.07.0：每条计划的真实执行状态由 app 层查 Windows 后回填文字，
        # 面板只负责显示（不在 ui 层导入任务查询，保持分层）。
        self._plan_texts = {}
        self._plan_loading = False
        self._plan_status_lbls = {}
        # 模板有效性：{模板 id: {"name","missing"}}，由 app 层只读校验后回填
        self._template_problems = {}
        SectionTitle(parent, "布局模板 + 定时恢复").pack(
            anchor="w", padx=26, pady=(14, 6))

        # ---- 布局模板 ----
        card = Card(parent)
        card.pack(fill="x", padx=14)
        self.inner = card.inner
        head = tk.Frame(self.inner, bg=UI["card"])
        head.pack(fill="x")
        self._build_restore_head(head, cfg)
        self.list_box = tk.Frame(self.inner, bg=UI["card"])
        self.list_box.pack(fill="x", pady=(8, 0))
        self.add_tpl_btn = Button(self.inner, "＋ 新建模板",
                                  self.app.new_snapshot_template, kind="link",
                                  height=26, pad_bg=UI["card"])
        self.add_tpl_btn.pack(anchor="w", pady=(6, 0))

        # ---- 定时恢复 ----
        SectionTitle(parent, "定时恢复").pack(anchor="w", padx=26, pady=(14, 6))
        plan = Card(parent)
        plan.pack(fill="x", padx=14)
        self.plan_inner = plan.inner
        # 「启用定时恢复」开关属于定时区域，不放模板卡（用户要求）。
        plan_head = tk.Frame(self.plan_inner, bg=UI["card"])
        plan_head.pack(fill="x")
        self.switch = Switch(plan_head, bool(cfg.get("enabled", False)),
                             self._on_toggle)
        self.switch.pack(side="left")
        Label(plan_head, "启用定时恢复", size=9,
              bg=UI["card"]).pack(side="left", padx=(8, 0))
        self.add_plan_btn = Button(plan_head, "＋ 新建定时恢复",
                                   self.app.new_snapshot_schedule, kind="link",
                                   height=26, pad_bg=UI["card"])
        self.add_plan_btn.pack(side="right")
        self.plan_box = tk.Frame(self.plan_inner, bg=UI["card"])
        self.plan_box.pack(fill="x", pady=(4, 0))

        self.status_lbl = Label(parent, "", size=8, color=UI["text3"],
                                bg=UI["card"], wraplength=420)
        self.status_lbl.pack(fill="x", padx=26, pady=(10, 0))
        self.render()

    def _build_restore_head(self, head, cfg):
        """右上角：模板下拉 + 秒数 + 「倒计时恢复」。从右往左 pack：
        恢复在最右（角上），依次向左是反馈位、秒数框、模板下拉。

        v2.16.8：标题行可用宽度实测只有 301px（窗口 801 宽，右栏就这么多），
        原来的 16 字下拉 + 左侧提示会整整溢出 77px，文字被裁。现在：
        下拉收窄到 10 字（名称左对齐、超长由控件裁切），秒数 4→3 位，
        再用**固定像素宽**的反馈位顶替原来的「秒」字 —— 平时显示「秒」，
        保存后显示「已保存✓」，切换文本不影响整行宽度。
        """
        self.restore_btn = Button(head, "倒计时恢复", self._do_restore,
                                  kind="primary", height=26, width=80)
        self.restore_btn.pack(side="right")
        self.save_box = tk.Frame(head, width=60, height=18, bg=UI["card"])
        self.save_box.pack_propagate(False)
        self.save_box.pack(side="right", padx=(0, 4))
        self.save_label = Label(self.save_box, "秒", size=8,
                                color=UI["text3"], bg=UI["card"])
        self.save_label.pack(side="right")
        self.sec_spin = ttk.Spinbox(head, from_=0, to=60, width=3,
                                    justify="center")
        # v2.16.6：秒数进配置，不再写死 3 秒（用户：改了重启就变回去）
        self.sec_spin.set(_safe_int(cfg.get("restore_seconds"), 3))
        self.sec_spin.pack(side="right", padx=(0, 4))
        # 打字走 KeyRelease；箭头走 Increment/Decrement；FocusOut 兜底。
        # 与设置页预设框同一套绑法（点 × 关窗时 FocusOut 不派发）。
        for seq in ("<<Increment>>", "<<Decrement>>", "<KeyRelease>",
                    "<Return>", "<FocusOut>"):
            self.sec_spin.bind(seq, self._save_sec)
        # ttk.Combobox 不支持 -anchor（那是 tk.Entry 的选项），默认就是左对齐；
        # 名称过长由控件自己裁切，get() 仍返回全名，render() 的选中项匹配不受影响。
        # v2.16.9：expand 吃掉标题行左侧那 34px 余量（实测），名称多露 1~2 个字，
        # 右侧那组控件仍贴右，切换反馈文本时宽度不变、不会抖。
        self.tpl_box = ttk.Combobox(head, state="readonly", width=10)
        self.tpl_box.pack(side="right", padx=(0, 6), fill="x", expand=True)
        self._save_hint_job = None

    def _save_sec(self, _event=None):
        """秒数改完立即落盘；清空重打途中不写（否则会先存个默认值）。"""
        text = self.sec_spin.get().strip()
        if not text:
            return
        sec = max(0, min(60, _safe_int(text, 3)))
        if sec == _safe_int(self.cfg.get("restore_seconds"), 3):
            return
        self.cfg["restore_seconds"] = sec     # 立刻生效，避免同一会话里读旧值
        self.app.apply_setting("restore_seconds", sec)
        self._flash_saved()

    def _flash_saved(self):
        """「已保存」提示：1.5 秒后回到「秒」；重复保存重置计时。"""
        if self._save_hint_job is not None:
            try:
                self.save_box.after_cancel(self._save_hint_job)
            except Exception:
                pass
        self.save_label.configure(text="已保存✓", fg=UI["green"])
        self._save_hint_job = self.save_box.after(1500, self._clear_saved)

    def _clear_saved(self):
        self._save_hint_job = None
        try:
            self.save_label.configure(text="秒", fg=UI["text3"])
        except Exception:
            pass

    def _on_toggle(self, value):
        if not self._actions_enabled:
            self.switch.set(not value)
            return
        self.app.toggle_snapshot_tasks(bool(value))

    def _do_restore(self):
        idx = self.tpl_box.current()
        if idx < 0:
            return
        self._save_sec()
        sec = _safe_int(self.sec_spin.get(), 3)
        self.app.restore_snapshot_with_countdown(idx, max(0, min(60, sec)))

    def render(self):
        for box in (self.list_box, self.plan_box):
            for w in box.winfo_children():
                w.destroy()
        templates = list(self.app.cfg.get("snapshot_templates") or [])
        schedules = list(self.app.cfg.get("snapshot_schedules") or [])
        names = [t.get("name") or "布局模板" for t in templates]
        current = self.tpl_box.get()
        self.tpl_box.configure(values=names)
        if names:
            self.tpl_box.current(names.index(current) if current in names else 0)
        else:
            self.tpl_box.set("")
        self._render_templates(templates)
        self._render_schedules(schedules, templates)

    def _render_templates(self, templates):
        if not templates:
            Label(self.list_box, "还没有布局模板。", size=8,
                  color=UI["text3"], bg=UI["card"]).pack(anchor="w", pady=4)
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
            Button(row, "执行", lambda i=i: self.app.apply_snapshot_now(i),
                   kind="link", height=20, width=40, pad_bg=UI["card"],
                   font_size=8).pack(side="right", padx=(0, 4))
            problem = self._template_problems.get(t.get("id"))
            if problem:
                bad = Label(row, "失效", size=8, color=UI["orange"],
                            bg=UI["card"])
                bad.pack(side="right", padx=(0, 6))
                Tooltip(bad, "当前拓扑缺少锚点：%s"
                        % "、".join(problem.get("missing") or []))
            txt = tk.Frame(row, bg=UI["card"])
            txt.pack(side="left", fill="x", expand=True)
            Label(txt, t.get("name") or "布局模板", size=9,
                  bg=UI["card"]).pack(anchor="w")
            on = sum(1 for s in t.get("screens", []) if s.get("active"))
            Label(txt, "%d 块点亮 / %d 块记录"
                  % (on, len(t.get("screens", []))),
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
            txt = tk.Frame(row, bg=UI["card"])
            txt.pack(side="left", fill="x", expand=True)
            Label(txt, "%s · %s" % (s.get("time", "--:--"),
                                    _days_text(s.get("days"))),
                  size=9, bg=UI["card"]).pack(anchor="w")
            Label(txt, "使用模板：%s" % names.get(s.get("template"), "（已丢失）"),
                  size=8, color=UI["text3"], bg=UI["card"]).pack(anchor="w")
            # 右栏窄（窗口 800px 时约 250px），超过一行要自动换行，别被裁掉
            lbl = Label(txt, self._plan_status_text(s), size=8,
                        color=UI["text3"], bg=UI["card"], wraplength=230)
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
                    sid, "未注册（保存一次或点开关会重建）"))

    # ---------- 模板有效性 ----------
    def set_template_health(self, problems):
        """回填模板有效性；None = 查询失败，保持现状（不弹窗）。"""
        if problems is None:
            return
        self._template_problems = {
            p.get("id"): p for p in problems if p.get("id")}
        self.render()

    def set_actions_enabled(self, enabled):
        self._actions_enabled = bool(enabled)
        self.restore_btn.set_enabled(enabled)
        self.tpl_box.configure(state="readonly" if enabled else "disabled")
        self.sec_spin.configure(state="normal" if enabled else "disabled")
        self.add_tpl_btn.set_enabled(enabled)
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
