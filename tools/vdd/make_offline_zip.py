# -*- coding: utf-8 -*-
"""组装断网可用的 MonitorBrightness 离线 zip。

结构：
  MonitorBrightness.exe
  VDD.Control.25.7.23.zip
  vdd/vdd-install.ps1
  离线部署说明.txt

不包含 config.json / diag.log / default_layout.json。
"""
import argparse
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

README = """MonitorBrightness 离线部署
============================

1. 解压整个目录（不要只拖 exe 出来）。
2. 双击 MonitorBrightness.exe。
3. 如果要把物理屏全部熄灭，程序会提示安装虚拟显示器；
   点“管理 → 安装”，允许 UAC 即可。
4. 安装包 VDD.Control.25.7.23.zip 就在本目录，全程不联网。

如果安装中屏幕黑掉：
- 先按 Win+P 选“扩展”；
- 仍不恢复，重启后运行程序，或到设备管理器卸载“Virtual Display Driver”。
"""


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", default="dist/MonitorBrightness.exe")
    ap.add_argument("--package", required=True)
    ap.add_argument("--helper", default="tools/vdd/vdd-install.ps1")
    ap.add_argument("--out", required=True)
    args = ap.parse_args()

    exe = Path(args.exe)
    pkg = Path(args.package)
    helper = Path(args.helper)
    out = Path(args.out)
    for p in (exe, pkg, helper):
        if not p.is_file():
            raise SystemExit("missing: %s" % p)

    out.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(out, "w", ZIP_DEFLATED) as z:
        z.write(exe, "MonitorBrightness.exe")
        z.write(pkg, pkg.name)
        z.write(helper, "vdd/vdd-install.ps1")
        z.writestr("离线部署说明.txt", README)
    print("offline zip -> %s (%d bytes)" % (out, out.stat().st_size))


if __name__ == "__main__":
    main()
