#!/usr/bin/env python3
"""Draw the launcher icons out of the palette, not out of the Flutter template.

The icon is the first screen of the design language: a dark plate, an ink
outline, a hard offset shadow, and the one thing the app does, which is a phone
sending sound outward. Every density and the Windows .ico come from the same
drawing, so changing a hex here and re-running is the whole edit.

    python packages/bmp_ui/tool/make_icons.py

Drawn at 1024 px and resampled, because an arc stroked directly at 48 px is a
staircase. Colours are copied from packages/bmp_ui/lib/src/design/palette.dart.
"""

import os

from PIL import Image, ImageDraw

BG = (0x12, 0x10, 0x21)
SURFACE = (0x1C, 0x19, 0x32)
SHADOW = (0x26, 0x22, 0x43)
TEXT = (0xF4, 0xF1, 0xFF)
PRIMARY = (0xA9, 0x96, 0xFF)
ACCENT = (0xFF, 0x7A, 0xB6)

CANVAS = 1024

# Where each mipmap density lands and how big the file has to be.
ANDROID = [
    ("mipmap-mdpi", 48),
    ("mipmap-hdpi", 72),
    ("mipmap-xhdpi", 96),
    ("mipmap-xxhdpi", 144),
    ("mipmap-xxxhdpi", 192),
]

WINDOWS_SIZES = [16, 24, 32, 48, 64, 128, 256]

# Everything is laid out in a 1000 unit square, so the numbers below can be read
# as percentages of the plate.
BODY = [300, 300, 470, 700]
SCREEN = [324, 332, 446, 638]
HOME = [362, 654, 408, 672]
ARC_CX, ARC_CY = 470, 500
ARCS = [(110, 26, PRIMARY), (180, 22, PRIMARY), (250, 18, ACCENT)]
OFFSET = (18, 26)


def repo_root():
    here = os.path.dirname(os.path.abspath(__file__))
    return os.path.abspath(os.path.join(here, "..", "..", ".."))


def paint(draw, u, dx, dy, body, screen, arc, ink):
    """One pass of the mark, in `body` / `screen` / `arc`, shifted by dx, dy."""

    def shift(box):
        corners = zip(box[0::2], box[1::2])
        return [v for x, y in corners for v in ((x + dx) * u, (y + dy) * u)]

    draw.rounded_rectangle(
        shift(BODY), 60 * u, fill=body, outline=ink, width=int(22 * u) if ink else 0
    )
    draw.rounded_rectangle(shift(SCREEN), 30 * u, fill=screen)
    draw.rounded_rectangle(shift(HOME), 9 * u, fill=screen)
    for radius, stroke, colour in ARCS:
        r, w = radius * u, stroke * u
        cx, cy = (ARC_CX + dx) * u, (ARC_CY + dy) * u
        draw.arc([cx - r, cy - r, cx + r, cy + r], -54, 54, fill=arc or colour, width=int(w))


def blob():
    img = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    u = CANVAS / 1000.0
    draw.rounded_rectangle([0, 0, CANVAS - 1, CANVAS - 1], int(215 * u), fill=BG)
    # Shadow first, then the mark on top. Two passes of one geometry is what
    # keeps the shadow hard rather than blurred.
    paint(draw, u, *OFFSET, SHADOW, SHADOW, SHADOW, None)
    paint(draw, u, 0, 0, SURFACE, PRIMARY, None, TEXT)
    return img


def main():
    root = repo_root()
    full = blob()

    res = os.path.join(root, "apps", "mobile", "android", "app", "src", "main", "res")
    for folder, size in ANDROID:
        path = os.path.join(res, folder, "ic_launcher.png")
        full.resize((size, size), Image.LANCZOS).save(path)
        print("wrote %s" % os.path.relpath(path, root))

    ico = os.path.join(
        root, "apps", "desktop", "windows", "runner", "resources", "app_icon.ico"
    )
    full.save(ico, sizes=[(n, n) for n in WINDOWS_SIZES])
    print("wrote %s" % os.path.relpath(ico, root))

    for size in (48, 96, 192):
        preview = os.path.join(root, "packages", "bmp_ui", "build", "icon-%d.png" % size)
        os.makedirs(os.path.dirname(preview), exist_ok=True)
        full.resize((size, size), Image.LANCZOS).save(preview)
        print("wrote %s" % os.path.relpath(preview, root))


if __name__ == "__main__":
    main()
