# -*- coding: utf-8 -*-
"""应用装配与入口编排（R4-5，从 monitor_brightness.py 逐字搬出）。"""

import sys
import os
import queue
import shutil
import threading
import traceback
import ctypes.wintypes
from ctypes import wintypes
from datetime import datetime
import tkinter as tk
from core.paths import CONFIG_DIR, ERROR_FILE, ICON_FILE, LOG_DIR
import core.config as _config
from core.config import APP_TITLE, APP_VERSION, load_config, old_config_present
from core.logging import write_event_log, dlog
from core.updater import extract_ready_arg, signal_update_ready
from core.util import ensure_utf8_stdio
from service import current_level
from ui.theme import PIL_OK, UI, apply_dark_theme, apply_tk_scaling, apply_dark_titlebar
from ui.widgets import Button, ScrollArea
from ui.sheets import DarkBox, HelpSheet, SettingsSheet
from ui.panels import BrightnessPanel, MonitorPanel, StatusCard
from ui.snapshot_panel import SnapshotPanel
from app.diag import DiagActions
from app.serial_queue import SerialQueue
from app.settings import SettingsActions
from app.brightness import BrightnessActions
from app.screen_power import ScreenPowerActions
from app.schedule import ScheduleActions
from app.snapshot_actions import SnapshotActions
from app.layout import LayoutActions
from app.cli_entry import run_cli
from app.runtime_state import RUNTIME_STATE
from app.topology_actions import TopologyActions
from app.update_actions import UpdateActions


def _migrate_old_logs():
    """老版本把日志写在 APPDATA，换到程序目录后把现有的几份搬一次过来。

    v2.01.5 之前日志在 `%APPDATA%\\MonitorBrightness`；现在优先放程序目录，
    这样出问题时整个目录打包发出去就行。搬一次、不覆盖已有的。
    **只在 main() 里调用**：单元测试不该有这个副作用。
    """
    if os.path.abspath(LOG_DIR) == os.path.abspath(CONFIG_DIR):
        return
    for name in ("events.log", "events.log.1", "error.log", "diag.log"):
        src = os.path.join(CONFIG_DIR, name)
        dst = os.path.join(LOG_DIR, name)
        try:
            if os.path.exists(src) and not os.path.exists(dst):
                shutil.copy2(src, dst)
        except Exception:
            pass


def _raster_line(x0, y0, x1, y1, thick=2):
    """把一条线段栅格化成像素集合（用于画对勾，避免手工列像素）。"""
    pts = set()
    steps = max(1, int(max(abs(x1 - x0), abs(y1 - y0)) * 3))
    for i in range(steps + 1):
        t = i / float(steps)
        x, y = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t
        for dx in range(thick):
            for dy in range(thick):
                pts.add((int(round(x)) + dx, int(round(y)) + dy))
    return pts


def route_wheel(event):
    """把滚轮事件交给鼠标下最近的「可滚动容器」。

    为什么不再让各个容器自己 bind_all：Tk 的 `unbind_all("<MouseWheel>")`
    会清掉**所有**绑定。P-27 那次修复（Sheet 里 bind_all + Destroy 时
    unbind_all）就引入了这个副作用 —— **开一次设置页再关掉，主界面滚轮
    永久失效**（用户实测：滚轮控制不了上下滚动）。

    现在的做法：整个进程只绑一次、永不 unbind；容器在自身上挂
    `_wheel_target` 标记，由本函数沿 master 链往上找。
    容器返回 False 表示"我不需要滚"，继续往上找。
    """
    w = getattr(event, "widget", None)
    while w is not None:
        target = getattr(w, "_wheel_target", None)
        if target is not None and target(event) is not False:
            return "break"
        w = getattr(w, "master", None)
    return None


def install_wheel_router(root):
    """进程级滚轮路由：只装一次（main 里调），谁都不许 unbind_all。"""
    root.bind_all("<MouseWheel>", route_wheel, add="+")


