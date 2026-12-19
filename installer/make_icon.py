# -*- coding: utf-8 -*-
"""Draws installer/icon.ico (terminal window with a "restore" arrow). Needs Pillow.

    python installer/make_icon.py
"""
import math
import os

from PIL import Image, ImageDraw

S = 1024  # drawn large, scaled down with antialiasing


def draw():
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    # window
    d.rounded_rectangle([64, 128, S - 64, S - 128], radius=96, fill=(30, 32, 44, 255))
    d.rounded_rectangle([64, 128, S - 64, 268], radius=96, fill=(217, 119, 87, 255))
    d.rectangle([64, 200, S - 64, 268], fill=(217, 119, 87, 255))
    for i, c in enumerate([(255, 255, 255, 200), (255, 255, 255, 140), (255, 255, 255, 90)]):
        x = 150 + i * 80
        d.ellipse([x - 26, 172, x + 26, 224], fill=c)
    # prompt ">_"
    w = 46
    d.line([(190, 430), (330, 540), (190, 650)], fill=(240, 240, 240, 255), width=w, joint="curve")
    d.line([(370, 690), (520, 690)], fill=(240, 240, 240, 255), width=w)
    # circular "restore" arrow
    cx, cy, r = 700, 560, 170
    d.arc([cx - r, cy - r, cx + r, cy + r], start=-60, end=230, fill=(217, 119, 87, 255), width=56)
    a = math.radians(-60)
    px, py = cx + r * math.cos(a), cy + r * math.sin(a)
    head = 92
    d.polygon([(px + head * 0.9, py - head * 0.15), (px - head * 0.55, py - head * 0.75), (px - head * 0.2, py + head * 0.75)],
              fill=(217, 119, 87, 255))
    return im


def main():
    big = draw()
    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "icon.ico")
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    big.resize((256, 256), Image.LANCZOS).save(out, sizes=[(s, s) for s in sizes])
    print(out, os.path.getsize(out))


if __name__ == "__main__":
    main()
