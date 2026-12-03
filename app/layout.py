# -*- coding: utf-8 -*-
"""布局 / 拓扑控制器（R4-4，从 monitor_brightness.py 逐字搬出）。"""
import ctypes
import json
import os
import subprocess
import threading
import time
from ctypes import wintypes

from core.config import _atomic_write_text, save_config
from core.logging import dlog
from core.paths import CONFIG_DIR
from domain.decisions import (
    ccd_friendly_name, is_vdd_index, plan_model_updates, restore_selection,
)
from hw.ccd import (
    _ccd_api, _ccd_apply, _ccd_make_snapshot, _ccd_query_raw, _ccd_wait_state,
    ccd_probe_topology, screen_verdict,
)
from hw.ccd_structs import (
    _CcdModeInfo, _CcdPathInfo, _CCD_APPLY_FLAGS, _SDC_APPLY, _SDC_SAVE_TO_DATABASE,
)
from hw.ddc import _display_key, _dxva2, enumerate_targets, monitor_model, release_targets
from hw.geometry import _ccd_layout_by_anchor
from service import (
    resolve_monitors, selection_anchors,
)
from app.common import selection_payload

# ---- 默认双屏布局快照（v2.01.12） ----------------------------------------
# 「恢复双屏」按钮要回到的是"用户记住的那一版默认布局"。整份 CCD 字节写回
# 是唯一同时做到「接回物理屏 + 让 VDD 退场 + 摆回原位」的办法（普通 topology_on
# 在 VDD 占着 (0,0) 时会把物理屏挤到桌面最右，参见 17:40 的 diag.log）。
# 快照跟 monitor_positions 一起记：**只在用户主动点「记住布局」时写**，
# 不自动覆盖（交接主屏那一刻的布局不是用户摆的，见 v2.01.11）。
DEFAULT_LAYOUT_FILE = os.path.join(CONFIG_DIR, "default_layout.json")
_SDC_VALIDATE = 0x00000040
# 必须与 _CCD_APPLY_FLAGS 完全同一套旗标，只把 APPLY 换成 VALIDATE，
# 否则会 rc=87 假失败（真机 18:5x 实测：漏掉 SAVE_TO_DATABASE 就拒）。
# 口径与 scripts/topology_handover_probe.py / topology_repro87.py 一致。
_VALIDATE_FLAGS = ((_CCD_APPLY_FLAGS | _SDC_VALIDATE)
                   & ~(_SDC_APPLY | _SDC_SAVE_TO_DATABASE))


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

def remember_layout_snapshot(cfg):
    """把"当前拓扑"记成用户的显示器布局（v2.01.11）。

    位置记录**不会自动覆盖**：交接主屏会把接班屏挪到桌面原点，那一刻的
    "真实位置"不是用户摆的。这条是唯一的主动更新入口，放主线程同步做
    （一次 CCD 查询 ~50ms，不值得异步）。
    返回 (布局, None) 或 (None, 错误文案)。
    """
    u32 = _ccd_api()
    raw = _ccd_query_raw(u32) if u32 is not None else None
    if raw is None:
        return None, "读不到当前显示器拓扑"
    paths, modes, pc, mc, rows = raw
    layout = _ccd_layout_by_anchor(rows, paths, modes)
    if not layout:
        return None, "当前没有活动的显示器"
    cfg["monitor_positions"] = {a: list(r) for a, r in layout.items()}
    ok, err = save_config(cfg)
    if not ok:
        return None, err or "配置保存失败"
    dlog("app.remember_layout", layout=cfg["monitor_positions"])
    return cfg["monitor_positions"], None

def save_default_layout():
    """把当前完整 CCD 布局存成"默认双屏"快照。

    返回 (简述, 错误文案)。简述里带屏数与友好名，给状态卡显示。
    快照里的 bytes 已按 count 截断（_ccd_slice_bytes），不会越界。
    """
    u32 = _ccd_api()
    raw = _ccd_query_raw(u32) if u32 is not None else None
    if raw is None:
        return None, "读不到当前显示器拓扑"
    paths, modes, pc, mc, rows = raw
    visible = [r for r in rows
               if r.get("active") and r.get("connected") and r.get("anchor")]
    # 同一块屏在 QDC_ALL_PATHS 下有多条 path，按锚点去重
    anchors = list(dict.fromkeys(r["anchor"] for r in visible))
    if not anchors:
        return None, "当前没有活动的显示器"
    snap = _ccd_make_snapshot(paths, modes, pc, mc, anchors)
    snap["note"] = "用户记住的默认双屏布局；「恢复双屏」按这份整份写回"
    try:
        _atomic_write_text(DEFAULT_LAYOUT_FILE,
                           json.dumps(snap, ensure_ascii=False, indent=2))
    except Exception as e:
        return None, str(e)
    dlog("app.save_default_layout", anchors=anchors, pc=pc, mc=mc)
    return "%d 块屏（%s）" % (len(anchors), ", ".join(
        r["friendly"] or "显示器" for r in
        {a: next(x for x in visible if x["anchor"] == a) for a in anchors}.values())), None

