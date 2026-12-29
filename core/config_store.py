# -*- coding: utf-8 -*-
"""配置存储：读 / 写 / 坏配置备份 / 运行期缓存分离（P2 从 core/config.py 拆出）。

分工：
  - 用户配置写 config.json（设置项来自 core.config_schema 的声明表）；
  - 运行期可重建缓存（models 型号 / caps 能力串）写同目录的 cache.json，
    不再混进用户配置；旧版把缓存嵌在 config.json 里的，加载时兼容读取，
    下一次保存自动迁到 cache.json（加载本身只读，不写文件）。
"""
import json
import os
import shutil
import tempfile
from datetime import datetime

from core import state as _state
from core.config_migrate import migrate_anchor_luid, migrate_raw, prune_snapshot_schedules
from core.config_schema import CONFIG_VERSION, SETTING_BY_KEY, coerce_setting, default_config
from core.logging import diag_set_enabled, write_event_log
from core.paths import CONFIG_DIR, CONFIG_FILE, LEGACY_CONFIG_DIR

CACHE_FILE_NAME = "cache.json"
# 不进用户配置的键：运行期缓存，存在 cache.json
CACHE_ONLY_KEYS = ("models", "caps")


def cache_file():
    """运行期缓存落盘位置：与 config.json 同目录的 cache.json。"""
    return os.path.join(CONFIG_DIR, CACHE_FILE_NAME)


def read_cache_file():
    """读 cache.json；不存在或读坏返回 None（调用方回退旧 config.json 内嵌缓存）。"""
    try:
        with open(cache_file(), "r", encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError):
        return None
    return data if isinstance(data, dict) else None


def load_model_cache(models):
    """型号名缓存（非用户设置）：第二次启动起秒出型号，不再读 3s 的 DDC。"""
    if isinstance(models, dict):
        return {str(k): str(v) for k, v in models.items() if v}
    return {}


def seed_caps_cache(caps_raw):
    """把能力串缓存播种进 core.state（只在加载时读，不回写文件）。

    能力串是面板的静态固件属性（实测 3.1s/台），每次熄灭前都重读一遍曾让
    DDC 熄灭耗时 6.3s/2 台 —— 缓存后只剩真正的写入 (~62ms/台)。换显示器后
    EDID 变化 → key 不命中 → 首次实测刷新。
    v1.9.0 起 key 里带 EDID 短哈希（dev#uid），旧 dev-only 键不再播种：
    换面板后不会沿用旧缓存，代价只是首次重新实测一次。
    走查 E2-02：caps 是程序自己写的缓存，但手工编辑/旧版残留可能写成
    list/str/int。原来只防 falsy，类型错时 .items() 抛 AttributeError，
    被外层 except 当成"整份配置读坏"→ 用户所有设置回落默认值。
    """
    if not isinstance(caps_raw, dict):
        return
    cache = _state.caps_cache()
    for dev, caps in caps_raw.items():
        if isinstance(caps, str) and caps and "#" in str(dev):
            cache.setdefault(dev, caps)


def backup_bad_config(reason):
    """读坏时把原文件留一份副本，避免下一次保存把它彻底覆盖掉。"""
    try:
        stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
        bak = "%s.bad-%s.json" % (CONFIG_FILE, stamp)
        shutil.copy2(CONFIG_FILE, bak)
        return "配置文件读取失败（%s）。已备份为 %s，本次使用默认值。" % (reason, bak)
    except Exception:
        return "配置文件读取失败（%s）。备份失败，本次使用默认值。" % reason


def _read_config_raw():
    """读 config.json 并做结构迁移；顶层不是 JSON 对象视作读坏。"""
    with open(CONFIG_FILE, "r", encoding="utf-8") as f:
        raw = json.load(f)
    if not isinstance(raw, dict):
        raise ValueError("顶层不是 JSON 对象")
    return migrate_raw(raw)


