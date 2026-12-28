"""Packs what render.py made into assets/art/ and lib/src/art_atlas.g.dart.

    python pack.py RENDERS LETTER_FONT
"""
import glob
import os
import sys

import numpy as np
from PIL import Image, ImageEnhance, ImageFont

src, letter_path = sys.argv[1:]
root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../packages/bmp_ui")
art = os.path.join(root, "assets/art")


def read(path):
    """A render, graded. Soft light washes colour out, and yellow turns to ochre in it."""
    im = Image.open(path).convert("RGBA")
    name = os.path.basename(path)
    if "yellow" not in name and not name.startswith("l_") and name != "fx_star.png":
        im = ImageEnhance.Color(im).enhance(1.7 if name.startswith("hero_play") else 1.2)
    a = np.asarray(im).astype(float) / 255
    r, g, b = a[..., 0], a[..., 1], a[..., 2]
    if name.startswith("hero_play"):
        # The side of the coin mirrors the white sky, which looks grey on a teal card.
        tint = np.clip((0.78 - (r + g + b) / 3) * 5, 0, 1)
        a[..., 0] = r * (1 - 0.75 * tint)
    warm = np.clip((np.minimum(r, g) - b) * 4, 0, 1)[..., None]
    a[..., :3] += (1 - (1 - a[..., :3]) ** np.array([1.75, 1.5, 1.35]) - a[..., :3]) * warm
    return Image.fromarray((a.clip(0, 1) * 255).round().astype("uint8"))


def load(name):
    return read(f"{src}/{name}.png")


def inked(im):
    return im.getchannel("A").point(lambda v: 255 * (v > 8)).getbbox()


def square(im, size, room=1.04):
    im = im.crop(inked(im))
    m = int(max(im.size) * room)
    c = Image.new("RGBA", (m, m))
    c.paste(im, ((m - im.width) // 2, (m - im.height) // 2))
    return c.resize((size, size), Image.LANCZOS)


def save(im, name, quality=88):
    im.save(f"{art}/{name}.webp", quality=quality, method=6)


for name in ("phone_teal", "laptop_teal", "phone_yellow", "laptop_yellow"):
    save(square(load(name), 400), name)
glyphs = ("stop", "next", "previous", "speaker", "muted", "gear", "refresh", "back",
          "forward", "close", "copy", "expand", "more", "check", "alert")
for name in glyphs:
    save(square(load(name), 132), name, 90)


def sheet(name, columns, size):
    frames = [read(f) for f in sorted(glob.glob(f"{src}/{name}_*.png"))]
    boxes = [inked(f) for f in frames]
    x0, y0 = min(b[0] for b in boxes), min(b[1] for b in boxes)
    x1, y1 = max(b[2] for b in boxes), max(b[3] for b in boxes)
    half = max(x1 - x0, y1 - y0) / 2 * 1.02
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    rows = -(-len(frames) // columns)
    c = Image.new("RGBA", (columns * size, rows * size))
    for i, f in enumerate(frames):
        f = f.crop((round(cx - half), round(cy - half), round(cx + half), round(cy + half)))
        c.paste(f.resize((size, size), Image.LANCZOS), (i % columns * size, i // columns * size))
    save(c, name, 86)


sheet("coin_teal", 6, 228)
sheet("coin_yellow", 6, 228)
sheet("hero_play", 5, 340)
sheet("hero_listen", 5, 340)

# The effects share one picture, so that a burst is one texture.
WIDTH, GAP = 1024, 3
sizes = {"fx_star": 220, "fx_flash": 180, "fx_cloud": 108, "fx_note": 110, "fx_bolt": 110,
         "fx_spark": 90, "fx_knob": 110, "fx_cube": 60, "fx_gem": 60, "fx_ring": 60, "fx_bead": 60}
font = ImageFont.truetype(letter_path, 1000)
cap = font.getbbox("H", anchor="ls")
em = 1000 / (cap[3] - cap[1])
# The letter camera shows 1.6 capitals across 300 pixels, with the pen at (-0.38, -0.5).
PER_CAP, PEN = 300 / 1.6, (150 - 0.38 * 300 / 1.6, 150 + 0.5 * 300 / 1.6)
LETTER = 0.62
pieces, letters = [], {}
for path in sorted(glob.glob(f"{src}/fx_*.png")):
    name = os.path.basename(path)[:-4]
    size = next(v for k, v in sizes.items() if name.startswith(k))
    im = read(path)
    pieces.append((name[3:], im.resize((size, size), Image.LANCZOS)))
for path in sorted(glob.glob(f"{src}/l_*.png")):
    ch = chr(int(os.path.basename(path)[2:-4]))
    im = read(path)
    b = inked(im)
    cut = im.crop(b)
    size = (max(1, round(cut.width * LETTER)), max(1, round(cut.height * LETTER)))
    pieces.append(("l" + ch, cut.resize(size, Image.LANCZOS)))
    letters[ch] = ((b[0] - PEN[0]) / PER_CAP, (b[1] - PEN[1]) / PER_CAP,
                   font.getlength(ch) / 1000 * em)

pieces.sort(key=lambda p: -p[1].height)
x = y = row = 0
at = {}
for name, im in pieces:
    if x + im.width > WIDTH:
        x, y, row = 0, y + row + GAP, 0
    at[name] = (x, y, im)
    x += im.width + GAP
    row = max(row, im.height)
atlas = Image.new("RGBA", (WIDTH, y + row))
for px, py, im in at.values():
    atlas.paste(im, (px, py))
save(atlas, "fx", 88)


def rect(name):
    px, py, im = at[name]
    return f"Rect.fromLTWH({px}, {py}, {im.width}, {im.height})"


out = ["/// Where each piece is in assets/art/fx.webp. Written by tool/art/pack.py.", "library;", "",
       "import 'dart:ui';", "", "const fxPieces = <String, Rect>{"]
for name in sorted(n for n, _ in pieces if not n.startswith("l")):
    out.append(f"  '{name}': {rect(name)},")
out += ["};", "", "/// Each letter with its offset from the pen and its advance, in capital heights.",
        "const fxLetters = <String, (Rect, Offset, double)>{"]
for ch, (dx, dy, adv) in sorted(letters.items()):
    out.append(f"  '{ch}': ({rect('l' + ch)}, Offset({dx:.3f}, {dy:.3f}), {adv:.3f}),")
out += ["};", "", "/// How many pixels a capital is high.", f"const double fxCapital = {PER_CAP * LETTER:.2f};", ""]
with open(os.path.join(root, "lib/src/art_atlas.g.dart"), "w") as f:
    f.write("\n".join(out))
total = sum(os.path.getsize(p) for p in glob.glob(f"{art}/*.webp"))
print("atlas", atlas.size, "art in all", total // 1024, "KB")
