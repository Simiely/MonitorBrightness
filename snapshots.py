# -*- coding: utf-8 -*-
"""快照任务：抓取当前显示器状态、按相对关系布局、执行快照。

数据只走语义字段：
  {anchor, active, level, primary, side(left/right), align(top/bottom), w, h}
不再要求用户填坐标；应用时按主屏 (0,0) 计算，写回 CCD source mode。
"""
import copy
from datetime import datetime

from core.config import save_config
from core.logging import dlog
from hw.ccd import (
    _ccd_api, _ccd_apply, _ccd_query_raw,
    _ccd_wait_state, ccd_probe_topology,
)
from hw.ccd_structs import _CCD_MODE_IDX_INVALID
from hw.ddc import get_brightness_many, set_brightness_many
from hw.geometry import _ccd_layout_by_anchor
from hw.topology import (
    topology_index_map, topology_indices_for_anchors, topology_off, topology_on,
)


def _active_rows(rows=None):
    rows = rows if rows is not None else ccd_probe_topology()
    return [r for r in rows
            if r.get("active") and r.get("connected") and not r.get("vdd")]


def _brightness_for(anchors):
    idx_map = topology_index_map(anchors)
    if not idx_map:
        return {}
    try:
        vals, _errs = get_brightness_many(list(idx_map.values()))
    except Exception:
        return {}
    return {a: vals.get(i) for a, i in idx_map.items()}


def capture_snapshot(name="当前布局"):
    """抓取当前物理屏的亮灭、亮度、主屏和位置，返回任务 dict 或 (None, err)。"""
    u32 = _ccd_api()
    raw = _ccd_query_raw(u32) if u32 is not None else None
    if raw is None:
        return None, "读不到当前显示器拓扑"
    paths, modes, pc, mc, rows = raw
    active = [r for r in rows
              if r.get("active") and r.get("connected") and not r.get("vdd")]
    if not active:
        return None, "当前没有活动的物理显示器"
    anchors = list(dict.fromkeys(r["anchor"] for r in active))
    layout = _ccd_layout_by_anchor(rows, paths, modes)
    bright = _brightness_for(anchors)
    prim = next((a for a in anchors if any(
        r["anchor"] == a and r.get("primary") for r in active)), anchors[0])
    pw = layout.get(prim, (0, 0, 1920, 1080))
    screens = []
    for a in anchors:
        x, y, w, h = layout.get(a, (0, 0, 0, 0))
        if a == prim:
            side, align = "right", "top"
        else:
            side = "left" if x + w / 2 < pw[0] + pw[2] / 2 else "right"
            align = ("top" if abs(y - pw[1]) <= abs((y + h) - (pw[1] + pw[3]))
                     else "bottom")
        # 读不到亮度（DDC 无响应 / KVM 切走）时记 50 这个中性值，**绝不能记 0**：
        # 到点执行会把这块屏真的写到 0 亮度，用户看到的是"屏幕瞎了"（走查 P-31）。
        lvl = bright.get(a)
        screens.append({
            "anchor": a, "label": next(
                (r.get("friendly") or r.get("gdi") or a for r in active
                 if r["anchor"] == a), a),
            "active": True, "level": 50 if lvl is None else int(lvl),
            "primary": a == prim, "side": side, "align": align,
            "w": int(w), "h": int(h),
        })
    # 断开但仍在的物理屏也列出来，用户可以在快照里把它设为点亮
    for r in rows:
        a = r.get("anchor")
        if not a or r.get("vdd") or not r.get("connected") or r.get("active"):
            continue
        if any(s["anchor"] == a for s in screens):
            continue
        screens.append({"anchor": a,
                        "label": r.get("friendly") or r.get("gdi") or a,
                        "active": False, "level": 50, "primary": False,
                        "side": "right", "align": "top", "w": 0, "h": 0})
    return {"name": name, "time": "22:00", "days": [],
            "screens": screens}, None


def _primary(screens):
    for s in screens:
        if s.get("active") and s.get("primary"):
            return s
    for s in screens:
        if s.get("active"):
            return s
    return None


def layout_positions(task):
    """按 primary + left/right + top/bottom 计算每块活动屏的绝对坐标。"""
    screens = [s for s in task.get("screens", []) if s.get("active")]
    prim = _primary(screens)
    if prim is None:
        return {}
    pw = max(1, int(prim.get("w") or 1920))
    ph = max(1, int(prim.get("h") or 1080))
    out = {prim["anchor"]: (0, 0, pw, ph)}
    left_edge, right_edge = 0, pw
    for s in screens:
        if s is prim:
            continue
        w = max(1, int(s.get("w") or 1920))
        h = max(1, int(s.get("h") or 1080))
        y = 0 if s.get("align", "top") == "top" else max(0, ph - h)
        if s.get("side", "right") == "left":
            x = left_edge - w
            left_edge = x
        else:
            x = right_edge
            right_edge += w
        out[s["anchor"]] = (x, y, w, h)
    return out


