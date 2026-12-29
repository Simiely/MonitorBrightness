# -*- coding: utf-8 -*-
"""配置门面（P2：原 637 行单体拆为 schema / migrate / store / autostart / version）。

拆分后本模块只保留对外兼容面，不含业务逻辑：
  - 再导出全部公开名：旧代码 `from core.config import X` 一处都不用改；
  - 保留旧私有名的别名（`_coerce_*` / `_migrate_*` / `_atomic_write_text` 等），
    供既有测试与脚本继续按旧路径取用；
  - 旧模块级状态名 CONFIG_LOAD_ERROR / CAPS_CACHE 只读转发到 core.state；
  - 路径名 CONFIG_DIR / CONFIG_FILE / LEGACY_CONFIG_DIR 的读写都转发到
    core.config_store：真正读写文件的是 store 的模块全局，测试用
    `cfg_mod.CONFIG_FILE = ...` 隔离时改的必须是 store 那一份才不会假隔离。

依赖方向：config → core.config_schema / config_migrate / config_store /
autostart / version / state；这些子模块互不依赖 config，没有环。
diag_export 需要的 load_config 在 core.logging 里用**局部 import**取，
两模块之间没有模块级环。
"""
import sys
import types

from core import config_store as _store
from core import state as _state
from core.autostart import (
    AUTOSTART_RUN_NAME, autostart_path, get_autostart, set_autostart,
)
from core.config_migrate import (
    migrate_anchor_luid, migrate_legacy_keys, migrate_raw,
    migrate_snapshot_tasks, prune_snapshot_schedules, screens_key,
)
from core.config_schema import (
    CONFIG_VERSION, DEFAULT_SLOTS, SETTING_BY_KEY, SETTINGS, SNAP_ID_CHARS,
    as_iterable, coerce_ids, coerce_levels, coerce_positions, coerce_setting,
    coerce_slots, coerce_snapshot_schedules, coerce_snapshot_screen,
    coerce_snapshot_templates, default_config, ensure_one_primary,
    normalize_indices, snapshot_task_id, split_spec, to_index, valid_hhmm,
)
from core.config_store import (
    CACHE_FILE_NAME, CACHE_ONLY_KEYS, atomic_write_text, backup_bad_config,
    cache_file, cache_payload, load_config, load_model_cache, old_config_present,
    read_cache_file, save_config, seed_caps_cache,
)
from core.version import APP_TITLE, APP_VERSION

# ---- 旧私有名兼容别名（新代码请改用公开名）--------------------------------
_coerce_levels = coerce_levels
_coerce_ids = coerce_ids
_valid_hhmm = valid_hhmm
_to_index = to_index
_split_spec = split_spec
_as_iterable = as_iterable
_snap_task_id = snapshot_task_id
_coerce_snapshot_screen = coerce_snapshot_screen
_ensure_one_primary = ensure_one_primary
_coerce_snapshot_templates = coerce_snapshot_templates
_coerce_snapshot_schedules = coerce_snapshot_schedules
_screens_key = screens_key
_migrate_snapshot_tasks = migrate_snapshot_tasks
_migrate_anchor_luid = migrate_anchor_luid
_load_model_cache = load_model_cache
_backup_bad_config = backup_bad_config
_atomic_write_text = atomic_write_text
_autostart_path = autostart_path

# 这些名字真实定义在 core.config_store，读写都要落到那边（见 _ConfigFacadeModule）
_FORWARDED_PATHS = frozenset(("CONFIG_DIR", "CONFIG_FILE", "LEGACY_CONFIG_DIR"))


def __getattr__(name):
    """PEP 562 兼容层：旧模块级名字按需转发。

    CONFIG_LOAD_ERROR / CAPS_CACHE 只读转发到 core.state（写入走
    core.state.set_load_error() / caps_cache()）；路径名转发到 core.config_store。
    """
    if name == "CONFIG_LOAD_ERROR":
        return _state.get_load_error()
    if name == "CAPS_CACHE":
        return _state.caps_cache()
    if name in _FORWARDED_PATHS:
        return getattr(_store, name)
    raise AttributeError("module %r has no attribute %r" % (__name__, name))


class _ConfigFacadeModule(types.ModuleType):
    """把对旧路径名的赋值转发到 core.config_store 的模块全局。"""

    def __setattr__(self, name, value):
        if name in _FORWARDED_PATHS:
            setattr(_store, name, value)
            return
        super().__setattr__(name, value)


__all__ = [
    "APP_TITLE", "APP_VERSION", "DEFAULT_SLOTS", "SETTINGS", "SETTING_BY_KEY",
    "CONFIG_VERSION", "SNAP_ID_CHARS", "as_iterable", "coerce_ids",
    "coerce_levels", "coerce_positions", "coerce_setting", "coerce_slots",
    "coerce_snapshot_schedules", "coerce_snapshot_screen",
    "coerce_snapshot_templates", "default_config", "ensure_one_primary",
    "normalize_indices", "snapshot_task_id", "split_spec", "to_index",
    "valid_hhmm", "migrate_anchor_luid", "migrate_legacy_keys", "migrate_raw",
    "migrate_snapshot_tasks", "prune_snapshot_schedules", "screens_key",
    "CACHE_FILE_NAME", "CACHE_ONLY_KEYS", "atomic_write_text",
    "backup_bad_config", "cache_file", "cache_payload", "load_config",
    "load_model_cache", "old_config_present", "read_cache_file", "save_config",
    "seed_caps_cache", "AUTOSTART_RUN_NAME", "autostart_path", "get_autostart",
    "set_autostart",
]

sys.modules[__name__].__class__ = _ConfigFacadeModule
