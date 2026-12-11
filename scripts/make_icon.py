#!/usr/bin/env python3
"""Render the SwitchDrop app icon at every size macOS needs.

Usage:  pip install cairocffi && python3 scripts/make_icon.py
Output: assets/icon/*.png (used by cargo-bundle) and assets/icon.png (window icon).
"""

import math
import os

import cairocffi as cairo

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "assets", "icon")

# Brand colours (same as the in-app theme)
TOP = (1.00, 0.42, 0.33)      # #FF6B54
BOTTOM = (0.89, 0.15, 0.42)   # #E3266B
WHITE = (1, 1, 1)


def squircle(ctx, x, y, w, h, n=5.0, steps=240):
    """Superellipse close to Apple's continuous-corner app icon shape."""
    cx, cy, a, b = x + w / 2, y + h / 2, w / 2, h / 2
    for i in range(steps + 1):
        t = 2 * math.pi * i / steps
        c, s = math.cos(t), math.sin(t)
        px = cx + a * math.copysign(abs(c) ** (2 / n), c)
        py = cy + b * math.copysign(abs(s) ** (2 / n), s)
        (ctx.move_to if i == 0 else ctx.line_to)(px, py)
    ctx.close_path()


def draw(size):
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, size, size)
    ctx = cairo.Context(surf)
    ctx.scale(size / 1024, size / 1024)

    # macOS icon grid: 824x824 body centred in a 1024 canvas
    x0, y0, s = 100, 92, 824

    # Soft drop shadow
    for i in range(12, 0, -1):
        ctx.save()
        squircle(ctx, x0 - i, y0 + 10 - i + 6, s + 2 * i, s + 2 * i)
        ctx.set_source_rgba(0, 0, 0, 0.018)
        ctx.fill()
        ctx.restore()

    # Body with a diagonal gradient
    squircle(ctx, x0, y0, s, s)
    g = cairo.LinearGradient(x0, y0, x0 + s, y0 + s)
    g.add_color_stop_rgb(0, *TOP)
    g.add_color_stop_rgb(1, *BOTTOM)
    ctx.set_source(g)
    ctx.fill_preserve()

    # Glossy highlight on the upper half
    ctx.save()
    ctx.clip()
    hl = cairo.LinearGradient(0, y0, 0, y0 + s * 0.6)
    hl.add_color_stop_rgba(0, 1, 1, 1, 0.22)
    hl.add_color_stop_rgba(1, 1, 1, 1, 0.0)
    ctx.rectangle(x0, y0, s, s * 0.6)
    ctx.set_source(hl)
    ctx.fill()
    ctx.restore()

    cx = 512

    # Tray (open box the file drops into)
    ctx.set_line_width(64)
    ctx.set_line_cap(cairo.LINE_CAP_ROUND)
    ctx.set_line_join(cairo.LINE_JOIN_ROUND)
    ctx.set_source_rgb(*WHITE)
    tray_top, tray_bottom, tray_half = 560, 720, 230
    r = 70
    ctx.move_to(cx - tray_half, tray_top)
    ctx.line_to(cx - tray_half, tray_bottom - r)
    ctx.arc_negative(cx - tray_half + r, tray_bottom - r, r, math.pi, math.pi / 2)
    ctx.line_to(cx + tray_half - r, tray_bottom)
    ctx.arc_negative(cx + tray_half - r, tray_bottom - r, r, math.pi / 2, 0)
    ctx.line_to(cx + tray_half, tray_top)
    ctx.stroke()

    # Down arrow
    ctx.set_line_width(72)
    ctx.move_to(cx, 250)
    ctx.line_to(cx, 600)
    ctx.stroke()
    ctx.move_to(cx - 140, 470)
    ctx.line_to(cx, 610)
    ctx.line_to(cx + 140, 470)
    ctx.stroke()

    return surf


def main():
    os.makedirs(OUT, exist_ok=True)
    sizes = {
        "icon_16.png": 16,
        "icon_32.png": 32,
        "icon_64.png": 64,
        "icon_128.png": 128,
        "icon_256.png": 256,
        "icon_512.png": 512,
        "icon_512@2x.png": 1024,
    }
    for name, px in sizes.items():
        draw(px).write_to_png(os.path.join(OUT, name))
    draw(256).write_to_png(os.path.join(ROOT, "assets", "icon.png"))
    print("icons written to", OUT)


if __name__ == "__main__":
    main()