def _layout_snapshot_error(snap):
    """校验快照形状；返回 "" 表示可用。

    P0-3：`pathCount/modeCount` 来自本地 JSON，不能直接拿去分配 ctypes 数组。
    先卡上限和 hex 字节数，畸形文件只报错、不分配。

    ⚠️ 上限不能用 32：QDC_ALL_PATHS 在本机实测 233 条 path（3 块屏），
    `save_default_layout()` 存的就是这 233 条；旧上限 32 会让“记住”永远
    过不了“恢复”的快照校验（用户报“恢复总是报错”的直接原因）。
    """
    if not isinstance(snap, dict):
        return "默认布局快照格式不对"
    try:
        pc = int(snap.get("pathCount"))
        mc = int(snap.get("modeCount"))
    except (TypeError, ValueError):
        return "默认布局快照格式不对"
    if not (1 <= pc <= 4096 and 1 <= mc <= 4096):
        return "默认布局快照与当前显示器结构不符"
    pb = snap.get("pathsHex")
    mb_ = snap.get("modesHex")
    if not isinstance(pb, str) or not isinstance(mb_, str):
        return "默认布局快照格式不对"
    if len(pb) != pc * ctypes.sizeof(_CcdPathInfo) * 2:
        return "默认布局快照与当前显示器结构不符"
    if len(mb_) != mc * ctypes.sizeof(_CcdModeInfo) * 2:
        return "默认布局快照与当前显示器结构不符"
    return ""


def load_default_layout():
    """读回默认布局快照；文件不存在/坏掉返回 (None, 原因)。"""
    try:
        with open(DEFAULT_LAYOUT_FILE, "r", encoding="utf-8") as f:
            snap = json.load(f)
        err = _layout_snapshot_error(snap)
        if err:
            return None, err
        return snap, None
    except FileNotFoundError:
        return None, "还没记住默认布局"
    except Exception as e:
        return None, "读默认布局失败：%s" % e

def _build_layout_arrays(snap):
    """把快照 hex 装回 ctypes 数组；返回 (paths, modes, (pc, mc), err)。"""
    paths = (_CcdPathInfo * int(snap["pathCount"]))()
    modes = (_CcdModeInfo * int(snap["modeCount"]))()
    pb = bytes.fromhex(snap["pathsHex"])
    mb_ = bytes.fromhex(snap["modesHex"])
    if len(pb) != ctypes.sizeof(paths) or len(mb_) != ctypes.sizeof(modes):
        return None, None, None, "快照与当前显示器结构不符，拒绝写回"
    if len(pb):
        ctypes.memmove(ctypes.byref(paths), pb, len(pb))
    if len(mb_):
        ctypes.memmove(ctypes.byref(modes), mb_, len(mb_))
    return paths, modes, (int(snap["pathCount"]), int(snap["modeCount"])), None


def restore_all_monitors_default():
    """兜底：让所有已连接显示器按 Windows 默认扩展模式恢复。

    快照校验/预检失败时用。不要求记住过布局，也不碰原始 CCD 字节；
    主屏由 Windows 自己决定，分辨率/刷新率用各屏首选模式。
    返回 None 表示成功，否则是错误文案。
    """
    exe = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"),
                       "System32", "DisplaySwitch.exe")
    if not os.path.isfile(exe):
        return "找不到 DisplaySwitch.exe，无法执行默认恢复"
    try:
        proc = subprocess.run([exe, "/extend"], timeout=15,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              creationflags=0x08000000)
        if getattr(proc, "returncode", 0) not in (0, None):
            return "默认恢复失败：DisplaySwitch rc=%s" % proc.returncode
    except Exception as e:
        return "默认恢复失败：%s" % e
    for _ in range(8):
        try:
            rows = ccd_probe_topology()
        except Exception:
            rows = []
        phys = [r for r in rows
                if r.get("connected") and not r.get("vdd")]
        # 有物理屏就要求全部 ACTIVE（“所有显示器都启用”）；纯 VDD 环境才放宽
        if phys and all(r.get("active") for r in phys):
            return None
        if not phys and any(r.get("active") for r in rows):
            return None
        time.sleep(0.25)
    return "已执行默认扩展，但 2 秒内没读到活动显示器"