def load_config():
    """读取配置；兼容 v1.0.0 的单选字段 monitor（int）→ v2 的 monitors（list）。

    逐键走 coerce_setting，所以新增一个设置**不用**再来这里加一行校验。
    读坏时不再静默吞掉：备份坏文件 + 把原因记到 CONFIG_LOAD_ERROR，由界面提示。
    models/caps 缓存优先读 cache.json；没有时回退旧 config.json 内嵌缓存。
    """
    _state.set_load_error("")
    cfg = default_config()
    if not os.path.exists(CONFIG_FILE):
        return cfg
    try:
        raw = _read_config_raw()
        cache = read_cache_file()
        if cache is None:                 # 旧版：缓存嵌在 config.json 里
            cache = {"caps": raw.get("caps"), "models": raw.get("models")}
        seed_caps_cache(cache.get("caps"))
        for key in SETTING_BY_KEY:
            if key in raw:
                cfg[key] = coerce_setting(key, raw[key])
        cfg = migrate_anchor_luid(cfg)
        cfg["snapshot_schedules"] = prune_snapshot_schedules(cfg)
        cfg["models"] = load_model_cache(cache.get("models"))
        diag_set_enabled(cfg.get("diag_log", True))
    except Exception as e:
        _state.set_load_error(backup_bad_config("%s: %s" % (type(e).__name__, e)))
    return cfg


def atomic_write_text(path, text):
    """原子写：同目录 mkstemp + os.replace，断电/并发读都不会读到半个文件。"""
    folder = os.path.dirname(path) or "."
    os.makedirs(folder, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=".tmp-", suffix=".json", dir=folder)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(text)
        os.replace(tmp, path)
    except Exception:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def cache_payload(cfg):
    """cache.json 的内容：运行期可重建的 models/caps。"""
    payload = {}
    models = cfg.get("models")
    if isinstance(models, dict):
        payload["models"] = {str(k): str(v) for k, v in models.items() if v}
    if _state.caps_cache():
        payload["caps"] = dict(_state.caps_cache())
    return payload


def save_config(cfg):
    """保存配置：原子写。用户配置写 config.json，运行期缓存写 cache.json。

    v2.01.0：不再做"屏幕状态按磁盘时间戳合并"——程序已经不记屏幕状态账
    （见 screen_verdict 的说明），没有需要跨进程协调的运行态字段，
    自然也没有"内存旧值覆盖磁盘新值"的问题。

    v2.01.20：**不迁移、不镜像**（用户决策）。配置就是程序目录那一份；
    老版本留在 APPDATA 的文件不自动搬，跨机器/跨版本各用各的。

    v2.03.0（重构 P1）：**写入失败必须留痕**。全文 18 处调用里，至少 7 处是
    `save_config(self.cfg)` 裸调用、直接丢弃返回值——磁盘只读、目录被占、
    杀软锁定都表现为"设置改了但下次启动又变回去"，且没有任何线索。
    这里统一写一条事件日志，不管调用方看不看返回值。

    P2：models/caps 从用户配置剥出来写 cache.json（先写缓存再写配置，
    缓存写失败时用户配置保持旧值，返回一致的失败结果）。
    """
    try:
        os.makedirs(CONFIG_DIR, exist_ok=True)
        atomic_write_text(cache_file(), json.dumps(
            cache_payload(cfg), ensure_ascii=False, indent=2))
        payload = {k: v for k, v in cfg.items() if k not in CACHE_ONLY_KEYS}
        payload["version"] = CONFIG_VERSION
        atomic_write_text(CONFIG_FILE, json.dumps(payload, ensure_ascii=False, indent=2))
        return True, ""
    except Exception as e:
        # 双层保护：日志本身再失败（比如整个目录只读）也不能把异常抛回调用方，
        # 否则"保存失败"会变成"程序崩溃"，那是更糟的结果。
        try:
            write_event_log("配置保存失败：%s" % e)
        except Exception:
            pass
        return False, str(e)


def old_config_present():
    """程序目录没有配置、而旧 APPDATA 目录有时，返回旧文件路径（否则 ""）。

    v2.01.20：不自动迁移，但要让用户知道"旧配置还在那儿"，而不是以为丢了。
    只读判断，不碰文件。
    """
    if os.path.abspath(CONFIG_DIR) == os.path.abspath(LEGACY_CONFIG_DIR):
        return ""
    if os.path.exists(CONFIG_FILE):
        return ""
    old = os.path.join(LEGACY_CONFIG_DIR, "config.json")
    return old if os.path.exists(old) else ""


__all__ = [
    "CONFIG_DIR", "CONFIG_FILE", "LEGACY_CONFIG_DIR", "CACHE_FILE_NAME",
    "CACHE_ONLY_KEYS", "cache_file", "read_cache_file", "load_model_cache",
    "seed_caps_cache", "backup_bad_config", "load_config", "atomic_write_text",
    "cache_payload", "save_config", "old_config_present",
]