class App:
    """协调者：只负责装配与生命周期；动作由 9 个控制器对象组合承担。

    P3：以前是 9 个动作 mixin 多重继承。现在方法搬进控制器类（各自文件不变），
    App 在 `_init_controllers` 里注入自己并持有它们；对调用方仍是
    `app.monitor_on()` 这一套名字（`__getattr__` 分派到对应控制器）。
    """

    def __init__(self, root, start_minimized=False):
        """装配窗口。四段拆开是为了让每段能单独看懂（v2.03.0 U5）：
        窗口设置 → 状态初始化 → UI 装配 → 启动序列，顺序不能变。"""
        self.root = root
        self.tray = None
        self._init_controllers()
        self._init_window()
        self._init_state()
        self._build_ui()
        self._start(start_minimized)

    def _init_controllers(self):
        """组合装配动作控制器（P3）。控制器共享 App 状态字典（见 app/controller.py）。"""
        self._ctl_brightness = BrightnessActions(self)
        self._ctl_screen_power = ScreenPowerActions(self)
        self._ctl_schedule = ScheduleActions(self)
        self._ctl_snapshots = SnapshotActions(self)
        self._ctl_layout = LayoutActions(self)
        self._ctl_topology = TopologyActions(self)
        self._ctl_settings = SettingsActions(self)
        self._ctl_diag = DiagActions(self)
        self._ctl_updates = UpdateActions(self)
        self._controllers = (
            self._ctl_brightness, self._ctl_screen_power, self._ctl_schedule,
            self._ctl_snapshots, self._ctl_layout, self._ctl_topology,
            self._ctl_settings, self._ctl_diag, self._ctl_updates,
        )

    def __getattr__(self, name):
        """动作分派：名字定义在某个控制器类上 → 返回该控制器上的绑定方法。

        组合化之后，界面回调、控制器互调与既有调用 `app.xxx(...)` 都不用改。
        """
        for ctrl in self.__dict__.get("_controllers", ()):
            if hasattr(type(ctrl), name):
                return getattr(ctrl, name)
        raise AttributeError("'%s' object has no attribute '%r'"
                             % (type(self).__name__, name))

    def _init_window(self):
        """窗口标题 / 尺寸策略 / 深色标题栏。"""
        self.root.title("%s v%s" % (APP_TITLE, APP_VERSION))
        self.root.resizable(False, False)
        apply_dark_theme(self.root)


    def _init_state(self):
        """配置、显示器数据、各种运行标志、状态变量。"""
        self.cfg = load_config()
        # R1：CONFIG_LOAD_ERROR 是 core.config 的模块级状态，必须读定义处的
        # 当前值；主文件里再导出的同名字符串只是 import 时的快照。
        self._config_error = _config.CONFIG_LOAD_ERROR
        self.monitors = []
        self.mon_info = []
        self.bright_values = {}           # 当前每台屏的亮度（下标 → 0~100）
        self.topo_inactive = []           # 拓扑模式下断开的物理屏（GUI 灰显行）
        self._row_action = False          # 本次动作来自行内逐台按钮（不改勾选）
        # 走查 E2-03：models 键被 _load_model_cache 统一 str() 存盘，但一个
        # 手工编辑/旧版残留的非数字键会让 int(k) 抛 ValueError，windowed 下
        # stderr=None → 用户只看到"程序打不开"。跳过坏键，不拖垮 GUI。
        self.mon_models = {}
        for k, v in self.cfg.get("models", {}).items():
            try:
                self.mon_models[int(k)] = v
            except (TypeError, ValueError):
                continue
        self._read_queue = queue.Queue()
        self._bg_tasks = 0
        self._busy = False
        self._busy_action = None      # 当前忙任务对应的屏幕动作（"on"/"off"/None）
        # 忙时最后一次点击的单一串行队列（P3）：负载 (动作, 锚点)，结束后补执行一次
        self._pending_actions = SerialQueue()

        # 启动时**不猜**屏幕状态：unknown 直到第一次「检测」拿到真实读数。
        # v2.01.0：以前这里从配置里读 screen_state，等于把上次的记账当成当前事实。
        self._last_verdict = {"state": "unknown", "detail": ""}
        self.status_var = tk.StringVar(value="就绪")
        self.msg = DarkBox(self.root)
        # windowed 打包后 stderr 为 None，Tk 回调异常会彻底静默；
        # 落到 error.log + 状态栏，避免再出现「点了没反应」式黑洞。
        self.root.report_callback_exception = self._report_tk_error
        self._sheet = None
        self._editor = None
        self._probing = False
        self._brighting = False
        self._fit_pending = False
        self._fitted_h = -1

        self._snapshot_checked = False

        # 在线更新（v2.16.0）：只持有运行态，不落盘（换没换成功看 exe 自身）
        self._update_busy = False
        self._update_sheet = None
        self._update_info = {}
        self._update_dl = {"done": 0, "total": 0}
        self._update_cancel = False


    def _build_ui(self):
        """滚动区、顶部入口、左右两栏、状态回显与关窗钩子。

        双栏（C1）：左栏 = 当场控制（显示器 / 状态卡 / 亮度），右栏 = 模板与计划。
        面板构造都接受 parent，默认仍是 self.body —— 单测里的鸭子类型 app 不受影响。
        两栏各自 fill="y" 不拉伸高度，窗口高度取两栏中较高的那栏。
        """
        self.scroll = ScrollArea(self.root, UI["bg"], on_fit=self._fit_window)
        self.scroll.pack(side="top", fill="both", expand=True)
        self.body = self.scroll.body

        # 顶部：右侧两个入口（标题由系统标题栏承担，避免重复）
        top = tk.Frame(self.body, bg=UI["bg"])
        top.pack(fill="x", padx=14, pady=(8, 0))
        Button(top, "设置", self.open_settings, kind="ghost", width=52,
               height=24, pad_bg=UI["bg"], font_size=8).pack(side="right")
        Button(top, "说明", self.open_help, kind="ghost", width=52,
               height=24, pad_bg=UI["bg"], font_size=8).pack(side="right", padx=(0, 6))
        # v2.16.5：检查更新挪到主界面顶部（用户要求）：入口就在说明旁边，
        # 不用再翻设置页；点击后的流程（确认/下载/替换）与原来完全一致。
        Button(top, "更新", self.check_update_manual, kind="ghost", width=52,
               height=24, pad_bg=UI["bg"], font_size=8).pack(side="right", padx=(0, 6))

        # 两栏容器：放在 top 之下、底部留白之上。列宽由内容决定，不做均分 ——
        # 右栏计划行有 3 行文字，需要的宽度比左栏控制区大。
        cols = tk.Frame(self.body, bg=UI["bg"])
        cols.pack(fill="x")
        left = tk.Frame(cols, bg=UI["bg"])
        right = tk.Frame(cols, bg=UI["bg"])
        left.pack(side="left", fill="y")
        right.pack(side="left", fill="y", padx=(10, 0))

        # 左栏：显示器 → 状态卡 → 亮度（顺序保持用户此前的要求）
        self.mon_panel = MonitorPanel(self, parent=left)
        self.status_card = StatusCard(self, parent=left)
        self.status_card.pack(fill="x", padx=14, pady=(8, 0))
        self.bri_panel = BrightnessPanel(self, current_level(self.cfg),
                                         self.cfg.get("presets"), parent=left)
        # 右栏：模板与计划
        self.sch_panel = SnapshotPanel(self, self.cfg, parent=right)

        # 底部留白：最后一张卡的下缘不贴窗口下边（用户要求 10px）
        tk.Frame(self.body, bg=UI["bg"], height=10).pack(fill="x")

        # 没有底部状态栏：status_var.set() 的消息统一走状态卡的临时反馈行
        # （闪 3 秒回到常驻提示）。trace 必须在状态卡建好之后再挂。
        self.status_var.trace_add(
            "write", lambda *_: self.status_card.flash(self.status_var.get()))

        self.root.protocol("WM_DELETE_WINDOW", self._on_close)


    def _start(self, start_minimized):
        """启动序列：先让窗口画出来，再枚举/探测。

        启动优化（不升版号）：`refresh_monitors` 会同步枚举 DDC + CCD，
        原来在 mainloop 之前跑，窗口要等它做完才可见。
        现在用 after(50) 把首屏探测挪到第一帧之后，窗口先出、列表晚一点填。
        `refresh_snapshot_status` 本来就走后台，保持在前面不占首屏。
        """
        self.root.after(50, self._start_probe)
        self.refresh_snapshot_status()
        if self.cfg.get("tray_enabled", True):
            self._create_tray()
        if start_minimized and self.tray is not None:
            self.root.withdraw()

        # 配置读坏的显式提示（不能静默吞掉：用户的设置还在坏文件里）
        self.root.after(150, self._warn_config_error)

        # 启动后台自检：只校验任务定义与当前进程是否一致（不一致则原地重建）。
        # 不补执行、不改亮度、不熄屏；900ms 是给首屏探测让路，全程后台线程。
        self.root.after(900, self._start_snapshot_auto_checks)

        # v2.16.0：打包态启动 8s 后静默查一次更新（源码运行直接返回）。
        # 晚于首屏与任务自检，失败只写 dlog，不弹窗。
        self.root.after(8000, self._start_update_check)

        # v2.01.20：发现旧 APPDATA 配置时提示一句（不自动迁移）。
        # 延迟到首屏探测之后，避免被启动期的其它状态文案盖掉。
        old_cfg = old_config_present()
        if old_cfg:
            write_event_log("检测到旧版配置（未自动迁移）：%s" % old_cfg)
            self.root.after(1400, lambda p=old_cfg: self.status_var.set(
                "旧版配置在 %s；要沿用就手动复制 config.json 到程序目录" % p))

    def _start_probe(self):
        """首帧之后的首次枚举：先把窗口画出来，再填显示器列表。

        首次启动还要补写锚点（v2.01.17）：只在"从未保存过锚点"时写一次，
        不覆盖用户后续的手动选择；必须等 refresh_monitors 建好列表后再跑。
        """
        self.refresh_monitors()
        self.probe_screens()
        if not (self.cfg.get("monitor_anchors") or []):
            self.root.after_idle(self._first_run_detect)

    def _fit_window(self):
        """内容晚到（任务状态行/显示器行）后按请求尺寸重排窗口。

        窗口 resizable(False) 时 WM 不会自动跟随内容增长，晚到的行会被
        底边裁掉（用户实测）。两个护栏：
        1) 防抖：合并 80ms 内的多次触发（探测/任务状态/渲染常常连环触发）；
        2) 高度没变就跳过 geometry("")——整窗重排不便宜，且会闪。
        超高部分仍由 ScrollArea 的封顶 + 滚动条兜底。
        """
        if self._fit_pending:
            return
        self._fit_pending = True
        self.root.after(80, self._fit_window_now)

    def _fit_window_now(self):
        self._fit_pending = False
        try:
            self.root.update_idletasks()
            need = self.scroll.body.winfo_reqheight()
            if need == self._fitted_h:
                return
            self._fitted_h = need
            self.root.geometry("")
        except Exception:
            pass

    # ---------- 顶部入口 ----------
    def open_settings(self):
        try:
            # 必须留一个引用：Toplevel 被 GC 时窗口会跟着消失（实测踩过）
            self._sheet = SettingsSheet(self)
        except Exception as e:
            self.msg.showerror("打开设置失败", "%s: %s" % (type(e).__name__, e))

    def open_help(self):
        try:
            self._sheet = HelpSheet(self)
        except Exception as e:
            self.msg.showerror("打开说明失败", "%s: %s" % (type(e).__name__, e))
















    def selected_indices(self):
        return self.mon_panel.selected()








    # ---------- 统一异步入口 ----------
    def run_bg(self, job, on_done=None, busy=False):
        if busy:
            self._busy = True
            self._set_actions_enabled(False)
        self._bg_tasks += 1

        def runner():
            try:
                result = job()
            except Exception as e:
                result = e
            self._read_queue.put(("done", (on_done, result, busy), None))

        threading.Thread(target=runner, daemon=True).start()
        self._poll_read_queue()

    def _poll_read_queue(self):
        # 走查 E1-03：回调里直接调 screen_on/off → run_bg 内又同步调
        # _poll_read_queue，每次重入都会多挂一条 after(150)，链数随调用次数
        # 线性增长且永不回落。用 _polling 护栏保证同时只有一条链。
        if getattr(self, "_polling", False):
            return
        self._polling = True
        try:
            self._poll_read_queue_inner()
        finally:
            self._polling = False

    def _poll_read_queue_inner(self):
        while True:
            try:
                kind, payload, _extra = self._read_queue.get_nowait()
            except queue.Empty:
                break
            if kind != "done":
                continue
            on_done, result, busy = payload
            self._bg_tasks = max(0, self._bg_tasks - 1)
            if busy:
                self._busy = False
                self._busy_action = None
                self._set_actions_enabled(True)
            try:
                if on_done is not None:
                    on_done(result)
            finally:
                # 忙时排队的屏幕请求：当前动作一结束就补执行（只一次）
                if busy:
                    self._dispatch_pending_screen()
        if self._bg_tasks > 0:
            self.root.after(150, self._poll_read_queue)





































    def _on_close(self):
        if self.tray is not None:
            self.root.withdraw()
            self.status_var.set("已最小化到托盘（右下角图标，右键可退出）")
            return
        self.root.destroy()

    # ---------- 启动自检（只校验任务，不执行业务动作） ----------
    def _report_tk_error(self, exc, val, tb):
        """Tk 回调异常兜底：windowed 下 stderr 不可见，必须落盘并提示。"""
        detail = "".join(traceback.format_exception(exc, val, tb))
        try:
            os.makedirs(CONFIG_DIR, exist_ok=True)
            with open(ERROR_FILE, "a", encoding="utf-8") as f:
                f.write("%s\n%s\n" % (datetime.now().strftime("%Y-%m-%d %H:%M:%S"), detail))
        except Exception:
            pass
        short = "%s: %s" % (getattr(exc, "__name__", "错误"), val)
        try:
            write_event_log("界面异常 %s" % short)
        except Exception:
            pass
        try:
            self.status_var.set("界面异常：%s（详见 error.log）" % short)
        except Exception:
            pass

    def _warn_config_error(self):
        if self._config_error:
            self.status_var.set("配置文件读取失败，已使用默认值")
            self.msg.showwarning("配置文件有问题", self._config_error)


