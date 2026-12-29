# -*- coding: utf-8 -*-
"""布局 / 拓扑控制器（R4-4，从 monitor_brightness.py 逐字搬出）。"""
import threading

from app.controller import Controller
from core.config import save_config
from core.logging import dlog
from domain.decisions import (
    ccd_friendly_name, is_vdd_index, plan_model_updates, restore_selection,
)
from hw.ccd import ccd_probe_topology, screen_verdict
from hw.ddc import display_key, dxva2, enumerate_targets, monitor_model, release_targets
from service import (
    resolve_monitors, selection_anchors,
)
from app.common import selection_payload

def topology_heir_candidates(off_anchors=(), rows=None):
    """能接班当主屏的屏：连着、且不在这次要断开的名单里。

    物理屏排前面（用户看得见），虚拟屏排后面 —— 只有"全部物理屏都要断"
    的时候才会轮到它，那正是串流场景。
    """
    rows = rows if rows is not None else ccd_probe_topology()
    skip = set(off_anchors or ())
    out, seen = [], set()
    for r in rows:
        anchor = r.get("anchor")
        if not r.get("connected") or not anchor or anchor in skip or anchor in seen:
            continue
        seen.add(anchor)
        out.append({"anchor": anchor,
                    "friendly": r.get("friendly") or anchor,
                    "vdd": bool(r.get("vdd")),
                    "active": bool(r.get("active")),
                    "gdi": r.get("gdi") or ""})
    out.sort(key=lambda c: (c["vdd"], not c["active"]))
    return out

