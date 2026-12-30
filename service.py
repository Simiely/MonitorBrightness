# -*- coding: utf-8 -*-
"""策略分发层（v2.03.0 R2）：按配置把动作路由到 hw/ 的具体实现。

放在 hw/ 之上、App 之下：v2.04 起开关屏只走 hw.topology，
DDC 只用于亮度读写；策略集中在 service.py。
"""
from core.config import load_config, normalize_indices
from core.logging import dlog
from domain.decisions import short_dev
from domain.result import OpResult
from domain.slots import minutes_of_day, slot_minutes, active_slot
from hw.ccd import ccd_probe_topology
from hw.ddc import enumerate_targets, release_targets, set_brightness_many
from hw.topology import (
    topology_indices_for_anchors, topology_off, topology_on,
    topology_wanted_anchors,
)

def topology_enable_anchor(cfg, anchor):
    """GUI「启用」按钮：把这一块屏加回**当前**拓扑（不再查历史快照）。

    v2.01.0 起不再要求"断开时留下的快照里得有它"——那等于要求程序维护状态账。
    现在只问当前拓扑：这块屏 connected 且 inactive 吗？是就直接接回。
    校验由 topology_plan_on 现读现判，这里不做重复预检。
    """
    anchor = str(anchor or "")
    if not anchor:
        return OpResult(errs=[(-1, "缺少显示器锚点")])
    return screen_on_cfg(cfg, [], anchors=[anchor], allow_vdd=True)

def screen_off_cfg(cfg, indices, allow_vdd=False):
    """熄灭显示器：v2.04 起只走 CCD 拓扑断开。

    `allow_vdd=True` 只给「用户点名这一块虚拟屏」的行内按钮用；
    全局熄灭仍不许摘 VDD（否则串流画面会直接黑）。
    返回 OpResult(ok, errs)，与逐台接口保持同一形状。
    """
    dlog("screen.off.enter", indices=normalize_indices(indices), allow_vdd=allow_vdd)
    out = topology_off(indices, cfg, allow_vdd=allow_vdd)
    res = OpResult(ok=list(out[0]), errs=list(out[1]))
    dlog("screen.off.exit", ok=res.ok, errs=res.errs)
    return res

def screen_on_row(cfg, index, allow_vdd=False):
    """行内「显示」：只把这一块按拓扑接回，再写亮度。

    v2.04：不再用 DDC 唤醒兜底——程序已不写 0xD6 待机，面板若被外部待机，
    请由显示器物理按键或系统自身的电源管理恢复。
    """
    anchors = selection_anchors([index], allow_vdd=allow_vdd)
    if not anchors:
        return OpResult(errs=[(-1, "拿不到这块屏的锚点，无法单独点亮")])
    ok, errs, restored = topology_on(anchors, cfg, allow_vdd=allow_vdd)
    if errs:
        return OpResult(ok=ok, errs=errs, restored=restored)
    if allow_vdd and _is_vdd_anchor(anchors, restored):
        dlog("screen.on.row.vdd", index=index, restored=restored)
        return OpResult(ok=ok, errs=errs, restored=restored)   # 虚拟屏无 DDC 背光，接回即完成
    ids = topology_indices_for_anchors(restored) or [index]
    bok, berrs = set_brightness_many(ids, current_level(cfg))
    dlog("screen.on.row", index=index, via="topology", ids=ids, restored=restored)
    return OpResult(ok=ok + bok, errs=errs + berrs, restored=restored)

def screen_on_cfg(cfg, indices, anchors=None, allow_vdd=False):
    """点亮显示器：现读现算把拓扑接回，再写亮度（虚拟屏跳过亮度）。"""
    dlog("screen.on.enter", indices=normalize_indices(indices), anchors=anchors,
         allow_vdd=allow_vdd)
    want = [str(a) for a in anchors] if anchors else topology_wanted_anchors(cfg)
    ok, errs, restored = topology_on(want, cfg, allow_vdd=allow_vdd)
    if errs:
        return OpResult(ok=ok, errs=errs, restored=restored)
    # 断开的屏在接回后才回到 EnumDisplayMonitors；用「接回后」的下标写亮度，
    # 否则副屏接回来了却拿不到亮度（D3）。
    # 虚拟屏没有 DDC 背光：先把 VDD 锚点剔掉，再算下标 —— 否则会去给虚拟屏
    # 写 VCP 0x10，白刷一堆"读取/写入失败"。
    rows = ccd_probe_topology()
    vdd_anchors = {r["anchor"] for r in rows if r.get("vdd")}
    phys_restored = [a for a in (restored or []) if a not in vdd_anchors]
    phys_want = [a for a in want if a not in vdd_anchors]
    write_to = set(normalize_indices(indices)) | set(
        topology_indices_for_anchors(phys_restored))
    if not write_to:
        # 拓扑 noop（目标屏已经在桌面里）也必须落到亮度：定时 "on" 档位
        # 把亮度写在这里，不能因为"已经亮着"就跳过。
        write_to |= set(topology_indices_for_anchors(phys_want))
    if not write_to and allow_vdd:
        # 只接回了虚拟屏：接回即完成，没有亮度可写
        return OpResult(ok=ok, errs=errs, restored=restored)
    if not write_to:
        # 没有保存锚点且全部已 ACTIVE：按当前拓扑取活动物理屏，排除 VDD。
        active = [r["anchor"] for r in rows
                  if r.get("active") and not r.get("vdd")]
        write_to = set(topology_indices_for_anchors(active))
    if not write_to:
        return OpResult(errs=[(-1, "没有可点亮的显示器")], restored=restored)
    bok, berrs = set_brightness_many(sorted(write_to), current_level(cfg))
    return OpResult(ok=ok + bok, errs=errs + berrs, restored=restored)