_MUTEX_NAME = "MonitorBrightness_SingleInstance"


# R6 批次 B：互斥体句柄由 app.runtime_state.RUNTIME_STATE 保活。


def acquire_single_instance(name=_MUTEX_NAME):
    """尝试获取单实例互斥体。返回 True=本进程是首个实例。

    已有实例时：尝试把它的主窗口恢复并置前，然后返回 False（调用方应退出）。
    name 参数供测试注入专用互斥体名（默认用全局单实例名）。
    互斥体随进程退出自动释放（崩溃残留的 abandoned 状态不影响下次创建）。
    """
    if os.name != "nt":
        return True
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    k32.CreateMutexW.restype = wintypes.HANDLE
    k32.CreateMutexW.argtypes = [wintypes.LPCWSTR, wintypes.BOOL, wintypes.LPCWSTR]
    handle = k32.CreateMutexW(None, False, name)
    if ctypes.get_last_error() == 183:          # ERROR_ALREADY_EXISTS
        _activate_existing_window()
        if handle:
            k32.CloseHandle(handle)
        return False
    RUNTIME_STATE.mutex_handle = handle         # 保引用，防止句柄被 GC 关闭
    return True


def _activate_existing_window():
    """把已运行实例的主窗口（按标题前缀枚举，含托盘隐藏态）恢复并置前。"""
    user32 = ctypes.windll.user32
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def cb(hwnd, _lparam):
        buf = ctypes.create_unicode_buffer(256)
        user32.GetWindowTextW(hwnd, buf, 256)
        if buf.value.startswith(APP_TITLE):
            found.append(hwnd)
        return True

    user32.EnumWindows(cb, 0)
    for hwnd in found:
        user32.ShowWindow(hwnd, 9)              # SW_RESTORE
        user32.SetForegroundWindow(hwnd)




