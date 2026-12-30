# -*- coding: utf-8 -*-
"""配置声明表与值规整（P2 从 core/config.py 拆出，函数体逐字搬移）。

设置项的唯一声明表在此，其余全部由它派生（默认值、校验、界面、注册脚本）。
本模块只做纯数据变换，不碰磁盘、不读路径；读写归 core.config_store，
跨版本迁移归 core.config_migrate。

依赖方向：config_schema → domain.timeutil。
"""
import uuid

from domain.timeutil import normalize_days, normalize_time_input, parse_hhmm

# ============================================================
# 一、配置声明表（设置项的唯一真源）
# ============================================================
# 为什么要有这张表：实测这些键在源码里触点 5~9 处（Fowler 的 Shotgun Surgery），
# 加一个设置要同时改 默认值表 / 校验 / 建控件 / 读表单 / 拼注册脚本 五六处。
# 现在只有这里声明一次，其余地方一律派生。
#   kind: indices 显示器序号列表 | hhmm 时间 | level 亮度 0-100 | flag 开关
DEFAULT_SLOTS = [{'time': '08:30', 'level': 80, 'screen': '', 'days': []},
                 {'time': '21:00', 'level': 0, 'screen': '', 'days': []}]


# v2.04：熄灭方式固定为 topology（CCD 断开副屏）。ddc 待机与系统级广播
# 因兼容性/适用性差已移除；旧配置里的 screen_off_method / ddc_allow_undeclared /
# wake_* 键会被 load_config 自动丢弃，不影响行为。
SETTINGS = (
    {"key": "monitors", "kind": "indices", "default": []},
    # 设备名锚点（如 ['DISPLAY1','DISPLAY2']），与 monitors 同序对应。
    # 为什么不只用下标：EnumDisplayMonitors 的顺序会随显卡驱动/接线变化而重排，
    # 只存下标就会出现"熄的是这块屏、点的是那块屏"（另一台电脑点亮失效的形态之一）。
    {"key": "monitor_ids", "kind": "ids", "default": []},
    # 快捷预设：三个按钮的亮度值，用户可改（0/75/100 是出厂默认）
    {"key": "presets", "kind": "levels", "default": [0, 75, 100]},
    {"key": "slots", "kind": "slots", "default": DEFAULT_SLOTS},
    # v2.06：布局模板与计划分开。模板 = 一组显示器状态（可复用），
    # 计划 = 时间/星期 + 引用哪个模板。旧 snapshot_tasks 在 load_config 里自动迁移
    # （屏幕构成完全相同的合并成一个模板），旧 slots 仅兼容读取。
    {"key": "snapshot_templates", "kind": "snapshot_templates", "default": []},
    {"key": "snapshot_schedules", "kind": "snapshot_schedules", "default": []},
    # 「倒计时恢复」的秒数（0~60）：v2.16.6 前写死在面板里，重启就回 3 秒
    {"key": "restore_seconds", "kind": "int", "min": 0, "max": 60, "default": 3},
    {"key": "enabled", "kind": "flag", "default": False},
    {"key": "catch_up_on_logon", "kind": "flag", "default": True},
    {"key": "tray_enabled", "kind": "flag", "default": True},             # 托盘开关（关 = 点 X 直接退出）
    # ⚠️ v2.01.0 删除了 screen_state / screen_state_at / screen_off_tick：
    # 程序不再维护"屏幕现在亮还是灭"的状态账。拓扑才是唯一事实源，
    # 每次需要结论时现场读（见 screen_verdict）。旧配置里残留的同名字段
    # 会被 load_config 丢弃，不影响任何行为。
    # v2.04：熄灭只走拓扑。DDC 仅保留亮度读写与只读探测；不再写 0xD6/0x60，
    # 也不发系统级 SC_MONITORPOWER 广播。点亮 = 拓扑接回 + 写亮度。
    # 拓扑模式的显示器锚点（显卡 LUID + EDID mfr/prod + connectorInstance）。
    # E1 只读层先声明；E2 才做旧 monitors/monitor_ids 的迁移。
    {"key": "monitor_anchors", "kind": "anchors", "default": []},
    # 每块屏"断开那一刻"的桌面位置与尺寸，只为接回时摆回原位。
    # **这不是状态账**：它记的是摆放偏好，而且每次断开前都按当下的真实值
    # 重写一遍 —— 用户在 Windows 里挪过屏，这里就跟着变，不会与现实脱节。
    # 断开之后这个信息就再也读不到了（Windows 会把该屏的 mode 项摘掉），
    # 所以只能在断开前抓一次。
    {"key": "monitor_positions", "kind": "positions", "default": {}},
    # 诊断日志开关（临时项，v2.01.4 引入；问题收敛后连同 dlog 一起删掉）。
    {"key": "diag_log", "kind": "flag", "default": True},
    # 交接主屏会把所有屏平移，Windows 会顺手把应用窗口挤到一起且不搬回来。
    # 打开时由本程序在动作后把窗口"跟着它的屏"搬一次（v2.01.9）。
    {"key": "window_follow", "kind": "flag", "default": True},
)
SETTING_BY_KEY = {s["key"]: s for s in SETTINGS}
CONFIG_VERSION = 12


