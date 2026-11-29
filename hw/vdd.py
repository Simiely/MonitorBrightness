# -*- coding: utf-8 -*-
"""虚拟显示器（MTT VDD）只读检测。

检测真源是注册表 `HKLM\\SYSTEM\\CurrentControlSet\\Enum\\ROOT\\DISPLAY`
里的 `{Root\\MttVDD}` 设备实例；CCD/DXGI 只回答“它现在有没有 attach 到桌面”。
不在这里做安装、提权或配置写入。

与 sunshine-lan-streaming 的 `_Baseline.ps1` 保持同一套判据：
- 不依赖 Get-PnpDevice（提权会话可能返回空）
- ConfigFlags=0 为 OK，含 0x8 为 Removed
- 第三方 IDD 不能被误判成 VDD
"""
import codecs
import ctypes
import os
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

try:
    import winreg
except Exception:                     # 非 Windows / 精简 Python
    winreg = None

from hw.ccd import ccd_probe_topology

VDD_CONFIG_PATH = r"C:\VirtualDisplayDriver\vdd_settings.xml"
VDD_PACKAGE_GLOB = "VDD.Control.*.zip"
VDD_HELPER_NAME = "vdd-install.ps1"
VDD_HWID = "root\\mttvdd"

# 这些第三方 IDD 不能当成 MTT VDD；命中时只作为“其它虚拟屏”提示。
THIRD_PARTY_IDD = (
    "raylink", "oray", "sunlogin", "parsec", "spacedesk",
    "usbmmidd", "iddsample", "duet", "twomon",
)
MTT_NAMES = ("vdd by mtt", "mtt1337", "mttvdd", "mtt vdd")


def _norm(text):
    return re.sub(r"[{}\s]", "", str(text or "")).lower()


def _truthy_hwid(value):
    if isinstance(value, (list, tuple)):
        return any(_norm(v) == VDD_HWID for v in value)
    return _norm(value) == VDD_HWID


def _read_value(key, name, default=None):
    try:
        return winreg.QueryValueEx(key, name)[0]
    except Exception:
        return default


def read_vdd_instances():
    """返回 MTT VDD 的设备实例列表（不靠 Get-PnpDevice）。

    每项：instance_id / friendly / config_flags / status / driver_version。
    """
    if winreg is None:
        return []
    out = []
    try:
        root = winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Enum\ROOT\DISPLAY")
    except OSError:
        return []
    try:
        i = 0
        while True:
            try:
                name = winreg.EnumKey(root, i)
            except OSError:
                break
            i += 1
            try:
                with winreg.OpenKey(root, name) as key:
                    hwid = _read_value(key, "HardwareID", "")
                    if not _truthy_hwid(hwid):
                        continue
                    flags = int(_read_value(key, "ConfigFlags", 0) or 0)
                    desc = (_read_value(key, "FriendlyName", "")
                            or _read_value(key, "DeviceDesc", "")
                            or "Virtual Display Driver")
                    if ";" in str(desc):
                        desc = str(desc).rsplit(";", 1)[-1]
                    if flags == 0:
                        status = "OK"
                    elif flags & 0x8:
                        status = "Removed"
                    else:
                        status = "ConfigFlags=%d" % flags
                    out.append({
                        "instance_id": r"ROOT\DISPLAY\%s" % name,
                        "friendly": str(desc),
                        "config_flags": flags,
                        "status": status,
                        "driver_version": str(
                            _read_value(key, "DriverVersion", "") or ""),
                    })
            except OSError:
                continue
    finally:
        root.Close()
    return out


def _parse_resolution(elem):
    def _num(*names):
        for n in names:
            child = elem.find(n)
            if child is not None and (child.text or "").strip():
                try:
                    return int(float(child.text.strip()))
                except ValueError:
                    pass
        for n in names:
            raw = elem.get(n)
            if raw:
                try:
                    return int(float(raw))
                except ValueError:
                    pass
        return None

    w = _num("width", "Width")
    h = _num("height", "Height")
    hz = _num("refresh_rate", "refresh", "RefreshRate", "Hz") or 60
    if w and h:
        return "%dx%d@%d" % (w, h, hz)
    return ""


def read_vdd_config(path=None):
    """读 vdd_settings.xml：存在性 / BOM / 分辨率列表 / 解析错误。"""
    path = Path(path or VDD_CONFIG_PATH)
    info = {"path": str(path), "present": False, "bom": False,
            "resolutions": [], "error": ""}
    if not path.is_file():
        return info
    info["present"] = True
    try:
        data = path.read_bytes()
        info["bom"] = data.startswith(codecs.BOM_UTF8)
        text = data.decode("utf-8-sig", errors="replace")
        root = ET.fromstring(text)
        modes = []
        for elem in root.iter():
            tag = str(elem.tag).rsplit("}", 1)[-1].lower()
            if tag == "resolution":
                mode = _parse_resolution(elem)
                if mode and mode not in modes:
                    modes.append(mode)
        info["resolutions"] = modes
    except Exception as e:
        info["error"] = "%s: %s" % (type(e).__name__, e)
    return info