def _apply_window_icon(root):
    """窗口/任务栏图标（v2.08.0）。

    `default=True` 让之后弹出的 Toplevel（帮助、设置）继承同一个图标，否则它们
    会退回 Tk 默认的羽毛图标。资源缺失只降级、不报错：图标是外观，不该拦住启动
    —— 但要留一行 dlog，否则"打包漏了 assets"会表现成"图标悄悄没了"，无从查起。
    """
    if not os.path.isfile(ICON_FILE):
        dlog("icon.missing", path=ICON_FILE, frozen=bool(getattr(sys, "frozen", False)))
        return
    try:
        root.iconbitmap(default=ICON_FILE)
    except Exception as e:
        dlog("icon.rejected", path=ICON_FILE, err="%s: %s" % (type(e).__name__, e))


def _start_gui(args, ready_file=""):
    """单实例检查通过后装配 Tk；失败路径只提示，不抛异常。"""
    if not acquire_single_instance():
        return                                  # 已有实例：已唤起其窗口，直接退出
    if not PIL_OK:
        # GUI 明确报错退出；CLI 路径（--set/--apply-schedule/--diag/--selftest）不受影响
        from tkinter import messagebox
        messagebox.showerror(
            "缺少 Pillow",
            "图形界面需要 Pillow（用于圆角抗锯齿贴图），当前环境没有安装。\n\n"
            "命令行功能仍可正常使用：--set / --list / --probe / --diag / --selftest / "
            "--apply-schedule。\n安装后重试：pip install pillow")
        return
    root = tk.Tk()
    _apply_window_icon(root)
    apply_tk_scaling(root)          # 必须在建控件之前：字体按新比例算
    install_wheel_router(root)      # 滚轮全局路由：只装这一次，谁都不许 unbind_all
    App(root, start_minimized=("--minimized" in args))
    apply_dark_titlebar(root)
    # P3：装配完成 → 写就绪握手；替换脚本以它（而非固定 1.5s 观察）判定成功
    signal_update_ready(ready_file, APP_VERSION)
    root.mainloop()


