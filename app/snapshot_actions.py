# -*- coding: utf-8 -*-
"""快照任务的界面动作：抓取、编辑、保存、立即执行、启用/清理。"""
from core.config import save_config
from core.logging import _write_event_log, dlog
from snapshot_schedule import (
    ensure_snapshot_tasks, task_status_text,
)
from snapshots import (
    apply_snapshot_task, capture_snapshot,
)


class _SnapshotActions:
    def _snapshot_list(self):
        return list(self.cfg.get("snapshot_tasks") or [])

    def new_snapshot_task(self):
        task, err = capture_snapshot()
        if err:
            self.msg.showerror("抓取失败", err)
            return
        self._open_snapshot_editor(task, None)

    def edit_snapshot_task(self, index):
        tasks = self._snapshot_list()
        if not (0 <= index < len(tasks)):
            return
        self._open_snapshot_editor(dict(tasks[index]), index)

    def _open_snapshot_editor(self, task, index):
        # 虚拟屏的分辨率清单由 hw 层枚举、这里注入（ui 层不许 import hw）。
        # 拿不到（设备名缺失/驱动不报模式）就传空表，编辑器会显示"无可用模式"。
        from hw.display_mode import list_modes
        from ui.snapshot_editor import SnapshotEditor
        modes = {s["anchor"]: list_modes(s.get("dev"))
                 for s in (task.get("screens") or [])
                 if s.get("anchor") and s.get("vdd") and s.get("dev")}
        self._editor = SnapshotEditor(
            self, task,
            lambda t, i=index: self.save_snapshot_task(t, i), modes)

    def save_snapshot_task(self, task, index=None):
        tasks = self._snapshot_list()
        if index is not None and 0 <= index < len(tasks):
            tasks[index] = task
        else:
            tasks.append(task)
        self.cfg["snapshot_tasks"] = tasks
        ok, msg = save_config(self.cfg)
        if not ok:
            self.msg.showerror("保存快照失败", msg)
            return
        dlog("snapshot.save", name=task.get("name"), index=index)
        self.sch_panel.render()
        self._register_snapshot_async()

    def delete_snapshot_task(self, index):
        tasks = self._snapshot_list()
        if not (0 <= index < len(tasks)):
            return
        if not self.msg.askyesno("删除快照", "删除「%s」？" % tasks[index].get("name")):
            return
        tasks.pop(index)
        self.cfg["snapshot_tasks"] = tasks
        ok, msg = save_config(self.cfg)
        if not ok:
            self.msg.showerror("保存失败", msg)
            return
        self.sch_panel.render()
        self._register_snapshot_async()

    def apply_snapshot_now(self, index):
        tasks = self._snapshot_list()
        if not (0 <= index < len(tasks)):
            return
        task = tasks[index]
        self.status_var.set("正在执行快照「%s」…" % task.get("name"))
        self.run_bg(lambda: apply_snapshot_task(task, self.cfg),
                    self._finish_apply_snapshot, busy=True)

    def _finish_apply_snapshot(self, result):
        if isinstance(result, Exception):
            self.msg.showerror("快照执行失败", str(result))
            return
        _ok, errs = result
        if errs:
            detail = "\n".join(str(e[1]) for e in errs)
            self.msg.showwarning("快照部分失败", detail)
            self.status_var.set("快照执行完成，但有失败项")
        else:
            self.status_var.set("快照已执行")
        self.probe_screens()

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
        self._register_snapshot_async(revert_to=prev if on else None)

    def _register_snapshot_async(self, revert_to=None):
        self.status_var.set("正在写入快照任务…")
        self.run_bg(lambda: ensure_snapshot_tasks(self.cfg),
                    lambda r: self._finish_snapshot_register(r, revert_to), busy=True)

    def _finish_snapshot_register(self, result, revert_to=None):
        if isinstance(result, Exception):
            self.status_var.set("快照任务写入失败：%s" % result)
            self._revert_enabled(revert_to)
            return
        ok, out = result
        if not ok:
            self.status_var.set("快照任务写入失败：%s" % (out or "").strip()[-120:])
            self.msg.showerror("快照任务写入失败", out or "未知错误")
            self._revert_enabled(revert_to)
            return
        self.sch_panel.set_task_status(task_status_text(self.cfg))
        self.status_var.set("快照任务已更新")
        _write_event_log("快照任务已更新：%s" % task_status_text(self.cfg))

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

    def _start_snapshot_auto_checks(self):
        """启动对齐：注销旧任务，并重建快照任务。"""
        if getattr(self, "_snapshot_checked", False):
            return
        self._snapshot_checked = True

        def job():
            return ensure_snapshot_tasks(self.cfg)

        self.run_bg(job, self._finish_snapshot_autocheck)

    def _finish_snapshot_autocheck(self, result):
        """启动自检的回调：**不弹窗**，只写状态栏 + 事件日志（走查 P-32）。

        开机自愈失败在任务计划程序被组策略/安全软件拒绝的机器上是常态
        （见 docs/问题记录/catchup-task-register-denied.md），每次开机弹一个
        模态框会直接糊脸；用户要排障时看状态栏和 events.log 就够。
        """
        if isinstance(result, Exception):
            detail = "%s: %s" % (type(result).__name__, result)
            self.status_var.set("快照任务自检失败：%s" % detail)
            _write_event_log("快照任务自检失败：%s" % detail)
            return
        ok, out = result
        if not ok:
            detail = (out or "").strip()[-160:] or "未知原因"
            self.status_var.set("快照任务自检失败：%s" % detail)
            _write_event_log("快照任务自检失败：%s" % detail)
            return
        text = task_status_text(self.cfg)
        self.sch_panel.set_task_status(text)
        self.status_var.set(text)
