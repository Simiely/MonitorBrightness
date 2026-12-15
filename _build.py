# -*- coding: utf-8 -*-
"""打包脚本（体积优化版）。

要点：
1. 进程内清掉被污染的 TCL/TK 环境变量（shell 的 env -u 不可靠，且空字符串
   会让 PyInstaller 把 tkinter 判成 missing）。
2. 排除 Pillow 用不到的图像编解码插件与可选二进制：本程序只创建内存 RGBA
   位图 + ImageTk 显示 + 读 `assets/MonitorBrightness.ico`（v2.08.0 起托盘用它），
   **只用到 IcoImagePlugin**，Jpeg/WebP/AVIF 等全部排除。PIL.Image.init() 对
   插件缺失去是"静默跳过"（设计如此），所以排除是安全的。
3. 可选 UPX 压缩（--upx-dir），再缩 30% 左右；个别杀软可能误报，需要时再用。
4. v2.15.x 起默认 --onedir：实测 --diag-log 冷启动 2426ms → 116ms，定时任务
   冷启动同步受益。设 MB_BUILD_ONEFILE=1 仍可出 ~15MB 单文件便携版。
   部署 onedir 时必须把 exe 与 _internal 一起复制，不能只拷 exe。
"""
import os

# v2.01.21：打包目录固定为 `dist`，不再每次建 `dist_v201xx`。
# 原因：v2.01.17 起配置便携化到程序同目录，换版本目录就等于"配置没了"，
# 用户每升一版都要手动拷一次 config.json（真实抱怨）。
# 固定目录后：覆盖 exe、配置与日志原地保留，双击同一个路径就是最新版。
# 需要留历史版本时，先把 dist 整个复制一份再打包。
VERSION_DIR = "dist"
# 默认 onedir；要单文件便携版：set MB_BUILD_ONEFILE=1
ONEFILE = os.environ.get("MB_BUILD_ONEFILE") == "1"
MODE = "--onefile" if ONEFILE else "--onedir"
for k in ("TCL_LIBRARY", "TK_LIBRARY", "PYTHONPATH"):
    os.environ.pop(k, None)
assert "TCL_LIBRARY" not in os.environ

import PyInstaller.__main__

# v2.08.0：图标是打包输入，缺了要在开始前就报错，别等 PyInstaller 跑到一半
_ICON = os.path.join("assets", "MonitorBrightness.ico")
if not os.path.isfile(_ICON):
    raise SystemExit("缺少图标 %s —— 先跑 py tools/make_icon.py 生成" % _ICON)

# 只创建内存 RGBA 位图 / ImageTk / 托盘 ICO：这些插件与可选二进制用不到
EXCLUDES = [
    # -- Pillow 图像编解码插件（Image.init() 对缺失插件静默跳过）
    "--exclude-module", "PIL.Jpeg2KImagePlugin",
    "--exclude-module", "PIL.WebPImagePlugin",
    "--exclude-module", "PIL.TiffImagePlugin",
    "--exclude-module", "PIL.JpegImagePlugin",
    "--exclude-module", "PIL.MpoImagePlugin",
    "--exclude-module", "PIL.PdfImagePlugin",
    "--exclude-module", "PIL.EpsImagePlugin",
    "--exclude-module", "PIL.DdsImagePlugin",
    "--exclude-module", "PIL.MicImagePlugin",
    "--exclude-module", "PIL.McIdasImagePlugin",
    "--exclude-module", "PIL.SpiderImagePlugin",
    "--exclude-module", "PIL.FliImagePlugin",
    "--exclude-module", "PIL.FpxImagePlugin",
    "--exclude-module", "PIL.GbrImagePlugin",
    "--exclude-module", "PIL.ImImagePlugin",
    "--exclude-module", "PIL.ImtImagePlugin",
    "--exclude-module", "PIL.IptcImagePlugin",
    "--exclude-module", "PIL.PcdImagePlugin",
    "--exclude-module", "PIL.PcxImagePlugin",
    "--exclude-module", "PIL.PixarImagePlugin",
    "--exclude-module", "PIL.SgiImagePlugin",
    "--exclude-module", "PIL.SunImagePlugin",
    "--exclude-module", "PIL.WmfImagePlugin",
    "--exclude-module", "PIL.XbmImagePlugin",
    "--exclude-module", "PIL.XpmImagePlugin",
    "--exclude-module", "PIL.BlpImagePlugin",
    "--exclude-module", "PIL.CurImagePlugin",
    "--exclude-module", "PIL.Hdf5StubImagePlugin",
    "--exclude-module", "PIL.MpegImagePlugin",
    # -- Pillow 可选二进制（freetype/lcms/webp/量化器，均未使用）
    "--exclude-module", "PIL._imagingft",
    "--exclude-module", "PIL._imagingcms",
    "--exclude-module", "PIL._webp",
    "--exclude-module", "PIL._imagingquant",
    # -- numpy（PIL._typing/Image 的可选依赖，运行时从不导入；OpenBLAS DLL 20MB+）
    "--exclude-module", "numpy",
    "--exclude-module", "numpy.typing",
    # -- AVIF 插件（自带 4.3MB 的 _avif.pyd，用不到）
    "--exclude-module", "PIL.AvifImagePlugin",
    "--exclude-module", "PIL._avif",
    # -- stdlib 里用不到的
    "--exclude-module", "unittest",
    "--exclude-module", "pydoc_data",
]

args = [
    "--noconfirm", MODE, "--windowed",
    "--name", "MonitorBrightness",
    "--distpath", VERSION_DIR,
    "--workpath", "build_tmp",
    "--specpath", ".",
] + EXCLUDES + [
    # v2.08.0 图标：--icon 写进 exe 的 PE 资源（Explorer/任务栏看这个）；
    # --add-data 把同一个 .ico 带进解包目录，窗口 iconbitmap 与托盘都读它。
    # ⚠️ 分隔符必须只有一个：PyInstaller 6 用正则找"唯一的"分隔符，写成
    # `assets;MonitorBrightness.ico;assets`（Windows 的 os.pathsep 是 ';'）
    # 会被判成三段而报 "Wrong syntax"。所以路径用 '/'、分隔符用 ':'。
    "--icon", _ICON,
    "--add-data", "assets/MonitorBrightness.ico:assets",
] + ["monitor_brightness.py"]

PyInstaller.__main__.run(args)
if ONEFILE:
    print("BUILD DONE ->", os.path.join(VERSION_DIR, "MonitorBrightness.exe"), "(onefile)")
else:
    print("BUILD DONE ->", os.path.join(VERSION_DIR, "MonitorBrightness", "MonitorBrightness.exe"),
          "(onedir, copy with _internal)")
