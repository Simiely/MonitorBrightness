# -*- coding: utf-8 -*-
"""组装独立的 VDD 安装包 zip（不含 MonitorBrightness 主程序）。"""
import argparse
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

HERE = Path(__file__).resolve().parent


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--package", required=True,
                    help="VDD.Control.25.7.23.zip 路径")
    ap.add_argument("--out", default="VDD-Setup-v1.0.0.zip")
    args = ap.parse_args()

    pkg = Path(args.package)
    if not pkg.is_file():
        raise SystemExit("missing package: %s" % pkg)
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(out, "w", ZIP_DEFLATED) as z:
        z.write(HERE / "安装虚拟显示器.cmd", "安装虚拟显示器.cmd")
        z.write(HERE / "vdd-install.ps1", "vdd-install.ps1")
        z.write(HERE / "README.md", "README.md")
        z.write(HERE / "manifest.json", "manifest.json")
        z.write(pkg, pkg.name)
        z.writestr("离线部署说明.txt", (HERE / "README.md").read_text(
            encoding="utf-8").split("## 使用", 1)[-1])
    print("VDD installer zip -> %s (%d bytes)" % (out, out.stat().st_size))


if __name__ == "__main__":
    main()
