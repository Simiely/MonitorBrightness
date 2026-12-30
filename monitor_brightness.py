#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""MonitorBrightness 入口 shim（v2.03.0 R4-5）。

真正的装配/CLI 分流在 app/base.py；本文件只负责 DPI 声明、兼容再导出和调用。
"""
# ── DPI 声明：必须在 import tkinter 之前 ────────────────────────────────
try:
    import ctypes as _dpi_ctypes
    try:
        _dpi_ctypes.windll.shcore.SetProcessDpiAwareness(1)
    except Exception:                    # Win7 没有 shcore
        _dpi_ctypes.windll.user32.SetProcessDPIAware()
except Exception:
    pass

from app.base import App, route_wheel, acquire_single_instance, install_wheel_router, main

# 兼容再导出：旧代码/测试仍按 monitor_brightness.xxx 访问这些名字。
import sys
import os
import re
import math
import json
import html
import queue
import shutil
import zipfile
import hashlib
import tempfile
import threading
import subprocess
import time
import traceback
import ctypes.wintypes
from ctypes import wintypes
from datetime import datetime, timezone
import tkinter as tk
import tkinter.font as tkfont
from tkinter import ttk
from domain.decisions import short_dev, ccd_friendly_name, is_vdd_index, plan_model_updates, restore_selection, display_name_for_row, is_vdd_row
from domain.timeutil import WEEKDAY_LABELS, WEEKDAY_NAMES_PS, WEEKDAY_PRESETS, clamp_level, days_label, normalize_days, normalize_time_input, parse_hhmm, shift_time, slot_matches_weekday, slots_for_weekday
from core.paths import APP_DIR, CONFIG_DIR, CONFIG_FILE, ERROR_FILE, EVENTS_FILE, LOG_DIR, LEGACY_CONFIG_DIR, pick_log_dir
from core.util import write_err, write_out, safe_int, short_dt
import core.config as _config
from core import state as _core_state
from core.config import APP_TITLE, APP_VERSION, AUTOSTART_RUN_NAME, CONFIG_VERSION, DEFAULT_SLOTS, SETTINGS, SETTING_BY_KEY, coerce_positions, coerce_slots, coerce_setting, default_config, get_autostart, load_config, normalize_indices, old_config_present, save_config, set_autostart
from core.logging import DIAG_LIMIT, diag_file, write_event_log, dlog, diag_dump, diag_enabled, diag_export, diag_set_enabled, read_recent_events, read_session_events
from hw.ddc import PHYSICAL_MONITOR, dxva2, read_vcp, enumerate_targets, release_targets, capabilities, display_key, caps_model, caps_inputs, caps_power, monitor_model, monitor_label, set_brightness_many, get_brightness_many, probe_states, NO_MONITOR_MSG, VCP_BRIGHTNESS, VCP_INPUT_SOURCE, VCP_POWER_MODE, POWER_ON, POWER_STANDBY, POWER_SUSPEND, POWER_SOFT_OFF, POWER_OFF, POWER_LABEL
from hw.ccd_structs import CcdLuid, CcdRational, CcdSourceInfo, CcdTargetInfo, CcdPathInfo, CcdPoint, CcdSourceMode, CcdModeInfo, CcdInfoHeader, CcdSourceName, CcdTargetName, Ccd2D, CcdVideoSignalInfo, CcdTargetPreferredMode, QDC_ALL_PATHS, QDC_VIRTUAL_MODE_AWARE, CCD_PATH_ACTIVE, CCD_GET_SOURCE_NAME, CCD_GET_TARGET_NAME, DC_GET_TARGET_PREFERRED_MODE, CCD_PIXELFORMAT_NONGDI, CCD_EDID_IDS_VALID, CCD_TARGET_IN_USE, SDC_USE_SUPPLIED, SDC_APPLY, SDC_SAVE_TO_DATABASE, SDC_ALLOW_CHANGES, SDC_VIRTUAL_MODE_AWARE, CCD_APPLY_FLAGS, CCD_MODE_IDX_INVALID, TOPO_VERIFY_TIMEOUT, CCD_TYPE_SOURCE, CCD_TYPE_TARGET, CCD_TYPE_DESKTOP
from hw.ccd import ccd_probe_topology, topology_state_for, screen_verdict, ccd_api, ccd_query_raw, ccd_slice_bytes, ccd_make_snapshot, ccd_apply, ccd_restore_from_bytes, ccd_wait_state, ccd_mode_entries, ccd_pick_mode
from hw.topology import topology_plan_off, fold_raw_rows, topology_plan_on, ccd_preferred_size, ccd_live_size, ccd_layout_rects, ccd_layout_by_anchor, ccd_free_origin, ccd_place, ccd_append_source_mode, ccd_capture_positions, ccd_fill_missing_source_modes, ccd_apply_plan_on, topology_off, topology_inactive_rows, topology_indices_for_anchors, topology_wanted_anchors, topology_on
from service import screen_off_cfg, screen_on_row, screen_on_cfg, topology_enable_anchor, current_level, selection_anchors, resolve_monitors
from schedule import TASK_CATCHUP, TASK_SCHEDULE, TASK_SHORT, LEGACY_TASKS, TASKS_DIR, days_by_min_from_fp, fp_text, next_run_text, run_ps, ps_quote, ps_script, ps_trigger_line, read_task_xml, same_path, settings_block, slot_trigger_fingerprint, task_action_for, task_definition, task_info_next, xml_flag, xml_trigger_fingerprint, apply_schedule, build_query_script, build_register_script, build_runtime_query_script, build_unregister_script, ensure_task_registration, query_task_runtime, query_task_status, query_task_status_local, register_tasks, task_match_reason, task_signature, task_summary, task_target, unregister_tasks
from cli import parse_level_arg, parse_index_arg, cli_set, cli_set_refresh, cli_apply_schedule, cli_list, cli_probe, cli_diag, cli_ensure_schedule, cli_selftest, parse_screen_action, cli_screen, INPUT_LABEL
from domain.slots import minutes_of_day, slot_minutes, active_slot, active_slot_dict
from hw.winfollow import iter_app_windows, win_snapshot, win_follow
from ui.theme import PIL_OK, UI, DARK, FONT_UI, ui_font, apply_dark_theme, apply_tk_scaling, install_dark_tickbox, aa_rounded, aa_circle, apply_dark_titlebar
from ui.widgets import Button, Card, Label, ScrollArea, SectionTitle, Segmented, Slider, Switch, TimeField, Tooltip, WeekdayPicker
from ui.sheets import DarkBox, HelpSheet, HeirSheet, SettingsSheet, Sheet
from ui.panels import BrightnessPanel, MonitorPanel, StatusCard
from app.diag import DiagActions
from app.settings import TRAY_OK, SettingsActions, tray_tooltip_text
from app.common import row_action_blocker, selection_payload, status_payload
from app.brightness import BrightnessActions
from app.screen_power import ScreenPowerActions
from app.schedule import ScheduleActions
from app.layout import LayoutActions, topology_heir_candidates
from app.topology_actions import TopologyActions


def __getattr__(name):
    """兼容再导出：R6 后这些名字的可变状态在 core.state，按访问器实时读取。"""
    if name == "CONFIG_LOAD_ERROR":
        return _core_state.get_load_error()
    if name == "CAPS_CACHE":
        return _core_state.caps_cache()
    raise AttributeError("module %r has no attribute %r" % (__name__, name))


if __name__ == "__main__":
    main()