def _log_cli_crash(exc):
    """CLI 路径的未捕获异常兜底（v2.07.0）。

    打包成 --windowed 后 `sys.stderr` 是 None，`write_err()` 写不出来；到点执行失败时
    任务计划程序只留一个退出码 1，**原因彻底丢失**。这里把完整堆栈写进 error.log，
    事件日志留一行摘要 —— 用户排障不用再靠猜。
    """
    detail = "".join(traceback.format_exception(type(exc), exc, exc.__traceback__))
    try:
        os.makedirs(LOG_DIR, exist_ok=True)
        with open(ERROR_FILE, "a", encoding="utf-8") as f:
            f.write("%s\n%s\n" % (datetime.now().strftime("%Y-%m-%d %H:%M:%S"), detail))
    except Exception:
        pass
    try:
        write_event_log("命令行执行异常：%s: %s" % (type(exc).__name__, exc))
    except Exception:
        pass
    try:
        dlog("cli.crash", err="%s: %s" % (type(exc).__name__, exc))
    except Exception:
        pass


def main():
    args = sys.argv[1:]
    # v2.06.1：先把 stdio 固定成 UTF-8，否则重定向/管道下继承代码页写不了中文，
    # --selftest / --diag 的中文行会被 write_out 的兜底静默吞掉。
    ensure_utf8_stdio()
    # v2.01.20：不自动迁移旧配置（用户决策：每台电脑各用各的）。
    # 旧 APPDATA 文件只在界面上提示一句，由用户决定是否手动拷贝。
    _migrate_old_logs()
    # P3：替换脚本用 `--update-ready <握手文件>` 拉起新版本；摘掉私有参数，
    # 其余 CLI 分支与 --minimized 判定照旧。
    ready_file, args = extract_ready_arg(args)
    dlog("app.start", ver=APP_VERSION, argv=args,
         packaged=bool(getattr(sys, "frozen", False)),
         py="%d.%d.%d" % sys.version_info[:3])
    try:
        if run_cli(args):
            return
    except SystemExit:
        raise
    except Exception as e:
        # 只兜 CLI 分支：GUI 有自己的 Tk 兜底与 PyInstaller 弹窗，不在这里吞掉
        _log_cli_crash(e)
        sys.exit(1)
    _start_gui(args, ready_file)
