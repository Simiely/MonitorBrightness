# -*- coding: utf-8 -*-
"""快照任务：抓取当前显示器状态、按相对关系布局、执行快照。

数据只走语义字段：
  {anchor, active, level, primary, side(left/right), align(top/bottom), w, h}
不再要求用户填坐标；应用时按主屏 (0,0) 计算，写回 CCD source mode。
"""
import copy
from datetime import datetime

from domain.timeutil import parse_hhmm

from core.config import save_config
from core.logging import dlog
from hw.ccd import (
    _ccd_api, _ccd_apply, _ccd_query_raw,
    _ccd_wait_state, ccd_probe_topology, ccd_rc_hint,
)
from hw.ccd_structs import _CCD_MODE_IDX_INVALID
import hw.display_mode as display_mode
from hw.ddc import get_brightness_many, set_brightness_many
from hw.geometry import _ccd_layout_by_anchor
from hw.topology import (
    topology_index_map, topology_indices_for_anchors, topology_off, topology_on,
)


def template_problems(templates, rows=None):
    """模板有效性（只读）：模板锚点是否还存在于当前拓扑。

    返回 `[{"id", "name", "missing": [anchor, ...]}]`。
    只认 `connected`：inactive 但 targetAvailable 的屏仍算“在”，模板可以把它
    接回来；锚点整个消失（换接口/拔线/VDD 未启动）才算失效。
    """
    rows = rows if rows is not None else ccd_probe_topology()
    present = {r.get("anchor") for r in (rows or [])
               if r.get("anchor") and r.get("connected", True)}
    out = []
    for t in templates or []:
        missing = [s.get("anchor") for s in (t.get("screens") or [])
                   if s.get("anchor") and s.get("anchor") not in present]
        if missing:
            out.append({"id": t.get("id"),
                        "name": t.get("name") or "布局模板",
                        "missing": missing})
    return out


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


def _active_screen_entry(a, active, layout, prim, pw, bright):
    """一块活动屏的快照条目（位置/主屏/亮度/刷新率）。"""
    x, y, w, h = layout.get(a, (0, 0, 0, 0))
    if a == prim:
        side, align = "right", "top"
    else:
        side = "left" if x + w / 2 < pw[0] + pw[2] / 2 else "right"
        align = ("top" if abs(y - pw[1]) <= abs((y + h) - (pw[1] + pw[3]))
                 else "bottom")
    # 读不到亮度（DDC 无响应 / KVM 切走）时记 50 这个中性值，**绝不能记 0**：
    # 到点执行会把这块屏真的写到 0 亮度，用户看到的是"屏幕瞎了"（走查 P-31）。
    row = next((r for r in active if r["anchor"] == a), {})
    vdd = bool(row.get("vdd"))
    dev = row.get("gdi") or ""
    hz = 0
    if vdd:
        # 虚拟屏的尺寸由驱动声明：优先用当前模式，读不到就用它枚举出的最大档
        cur = display_mode.current_mode(dev)
        if cur:
            hz = cur[2]
            if not w or not h:
                w, h = cur[0], cur[1]
        elif not w or not h:
            modes = display_mode.list_modes(dev)
            if modes:
                w, h, hz = modes[-1]
    elif dev:
        # 物理屏只记当前刷新率（分辨率由布局给出，执行时也不改写）
        cur = display_mode.current_mode(dev)
        if cur:
            hz = cur[2]
    lvl = None if vdd else bright.get(a)
    return {
        "anchor": a, "label": next(
            (r.get("friendly") or r.get("gdi") or a for r in active
             if r["anchor"] == a), a),
        "dev": dev, "vdd": vdd, "hz": int(hz or 0),
        "active": True, "level": 50 if lvl is None else int(lvl),
        "primary": a == prim, "side": side, "align": align,
        "w": int(w), "h": int(h),
    }


