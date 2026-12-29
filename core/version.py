# -*- coding: utf-8 -*-
"""程序身份常量（标题 / 版本号）。

独立成模块：core.logging、ui.sheets、app.* 与入口都只读这里拿版本号，
不必把整条配置读写依赖链拉进来。
"""

APP_TITLE = "显示器亮度定时调节"
APP_VERSION = "2.16.9"     # 模板下拉吃掉标题行左侧 34px 余量（走查修正）

__all__ = ["APP_TITLE", "APP_VERSION"]
