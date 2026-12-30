# -*- coding: utf-8 -*-
"""命令行模式（v2.03.0 R3，从 monitor_brightness.py 逐字搬出）。

供任务计划静默调用与排障使用；GUI 入口 main() 仍留在主文件。
"""
import json
import sys

from core.config import APP_TITLE, APP_VERSION, load_config
from core.logging import diag_file, write_event_log, diag_enabled, dlog
from core.paths import APP_DIR, CONFIG_FILE, LOG_DIR
from core.updater import RELEASES_URL, fetch_manifest, is_newer
from core.util import write_err, write_out
from domain.slots import minutes_of_day, slot_minutes, active_slot
import hw.display_mode as display_mode
from hw.ccd import ccd_probe_topology, screen_verdict, topology_state_for
from hw.ddc import (
    NO_MONITOR_MSG, VCP_BRIGHTNESS, VCP_INPUT_SOURCE, VCP_POWER_MODE,
    capabilities, caps_inputs, caps_model, caps_power, read_vcp,
    enumerate_targets, monitor_label, probe_states, release_targets,
    set_brightness_many,
)
from schedule import (
    task_action_for, apply_schedule, ensure_task_registration, query_task_runtime,
    query_task_status, task_match_reason,
)
from service import resolve_monitors, screen_off_cfg, screen_on_cfg
from snapshots import apply_due_snapshot
from snapshot_schedule import apply_snapshot_tasks, parse_pruned

# 0x60 输入源取值（只列常见项，其余照原样显示数字）
INPUT_LABEL = {1: "模拟1", 2: "模拟2", 3: "DVI-1", 4: "DVI-2", 5: "复合1",
               6: "复合2", 15: "DP-1", 16: "DP-2", 17: "HDMI-1", 18: "HDMI-2",
               19: "HDMI-3"}

# ============================================================
# 六、命令行模式（供任务计划静默调用）
# ============================================================
def parse_level_arg(text):
    """严格解析命令行里的亮度：必须是 0-100 的整数，非法返回 None。

    ⚠️ 不能复用 clamp_level —— 它会把 'abc' 静默变成 0，
    那样任务计划里参数写错就会把屏幕直接调黑。
    """
    try:
        v = int(str(text).strip())
    except (TypeError, ValueError):
        return None
    return v if 0 <= v <= 100 else None

def parse_index_arg(spec):
    """解析命令行里的显示器序号：'all' → []（全部）；'0,1' → [0, 1]；非法 → None。

    同样不能退化成"全部"：写错序号就去动所有显示器是危险的。
    """
    s = str(spec).strip().lower()
    if s in ("all", "*"):
        return []
    parts = [p for p in s.replace(" ", "").split(",") if p != ""]
    if not parts:
        return None
    out = []
    for p in parts:
        try:
            i = int(p)
        except (TypeError, ValueError):
            return None
        if i < 0:
            return None
        if i not in out:
            out.append(i)
    return sorted(out)

def cli_set(spec, value):
    level = parse_level_arg(value)
    if level is None:
        write_err("亮度必须是 0-100 的整数，收到：%r" % (value,))
        sys.exit(2)
    indices = parse_index_arg(spec)
    if indices is None:
        write_err("显示器序号不合法，应为 all 或 0,1 这样的写法，收到：%r" % (spec,))
        sys.exit(2)
    try:
        ok, errs = set_brightness_many(indices, level)
        for i, e in errs:
            write_err("显示器 %s: %s" % (i, e))
        sys.exit(0 if ok else 1)
    except Exception as e:
        write_err(e)
        sys.exit(1)

def parse_hz_arg(text):
    """严格解析命令行里的刷新率：1-1000 的整数，非法返回 None。

    和亮度一样不能就近取整：把 144 写成 143 就切到别的档位，
    屏幕会闪一下再回来，任务计划里更是完全看不出来。
    """
    try:
        v = int(str(text).strip())
    except (TypeError, ValueError):
        return None
    return v if 1 <= v <= 1000 else None