def _inactive_screen_entries(rows, screens):
    """断开但连着的屏（含虚拟屏）：VDD 的典型形态就是"连着、断开"。

    用户要能在快照里把它点亮并选分辨率。物理屏记中性亮度 50，
    虚拟屏没有 DDC 只能记 0。
    """
    out = []
    for r in rows:
        a = r.get("anchor")
        if not a or not r.get("connected") or r.get("active"):
            continue
        if any(s["anchor"] == a for s in screens):
            continue
        vdd = bool(r.get("vdd"))
        dev = r.get("gdi") or ""
        w = h = 0
        hz = 0
        if vdd:
            cur = display_mode.current_mode(dev)
            if cur:
                w, h, hz = cur
            else:
                modes = display_mode.list_modes(dev)
                if modes:
                    w, h, hz = modes[-1]
        out.append({"anchor": a, "dev": dev, "vdd": vdd, "hz": int(hz or 0),
                    "label": r.get("friendly") or r.get("gdi") or a,
                    "active": False, "level": 0 if vdd else 50,
                    "primary": False,
                    "side": "right", "align": "top",
                    "w": int(w), "h": int(h)})
    return out


def capture_snapshot(name="当前布局"):
    """抓取当前物理屏的亮灭、亮度、主屏和位置，返回任务 dict 或 (None, err)。"""
    u32 = _ccd_api()
    raw = _ccd_query_raw(u32) if u32 is not None else None
    if raw is None:
        return None, "读不到当前显示器拓扑"
    paths, modes, pc, mc, rows = raw
    active = [r for r in rows if r.get("active") and r.get("connected")]
    if not active:
        return None, "当前没有活动的显示器"
    anchors = list(dict.fromkeys(r["anchor"] for r in active))
    layout = _ccd_layout_by_anchor(rows, paths, modes)
    # 虚拟屏没有 DDC，别去读它的亮度（读了只会得到 None，再被当成 0）
    phys = [a for a in anchors if not _row_vdd(active, a)]
    bright = _brightness_for(phys)
    prim = next((a for a in anchors if any(
        r["anchor"] == a and r.get("primary") for r in active)), anchors[0])
    pw = layout.get(prim, (0, 0, 1920, 1080))
    screens = [_active_screen_entry(a, active, layout, prim, pw, bright)
               for a in anchors]
    screens += _inactive_screen_entries(rows, screens)
    return {"name": name, "screens": screens}, None


def _row_vdd(rows, anchor):
    return any(r.get("anchor") == anchor and r.get("vdd") for r in rows)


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
        hint = ccd_rc_hint(rc)
        return "位置写回失败：SetDisplayConfig rc=%d%s" % (
            rc, "：" + hint if hint else "")
    if not _ccd_wait_state(list(positions), True, allow_vdd=True):
        # 位置已经写回；回读超时只是"没确认"，不是"写失败"。
        # 不把任务整体判失败，避免锁屏/VDD 下出现"明明已切好却报错"。
        dlog("snapshot.positions.unverified", positions=positions)
    return ""


def _apply_modes(screens):
    """把快照里的显示模式写回显示器。

    - 虚拟屏：分辨率 + 刷新率一起写（保持原有行为）；
    - 物理屏：模板选了模式（hz>0）就写分辨率+刷新率；hz=0（「不变」）跳过。
      只有 hz 没有宽高的旧数据退回 set_refresh，仍然只改刷新率。
    先比对当前模式，一致就跳过——避免每次执行都触发一次无意义的模式切换闪屏。
    """
    errs = []
    rows = ccd_probe_topology()
    by_anchor = {r.get("anchor"): r for r in rows}
    for s in screens:
        dev = (by_anchor.get(s["anchor"]) or {}).get("gdi") or s.get("dev") or ""
        hz = int(s.get("hz") or 0)
        cur = display_mode.current_mode(dev) if dev else None
        label = s.get("label") or s["anchor"]
        if not s.get("vdd"):
            if hz <= 0:
                continue
            w, h = int(s.get("w") or 0), int(s.get("h") or 0)
            if w > 0 and h > 0:
                if cur and cur[0] == w and cur[1] == h and cur[2] == hz:
                    continue
                ok, err = display_mode.set_mode(dev, w, h, hz)
                if ok:
                    dlog("snapshot.mode", anchor=s["anchor"], w=w, h=h, hz=hz)
                else:
                    errs.append((-1, "%s 模式未写入：%s" % (label, err)))
                continue
            # 兼容只记录刷新率的旧数据
            ok, msg, actual = display_mode.set_refresh(dev, hz)
            if ok:
                dlog("snapshot.refresh", anchor=s["anchor"], hz=hz, actual=actual)
                if msg:
                    errs.append((-1, "%s：%s" % (label, msg)))
            else:
                errs.append((-1, "%s 刷新率未写入：%s" % (label, msg)))
            continue
        w, h = int(s.get("w") or 0), int(s.get("h") or 0)
        if w <= 0 or h <= 0:
            continue
        if cur and cur[0] == w and cur[1] == h and (not hz or cur[2] == hz):
            continue
        ok, err = display_mode.set_mode(dev, w, h, hz)
        if ok:
            dlog("snapshot.mode", anchor=s["anchor"], w=w, h=h, hz=hz)
        else:
            errs.append((-1, "%s 分辨率未写入：%s" % (label, err)))
    return errs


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
    # v2.05.2：虚拟屏也算"当前在桌上"的一员，否则快照里没有它时摘不掉
    current = {r["anchor"] for r in rows
               if r.get("active") and r.get("connected")}
    extra = sorted(current - set(wanted))
    errs = []
    if extra:
        idxs = topology_indices_for_anchors(extra, allow_vdd=True)
        if idxs:
            _ok, e = topology_off(idxs, cfg, allow_vdd=True)
            errs.extend(e)
        else:
            # 空列表在 topology_off 里等于“全部屏”，映射失败时绝不能传进去。
            dlog("snapshot.extra.unmapped", extra=extra)
            errs.append((-1, "多余屏未找到对应显示器：%s（已跳过断开）"
                         % ", ".join(extra)))
    cfg2 = dict(cfg)
    cfg2["monitor_positions"] = {a: list(v) for a, v in positions.items()}
    _ok, e, _restored = topology_on(wanted, cfg2, allow_vdd=True)
    errs.extend(e)
    # 分辨率/刷新率必须在接回之后写：没上桌面的屏没有可写的模式
    errs.extend(_apply_modes(active))
    perr = _apply_positions(positions)
    if perr:
        errs.append((-1, perr))
    for s in active:
        if s.get("vdd"):
            continue                       # 虚拟屏没有 DDC 背光，跳过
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


