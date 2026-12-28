"""Renders every piece into OUT, or only the ones named after it.

    python render.py OUT ICON_FONT LETTER_FONT [name...]
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from models import *  # noqa: E402,F403

out, icon_path, letter_path, *wanted = sys.argv[1:]
os.makedirs(out, exist_ok=True)
LIT_TEAL, LIT_YELLOW = "#8CF5EF", "#FFDD7A"


def turned(e, x=0, y=0, z=0):
    e.rotation_euler = [math.radians(a) for a in (x, y, z)]
    return e


def device(kind, colour, lit, side):
    reset(560, 64, 3)
    if kind == "phone":
        turned(phone(colour, INK, lit), -8, -6 * side, 26 * side)
    else:
        e = turned(laptop(colour, INK, lit), 20, 0, 26 * side)
        e.location = (-0.12 * side, 0, -0.45)
        e.scale = (0.94,) * 3


GLYPHS = {
    "next": 0xF0192, "previous": 0xF0193, "gear": 0xF0164, "refresh": 0xF00E9, "back": 0xf572,
    "forward": 0xF57A, "close": 0xF647, "copy": 0xF66C, "expand": 0xF720, "more": 0xF8DC,
}


def icon(code, colour=PEARL):
    reset(208, 48)
    g = balloon(icon_path, code, 1.7, 0.24, material(colour, 0.3, coat=0.7, bleed=0.1), swell=0.035)
    turned(group([g]), -7, 0, 20)


def check():
    reset(208, 48)
    disc = lathe([(0, -0.13), (0.78, -0.13)] + arc(0.80, 0, 0.13, -90, 90, 12) + [(0, 0.13)], material(TEAL, 0.25, coat=0.8))
    tick = balloon(icon_path, 0xF636, 1.05, 0.13, material(PEARL, 0.24), -0.16, swell=0.05)
    turned(group([disc, tick]), -7, 0, 20)


def letter(ch):
    s = reset(300, 40, 2.4)
    s.camera.data.type = "ORTHO"
    s.camera.data.ortho_scale = 1.6
    face = balloon(letter_path, ch, 1.0, 0.12, material(YELLOW, 0.24, coat=0.8, bleed=0.05), -0.1, baseline=True)
    back = balloon(letter_path, ch, 1.0, 0.10, material(INK, 0.4, coat=0.2, bleed=0), 0.02, swell=0.075, baseline=True, dome=0)
    e = turned(group([face, back]), -10, 0, 10)
    e.location = (-0.38, 0, -0.5)


def stop():
    reset(208, 48)
    turned(group([slab(1.6, 1.6, 0.42, 0.36, material(CORAL, 0.25, coat=0.8), 0.16)]), -7, 0, 14)


def speaker(on):
    reset(208, 48)
    white = material(PEARL, 0.3, coat=0.7, bleed=0.1)
    body = balloon(icon_path, 0xF0298, 1.2, 0.24, white, swell=0.035)
    body.location.x = -0.42
    if on:
        side = sound(0.02, white)
    else:
        side = [balloon(icon_path, 0xF647, 0.62, 0.13, material(CORAL, 0.25, coat=0.8), swell=0.05)]
        side[0].location.x = 0.56
    turned(group([body, *side]), -7, 0, 14)


def alert():
    reset(208, 48)
    disc = lathe([(0, -0.13), (0.78, -0.13)] + arc(0.80, 0, 0.13, -90, 90, 12) + [(0, 0.13)], material(CORAL, 0.25, coat=0.8))
    bar = slab(0.2, 0.62, 0.22, 0.095, material(PEARL, 0.24), 0.08, -0.16)
    bar.location.z = 0.18
    dot = solid("ball", material(PEARL, 0.24))
    dot.scale = (0.155,) * 3
    dot.location = (0, -0.16, -0.36)
    turned(group([disc, bar, dot]), -7, 0, 20)


COINS = {"coin_teal": (TEAL, 24), "coin_yellow": (YELLOW, 24)}
SWAY = 17
SOLIDS = {"cube": ("cube", TEAL), "gem": ("gem", YELLOW), "ring": ("ring", PEARL), "bead": ("ball", CORAL)}

jobs = {
    "phone_teal": lambda: device("phone", TEAL, LIT_TEAL, 1),
    "laptop_teal": lambda: device("laptop", TEAL, LIT_TEAL, 1),
    "phone_yellow": lambda: device("phone", YELLOW, LIT_YELLOW, -1),
    "laptop_yellow": lambda: device("laptop", YELLOW, LIT_YELLOW, -1),
    "check": check,
    "stop": stop,
    "speaker": lambda: speaker(True),
    "muted": lambda: speaker(False),
    "alert": alert,
}
for name, code in GLYPHS.items():
    jobs[name] = lambda code=code: icon(code)
WEAR = 8


def simple(make, x=0, y=0, z=0, res=160):
    def run():
        reset(res, 32)
        turned(make(), x, y, z)
    return run


jobs["fx_star"] = simple(lambda: star(12, 0.52, material(YELLOW), seed=4), res=260)
jobs["fx_flash"] = simple(lambda: star(9, 0.46, material(PEARL, 0.4, glow=0.25), seed=9), res=220)
jobs["fx_spark"] = simple(lambda: star(4, 0.26, material(YELLOW, glow=0.15), 0.3), 0, 0, 0, 120)
jobs["fx_note_teal"] = simple(lambda: group([note(material(TEAL))]), -6, 0, 22)
jobs["fx_note_yellow"] = simple(lambda: group([note(material(YELLOW))]), -6, 0, -22)
jobs["fx_bolt"] = simple(lambda: group([balloon(icon_path, 0xF5CA, 1.8, 0.24, material(YELLOW))]), -6, 0, 20)
jobs["fx_knob"] = simple(lambda: solid("ball", material(PEARL, 0.2, coat=0.8, bleed=0.05)))
for ch in sorted(set("SNAP!POP!PLAY!LISTEN!BOOM!SHH...ZOOM!CLICK!WHOOSH!BYE!TADA!HEY!COPIED!NOPE!POOF!")):
    jobs[f"l_{ord(ch)}"] = lambda ch=ch: letter(ch)

for name, make in jobs.items():
    if not wanted or name in wanted:
        make()
        shoot(f"{out}/{name}.png")

for name, (kind, colour) in SOLIDS.items():
    if not wanted or name in wanted:
        reset(88, 32)
        o = solid(kind, material(colour))
        for f in range(12):
            turn = f / 12 * math.tau
            o.rotation_euler = (0.5 + turn, 0.5, turn)
            shoot(f"{out}/fx_{name}_{f:02d}.png")

for i in range(4):
    if not wanted or "clouds" in wanted:
        for f in range(WEAR):
            reset(132, 24)
            cloud(i + 3, f / (WEAR - 1))
            shoot(f"{out}/fx_cloud{i}_{f:02d}.png")

for name, (colour, frames) in COINS.items():
    if not wanted or name in wanted:
        reset(256, 40, 2.35)
        e = coin(colour, INK if colour == YELLOW else PEARL)
        group([e], (-9, 0, 0))
        for f in range(frames):
            turned(e, 0, 0, 360 * f / frames)
            shoot(f"{out}/{name}_{f:02d}.png")

for name in ("hero_play", "hero_listen"):
    if not wanted or name in wanted:
        reset(384, 48, 2.45)
        e = coin(DEEP) if name == "hero_play" else headphones()
        group([e], (6 if name == "hero_listen" else -10, 0, 0))
        for f in range(SWAY):
            turned(e, 0, 0, -36 + 72 * f / (SWAY - 1))
            shoot(f"{out}/{name}_{f:02d}.png")