def cli_set_refresh(spec, value):
    """只改刷新率：不写分辨率，必须命中枚举出的档位。"""
    hz = parse_hz_arg(value)
    if hz is None:
        write_err("刷新率必须是 1-1000 的整数，收到：%r（可选档位见 --diag）" % (value,))
        sys.exit(2)
    indices = parse_index_arg(spec)
    if indices is None:
        write_err("显示器序号不合法，应为 all 或 0,1 这样的写法，收到：%r" % (spec,))
        sys.exit(2)
    targets = enumerate_targets()
    if not targets:
        write_err(NO_MONITOR_MSG)
        sys.exit(1)
    try:
        picked = [t for t in targets if not indices or t["index"] in indices]
        if not picked:
            write_err("没有匹配的显示器序号：%r" % (spec,))
            sys.exit(2)
        fails = 0
        for t in picked:
            ok, msg, actual = display_mode.set_refresh(t["dev"], hz)
            if not ok:
                fails += 1
                write_err("显示器 %d: %s" % (t["index"], msg))
                continue
            write_out("显示器 %d：已切换到 %d Hz（系统实际 %d Hz）"
                 % (t["index"], hz, actual or hz))
            if msg:
                write_out("  %s" % msg)
        sys.exit(0 if not fails else 1)
    finally:
        release_targets(targets)

def cli_apply_schedule():
    # 走查 P-02 补充：注销任务失败时任务可能残留，但配置已 enabled=False。
    # 到这里必须再确认一次用户意图，否则"已关闭定时"仍会熄屏。
    try:
        cfg = load_config()
        if not cfg.get("enabled"):
            write_out("定时已关闭（enabled=false），本次不执行档位")
            sys.exit(0)
    except Exception:
        pass                      # 读不到配置时照旧执行，避免升级为阻断
    try:
        level, screen, ok, errs = apply_schedule()
        for i, e in errs:
            write_err("显示器 %s: %s" % (i, e))
        if screen:
            write_out("屏幕动作: %s" % screen)
        # 拓扑 noop（本来就已经是目标状态）不算失败；有错误才非零退出。
        sys.exit(0 if ok or not errs else 1)
    except Exception as e:
        write_err(e)
        sys.exit(1)

def cli_ensure_snapshot_schedule():
    """每日对账（也可手动跑）：补齐本配置的任务，回收本安装建过的多余任务。

    只动本安装建的任务 —— 归属由任务 action 里的 exe 路径判定，
    不是按名字前缀（v2.08.2）。
    """
    try:
        ok, out = apply_snapshot_tasks(load_config())
        write_out(out)
        # 每日对账也会删任务（本安装建的、配置里已经没有的）：删了什么必须留痕，
        # 否则第二天"任务少了几条"又变成无从追查的事。
        pruned = parse_pruned(out)
        if pruned:
            write_event_log("计划任务已回收 %d 条（自动对账）：%s"
                             % (len(pruned), "、".join(pruned)))
        if not ok:
            # 每日对账任务也走这条路：失败必须留痕，否则第二天什么都没发生也没人知道
            write_event_log("计划任务对齐失败：%s" % str(out or "").strip()[-120:])
        sys.exit(0 if ok else 1)
    except Exception as e:
        write_err(e)
        write_event_log("计划任务对齐异常：%s: %s" % (type(e).__name__, e))
        sys.exit(1)


def cli_apply_snapshot_schedule(task_id=None):
    """计划任务入口：带 id 就执行那一条；不带则按当前分钟匹配（旧任务/手动）。

    退出码约定（v2.07.0，任务计划程序的"上次结果"直接取自这里）：
      0 执行成功 / 1 执行失败或异常 / 3 没有可执行的计划（被删了、时间不匹配）
    """
    try:
        cfg = load_config()
        if not cfg.get("enabled"):
            write_out("快照任务已关闭（enabled=false），本次不执行")
            sys.exit(0)
        ok, errs = apply_due_snapshot(cfg, task_id)
        if ok is None:
            # v2.07.0：以前这里是 exit 0 —— 残留任务会"成功"地什么都不做，
            # 任务计划程序记 0x0，事后完全看不出来。改用 3 把"没执行"暴露出去。
            write_event_log("计划未执行：%s" % errs)
            dlog("snapshot.skip", task=task_id, reason=errs)
            write_out(errs)
            sys.exit(3)
        for i, e in errs:
            write_err("显示器 %s: %s" % (i, e))
        if errs:
            brief = "；".join("%s:%s" % (i, str(e)[:40]) for i, e in errs[:3])
            write_event_log("计划执行失败（%s）：%d 处错误 %s"
                             % (task_id or "按时间", len(errs), brief))
            dlog("snapshot.fail", task=task_id, errs=len(errs))
        else:
            dlog("snapshot.ok", task=task_id)
        sys.exit(0 if not errs else 1)
    except Exception as e:
        write_err(e)
        write_event_log("计划执行异常：%s: %s" % (type(e).__name__, e))
        sys.exit(1)


