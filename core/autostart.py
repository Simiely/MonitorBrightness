# -*- coding: utf-8 -*-
"""开机自启动项（HKCU Run 键，免管理员；P2 从 core/config.py 拆出）。"""

AUTOSTART_RUN_NAME = "MonitorBrightness"


def autostart_path():
    return r"Software\Microsoft\Windows\CurrentVersion\Run"


def get_autostart():
    """读开机自启动项。返回 (是否存在, 命令文本 or "")。"""
    try:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, autostart_path()) as k:
            val, _t = winreg.QueryValueEx(k, AUTOSTART_RUN_NAME)
            return True, str(val)
    except FileNotFoundError:
        return False, ""
    except Exception:
        return False, ""


def set_autostart(enable, command):
    """写/删开机自启动项。command 例：'"C:////...exe" --minimized'。"""
    import winreg
    if enable:
        with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, autostart_path(), 0,
                                winreg.KEY_SET_VALUE) as k:
            winreg.SetValueEx(k, AUTOSTART_RUN_NAME, 0, winreg.REG_SZ, command)
    else:
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, autostart_path(), 0,
                                winreg.KEY_SET_VALUE) as k:
                winreg.DeleteValue(k, AUTOSTART_RUN_NAME)
        except FileNotFoundError:
            pass


__all__ = ["AUTOSTART_RUN_NAME", "autostart_path", "get_autostart", "set_autostart"]
