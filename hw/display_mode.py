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
    -6: "双屏（克隆）模式下不支持该设置",
    -5: "参数不合法",
    -4: "标志位不合法",
    -3: "已写入，但注册表未更新",
    -2: "不支持该显示模式",
    -1: "显示模式切换失败（驱动拒绝或模式不可用）",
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


def _dev_name(dev):
    """`DISPLAY1` → `\\\\.\\DISPLAY1`（GDI 接口要求完整设备名）。

    DDC 枚举返回的是裸名，CCD 返回的是带前缀的名；两者都接受，幂等。
    """
    s = str(dev or "")
    if not s:
        return ""
    if s.startswith("\\\\.\\") or s.startswith("\\\\?\\"):
        return s
    return "\\\\.\\" + s


def list_modes(dev):
    """某块屏支持的 [(宽, 高, 刷新率)]，去重并按面积/刷新率排序。

    `dev` 是 GDI 设备名（`\\\\.\\DISPLAY92`）。枚举失败返回 []——
    调用方据此判断"这块屏没有可选模式"，而不是猜一个默认值。
    """
    dev = _dev_name(dev)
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
    dev = _dev_name(dev)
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
    dev = _dev_name(dev)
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


def list_refresh_rates(dev, width=None, height=None):
    """某块屏在指定分辨率下支持的刷新率（去重升序）。

    不传宽高就用当前模式的分辨率；读不到当前模式返回 []。
    驱动/线材/DSC 决定了可用档位，调用方必须先看清单再写，不能猜接近值。
    """
    dev = _dev_name(dev)
    if not dev:
        return []
    if not width or not height:
        cur = current_mode(dev)
        if not cur:
            return []
        width, height = cur[0], cur[1]
    try:
        width, height = int(width), int(height)
    except (TypeError, ValueError):
        return []
    out = {m[2] for m in list_modes(dev)
           if m[0] == width and m[1] == height and m[2] > 0}
    return sorted(out)


def set_refresh(dev, hz):
    """只改刷新率、不动分辨率；返回 (ok, 说明, 实际 Hz)。

    - 必须命中枚举出的档位（先枚举再写，K-0010）；
    - 只写 DM_DISPLAYFREQUENCY，其余字段沿用当前 DEVMODE；
    - 个别驱动要求同时带宽高，失败后用当前宽高重试一次（分辨率不变）；
    - 写完回读，返回系统实际生效的值；回读与请求不一致时在说明里点明。
    """
    dev = _dev_name(dev)
    if not dev:
        return False, "没有设备名，无法设置刷新率", 0
    try:
        hz = int(hz)
    except (TypeError, ValueError):
        return False, "刷新率参数不合法", 0
    if hz <= 0:
        return False, "刷新率参数不合法", 0
    cur = current_mode(dev)
    if not cur:
        return False, "读不到当前显示模式", 0
    width, height, old_hz = cur
    rates = list_refresh_rates(dev, width, height)
    if not rates:
        return False, "读不到 %d×%d 支持的刷新率" % (width, height), old_hz
    if hz not in rates:
        return False, "该分辨率不支持 %d Hz（可选：%s）" % (
            hz, "/".join(str(r) for r in rates)), old_hz
    if old_hz == hz:
        return True, "", old_hz
    dm = _DEVMODE()
    dm.dmSize = ctypes.sizeof(_DEVMODE)
    if not _enum(dev, ENUM_CURRENT_SETTINGS, ctypes.byref(dm)):
        return False, "读不到当前显示模式", 0
    dm.dmDisplayFrequency = hz
    dm.dmFields = DM_DISPLAYFREQUENCY
    rc = _cds(dev, ctypes.byref(dm), None, CDS_UPDATEREGISTRY, None)
    if rc != 0:
        # 重试：用同一份当前 DEVMODE 补上当前宽高，分辨率本身不变。
        dm = _DEVMODE()
        dm.dmSize = ctypes.sizeof(_DEVMODE)
        if not _enum(dev, ENUM_CURRENT_SETTINGS, ctypes.byref(dm)):
            return False, "读不到当前显示模式", 0
        dm.dmPelsWidth, dm.dmPelsHeight = width, height
        dm.dmDisplayFrequency = hz
        dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY
        rc = _cds(dev, ctypes.byref(dm), None, CDS_UPDATEREGISTRY, None)
    if rc != 0:
        return False, "系统拒绝该刷新率：%s（rc=%d）" % (
            _DISP_CHANGE_TEXT.get(rc, "未知原因"), rc), old_hz
    after = current_mode(dev)
    actual = after[2] if after else 0
    if actual and actual != hz:
        return True, "系统实际生效 %d Hz（请求 %d Hz）" % (actual, hz), actual
    return True, "", actual or hz


def mode_label(w, h, hz=0):
    """UI 展示用：`2560×1440 @60`。"""
    try:
        w, h, hz = int(w), int(h), int(hz or 0)
    except (TypeError, ValueError):
        return ""
    return "%d×%d%s" % (w, h, " @%d" % hz if hz else "")
