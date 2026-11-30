# -*- coding: utf-8 -*-
"""程序图标生成器：一份几何 → 同时产出 SVG 矢量源与多尺寸 ICO（v2.08.0）。

为什么不是"手写 SVG 再转位图"：
    本机既没有 cairo 运行时给 cairosvg 用，也不该让**构建**依赖一个 SVG 栅格化器
    （PyInstaller 打包只需要 .ico 这个成品文件）。所以几何用 pycairo 描述一次，
    SVG 由 cairo 的 SVGSurface 直出，位图由同一份 draw() 渲染 —— 两个产物永远一致，
    不存在"改了 svg 忘了重导 ico"的漂移。

依赖：仅开发时需要 pycairo（`pip install pycairo`）。构建与运行都不需要。
产物已入库，改图标才需要重跑：

    py tools/make_icon.py             # assets/icon.svg + assets/MonitorBrightness.ico
    py tools/make_icon.py --preview   # 额外出 _tmp/icon-preview.png（含小尺寸对比）

⚠️ SVG 里没有 <text>/滤镜/位图：只用圆角矩形、圆、圆角描边，保证任何栅格化器
（含浏览器、Illustrator、未来的 cairosvg）都能一模一样地画出来。
"""
import math
import os
import sys

import cairo

# ---------- 画布与配色（取自 ui/theme.py 的深色 UI） ----------
SIZE = 256
BG_TOP = "#23262c"          # 底色渐变：上浅下深，托盘/标题栏上都压得住
BG_BOTTOM = "#0d0e11"
RIM = (1.0, 1.0, 1.0, 0.06)  # 极淡描边，暗色背景上勾出方形轮廓
SCREEN_TOP = "#46a4ff"      # 屏幕渐变：与 UI accent (#0a84ff) 同族
SCREEN_BOTTOM = "#0a63cf"
STAND = "#c9d9eb"           # 支架用浅蓝白：16px 下仍能看出"显示器"
SUN = "#fffdf4"             # 太阳近白（带一点暖），小尺寸下比纯黄更清楚
RAY_ALPHA = 0.92

ICO_SIZES = (16, 24, 32, 48, 64, 128, 256)
HINT_MAX = 24               # ≤ 这个边长改用"无光线 + 大太阳"的小尺寸适配
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ASSETS = os.path.join(ROOT, "assets")
SVG_FILE = os.path.join(ASSETS, "icon.svg")
ICO_FILE = os.path.join(ASSETS, "MonitorBrightness.ico")


def _hex(c):
    """'#rrggbb' → cairo 的 (r, g, b)，0-1 浮点。"""
    c = c.lstrip("#")
    return tuple(int(c[i:i + 2], 16) / 255.0 for i in (0, 2, 4))


def _rounded_rect(cr, x, y, w, h, r):
    """圆角矩形路径（四段圆弧，端点接直线，闭合）。"""
    cr.new_sub_path()
    cr.arc(x + w - r, y + r, r, -math.pi / 2, 0)
    cr.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
    cr.arc(x + r, y + h - r, r, math.pi / 2, math.pi)
    cr.arc(x + r, y + r, r, math.pi, 3 * math.pi / 2)
    cr.close_path()


def _ray(cr, cx, cy, angle, r1, r2, width):
    """一根圆头光线。"""
    cr.set_line_width(width)
    cr.set_line_cap(cairo.LINE_CAP_ROUND)
    cr.move_to(cx + math.cos(angle) * r1, cy + math.sin(angle) * r1)
    cr.line_to(cx + math.cos(angle) * r2, cy + math.sin(angle) * r2)
    cr.stroke()