def cli_list():
    """列出显示器（含设备名 / 分辨率 / 主副屏 / 当前输入源）。"""
    targets = enumerate_targets()
    if not targets:
        write_err(NO_MONITOR_MSG)
        sys.exit(1)
    try:
        for t in targets:
            line = monitor_label(t["index"], (t["dev"], t["w"], t["h"], t["primary"]))
            cur = display_mode.current_mode(t["dev"])
            if cur and cur[2]:
                line += " @%dHz" % cur[2]
            src = read_vcp(t["handle"], VCP_INPUT_SOURCE)
            if src:
                line += " · %s" % INPUT_LABEL.get(src[0], "输入源 %d" % src[0])
            write_out(line)
    finally:
        release_targets(targets)
    sys.exit(0)

def cli_probe():
    """打印"亮还是灭"的结论 + 每台的回读证据（只读 DDC，不写任何寄存器）。"""
    cfg = load_config()
    try:
        states = probe_states()
    except Exception as e:
        write_err(e)
        sys.exit(1)
    v = screen_verdict(cfg)
    write_out(v["text"])
    for s in states:
        write_out("  显示器 %d（%s）：回读 %s — %s"
             % (s["index"], s["dev"],
                {"on": "亮", "off": "灭"}.get(s["state"], "未知"), s["why"]))
    if states:
        write_out("  说明：0xD6 只会假阴性（待机时仍报 1），所以「报灭」可信、"
             "「报亮」不能证明面板亮着；程序不再记账，读不到就说不知道")
    if v.get("detail"):
        write_out("  " + v["detail"])
    sys.exit(0)

def _diag_header_lines():
    lines = []
    lines.append("MonitorBrightness v%s 诊断报告" % APP_VERSION)
    lines.append("Python %s · 打包态=%s · 配置=%s"
         % (sys.version.split()[0], bool(getattr(sys, "frozen", False)), CONFIG_FILE))
    cfg = load_config()
    lines.append("配置：presets=%s · 熄灭方式=topology（屏幕亮灭每次现读，不记账）"
         % cfg.get("presets"))
    lines.append("配置里的显示器选择：monitors=%s · monitor_ids=%s · monitor_anchors=%s"
         % (cfg.get("monitors"), cfg.get("monitor_ids"), cfg.get("monitor_anchors")))
    lines.append("接回位置记录：%s" % (cfg.get("monitor_positions") or "{}"))
    lines.append("锚点优先解析结果：%s" % (resolve_monitors(cfg) or "[]（= 全部）"))
    lines.append("日志目录：%s（%s）" % (LOG_DIR, "程序同目录" if LOG_DIR == APP_DIR else "回退到 APPDATA"))
    lines.append("诊断日志：%s（%s，用 --diag-log 看内容）"
         % (diag_file(), "开启" if diag_enabled() else "已关闭"))

    return cfg, lines


def _diag_target_lines(targets):
    lines = []
    lines.append("")
    lines.append("一、枚举结果（共 %d 个输出，即界面上的行数）" % len(targets))
    for t in targets:
        pow_ = read_vcp(t["handle"], VCP_POWER_MODE)
        src = read_vcp(t["handle"], VCP_INPUT_SOURCE)
        lum = read_vcp(t["handle"], VCP_BRIGHTNESS)
        caps = capabilities(t["handle"])
        lines.append("  [%d] %s  %d×%d  %s  desc=%r"
             % (t["index"], t["dev"], t["w"], t["h"],
                "主屏" if t["primary"] else "副屏", t["desc"]))
        lines.append("      电源 0xD6=%s · 输入源 0x60=%s · 亮度 0x10=%s"
             % (pow_[0] if pow_ else "不可读", src[0] if src else "不可读",
                lum[0] if lum else "不可读"))
        lines.append("      型号=%r · 支持输入源=%s · 支持电源值 0xD6=%s"
             % (caps_model(caps), caps_inputs(caps) or "读不到",
                caps_power(caps) or "读不到"))
        cur = display_mode.current_mode(t["dev"])
        rates = display_mode.list_refresh_rates(t["dev"])
        cur_text = "读不到"
        if cur:
            cur_text = display_mode.mode_label(*cur)
            if cur[2]:
                cur_text += "Hz"
        lines.append("      当前模式=%s · 当前分辨率可选刷新率=%s"
             % (cur_text,
                "/".join(str(r) for r in rates) if rates else "读不到"))

    return lines


