# -*- coding: utf-8 -*-
"""基础工具（v2.03.0 R1，从 monitor_brightness.py 搬出）。

只依赖标准库的纯小函数：控制台输出、错误输出、宽松整数解析、时间串缩写。
本层不持有可变状态，也不 import 本项目其它层；函数体逐字搬移，零行为变化。
"""
import re
import sys

__all__ = [
    "stable_anchor", "write_out", "write_err", "safe_int", "short_dt",
    "ensure_utf8_stdio",
]


def _write_line(stream, msg):
    """向 stream 写一行；编码不下时降级为 '?'，**绝不整行消失**。

    v2.06.1：以前 write 抛 UnicodeEncodeError 会被调用方的 except 吞掉，
    非 UTF-8 代码页下含中文的行（`--selftest` 的「配置：」「当前档：」）
    整行不见，纯看输出还以为程序没跑。现在降级写出，内容可辨认。
    """
    text = str(msg) + "\n"
    try:
        stream.write(text)
    except UnicodeEncodeError:
        enc = getattr(stream, "encoding", None) or "utf-8"
        stream.write(text.encode(enc, "replace").decode(enc, "replace"))
    stream.flush()


def write_out(msg=""):
    """打印到 stdout。--windowed 打包后若没有控制台，sys.stdout 可能是 None。"""
    try:
        if sys.stdout is not None:
            _write_line(sys.stdout, msg)
    except (OSError, ValueError, UnicodeError):
        pass


def write_err(msg):
    try:
        if sys.stderr is not None:
            _write_line(sys.stderr, msg)
    except (OSError, ValueError, UnicodeError):
        pass


def stable_anchor(anchor):
    """去掉 CCD 锚点的 adapter LUID 前缀，得到跨会话稳定的键。

    锚点形如 `00010CBD:00000000/AE30/68C7/1`；LUID 是适配器会话 id，
    登录 / 驱动重启后会变，但 EDID + 连接器实例（`AE30/68C7/1`）不变。
    不带 LUID 的锚点（测试数据 / 旧配置）原样返回。
    """
    s = str(anchor or "")
    head, sep, rest = s.partition("/")
    if sep and ":" in head:
        return rest
    return s


def ensure_utf8_stdio():
    """把 stdout/stderr 统一成 UTF-8（errors='replace'）。

    v2.06.1：输出被重定向到管道/文件时，子进程拿到的是系统代码页（英文版
    Windows、CI runner 上是 cp1252 之类），写中文直接抛 UnicodeEncodeError。
    入口处统一切成 UTF-8，捕获方（`--diag > out.txt`、父进程读管道）才能拿到完整内容。
    `--windowed` 打包没有控制台时 sys.stdout 可能为 None，跳过。
    """
    for stream in (sys.stdout, sys.stderr):
        try:
            if stream is not None and hasattr(stream, "reconfigure"):
                stream.reconfigure(encoding="utf-8", errors="replace")
        except (OSError, ValueError, AttributeError):
            pass


def safe_int(text, fallback=0):
    try:
        return int(float(str(text).strip()))
    except Exception:
        return fallback


def short_dt(text):
    """'2026-11-04 08:30' → '11-04 08:30'；格式不认识就原样返回。"""
    m = re.match(r"^(\d{4})-(\d{2})-(\d{2}) (\d{2}:\d{2})$", str(text or "").strip())
    return "%s-%s %s" % (m.group(2), m.group(3), m.group(4)) if m else str(text or "")