def _apply_positions(positions):
    u32 = _ccd_api()
    raw = _ccd_query_raw(u32) if u32 is not None else None
    if raw is None:
        return "读不到当前拓扑，位置未写入"
    paths, modes, pc, mc, rows = raw
    for r in rows:
        if not (r.get("active") and r.get("connected")):
            continue
        pos = positions.get(r.get("anchor"))
        if not pos:
            continue
        idx = int(paths[int(r["pathIndex"])].sourceInfo.modeInfoIdx)
        if idx == _CCD_MODE_IDX_INVALID:
            continue
        src = (idx >> 16) & 0xFFFF
        if src >= len(modes):
            continue
        sm = modes[src].sourceMode
        sm.position.x, sm.position.y = int(pos[0]), int(pos[1])
    rc = _ccd_apply(u32, paths, modes, pc, mc)
    if rc != 0:
        return "位置写回失败：SetDisplayConfig rc=%d" % rc
    if not _ccd_wait_state(list(positions), True):
        return "位置已写回，但 2 秒内没读到确认"
    return ""


def apply_snapshot_task(task, cfg):
    """执行快照任务；返回 (ok, errs)。"""
    screens = [s for s in task.get("screens", []) if s.get("anchor")]
    if not screens:
        return [], [(-1, "快照里没有显示器")]
    active = [s for s in screens if s.get("active")]
    if not active:
        return [], [(-1, "快照里没有点亮任何显示器")]
    positions = layout_positions(task)
    wanted = [s["anchor"] for s in active]
    rows = ccd_probe_topology()
    current = {r["anchor"] for r in rows
               if r.get("active") and r.get("connected") and not r.get("vdd")}
    extra = sorted(current - set(wanted))
    errs = []
    if extra:
        idxs = topology_indices_for_anchors(extra)
        _ok, e = topology_off(idxs, cfg)
        errs.extend(e)
    cfg2 = dict(cfg)
    cfg2["monitor_positions"] = {a: list(v) for a, v in positions.items()}
    _ok, e, _restored = topology_on(wanted, cfg2)
    errs.extend(e)
    perr = _apply_positions(positions)
    if perr:
        errs.append((-1, perr))
    for s in active:
        idxs = topology_indices_for_anchors([s["anchor"]])
        if not idxs:
            errs.append((-1, "%s 未接回，亮度未写" % s.get("label", s["anchor"])))
            continue
        _ok, e = set_brightness_many(idxs, int(s.get("level", 50)))
        errs.extend(e)
    dlog("snapshot.apply", name=task.get("name"), screens=len(screens),
         active=len(active), errs=errs)
    return ([] if errs else [s["anchor"] for s in active]), errs


def task_matches(task, now=None):
    now = now or datetime.now()
    if task.get("days") and now.isoweekday() not in task["days"]:
        return False
    return task.get("time") == now.strftime("%H:%M")


def find_due_task(tasks, now=None):
    for t in tasks or []:
        if task_matches(t, now):
            return t
    return None


def find_task_by_id(cfg, task_id):
    """按 id 找快照任务。计划任务 action 里带的就是这个 id（K-01/K-02 的解法）。"""
    tid = str(task_id or "").strip().lower()
    if not tid:
        return None
    for t in cfg.get("snapshot_tasks") or []:
        if str(t.get("id") or "").lower() == tid:
            return t
    return None


def apply_due_snapshot(cfg, task_id=None):
    """有 id 就按 id 认领（Windows 指定了跑哪条）；没 id 才退回按 HH:MM 匹配。

    没 id 的分支只服务 v2.05.0 遗留任务和手动 `--apply-snapshot-schedule`。
    """
    if task_id:
        task = find_task_by_id(cfg, task_id)
        if task is None:
            return None, "快照任务 %s 已不存在（可能被删了），本次不执行" % task_id
        return apply_snapshot_task(task, cfg)
    task = find_due_task(cfg.get("snapshot_tasks", []))
    if task is None:
        return None, "当前时间没有匹配的快照任务"
    return apply_snapshot_task(task, cfg)


def save_task(cfg, task, old_index=None):
    """保存/替换任务；返回 (ok, err)。"""
    tasks = [copy.deepcopy(t) for t in (cfg.get("snapshot_tasks") or [])]
    if old_index is not None and 0 <= old_index < len(tasks):
        tasks[old_index] = task
    else:
        tasks.append(task)
    cfg["snapshot_tasks"] = tasks
    return save_config(cfg)