def find_template(cfg, template_id):
    """按 id 取布局模板。"""
    tid = str(template_id or "").strip().lower()
    if not tid:
        return None
    for t in cfg.get("snapshot_templates") or []:
        if str(t.get("id") or "").lower() == tid:
            return t
    return None


def find_schedule(cfg, schedule_id):
    """按 id 取计划（Windows 任务 action 里带的就是它）。"""
    sid = str(schedule_id or "").strip().lower()
    if not sid:
        return None
    for s in cfg.get("snapshot_schedules") or []:
        if str(s.get("id") or "").lower() == sid:
            return s
    return None


def schedule_template(cfg, schedule):
    """计划 → 模板；任一环缺失返回 (None, 人话原因)。"""
    if not schedule:
        return None, "计划不存在"
    tpl = find_template(cfg, schedule.get("template"))
    if tpl is None:
        return None, "计划引用的布局模板已不存在（可能被删了）"
    return tpl, ""


def apply_due_snapshot(cfg, schedule_id=None):
    """有 id 就按 id 认领（Windows 指定了跑哪条）；没 id 才退回按 HH:MM 匹配。"""
    if schedule_id:
        sch = find_schedule(cfg, schedule_id)
        if sch is None:
            return None, "计划 %s 已不存在（可能被删了），本次不执行" % schedule_id
    else:
        sch = find_due_task(cfg.get("snapshot_schedules") or [])
        if sch is None:
            return None, "当前时间没有匹配的计划"
    tpl, why = schedule_template(cfg, sch)
    if tpl is None:
        return None, why
    return apply_snapshot_task(tpl, cfg)


def save_template(cfg, template, old_index=None):
    """保存/替换模板；返回 (ok, err)。"""
    rows = [copy.deepcopy(t) for t in (cfg.get("snapshot_templates") or [])]
    if old_index is not None and 0 <= old_index < len(rows):
        rows[old_index] = template
    else:
        rows.append(template)
    cfg["snapshot_templates"] = rows
    return save_config(cfg)


def save_schedule(cfg, schedule, old_index=None):
    """保存/替换计划；返回 (ok, err)。"""
    rows = [copy.deepcopy(s) for s in (cfg.get("snapshot_schedules") or [])]
    if old_index is not None and 0 <= old_index < len(rows):
        rows[old_index] = schedule
    else:
        rows.append(schedule)
    rows.sort(key=lambda s: parse_hhmm(s.get("time"), (0, 0)))
    cfg["snapshot_schedules"] = rows
    return save_config(cfg)