def _diag_selection_lines(cfg):
    lines = []
    lines.append("")
    lines.append("二、程序实际会操作的序号（按设备名锚点解析）")
    lines.append("  resolve_monitors() -> %s" % (resolve_monitors(cfg) or "[]（= 全部）"))

    lines.append("")
    lines.append("三、亮灭判定")
    for s in probe_states():
        lines.append("  [%d] %s -> %s（%s）"
             % (s["index"], s["dev"],
                {"on": "亮", "off": "灭"}.get(s["state"], "未知"), s["why"]))

    lines.append("")
    lines.append("四、显示拓扑（只读，含被断开的屏）")
    ccd_rows = ccd_probe_topology()
    if not ccd_rows:
        lines.append("  未取到 CCD 拓扑（非控制台会话 / 驱动不支持？）")
    for r in ccd_rows:
        extra = [a for a in r.get("aliases", []) if a != r["gdi"]]
        lines.append("  %s %s  %s  锚点=%s  gdi=%s%s" %
             ("ACTIVE " if r["active"] else "inactive",
              "虚拟屏" if r["vdd"] else "物理屏",
              r["friendly"] or "(无友好名)", r["anchor"], r["gdi"] or "-",
              "  (同源: %s)" % ",".join(extra) if extra else ""))
    lines.append("  折叠状态：%s" % topology_state_for(cfg, ccd_rows)["detail"])

    return lines


def _diag_schedule_lines(cfg):
    lines = []
    lines.append("")
    lines.append("五、定时任务")
    for line in (query_task_status() or "").splitlines():
        lines.append("  " + line)
    for line in (query_task_runtime() or "").splitlines():
        lines.append("  " + line)
    reason = task_match_reason(cfg)
    lines.append("  任务定义与当前进程：%s" % (reason or "一致"))
    lines.append("  当前进程应写：%s | %s" % task_action_for(cfg))
    return lines


def _diag_collect():
    cfg, lines = _diag_header_lines()
    targets = enumerate_targets()
    if not targets:
        return lines + ["", NO_MONITOR_MSG], 1
    try:
        lines += _diag_target_lines(targets)
        lines += _diag_selection_lines(cfg)
        lines += _diag_schedule_lines(cfg)
    finally:
        release_targets(targets)
    return lines, 0


def cli_diag():
    """打印一份只读诊断报告（给"另一台电脑上点不亮"取证用）。

    刻意把"同一个物理屏被枚举成几个输出""现在每个输出的输入源是什么"
    都打出来：DP+HDMI 双线接法下，这两项直接决定"点亮"会不会切到空口。
    """
    lines, code = _diag_collect()
    for line in lines:
        write_out(line)
    sys.exit(code)


def cli_ensure_schedule():
    """按当前配置/当前 exe 重建计划任务（供发版部署后无界面自愈；也可排障用）。"""
    cfg = load_config()
    write_out("配置：enabled=%s · slots=%s"
         % (cfg.get("enabled"), [s.get("time") for s in cfg.get("slots", [])]))
    ok, msg = ensure_task_registration(cfg, force=("--force" in sys.argv))
    write_out(msg or "任务定义与当前程序一致，无需重建")
    if cfg.get("enabled"):
        for line in (query_task_runtime() or "").splitlines():
            write_out("  " + line)
    sys.exit(0 if ok else 1)

SELFTEST_TIMES = ((0, 0), (8, 28), (8, 30), (8, 32), (12, 0),
                  (20, 58), (21, 0), (21, 2), (23, 59))


def _struct_sizes():
    """CCD 结构体尺寸（跨机器核对 ctypes 布局是否一致，只读纯计算）。"""
    import ctypes
    import hw.ccd_structs as ccd_structs
    out = {}
    for name in sorted(dir(ccd_structs)):
        obj = getattr(ccd_structs, name)
        if isinstance(obj, type) and issubclass(obj, ctypes.Structure):
            out[name] = ctypes.sizeof(obj)
    return out