def _is_vdd_anchor(anchors, restored=None):
    """这批锚点里有没有虚拟屏（按当前拓扑判，不靠调用方传标记）。"""
    want = set(anchors or []) | set(restored or [])
    if not want:
        return False
    return any(r.get("vdd") and r.get("anchor") in want
               for r in ccd_probe_topology())


def current_level(cfg=None, now=None):
    """当前时刻应处的亮度（纯逻辑；定时任务与「测试当前档」共用）。"""
    cfg = cfg or load_config()
    return active_slot(slot_minutes(cfg), minutes_of_day(now))[1]

def anchor_is_vdd(anchor):
    """这个锚点是不是虚拟显示器（现读拓扑，不信界面缓存）。"""
    a = str(anchor or "")
    return bool(a) and any(r.get("vdd") and r.get("anchor") == a
                           for r in ccd_probe_topology())


def selection_anchors(indices, targets=None, allow_vdd=False):
    """给勾选的下标生成 CCD 稳定锚点（E2）。

    锚点来自 `ccd_probe_topology()`：显卡 LUID + EDID mfr/prod + connectorInstance。
    **只按 `gdi`（当前 ACTIVE 的 source 名）匹配，绝不用 `aliases`**：
    QDC_ALL_PATHS 下每块屏的 aliases 都会列出 DISPLAY1~4 全部四个 source 名，
    用它匹配等于"任何选中都命中所有屏"——v2.01.8 实测：只点一块屏的「显示」，
    实际拿到了两块屏的锚点，于是"点亮这一块"变成了"接回全部"。
    取不到就返回 []，绝不把不确定的锚点写进配置。

    v2.05.4：`allow_vdd=True` 才把虚拟屏的锚点也返回 —— 逐台「熄灭」点名的是
    虚拟屏时必须拿得到它，否则用户点了没反应（实测报“拿不到这块屏的锚点”）。
    默认仍排除，避免勾选/批量动作把 VDD 卷进去。
    """
    idx = normalize_indices(indices)
    if not idx:
        return []                          # 空选择 = 全部，不锚死
    owned = targets is None
    if owned:
        targets = enumerate_targets()
    try:
        wanted = {short_dev(t["dev"]) for t in targets if t["index"] in idx}
        rows = ccd_probe_topology()
        out = []
        for r in rows:
            if r["vdd"] and not allow_vdd:
                continue
            # v2.01.18：只认 ACTIVE path 的 gdi（微软文档 DISPLAYCONFIG_PATH_ACTIVE
            # = "路径处于活动状态且是桌面的一部分"）。断开屏没有 active path，
            # 折叠后残留的 gdi 会和当前主屏撞名（都是 DISPLAY1）；不排除它，
            # selection_anchors 会把主屏和断开屏一起命中 → 交接弹窗 skip 掉
            # 两块 → 候选只剩 VDD（用户 19:46 截图实证）。
            if not r.get("active"):
                continue
            if short_dev(r.get("gdi")) in wanted and r["anchor"] not in out:
                out.append(r["anchor"])
        return out
    finally:
        if owned:
            release_targets(targets)

def resolve_monitors(cfg):
    """把"用户选过的显示器"解析成**当前**的下标列表。

    优先级（新 → 旧）：
      1. `monitor_anchors`：CCD 稳定锚点，跨 `DISPLAYn` 重排仍认得人；
      2. `monitor_ids`：旧的设备名锚点（DISPLAY1 这类），兼容旧配置；
      3. `monitors`：纯下标，最后兜底。

    任一层"没命中"都继续往下走，绝不静默把用户选择清空。
    返回 [] 表示"全部显示器"（与界面上"一个都不勾 = 全部"一致）。
    """
    anchors = cfg.get("monitor_anchors") or []
    ids = cfg.get("monitor_ids") or []
    if anchors or ids:
        targets = enumerate_targets()
        try:
            by_dev = {short_dev(t["dev"]): t["index"] for t in targets}
        finally:
            release_targets(targets)      # 只借一瞬，别把句柄漏在这
        hit = set()
        if anchors:
            for r in ccd_probe_topology():
                if r["vdd"] or r["anchor"] not in anchors:
                    continue
                names = [short_dev(r.get("gdi"))] + [
                    short_dev(a) for a in r.get("aliases", [])]
                hit.update(by_dev[n] for n in names if n in by_dev)
        if not hit and ids:
            hit.update(by_dev[d] for d in (short_dev(i) for i in ids) if d in by_dev)
        if hit:
            return sorted(hit)
    return normalize_indices(cfg.get("monitors"))