def _verify_restored_layout(snap):
    """写回后回读验证：只拿物理屏锚点，VDD 因 allow_vdd=False 会被过滤。"""
    anchors = list(snap.get("targetAnchors") or [])
    # v2.01.19：快照可能是在串流形态（VDD 当主屏）下记的，此时 targetAnchors
    # 含 VDD。_ccd_wait_state 的 allow_vdd=False 会把 VDD 过滤掉，导致
    # wanted 里的 VDD 永远等不到 → 误报"2 秒内没读到确认"（实际已写回）。
    # 所以只拿物理屏锚点做回读验证。
    try:
        vdd_anchors = {r["anchor"] for r in ccd_probe_topology()
                       if r.get("vdd") and r.get("anchor")}
    except Exception:
        vdd_anchors = set()
    phys = [a for a in anchors if a not in vdd_anchors]
    ok = _ccd_wait_state(phys, True) if phys else True
    dlog("app.restore_default.done", anchors=anchors, verified=ok,
         vdd_skipped=sorted(vdd_anchors & set(anchors)))
    return ok


def restore_default_layout(snap=None):
    """把默认双屏布局整份写回；预检失败时走“全部显示器默认扩展”兜底。

    返回错误文案或 None；兜底成功也返回 None。
    """
    if snap is None:
        snap, err = load_default_layout()
        if err:
            if "还没记住" in err:
                return err
            dlog("app.restore_default.fail", stage="load", err=err)
            return restore_all_monitors_default()
    err = _layout_snapshot_error(snap)
    if err:
        dlog("app.restore_default.fail", stage="shape", err=err)
        return restore_all_monitors_default()
    u32 = _ccd_api()
    if u32 is None:
        return restore_all_monitors_default()
    try:
        u32.SetDisplayConfig.argtypes = [
            wintypes.UINT, ctypes.c_void_p, wintypes.UINT, ctypes.c_void_p, wintypes.UINT]
        u32.SetDisplayConfig.restype = wintypes.LONG
    except (AttributeError, TypeError):
        pass                      # 测试假对象没有 ctypes 的 argtypes

    paths, modes, counts, err = _build_layout_arrays(snap)
    if err:
        dlog("app.restore_default.fail", stage="shape", err=err)
        return restore_all_monitors_default()
    pc, mc = counts
    rc = u32.SetDisplayConfig(pc, ctypes.byref(paths), mc, ctypes.byref(modes),
                              _VALIDATE_FLAGS)
    dlog("app.restore_default.validate", pc=pc, mc=mc,
         flags="0x%08X" % _VALIDATE_FLAGS, rc=rc)
    if rc != 0:
        dlog("app.restore_default.fallback", stage="validate", rc=rc)
        return restore_all_monitors_default()
    # 校验通过 → 用带 SAVE_TO_DATABASE 的正式 flags 提交
    rc = _ccd_apply(u32, paths, modes, pc, mc)
    if rc != 0:
        dlog("app.restore_default.fail", stage="apply", rc=rc)
        return restore_all_monitors_default()
    ok = _verify_restored_layout(snap)
    return None if ok else "布局已写回，但 2 秒内没读到确认，请「检测」看结果"


