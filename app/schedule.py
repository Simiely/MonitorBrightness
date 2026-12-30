# -*- coding: utf-8 -*-
"""定时入口（旧「每日定时」面板已移除）。

只保留托盘菜单用到的快照任务总开关；时间段编辑、任务重建等 UI 已删。
`schedule.py` 本身仍被快照任务注册与 CLI `--apply-schedule` /
`--ensure-schedule` 复用，不在本次清理范围内。
"""
from app.controller import Controller


class ScheduleActions(Controller):
    """托盘入口：切换快照任务总开关。"""

    def _tray_toggle_schedule(self):
        self.toggle_snapshot_tasks(not self.cfg.get("enabled"))
