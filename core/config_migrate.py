# -*- coding: utf-8 -*-
"""旧版本配置迁移（P2 从 core/config.py 拆出，函数体逐字搬移）。

只做纯数据变换：输入原始 dict / 规整后的 cfg，返回迁移后的结果，不碰磁盘、
不改全局状态。由 core.config_store.load_config 按固定顺序调用。
"""
import json
import uuid

from core.util import stable_anchor


def screens_key(screens):
    """把屏幕构成压成可比较的串：迁移时用它合并“完全一样”的布局。"""
    rows = sorted(
        (str(s.get("anchor") or ""), 1 if s.get("active") else 0,
         int(s.get("level") or 0), 1 if s.get("primary") else 0,
         str(s.get("side") or ""), str(s.get("align") or ""),
         int(s.get("w") or 0), int(s.get("h") or 0), int(s.get("hz") or 0),
         1 if s.get("vdd") else 0)
        for s in screens)
    return json.dumps(rows, ensure_ascii=False)


def migrate_snapshot_tasks(raw):
    """v10 → v11：一条旧任务 → 一个计划 + 一个模板；屏幕构成相同的合并模板。

    计划沿用旧任务的 id，所以 Windows 任务名与 `--apply-snapshot-schedule <id>`
    参数都不断裂；模板另发 id。旧键不从 raw 里删，只是不再写回（SETTINGS 里没有它）。
    """
    tasks = raw.get("snapshot_tasks")
    if not isinstance(tasks, (list, tuple)) or not tasks:
        return raw
    if raw.get("snapshot_templates") or raw.get("snapshot_schedules"):
        return raw                      # 已迁移过：绝不覆盖用户后来的编辑
    templates, by_key, schedules = [], {}, []
    for item in tasks[:64]:
        if not isinstance(item, dict):
            continue
        screens = [s for s in (item.get("screens") or []) if isinstance(s, dict)]
        if not screens:
            continue
        key = screens_key(screens)
        tpl = by_key.get(key)
        if tpl is None:
            tpl = {"id": uuid.uuid4().hex[:8],
                   "name": str(item.get("name") or "布局模板")[:40],
                   "screens": screens}
            by_key[key] = tpl
            templates.append(tpl)
        schedules.append({"id": item.get("id") or uuid.uuid4().hex[:8],
                          "template": tpl["id"],
                          "time": item.get("time") or "22:00",
                          "days": item.get("days") or []})
    if not templates:
        return raw
    return dict(raw, snapshot_templates=templates, snapshot_schedules=schedules)


def migrate_legacy_keys(raw):
    """老版本键名迁移：v2→v3（day/night 四键→slots）、v1→v2（monitor→monitors）。

    v2.04 起旧熄灭方式键不再迁移，也不写回；它们不在 SETTING_BY_KEY 里，
    加载时会被自动丢弃。
    """
    if "slots" not in raw and "day_time" in raw:
        raw = dict(raw, slots=[
            {"time": raw.get("day_time", "09:00"),
             "level": raw.get("day_level", 80)},
            {"time": raw.get("night_time", "20:00"),
             "level": raw.get("night_level", 30)}])
    if "monitors" not in raw and "monitor" in raw:
        raw = dict(raw, monitors=[raw["monitor"]])
    return raw


def migrate_raw(raw):
    """加载前的整份迁移入口（顺序与旧 load_config 一致）。"""
    raw = migrate_snapshot_tasks(raw)
    return migrate_legacy_keys(raw)


def migrate_anchor_luid(cfg):
    """v2.11.1：锚点去掉 adapter LUID 前缀。

    LUID 是会话级的，登录/驱动重启后会变；旧配置/旧模板在这里一次性归一化，
    否则执行会报“锚点不存在”。
    """
    cfg["monitor_anchors"] = [stable_anchor(a)
                              for a in (cfg.get("monitor_anchors") or [])]
    cfg["monitor_positions"] = {
        stable_anchor(k): v
        for k, v in (cfg.get("monitor_positions") or {}).items()}
    for tpl in cfg.get("snapshot_templates") or []:
        for s in tpl.get("screens") or []:
            s["anchor"] = stable_anchor(s.get("anchor"))
    return cfg


def prune_snapshot_schedules(cfg):
    """丢掉引用了不存在模板的计划（手改配置/迁移残缺），避免注册空任务。"""
    tpl_ids = {x["id"] for x in cfg.get("snapshot_templates") or []}
    return [s for s in (cfg.get("snapshot_schedules") or [])
            if s.get("template") in tpl_ids]


__all__ = [
    "screens_key", "migrate_snapshot_tasks", "migrate_legacy_keys",
    "migrate_raw", "migrate_anchor_luid", "prune_snapshot_schedules",
]
