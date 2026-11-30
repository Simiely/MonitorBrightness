# -*- coding: utf-8 -*-
"""快照任务的界面动作：抓取、编辑、保存、立即执行、启用/清理。"""
from core.config import save_config
from core.logging import _write_event_log, dlog
from snapshot_schedule import (
    ensure_snapshot_tasks, task_status_text, unregister_snapshot_tasks,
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
        from ui.sheets import SnapshotEditor
        self._editor = SnapshotEditor(
            self, task,
            lambda t, i=index: self.save_snapshot_task(t, i))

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
        self.cfg["enabled"] = bool(on)
        ok, msg = save_config(self.cfg)
        if not ok:
            self.cfg["enabled"] = not bool(on)
            self.msg.showerror("保存失败", msg)
            self.sch_panel.set_enabled_flag(not bool(on))
            return
        self._register_snapshot_async()

    def _register_snapshot_async(self):
        self.status_var.set("正在写入快照任务…")
        self.run_bg(lambda: ensure_snapshot_tasks(self.cfg),
                    self._finish_snapshot_register, busy=True)

    def _finish_snapshot_register(self, result):
        if isinstance(result, Exception):
            self.status_var.set("快照任务写入失败：%s" % result)
            return
        ok, out = result
        if not ok:
            self.status_var.set("快照任务写入失败：%s" % (out or "").strip()[-120:])
            self.msg.showerror("快照任务写入失败", out or "未知错误")
            return
        self.sch_panel.set_task_status(task_status_text(self.cfg))
        self.status_var.set("快照任务已更新")
        _write_event_log("快照任务已更新：%s" % task_status_text(self.cfg))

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
            if not self.cfg.get("snapshot_tasks"):
                return unregister_snapshot_tasks()
            return ensure_snapshot_tasks(self.cfg, force=True)

        self.run_bg(job, self._finish_snapshot_register)