def _enum_summary():
    """关键枚举/标志位摘要（跨机器核对用，值不在运行期改）。"""
    import hw.ccd_structs as cs
    return {
        "ccd_qdc_flags": {"all_paths": cs.QDC_ALL_PATHS,
                          "virtual_mode_aware": cs.QDC_VIRTUAL_MODE_AWARE},
        "ccd_path_flags": {"active": cs.CCD_PATH_ACTIVE},
        "ccd_device_info_type": {"source_name": cs.CCD_GET_SOURCE_NAME,
                                 "target_name": cs.CCD_GET_TARGET_NAME,
                                 "target_preferred_mode": cs.DC_GET_TARGET_PREFERRED_MODE},
        "ccd_mode_info_type": {"source": cs.CCD_TYPE_SOURCE,
                               "target": cs.CCD_TYPE_TARGET,
                               "desktop": cs.CCD_TYPE_DESKTOP},
        "ccd_apply_flags": cs.CCD_APPLY_FLAGS,
        "ddc_vcp": {"brightness": VCP_BRIGHTNESS,
                    "input_source": VCP_INPUT_SOURCE,
                    "power_mode": VCP_POWER_MODE},
    }


def _selftest_payload(cfg):
    """`--selftest --json` 的可回传摘要：档位表 + 结构体尺寸 + 枚举摘要。"""
    slots = slot_minutes(cfg)
    return {
        "app": APP_TITLE,
        "version": APP_VERSION,
        "ok": True,
        "platform": sys.platform,
        "python": "%d.%d.%d" % sys.version_info[:3],
        "config": {
            "enabled": bool(cfg.get("enabled")),
            "slots": [{"time": x.get("time"), "level": x.get("level"),
                       "days": x.get("days") or []}
                      for x in cfg.get("slots", [])],
        },
        "active_level": active_slot(slots, minutes_of_day())[1],
        "timeline": [{"at": "%02d:%02d" % (hh, mm),
                      "level": active_slot(slots, hh * 60 + mm)[1]}
                     for hh, mm in SELFTEST_TIMES],
        "structs": _struct_sizes(),
        "enums": _enum_summary(),
    }


def cli_selftest():
    """打印 N 档调度自检表（不触碰显示器）；`--json` 输出可回传的结构化摘要。"""
    cfg = load_config()
    if "--json" in sys.argv:
        write_out(json.dumps(_selftest_payload(cfg), ensure_ascii=False, sort_keys=True))
        sys.exit(0)
    slots = slot_minutes(cfg)
    write_out("配置：%s" % " / ".join("%s->%s%%" % (x["time"], x["level"])
                                 for x in cfg.get("slots", [])))
    write_out("当前档：%s%%" % active_slot(slots, minutes_of_day())[1])
    for hh, mm in SELFTEST_TIMES:
        t = hh * 60 + mm
        write_out("  %02d:%02d -> %s%%" % (hh, mm, active_slot(slots, t)[1]))
    sys.exit(0)

def cli_check_update():
    """只读检查更新：退出码 0=已是最新，3=有新版，1=检查失败。

    只读：不下载、不落盘、不碰显示器；清单里的信息原样报给用户。
    """
    try:
        info = fetch_manifest()
    except Exception as e:
        write_out("检查更新失败：%s" % e)
        write_out("可手动下载：%s" % RELEASES_URL)
        sys.exit(1)
    write_out("当前版本：v%s" % APP_VERSION)
    write_out("最新版本：v%s" % info["version"])
    if is_newer(info["version"], APP_VERSION):
        notes = " ".join(str(info.get("notes") or "").split())
        write_out("有可用更新：%s" % (notes[:200] or "（无更新说明）"))
        sys.exit(3)
    write_out("已是最新版本")
    sys.exit(0)


def parse_screen_action(text):
    """'off'/'on' -> 规范动作名；其他 -> None（供 CLI 与测试复用）。"""
    t = str(text).strip().lower()
    return t if t in ("off", "on") else None

def cli_screen(action):
    """熄灭/点亮选中的显示器（配置里的选择；空 = 全部）。

    v2.01.0：不再把动作结果记账落盘——动作做完就是做完了，
    屏幕现在什么状态要靠 screen_verdict 现场读。
    """
    cfg = load_config()
    targets = resolve_monitors(cfg)
    if action == "off":
        res = screen_off_cfg(cfg, targets)
        write_out("已熄灭显示器" if res.ok or not res.errs else "熄灭失败")
    else:
        res = screen_on_cfg(cfg, targets)
        write_out("已点亮显示器" if res.ok or not res.errs else "点亮失败")
    for i, e in res.errs:
        write_out("显示器 %d：%s" % (i, e))
    if res.errs and not res.ok:
        sys.exit(1)