def coerce_setting(key, value):
    """按声明表把值规整到合法域；非法/缺失一律回落默认值。"""
    spec = SETTING_BY_KEY.get(key)
    if spec is None:
        return value
    kind = spec["kind"]
    if kind == "level":
        try:
            return max(0, min(100, int(float(value))))
        except Exception:
            return spec["default"]
    if kind == "hhmm":
        return value if valid_hhmm(value) else spec["default"]
    if kind == "flag":
        return bool(value)
    if kind == "slots":
        return coerce_slots(value)
    if kind == "snapshot_templates":
        return coerce_snapshot_templates(value)
    if kind == "snapshot_schedules":
        return coerce_snapshot_schedules(value)
    if kind == "levels":
        return coerce_levels(value, spec["default"])
    if kind == "ids":
        return coerce_ids(value)
    if kind == "choice":
        return value if value in spec.get("values", ()) else spec["default"]
    if kind == "int":
        try:
            n = int(value)
            lo = int(spec.get("min", 0))
            hi = int(spec.get("max", 120))
            return max(lo, min(hi, n))
        except Exception:
            return spec["default"]
    if kind == "anchors":
        if not isinstance(value, (list, tuple)):
            return []
        out = []
        for a in value:
            text = str(a or "").strip()
            if text and text not in out:
                out.append(text)
            if len(out) >= 32:
                break
        return out
    if kind == "positions":
        return coerce_positions(value)
    return normalize_indices(value)


def coerce_positions(value):
    """{锚点: [x, y, w, h]}；坏项直接丢掉，不让一个坏值毁掉整份配置。"""
    if not isinstance(value, dict):
        return {}
    out = {}
    for k, v in value.items():
        if not isinstance(v, (list, tuple)) or len(v) != 4:
            continue
        try:
            nums = [int(round(float(n))) for n in v]
        except (TypeError, ValueError, OverflowError):
            continue
        if nums[2] <= 0 or nums[3] <= 0:      # 宽高必须为正
            continue
        out[str(k)] = nums
        if len(out) >= 16:                    # 换过的屏会留下旧锚点，封个顶
            break
    return out


def coerce_levels(value, fallback):
    """把预设亮度规整成与默认值**等长**的 0-100 整数列表。

    长度以默认值为准（当前 3 个）：多截断、少用默认值补齐，
    这样界面永远有固定个数的按钮，不会因配置残缺而少画一个。
    """
    want = len(fallback)
    out = []
    for item in as_iterable(value):
        if len(out) >= want:
            break
        try:
            out.append(max(0, min(100, int(float(item)))))
        except (TypeError, ValueError, OverflowError):
            continue
    while len(out) < want:
        out.append(fallback[len(out)])
    return out[:want]


def coerce_ids(value):
    """设备名锚点：去空、去重、保持顺序（如 ['DISPLAY1','DISPLAY2']）。"""
    out = []
    for item in as_iterable(value):
        name = str(item).strip()
        if name and name not in out:
            out.append(name)
    return out


def valid_hhmm(text):
    """'HH:MM' 合法性（时间分档、时间段编辑共用）。"""
    try:
        h, m = str(text).strip().split(":")
        return 0 <= int(h) <= 23 and 0 <= int(m) <= 59
    except (TypeError, ValueError, AttributeError):
        return False


def to_index(item):
    """单个元素转成非负整数序号；非法返回 None。"""
    try:
        i = int(item)
    except (TypeError, ValueError, OverflowError):
        return None
    return i if i >= 0 else None


def split_spec(text):
    """'0, 2' → ['0','2']。"""
    return [p for p in text.replace(" ", "").split(",") if p != ""]


def as_iterable(value):
    """不是可迭代对象就返回空列表，让上层自然得到空结果。"""
    try:
        iter(value)
    except TypeError:
        return []
    return value


def normalize_indices(value):
    """把各种写法的显示器序号整理成有序去重的 int 列表。空/all → []（表示全部）。"""
    if value is None or value == "" or value == "all":
        return []
    if isinstance(value, (int, float)):
        value = [value]
    elif isinstance(value, str):
        value = split_spec(value)
    out = []
    for item in as_iterable(value):
        i = to_index(item)
        if i is not None and i not in out:
            out.append(i)
    return sorted(out)


def coerce_slots(value):
    """把各种写法规整成 [{time, level}]：按时间排序、时间去重、亮度 0-100、至少一档。"""
    out, seen = [], set()
    if isinstance(value, (list, tuple)):
        for item in value:
            if not isinstance(item, dict):
                continue
            # 兼容旧写法：9:5 / 09：05 / 0905 统一成 09:05，顺带把"同一分钟"
            # 的不同写法去重（否则会注册两个同一时刻的触发器）
            t = normalize_time_input(item.get("time")) or ""
            if not t or t in seen:
                continue
            seen.add(t)
            try:
                lv = max(0, min(100, int(float(item.get("level", 50)))))
            except Exception:
                lv = 50
            scr = str(item.get("screen", "")).strip().lower()
            if scr not in ("", "off", "on"):
                scr = ""
            out.append({"time": t, "level": lv, "screen": scr,
                        "days": normalize_days(item.get("days"))})
    if not out:                      # 至少一档，否则调度无从判定
        out = [dict(d) for d in DEFAULT_SLOTS]
    return sorted(out, key=lambda x: parse_hhmm(x["time"], (0, 0)))