def draw(cr, hint=False):
    """在 256×256 坐标系里画一遍图标。SVG 与各尺寸位图都走这里。

    hint=True 是**小尺寸适配**（≤24px 才用）：8 根光线在 16px 下会糊成一团白斑，
    所以小尺寸直接去掉光线、把太阳放大、支架加粗 —— 保"蓝屏 + 白亮点"这两个
    能认出来的特征。这与"一套几何"不冲突：是同一套几何的显式降级，写在这里
    而不是靠缩小后碰运气。
    """
    stand_w = 32 if hint else 24
    stand_x = 128 - stand_w / 2
    base_w = 84 if hint else 76
    base_h = 16 if hint else 14
    base_y = 203 - base_h          # 底边统一贴 203，只改厚度
    # ---- 1. 底板：圆角方形 + 竖向渐变 ----
    _rounded_rect(cr, 10, 10, 236, 236, 56)
    grad = cairo.LinearGradient(0, 10, 0, 246)
    grad.add_color_stop_rgb(0, *_hex(BG_TOP))
    grad.add_color_stop_rgb(1, *_hex(BG_BOTTOM))
    cr.set_source(grad)
    cr.fill()

    _rounded_rect(cr, 11.5, 11.5, 233, 233, 54.5)
    cr.set_source_rgba(*RIM)
    cr.set_line_width(3)
    cr.stroke()

    # ---- 2. 支架（先画，屏幕会盖住接缝）----
    cr.set_source_rgb(*_hex(STAND))
    _rounded_rect(cr, stand_x, 158, stand_w, 34, 4)
    cr.fill()
    _rounded_rect(cr, 128 - base_w / 2, base_y, base_w, base_h, base_h / 2)
    cr.fill()

    # ---- 3. 屏幕 ----
    _rounded_rect(cr, 34, 53, 188, 116, 16)
    sgrad = cairo.LinearGradient(0, 53, 0, 169)
    sgrad.add_color_stop_rgb(0, *_hex(SCREEN_TOP))
    sgrad.add_color_stop_rgb(1, *_hex(SCREEN_BOTTOM))
    cr.set_source(sgrad)
    cr.fill()

    # ---- 4. 屏幕里的太阳：亮度隐喻 ----
    cx, cy, r = 128, 110, (30 if hint else 22)
    cr.set_source_rgb(*_hex(SUN))
    cr.arc(cx, cy, r, 0, 2 * math.pi)
    cr.fill()

    if not hint:
        cr.set_source_rgba(*_hex(SUN), RAY_ALPHA)
        for i in range(8):
            _ray(cr, cx, cy, math.pi / 8 + i * math.pi / 4, 31, 42, 8)


def render_png_bytes(px, hint=None):
    """渲染成 PNG 字节（px 边长），内存里完成，不落中间文件。

    hint 为 None 时按 px 自动判定（≤HINT_MAX 走小尺寸适配）。
    """
    if hint is None:
        hint = px <= HINT_MAX
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, px, px)
    cr = cairo.Context(surface)
    cr.scale(px / SIZE, px / SIZE)
    draw(cr, hint=hint)
    surface.flush()

    import io
    buf = io.BytesIO()
    surface.write_to_png(buf)
    return buf.getvalue()


def write_svg(path):
    """矢量源：cairo 直出 SVG 1.2（纯 path + 渐变，无外部依赖）。"""
    surface = cairo.SVGSurface(path, SIZE, SIZE)
    cr = cairo.Context(surface)
    draw(cr)
    surface.finish()


def _frame(size):
    """按目标边长出一帧 RGBA：小尺寸先 4x 超采样再缩，边缘更干净。"""
    from PIL import Image
    import io
    sup = size * 4 if size < 64 else size
    img = Image.open(io.BytesIO(render_png_bytes(sup, hint=size <= HINT_MAX)))
    img = img.convert("RGBA")
    if sup != size:
        img = img.resize((size, size), Image.LANCZOS)
    return img


def write_ico(path):
    """多尺寸 ICO：每档**单独渲染**（小尺寸带 hint），不靠 256 硬缩。"""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    frames = [_frame(s) for s in ICO_SIZES]
    frames[-1].save(path, format="ICO", sizes=[(s, s) for s in ICO_SIZES],
                    append_images=frames[:-1])


def write_preview(path):
    """人眼校验用：256 大图 + 实际像素的小尺寸并排（铺在中灰上，别被深色骗了）。"""
    from PIL import Image
    big = _frame(256)
    smalls = [_frame(s) for s in (16, 24, 32, 48, 64)]
    W, H = 256 + 24 + sum(s + 12 for s in (16, 24, 32, 48, 64)), 256
    canvas = Image.new("RGBA", (W, H), (58, 58, 62, 255))
    canvas.alpha_composite(big, (0, 0))
    x = 256 + 24
    for img in smalls:
        canvas.alpha_composite(img, (x, (H - img.height) // 2))
        x += img.width + 12
    os.makedirs(os.path.dirname(path), exist_ok=True)
    canvas.save(path)


def main(argv):
    os.makedirs(ASSETS, exist_ok=True)
    write_svg(SVG_FILE)
    write_ico(ICO_FILE)
    print("SVG  ->", SVG_FILE)
    print("ICO  ->", ICO_FILE, "sizes:", ",".join(str(s) for s in ICO_SIZES))
    if "--preview" in argv:
        out = os.path.join(ROOT, "_tmp", "icon-preview.png")
        write_preview(out)
        print("PREVIEW ->", out)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