class _LayoutActions:
    """布局：拓扑断开/接回、主屏交接、位置记忆、显示器数据。

    v2.03.0 U5-2：从 App 里按职责切出。方法体一字未改（`self.xxx`
    仍指向最终的 App 实例），因此零行为变化。将来的物理分离只需
    把这些类搬到独立文件再 import —— 那时才算真正的模块化。
    """

    def remember_layout(self):
        """把现在的显示器摆法记成"用户的布局"，断开/接回都按这份来。"""
        layout, err = remember_layout_snapshot(self.cfg)
        if err:
            self.status_var.set("记不住布局：%s" % err)
            self.msg.showerror("记住布局失败", err)
            return
        dlog("app.action", what="remember_layout", count=len(layout))
        # v2.01.12：位置与完整 CCD 快照一起记，供「恢复双屏」整份写回
        desc, snap_err = save_default_layout()
        if snap_err:
            self.status_var.set("位置已记住，但默认布局快照没存上：%s" % snap_err)
            self._flash_remember_btn("快照失败", err=True)
            return
        self.status_var.set("已记住 %d 块屏的位置和布局（%s）" % (len(layout), desc))
        self._flash_remember_btn("已记住 ✓")
        self.msg.shownotice(
            "布局已记住",
            "已记录 %d 块屏的位置和完整布局。\n"
            "「恢复双屏」会按这份记录整份写回。" % len(layout))

    def _flash_remember_btn(self, text, err=False):
        """在「记住」按钮上短暂显示结果（v2.01.25）。

        设置弹层是模态的，会挡住主窗口状态卡；不给就地回执，用户就以为没反应。
        2 秒后复原；弹层先被关掉时 widget 已销毁，静默跳过。
        """
        btn = getattr(self, "_remember_btn", None)
        if btn is None:
            return
        try:
            btn.set_text(text)
            if err:
                btn.after(2600, lambda: self._restore_remember_btn(btn))
            else:
                btn.after(1800, lambda: self._restore_remember_btn(btn))
        except Exception:
            pass

    def _restore_remember_btn(self, btn):
        try:
            if btn.winfo_exists():
                btn.set_text("记住")
        except Exception:
            pass

    # ---- 恢复双屏（倒计时） ------------------------------------------------
    def ask_restore_default(self):
        """点「恢复双屏」：只确认快照文件存在，然后启动倒计时。

        预检/写回失败不再拦用户，倒计时结束统一走
        “所有显示器默认扩展”的兜底。
        """
        if getattr(self, "_restore_after", None) is not None:
            return
        if not os.path.isfile(DEFAULT_LAYOUT_FILE):
            self.status_var.set("还没记住默认布局")
            self.msg.showwarning("恢复双屏不可用", "还没记住默认布局")
            return
        secs = max(0, min(120, int(self.cfg.get("restore_delay", 3))))
        dlog("app.action", what="restore_default", stage="countdown", seconds=secs)
        self._restore_deadline = time.monotonic() + secs
        self._tick_restore()

    def _tick_restore(self):
        """每秒刷一次剩余秒数；到点执行恢复。"""
        left = int(self._restore_deadline - time.monotonic() + 0.999)
        if left > 0:
            self.status_card.set_restore_countdown(left)
            self._restore_after = self.root.after(200, self._tick_restore)
        else:
            self._restore_after = None
            self.status_card.set_restore_countdown(None)
            self._do_restore_default()

    def cancel_restore_default(self):
        if getattr(self, "_restore_after", None) is not None:
            self.root.after_cancel(self._restore_after)
            self._restore_after = None
        self.status_card.set_restore_countdown(None)
        dlog("app.action", what="restore_default", stage="cancel")
        self.status_var.set("已取消恢复双屏")

    def _do_restore_default(self):
        """倒计时到点：整份写回默认双屏布局（后台线程，不卡 UI）。"""
        # v2.01.20（走查 P-22）：到点时如果正有屏幕动作在跑（用户刚点了
        # 熄灭/点亮），两边都改拓扑会互相覆盖，_busy 的归属也会错乱
        # （先完成的那个把按钮启用了，另一个还在跑）。直接取消并说明。
        if self._busy:
            self.status_var.set("有屏幕操作正在进行，恢复双屏已取消，请稍后重试")
            dlog("app.action", what="restore_default", stage="cancel_busy",
                 busy_action=self._busy_action)
            return

        def job():
            return restore_default_layout()

        def done(err):
            if err:
                self.status_var.set(err)
                self.msg.showerror("恢复双屏失败", err)
            else:
                dlog("app.action", what="restore_default", stage="done")
                self.status_var.set("已恢复显示器布局（记录或默认扩展）")
                self.refresh_monitors()
        self.run_bg(job, done, busy=True)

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
            lib = _dxva2()
            used = [t for t in targets_now if t["index"] in missing]

            def one(t):
                try:
                    out[t["index"]] = monitor_model(t["handle"], _display_key(t))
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