SNAP_ID_CHARS = frozenset("0123456789abcdef")


def snapshot_task_id(value):
    """快照任务身份：8 位小写十六进制；缺失或不合法就新生成。

    它是「配置里的任务」与「Windows 计划任务名 / CLI 参数」之间的唯一桥梁。
    v2.05.1 起一条快照对应一个计划任务，靠这个 id 认领，不再用 HH:MM 反查
    （走查 K-01 同分钟多任务、K-02 补跑跨分钟，根因都是反查）。
    """
    tid = str(value or "").strip().lower()
    if len(tid) == 8 and set(tid) <= SNAP_ID_CHARS:
        return tid
    return uuid.uuid4().hex[:8]


def coerce_snapshot_screen(s):
    """单块屏的字段规整；不是 dict、或没有锚点 → 丢弃（返回 None）。"""
    if not isinstance(s, dict):
        return None
    anchor = str(s.get("anchor") or "").strip()
    if not anchor:
        return None
    try:
        lv = max(0, min(100, int(float(s.get("level", 50)))))
    except Exception:
        lv = 50
    try:
        hz = max(0, min(1000, int(float(s.get("hz") or 0))))
    except Exception:
        hz = 0
    side = str(s.get("side") or "right").lower()
    align = str(s.get("align") or "top").lower()
    return {
        "anchor": anchor,
        "label": str(s.get("label") or "")[:80],
        "dev": str(s.get("dev") or "")[:64],
        "vdd": bool(s.get("vdd")),
        "hz": hz,
        "active": bool(s.get("active", True)),
        "level": lv,
        "primary": bool(s.get("primary")),
        "side": side if side in ("left", "right") else "right",
        "align": align if align in ("top", "bottom") else "top",
        "w": max(0, int(s.get("w") or 0)),
        "h": max(0, int(s.get("h") or 0)),
    }


def ensure_one_primary(screens):
    """主屏最多一块；一块都没选就把第一块点亮的设为主屏。"""
    prim = [s for s in screens if s["primary"] and s["active"]]
    if len(prim) > 1:
        for s in prim[1:]:
            s["primary"] = False
    elif not prim:
        first = next((s for s in screens if s["active"]), None)
        if first is not None:
            first["primary"] = True


def coerce_snapshot_templates(value):
    """布局模板：id + 名称 + 一组屏幕状态；坏项丢弃，不毁整份配置。"""
    if not isinstance(value, (list, tuple)):
        return []
    out, seen = [], set()
    for item in value[:64]:
        if not isinstance(item, dict):
            continue
        tid = snapshot_task_id(item.get("id"))
        while tid in seen:               # 撞 id 会撞 Windows 任务名/引用
            tid = uuid.uuid4().hex[:8]
        seen.add(tid)
        screens = []
        for s in (item.get("screens") or [])[:32]:
            got = coerce_snapshot_screen(s)
            if got is not None:
                screens.append(got)
        if not screens:
            continue
        ensure_one_primary(screens)
        out.append({"id": tid,
                    "name": str(item.get("name") or "布局模板")[:40],
                    "screens": screens})
    return out


def coerce_snapshot_schedules(value):
    """计划：时间/星期 + 模板 id。引用不存在的模板由 load_config 统一清掉。"""
    if not isinstance(value, (list, tuple)):
        return []
    out, seen = [], set()
    for item in value[:128]:
        if not isinstance(item, dict):
            continue
        t = normalize_time_input(item.get("time")) or ""
        tpl = str(item.get("template") or "").strip().lower()
        if not t or not tpl:
            continue
        sid = snapshot_task_id(item.get("id"))
        while sid in seen:
            sid = uuid.uuid4().hex[:8]
        seen.add(sid)
        out.append({"id": sid, "template": tpl, "time": t,
                    "days": normalize_days(item.get("days"))})
    out.sort(key=lambda x: parse_hhmm(x["time"], (0, 0)))
    return out


def default_config():
    """默认配置 —— 由 SETTINGS 表派生（不再手写第二份默认值）。"""
    return {spec["key"]: spec["default"] for spec in SETTINGS}


__all__ = [
    "DEFAULT_SLOTS", "SETTINGS", "SETTING_BY_KEY", "CONFIG_VERSION",
    "coerce_setting", "coerce_positions", "coerce_levels", "coerce_ids",
    "valid_hhmm", "to_index", "split_spec", "as_iterable", "normalize_indices",
    "coerce_slots", "SNAP_ID_CHARS", "snapshot_task_id", "coerce_snapshot_screen",
    "ensure_one_primary", "coerce_snapshot_templates", "coerce_snapshot_schedules",
    "default_config",
]