def _default_dirs():
    dirs = []
    try:
        dirs.append(Path(sys.executable).resolve().parent)
    except Exception:
        pass
    dirs.append(Path(__file__).resolve().parents[1])
    dirs.append(Path.cwd())
    return dirs


def _version_key(path):
    nums = re.findall(r"\d+", path.name)
    return tuple(int(n) for n in nums)


def find_package(base_dirs=None):
    """找离线 VDD 包：exe 同目录 / 仓库根 / vendor / tools/vdd。"""
    for base in (base_dirs or _default_dirs()):
        base = Path(base)
        for folder in (base, base / "vendor", base / "tools" / "vdd",
                       base / "vdd"):
            try:
                hits = sorted(folder.glob(VDD_PACKAGE_GLOB),
                              key=_version_key, reverse=True)
            except OSError:
                hits = []
            if hits:
                return str(hits[0])
    return ""


def find_helper(base_dirs=None):
    for base in (base_dirs or _default_dirs()):
        base = Path(base)
        for folder in (base, base / "vdd", base / "tools" / "vdd"):
            p = folder / VDD_HELPER_NAME
            if p.is_file():
                return str(p)
    return ""


def is_admin():
    if os.name != "nt":
        return False
    try:
        return bool(ctypes.windll.shell32.IsUserAnAdmin())
    except Exception:
        return False


def _is_mtt_row(row):
    friendly = str(row.get("friendly") or "").lower()
    return any(k in friendly for k in MTT_NAMES)


def _is_third_party(row):
    friendly = str(row.get("friendly") or "").lower()
    return any(k in friendly for k in THIRD_PARTY_IDD)


def _vdd_issues(installed, disabled, cfg, attached, helper, package, other):
    issues = []
    if not installed:
        issues.append("not_installed")
    if disabled:
        issues.append("disabled")
    if installed and not cfg["present"]:
        issues.append("config_missing")
    if cfg["present"] and cfg["bom"]:
        issues.append("config_bom")
    if cfg["error"]:
        issues.append("config_invalid")
    if installed and not attached:
        issues.append("not_attached")
    if not helper:
        issues.append("helper_missing")
    if not package:
        issues.append("package_missing")
    if other:
        # 只提示，不影响 MTT VDD 的判定
        issues.append("third_party_idd")
    return issues


def detect_vdd(rows=None, instances=None, config_path=None, base_dirs=None):
    """合并注册表 + CCD + XML，返回可直接序列化的状态。"""
    if instances is None:
        instances = read_vdd_instances()
    if rows is None:
        try:
            rows = ccd_probe_topology()
        except Exception:
            rows = []
    cfg = read_vdd_config(config_path)
    package = find_package(base_dirs)
    helper = find_helper(base_dirs)

    mtt_rows = [r for r in rows if _is_mtt_row(r)]
    other_rows = [r for r in rows
                  if r.get("vdd") and not _is_mtt_row(r)]
    attached_rows = [r for r in mtt_rows if r.get("active")]
    if not mtt_rows and instances:
        # 注册表能证明装了，但 CCD 暂时没画出来（未 attach / 单屏未 extend）
        mtt_rows = []

    installed = bool(instances) or bool(mtt_rows)
    disabled = bool(instances) and all(
        i.get("status") != "OK" for i in instances)
    issues = _vdd_issues(installed, disabled, cfg, bool(attached_rows),
                         helper, package, bool(other_rows))

    output = ""
    if attached_rows:
        output = str(attached_rows[0].get("gdi") or "")
    return {
        "schema": 1,
        "installed": installed,
        "driver_version": next(
            (i.get("driver_version") for i in instances
             if i.get("driver_version")), ""),
        "device_instances": [i["instance_id"] for i in instances],
        "instance_status": [i["status"] for i in instances],
        "config_path": cfg["path"],
        "config_present": cfg["present"],
        "config_bom": cfg["bom"],
        "resolutions": cfg["resolutions"],
        "config_error": cfg["error"],
        "attached": bool(attached_rows),
        "active": bool(attached_rows),
        "output": output,
        "device_id": "",              # 当前软件不需要；留给 Sunshine 兼容层
        "admin": is_admin(),
        "package_path": package,
        "helper_path": helper,
        "issues": issues,
        "ready": bool(installed and cfg["present"] and not cfg["bom"]),
    }
