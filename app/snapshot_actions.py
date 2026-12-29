# -*- coding: utf-8 -*-
"""快照的界面动作：模板（布局）与计划（时间）分开管理。

v2.06 起的数据模型：
  - `snapshot_templates`：一组屏幕状态，可被任意多个计划复用；
  - `snapshot_schedules`：时间 + 星期 + 引用哪个模板。
抓取只产生模板；计划在弹窗里选模板 + 填时间。删模板时若还有计划引用，拒绝删除。
"""
import copy
import uuid

from app.controller import Controller
from core.config import save_config
from core.logging import write_event_log, dlog
from snapshot_schedule import (
    SYNC_SKIP_PREFIX, apply_snapshot_tasks, describe_status, parse_pruned,
    query_task_status_map, sync_snapshot_tasks, task_status_text,
)
from snapshots import (
    apply_snapshot_task, capture_snapshot, save_schedule, save_template,
    template_problems,
)


class SnapshotActions(Controller):
    # ---------- 读取 ----------
    def _templates(self):
        return list(self.cfg.get("snapshot_templates") or [])

    def _schedules(self):
        return list(self.cfg.get("snapshot_schedules") or [])

    def _template_name(self, template_id):
        for t in self._templates():
            if t.get("id") == template_id:
                return t.get("name") or "布局模板"
        return "布局模板"

    # ---------- 模板 ----------
    def new_snapshot_template(self):
        """抓取当前布局并打开模板编辑器（保存后才进列表）。"""
        tpl, err = capture_snapshot(name="布局模板")
        if err:
            self.msg.showerror("抓取失败", err)
            return
        self._open_template_editor(tpl, None)

    def edit_snapshot_template(self, index):
        rows = self._templates()
        if not (0 <= index < len(rows)):
            return
        self._open_template_editor(dict(rows[index]), index)

    def _open_template_editor(self, tpl, index):
        """打开模板编辑器：按稳定锚点重新解析设备名和可用模式。

        模板里的 `dev` 是抓取时的快照；VDD/物理屏重启后 `DISPLAYn` 会换号，
        直接用旧名会枚举不到模式（v2.14.0 修复）。这里用深拷贝，取消编辑
        不会改动内存里的配置；保存时才把新设备名写回去。
        """
        from hw.ccd import ccd_probe_topology
        from hw.display_mode import current_mode, list_modes
        from ui.snapshot_editor import TemplateEditor
        tpl = copy.deepcopy(tpl)
        by_anchor = {r.get("anchor"): r for r in ccd_probe_topology()
                     if r.get("anchor")}
        modes, live = {}, {}
        for s in tpl.get("screens") or []:
            anchor = s.get("anchor")
            row = by_anchor.get(anchor) or {}
            dev = row.get("gdi") or s.get("dev") or ""
            if row.get("gdi"):
                s["dev"] = row["gdi"]           # 旧模板自愈
            if row.get("friendly"):
                s["label"] = row["friendly"]
            if not anchor:
                continue
            if dev:
                # 熄灭的屏也能枚举模式：模板要能编辑，而不是看当前亮没亮
                modes[anchor] = list_modes(dev)
            live[anchor] = {"mode": current_mode(dev) if dev else None,
                            "active": bool(row.get("active")),
                            "present": bool(row)}
        self._editor = TemplateEditor(
            self, tpl,
            lambda t, i=index: self.save_snapshot_template(t, i), modes, live)

    def save_snapshot_template(self, tpl, index=None):
        tpl = dict(tpl)
        tpl["id"] = tpl.get("id") or uuid.uuid4().hex[:8]
        ok, msg = save_template(self.cfg, tpl, index)
        if not ok:
            self.msg.showerror("保存模板失败", msg)
            return
        dlog("snapshot.template.save", name=tpl.get("name"), index=index)
        self.sch_panel.render()
        self.refresh_template_health()
        # 模板改了，引用它的计划要重新注册（描述/内容都取自模板）
        self._register_snapshot_async()

    def delete_snapshot_template(self, index):
        rows = self._templates()
        if not (0 <= index < len(rows)):
            return
        tpl = rows[index]
        used = [s for s in self._schedules() if s.get("template") == tpl.get("id")]
        if used:
            times = "、".join(str(s.get("time")) for s in used)
            self.msg.showwarning(
                "模板正在被使用",
                "「%s」还被 %d 个计划引用（%s）。\n\n"
                "请先把这些计划改成别的模板，或删掉这些计划，再删模板。"
                % (tpl.get("name"), len(used), times))
            return
        if not self.msg.askyesno("删除模板", "删除「%s」？" % tpl.get("name")):
            return
        rows.pop(index)
        self.cfg["snapshot_templates"] = rows
        ok, msg = save_config(self.cfg)
        if not ok:
            self.msg.showerror("保存失败", msg)
            return
        self.sch_panel.render()
        self.refresh_template_health()
        self._register_snapshot_async()

    # ---------- 恢复（选模板 + 倒计时） ----------
    def restore_snapshot_with_countdown(self, index, seconds):
        self._cancel_restore_countdown()
        if not (0 <= index < len(self._templates())):
            return
        if seconds <= 0:
            self.apply_snapshot_now(index)
            return
        self._restore_index = int(index)
        self._restore_left = int(seconds)
        self.status_var.set("%d 秒后恢复布局…" % self._restore_left)
        self._restore_after = self.root.after(
            1000, self._tick_restore_countdown)

    def _tick_restore_countdown(self):
        self._restore_left -= 1
        if self._restore_left > 0:
            self.status_var.set("%d 秒后恢复布局…" % self._restore_left)
            self._restore_after = self.root.after(
                1000, self._tick_restore_countdown)
            return
        index = self._restore_index
        self._cancel_restore_countdown()
        self.apply_snapshot_now(index)

    def _cancel_restore_countdown(self):
        after = getattr(self, "_restore_after", None)
        if after is not None:
            try:
                self.root.after_cancel(after)
            except Exception:
                pass
        self._restore_after = None
        self._restore_index = None
        self._restore_left = 0

    def apply_snapshot_now(self, index):
        rows = self._templates()
        if not (0 <= index < len(rows)):
            return
        tpl = rows[index]
        self.status_var.set("正在执行布局「%s」…" % tpl.get("name"))
        self.run_bg(lambda: apply_snapshot_task(tpl, self.cfg),
                    self._finish_apply_snapshot, busy=True)

    def _finish_apply_snapshot(self, result):
        if isinstance(result, Exception):
            self.msg.showerror("执行失败", str(result))
            return
        _ok, errs = result
        if errs:
            detail = "\n".join(str(e[1]) for e in errs)
            self.msg.showwarning("执行部分失败", detail)
            self.status_var.set("布局执行完成，但有失败项")
        else:
            self.status_var.set("布局已执行")
        self.probe_screens()

    # ---------- 计划 ----------
    def new_snapshot_schedule(self):
        if not self._templates():
            self.msg.showwarning("还没有布局模板",
                                 "先点「＋ 新建模板」抓一份当前布局，再建定时恢复。")
            return
        tpl = self._templates()[0]
        self._open_schedule_editor({"template": tpl.get("id"),
                                    "time": "22:00", "days": []}, None)

    def edit_snapshot_schedule(self, index):
        rows = self._schedules()
        if not (0 <= index < len(rows)):
            return
        self._open_schedule_editor(dict(rows[index]), index)

    def _open_schedule_editor(self, sch, index):
        from ui.snapshot_editor import ScheduleEditor
        self._editor = ScheduleEditor(
            self, sch, self._templates(),
            lambda s, i=index: self.save_snapshot_schedule(s, i))

    def save_snapshot_schedule(self, sch, index=None):
        sch = dict(sch)
        sch["id"] = sch.get("id") or uuid.uuid4().hex[:8]
        ok, msg = save_schedule(self.cfg, sch, index)
        if not ok:
            self.msg.showerror("保存计划失败", msg)
            return
        dlog("snapshot.schedule.save", time=sch.get("time"), index=index)
        self.sch_panel.render()
        self._register_snapshot_async()

    def delete_snapshot_schedule(self, index):
        rows = self._schedules()
        if not (0 <= index < len(rows)):
            return
        sch = rows[index]
        if not self.msg.askyesno(
                "删除计划", "删除 %s 的计划（模板「%s」）？"
                % (sch.get("time"), self._template_name(sch.get("template")))):
            return
        rows.pop(index)
        self.cfg["snapshot_schedules"] = rows
        ok, msg = save_config(self.cfg)
        if not ok:
            self.msg.showerror("保存失败", msg)
            return
        self.sch_panel.render()
        # 删掉最后一条计划时允许走“清空本安装任务”，避免 Windows 里留孤儿任务。
        # 还有剩余计划时 apply_snapshot_tasks 会正常重注册，不会误删。
        self._register_snapshot_async(allow_disable=True)

    # ---------- 开关 / 注册 / 自检 ----------
    def toggle_snapshot_tasks(self, on):
        """启用开关：先落配置再注册；注册失败必须把开关**回滚**（走查 P-34）。

        原来只弹一句错误、开关仍停在"开"，配置也写着 enabled=true ——
        界面说已启用、Windows 里没有任务，到点什么都不发生，用户无从判断。
        """
        on = bool(on)
        prev = bool(self.cfg.get("enabled"))
        self.cfg["enabled"] = on
        ok, msg = save_config(self.cfg)
        if not ok:
            self.cfg["enabled"] = prev
            self.msg.showerror("保存失败", msg)
            self.sch_panel.set_enabled_flag(prev)
            return
        # 只有"开"失败才回滚；"关"失败说明只是旧任务没清掉，意图仍然是关。
        # allow_disable：只有用户真的动了开关，才允许走"清空本安装任务"这一支。
        self._register_snapshot_async(revert_to=prev if on else None,
                                      allow_disable=not on)

    def _register_snapshot_async(self, revert_to=None, allow_disable=False):
        self.status_var.set("正在写入计划任务…")
        self.run_bg(lambda: apply_snapshot_tasks(self.cfg, allow_disable=allow_disable),
                    lambda r: self._finish_snapshot_register(r, revert_to), busy=True)

    def _finish_snapshot_register(self, result, revert_to=None):
        if isinstance(result, Exception):
            detail = "%s: %s" % (type(result).__name__, result)
            self.status_var.set("计划任务写入失败：%s" % detail)
            # v2.07.0：失败必须留痕。之前这里只改状态栏 + 弹窗 + 回滚，
            # events.log 一个字都没有，事后再查根本不知道发生过什么。
            write_event_log("计划任务写入失败：%s" % detail)
            self._revert_enabled(revert_to)
            return
        ok, out = result
        if not ok:
            detail = (out or "").strip()[-160:] or "未知原因"
            self.status_var.set("计划任务写入失败：%s" % detail)
            self.msg.showerror("计划任务写入失败", out or "未知错误")
            write_event_log("计划任务写入失败：%s" % detail)
            self._revert_enabled(revert_to)
            return
        self.sch_panel.set_task_status(task_status_text(self.cfg))
        self.status_var.set("计划任务已更新")
        write_event_log("计划任务已更新：%s" % task_status_text(self.cfg))
        # v2.08.2：删了哪些任务必须留痕。以前只记一句"已更新"，事故后翻日志
        # 根本看不出"是谁把 5 条任务删掉的"。
        self._log_pruned(out)
        self.refresh_snapshot_task_status()

    def _log_pruned(self, out):
        """把脚本回传的 `PRUNED=<任务名>` 写进 events.log；返回被删条数。"""
        pruned = parse_pruned(out)
        if not pruned:
            return 0
        write_event_log("计划任务已回收 %d 条（本安装创建、配置里已无）：%s"
                         % (len(pruned), "、".join(pruned)))
        return len(pruned)

    def refresh_snapshot_task_status(self, allow_reconcile=True):
        """后台读每条计划的真实状态（谁的 LastRunTime/结果码/下次时间）。

        名字必须和 `ScheduleActions.refresh_task_status`（每日亮度定时）区分开：
        App 的 MRO 里 ScheduleActions 在前，同名方法会把这里整个覆盖掉，
        快照计划的状态行就永远不刷新（v2.11.0 实测）。

        只读查询，2~3 秒，不占界面；`busy=False` 免得每次刷新把按钮全灰一遍。
        查询失败（权限/服务异常）时传 None 给面板，界面显示"读取失败"而不是
        假装"系统里没有任务"。

        v2.07.1：顺手对账（`allow_reconcile`）。查到状态后如果发现"配置里有、
        系统里没有"或"系统里多出来"，才真正重写任务一次；两者一致就什么都不做 ——
        每次刷新都全量重建既慢，又可能撞上正在运行的那条任务。
        """
        if getattr(self, "_task_status_busy", False):
            return
        self._task_status_busy = True
        try:
            self.sch_panel.set_plan_status_loading()
        except Exception:
            pass
        self.run_bg(query_task_status_map,
                    lambda r: self._finish_task_status(r, allow_reconcile))

    def _finish_task_status(self, result, allow_reconcile=True):
        self._task_status_busy = False
        self._plan_status_ok = result is not None and not isinstance(result, Exception)
        if result is None or isinstance(result, Exception):
            try:
                self.sch_panel.set_plan_status(None)
            except Exception:
                pass
            return
        # 配置里有、Windows 里没有的计划也要给一句话，别留空白
        texts = {}
        for sch in self._schedules():
            sid = sch.get("id")
            if sid:
                texts[sid] = describe_status(result.get(sid))
        try:
            self.sch_panel.set_plan_status(texts)
        except Exception:
            pass
        if allow_reconcile:
            self._maybe_reconcile(result)

    def _reconcile_gap(self, status_map):
        """配置期望的任务 id 集合 vs 系统里真实存在的集合。

        返回 (缺失, 多余)；两者都空 = 已对齐，不需要动系统。
        未启用时返回空集对：关闭状态本来就不维护快照任务，"系统里有"不等于
        "该删"——以前这里返回"全部都是多余"，一次刷新就能把任务删空（D2）。
        """
        if not self.cfg.get("enabled"):
            return set(), set()
        actual = set(status_map or {})
        expected = {s.get("id") for s in self._schedules() if s.get("id")}
        return expected - actual, actual - expected

    def _maybe_reconcile(self, status_map):
        """刷新即对账：**只补不缺，多余的只报告不删**（v2.08.2）。

        以前这里调 `ensure_snapshot_tasks`，它在"未启用 / 没有计划"时的规则是
        "系统里全部算多余 → 注销"，于是启动自检和一次状态刷新都能删空任务。
        现在写操作只走 `sync_snapshot_tasks`（只注册）；多余的留给显式路径
        （删计划 / 关开关 / 每日对账）去做归属受限回收。
        """
        if getattr(self, "_reconcile_busy", False):
            return
        if getattr(self, "_autocheck_busy", False):
            return                       # 启动自检还在跑，别和它同时 Set
        # 启动自检（`_start_snapshot_auto_checks`）本来就会全量对齐；它还没跑之前
        # 这里不要动，否则两路会同时对同一批任务做 Set，出现无谓的并发写入。
        if not getattr(self, "_snapshot_checked", False):
            return
        if not self.cfg.get("enabled"):
            return                       # 关闭状态不维护、也不清理（清理是显式动作）
        missing, orphans = self._reconcile_gap(status_map)
        if not missing and not orphans:
            return                       # 已对齐：一个写操作都不做
        if orphans:
            # 只报告。这里删等于"刷新一下就替用户做了决定"，正是事故的成因。
            names = "、".join(sorted(orphans))
            write_event_log("计划任务与配置不一致：多出 %d 条（未删除）：%s"
                             % (len(orphans), names))
            self.status_var.set("检测到 %d 条配置里没有的任务（未删除）"
                                % len(orphans))
        if not missing:
            return
        self._reconcile_busy = True
        self.status_var.set("计划任务与配置不一致（缺 %d 条），正在自动对齐…"
                            % len(missing))
        self.run_bg(lambda: sync_snapshot_tasks(self.cfg),
                    self._finish_auto_reconcile)

    def _finish_auto_reconcile(self, result):
        self._reconcile_busy = False
        if isinstance(result, Exception):
            detail = "%s: %s" % (type(result).__name__, result)
            self.status_var.set("自动对齐失败：%s" % detail)
            write_event_log("计划任务自动对齐失败：%s" % detail)
            return
        ok, out = result
        if not ok:
            detail = (out or "").strip()[-160:] or "未知原因"
            self.status_var.set("自动对齐失败：%s" % detail)
            write_event_log("计划任务自动对齐失败：%s" % detail)
            return
        write_event_log("计划任务已自动对齐：%s" % task_status_text(self.cfg))
        self.status_var.set("计划任务已自动对齐")
        # 再读一次状态给界面看；这次不再触发对账，避免来回循环
        self.refresh_snapshot_task_status(allow_reconcile=False)

    def _revert_enabled(self, revert_to):
        """注册失败时把开关恢复到操作前的状态，别让界面撒谎。"""
        if revert_to is None:
            return
        self.cfg["enabled"] = bool(revert_to)
        save_config(self.cfg)
        self.sch_panel.set_enabled_flag(bool(revert_to))

    def refresh_snapshot_status(self):
        try:
            self.sch_panel.set_task_status(task_status_text(self.cfg))
        except Exception:
            pass
        # 汇总那句是配置算出来的；每条计划的真实执行状态得问 Windows（后台）
        self.refresh_snapshot_task_status()

    # ---------- 模板有效性（只读） ----------
    def refresh_template_health(self):
        """校验模板锚点是否还在当前拓扑；结果回填面板，不弹窗。"""
        if getattr(self, "_health_busy", False):
            return
        self._health_busy = True
        self.run_bg(lambda: template_problems(self._templates()),
                    self._finish_template_health)

    def _finish_template_health(self, result):
        self._health_busy = False
        if isinstance(result, Exception):
            write_event_log("模板有效性检查失败：%s: %s"
                             % (type(result).__name__, result))
            return
        try:
            self.sch_panel.set_template_health(result)
        except Exception:
            pass

    def _start_snapshot_auto_checks(self):
        """启动对齐：只补不缺，**绝不注销**（v2.08.1）。

        以前这里也走 `ensure_snapshot_tasks`，而它的规则是"未启用/没计划 → 注销
        全部"。后果：同一台机器上任意一份空配置的便携拷贝一启动，就把别的安装
        注册的任务全删了（用户实测：exe 单独复制到 `D:\\Tool\\` 双击后，任务
        计划程序里 5 条计划全没了，配置却完好）。启动不是意图表达，没计划就
        什么都不做；注销只走显式动作。
        """
        if getattr(self, "_snapshot_checked", False):
            return
        self._snapshot_checked = True
        self._autocheck_busy = True

        def job():
            return sync_snapshot_tasks(self.cfg)

        self.run_bg(job, self._finish_snapshot_autocheck)

    def _finish_snapshot_autocheck(self, result):
        """启动自检的回调：**不弹窗**，只写状态栏 + 事件日志（走查 P-32）。

        开机自愈失败在任务计划程序被组策略/安全软件拒绝的机器上是常态
        （见 docs/问题记录/catchup-task-register-denied.md），每次开机弹一个
        模态框会直接糊脸；用户要排障时看状态栏和 events.log 就够。
        """
        # 模板有效性是只读检查，与任务对齐结果无关，先跑（不弹窗）。
        self._autocheck_busy = False
        self.refresh_template_health()
        if isinstance(result, Exception):
            detail = "%s: %s" % (type(result).__name__, result)
            self.status_var.set("计划任务自检失败：%s" % detail)
            write_event_log("计划任务自检失败：%s" % detail)
            return
        ok, out = result
        if not ok:
            detail = (out or "").strip()[-160:] or "未知原因"
            self.status_var.set("计划任务自检失败：%s" % detail)
            write_event_log("计划任务自检失败：%s" % detail)
            return
        text = task_status_text(self.cfg)
        self.sch_panel.set_task_status(text)
        self.status_var.set(text)
        # v2.08.2：成功也留一行。事故当天要回答的第一个问题是"启动时到底动了
        # 什么"，没有成功日志就只能靠猜（当时确实查不出来）。
        skipped = str(out or "").startswith(SYNC_SKIP_PREFIX)
        if skipped:
            write_event_log("启动自检：%s" % str(out)[len(SYNC_SKIP_PREFIX):])
        else:
            write_event_log("启动自检：%s" % text)
        # 零写入且初始状态查询已经成功 → 不必再起一次 PowerShell。
        # 如果初始查询还在跑/失败了，仍然刷新（busy 守卫会避免并发）。
        if skipped and getattr(self, "_plan_status_ok", False):
            return
        self.refresh_snapshot_task_status()
