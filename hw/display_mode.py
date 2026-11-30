# -*- coding: utf-8 -*-
"""显示模式：枚举某块屏支持的分辨率/刷新率，并写回选中的那一档。

为什么用 GDI 的 EnumDisplaySettings / ChangeDisplaySettingsEx，而不是手改 CCD
的 mode 数组：
  - 虚拟显示器（VDD）的分辨率清单由驱动声明，GDI 直接给全（实测未激活的 VDD
    也能枚举出 9 档）；CCD 的 modes 数组只包含"当前被 path 引用"的那些。
  - 改分辨率涉及 source mode（宽高）与 target mode（刷新率）两处配对，手改
    必然踩 rc=87；交给系统协商，失败会返回明确错误码。

只负责"模式"，不碰拓扑、不碰位置——拓扑仍由 hw/topology.py 独占。
"""
import ctypes
from ctypes import wintypes as w

ENUM_CURRENT_SETTINGS = 0xFFFFFFFF
CDS_UPDATEREGISTRY = 0x00000001

DM_PELSWIDTH = 0x00080000
DM_PELSHEIGHT = 0x00100000
DM_DISPLAYFREQUENCY = 0x00400000

_DISP_CHANGE_TEXT = {
    0: "成功",
    1: "重启后生效",
    2: "驱动不支持该模式",
    3: "写注册表失败",
    4: "模式无效",
    5: "需要不同的显示模式",
    6: "驱动内部失败",
}


class _DEVMODE(ctypes.Structure):
    _fields_ = [
        ("dmDeviceName", w.WCHAR * 32),
        ("dmSpecVersion", w.WORD), ("dmDriverVersion", w.WORD),
        ("dmSize", w.WORD), ("dmDriverExtra", w.WORD),
        ("dmFields", w.DWORD),
        ("dmPositionX", ctypes.c_long), ("dmPositionY", ctypes.c_long),
        ("dmDisplayOrientation", w.DWORD), ("dmDisplayFixedOutput", w.DWORD),
        ("dmColor", ctypes.c_short), ("dmDuplex", ctypes.c_short),
        ("dmYResolution", ctypes.c_short), ("dmTTOption", ctypes.c_short),
        ("dmCollate", ctypes.c_short), ("dmFormName", w.WCHAR * 32),
        ("dmLogPixels", w.WORD), ("dmBitsPerPel", w.DWORD),
        ("dmPelsWidth", w.DWORD), ("dmPelsHeight", w.DWORD),
        ("dmDisplayFlags", w.DWORD), ("dmDisplayFrequency", w.DWORD),
        ("dmICMMethod", w.DWORD), ("dmICMIntent", w.DWORD),
        ("dmMediaType", w.DWORD), ("dmDitherType", w.DWORD),
        ("dmReserved1", w.DWORD), ("dmReserved2", w.DWORD),
        ("dmPanningWidth", w.DWORD), ("dmPanningHeight", w.DWORD),
    ]


_user32 = ctypes.WinDLL("user32", use_last_error=True)
_enum = _user32.EnumDisplaySettingsW
_enum.argtypes = [w.LPCWSTR, w.DWORD, ctypes.POINTER(_DEVMODE)]
_enum.restype = w.BOOL
_cds = _user32.ChangeDisplaySettingsExW
_cds.argtypes = [w.LPCWSTR, ctypes.POINTER(_DEVMODE), w.HWND, w.DWORD, ctypes.c_void_p]
_cds.restype = ctypes.c_long


def list_modes(dev):
    """某块屏支持的 [(宽, 高, 刷新率)]，去重并按面积/刷新率排序。

    `dev` 是 GDI 设备名（`\\\\.\\DISPLAY92`）。枚举失败返回 []——
    调用方据此判断"这块屏没有可选模式"，而不是猜一个默认值。
    """
    if not dev:
        return []
    out = set()
    i = 0
    while True:
        dm = _DEVMODE()
        dm.dmSize = ctypes.sizeof(_DEVMODE)
        if not _enum(dev, i, ctypes.byref(dm)):
            break
        if dm.dmPelsWidth and dm.dmPelsHeight:
            out.add((int(dm.dmPelsWidth), int(dm.dmPelsHeight),
                     int(dm.dmDisplayFrequency or 0)))
        i += 1
    return sorted(out, key=lambda m: (m[0] * m[1], m[2]))


def current_mode(dev):
    """当前模式 (宽, 高, 刷新率)；读不到返回 None。未激活的屏也能读到上次的值。"""
    if not dev:
        return None
    dm = _DEVMODE()
    dm.dmSize = ctypes.sizeof(_DEVMODE)
    if not _enum(dev, ENUM_CURRENT_SETTINGS, ctypes.byref(dm)):
        return None
    return (int(dm.dmPelsWidth), int(dm.dmPelsHeight),
            int(dm.dmDisplayFrequency or 0))


def set_mode(dev, width, height, hz=0):
    """把某块屏切到指定模式；返回 (ok, 说明)。

    只改宽高与刷新率三项，其余字段沿用当前值（位深、方向都不动）。
    必须在屏已经 ACTIVE 之后调用——没接回桌面的屏没有可写的模式。
    """
    if not dev:
        return False, "没有设备名，无法设置分辨率"
    try:
        width, height, hz = int(width), int(height), int(hz or 0)
    except (TypeError, ValueError):
        return False, "分辨率参数不合法"
    if width <= 0 or height <= 0:
        return False, "分辨率参数不合法"
    dm = _DEVMODE()
    dm.dmSize = ctypes.sizeof(_DEVMODE)
    if not _enum(dev, ENUM_CURRENT_SETTINGS, ctypes.byref(dm)):
        return False, "读不到当前显示模式"
    dm.dmPelsWidth = width
    dm.dmPelsHeight = height
    dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT
    if hz > 0:
        dm.dmDisplayFrequency = hz
        dm.dmFields |= DM_DISPLAYFREQUENCY
    rc = _cds(dev, ctypes.byref(dm), None, CDS_UPDATEREGISTRY, None)
    if rc == 0:
        return True, ""
    return False, "系统拒绝该模式：%s（rc=%d）" % (
        _DISP_CHANGE_TEXT.get(rc, "未知原因"), rc)


def mode_label(w, h, hz=0):
    """UI 展示用：`2560×1440 @60`。"""
    try:
        w, h, hz = int(w), int(h), int(hz or 0)
    except (TypeError, ValueError):
        return ""
    return "%d×%d%s" % (w, h, " @%d" % hz if hz else "")