class LayoutActions(Controller):
    """布局：拓扑断开/接回、主屏交接、位置记忆、显示器数据。

    v2.03.0 U5-2：从 App 里按职责切出。方法体一字未改（`self.xxx`
    仍指向最终的 App 实例），因此零行为变化。将来的物理分离只需
    把这些类搬到独立文件再 import —— 那时才算真正的模块化。
    """

    def _restore_selection(self, prev):
        """转发到模块级纯函数（v2.03.0 P2）。"""
        return restore_selection(prev, len(self.monitors))

    def _first_run_detect(self):
        """首次启动补一次全量检测，并补写显示器锚点（v2.01.17，v2.01.19 修）。

        v2.01.19 修：原实现无条件 `list(range(len(self.monitors)))`，把老配置
        里"用户只勾了一块屏"的选择**静默改成全选**。现在按配置解析：
        `resolve_monitors()` 返回 [] 才表示"配置里确实没有选择信息"= 全选；
        有选择就按原选择补锚点，不动物理勾选语义。
        """
        if not self.monitors:
            return
        # 全量检测一次（启动链路里已有一次 probe_screens，这里再补一次是
        # 为了 after_idle 时窗口已可见、显示器句柄都稳定了，读数更可靠）
        self.probe_screens()
        idx = resolve_monitors(self.cfg) or list(range(len(self.monitors)))
        anchors = selection_anchors(idx)
        if not anchors:
            dlog("app.first_run_detect", err="拿不到锚点", idx=idx)
            return
        # v2.01.24（走查 R-02 转正）：只写 anchors，**不动 monitors/monitor_ids**。
        # 用户配的 `monitors: []` 是"全部"语义；写成 [0,1] 会把"全部"固化成
        # "这两块"，以后插新屏不会自动纳入。anchors 只用来让定时任务认得住屏，
        # 不承担"范围"语义。
        self.cfg["monitor_anchors"] = anchors
        ok, err = save_config(self.cfg)
        dlog("app.first_run_detect", idx=idx, anchors=anchors, saved=ok, err=err)
        if ok:
            self.status_var.set("已自动识别 %d 块显示器" % len(idx))

    def is_vdd(self, index):
        """转发到模块级纯函数（v2.03.0 P2）。"""
        return is_vdd_index(index, self.monitors,
                            getattr(self, "_vdd_devs", ()))

    def ccd_friendly(self, index):
        """转发到模块级纯函数（v2.03.0 P2）。"""
        return ccd_friendly_name(index, self.monitors,
                                 getattr(self, "_ccd_names", {}))

    def _apply_models(self, models):
        """把读到的型号刷到界面上（判断由 plan_model_updates 负责）。"""
        changed = False
        for i, name in plan_model_updates(models, self.mon_models,
                                          len(self.monitors)):
            self.mon_models[i] = name
            self.mon_panel.set_row_text(i, name)
            changed = True
        if changed:
            self.cfg["models"] = {str(k): v for k, v in self.mon_models.items() if v}
            save_config(self.cfg)

    def _fetch_models(self):
        """显示器型号缓存没有的补一次（写入行标题与配置）。"""
        targets = self.selected_indices() or list(range(len(self.monitors)))
        # VDD 不读型号：它没有真实 EDID，按 index 缓存下来的名字会串到
        # 物理屏行（或反过来，VDD 当主屏时套用物理屏名）—— v2.01.12 修
        missing = [i for i in targets
                   if i not in self.mon_models and 0 <= i < len(self.monitors)
                   and not self.is_vdd(i)]
        if not missing:
            return

        def job_models():
            out = {}
            targets_now = enumerate_targets()
            lib = dxva2()
            used = [t for t in targets_now if t["index"] in missing]

            def one(t):
                try:
                    out[t["index"]] = monitor_model(t["handle"], display_key(t))
                finally:
                    # 句柄由线程自己销毁，避免 join 超时后 UAF
                    try:
                        lib.DestroyPhysicalMonitor(t["handle"])
                    except Exception:
                        pass

            threads = [threading.Thread(target=one, args=(t,), daemon=True) for t in used]
            for th in threads:
                th.start()
            for th in threads:
                th.join(20)
            release_targets([t for t in targets_now if all(t is not u for u in used)])
            return {i: v for i, v in out.items() if v}

        self.run_bg(job_models, self._apply_models)

    def _slider_level_from_bright(self, bright):
        """从本次读数里取一个给滑块的值：选中屏优先，其次全部屏。"""
        if not bright:
            return None
        try:
            selected = self.selected_indices() or []
        except Exception:
            selected = []
        vals = [int(bright[i]) for i in selected if i in bright]
        if not vals:
            vals = [int(bright[i]) for i in sorted(bright)
                    if bright.get(i) is not None]
        return vals[0] if vals else None

    def _render_states(self, result):
        self._probing = False
        self._brighting = False
        if isinstance(result, Exception):
            self.status_var.set("检测失败：%s" % result)
            return
        states, bright = result
        self.bright_values = {int(k): int(v) for k, v in (bright or {}).items()
                              if v is not None}
        # 读到的亮度同步到滑块：以前只改显示器行的“当前亮度”文字，滑块不动。
        # 多块选中屏亮度不同时，滑块显示第一块选中屏的值；完整差异仍在提示行。
        bri = getattr(self, "bri_panel", None)
        if bri is not None and not getattr(self, "_busy", False):
            level = self._slider_level_from_bright(self.bright_values)
            if level is not None:
                bri.set_level(level)
        # 启动早期可能还没建面板；建了才让它按最新亮灭重画行内按钮
        panel = getattr(self, "mon_panel", None)
        if panel is not None:
            panel.refresh_buttons()
            panel.set_brightness(self.bright_values)
        if not states:
            # 轻量刷新（只读亮度）：不动亮灭结论，只更新提示行
            if bright and self._last_verdict:
                self._update_hint_brightness(bright)
            return
        v = screen_verdict(self.cfg)
        # v2.01.0：这里以前会在"被键鼠唤醒"时把状态回写落盘。程序不再记账，
        # 结论就是当次探测的结果，不需要也不应该往配置里写运行态。
        if v["state"] != "off":
            vals = [bright[i] for i in sorted(bright) if bright.get(i) is not None]
            if vals and len(set(vals)) == 1:
                hint = "当前 %d%% · %d 台显示器" % (vals[0], len(states))
            elif vals:
                hint = "当前 %s%% · %d 台显示器" % (
                    "/".join(str(x) for x in vals), len(states))
            else:
                hint = "%d 台显示器 · 亮度可调" % len(states)
        else:
            hint = "键鼠输入不会点亮它；点「点亮屏幕」恢复"
        # 状态未知时，把"为什么不知道"直接摆在提示行——否则用户点一次「检测」
        # 只看到一片空白，不知道程序到底读了什么。
        if v["state"] == "unknown" and v.get("evidence"):
            hint = hint + " · " + v["evidence"]
        self.status_card.render(self._status_payload(v["state"], hint))
        self._last_verdict = v
        self._fit_window()

    def _remember_selection(self):
        idx, ids = selection_payload(self.selected_indices())
        self.cfg["monitors"] = idx
        self.cfg["monitor_ids"] = ids
        self.cfg["monitor_anchors"] = selection_anchors(idx)
