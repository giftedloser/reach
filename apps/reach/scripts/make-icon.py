"""Reach's app icon: the falling star of its backdrop, bright at the head with its trail behind it.

Writes, in apps/reach/assets/icon/: reach-1024.png and reach.ico.

    python apps/reach/scripts/make-icon.py

The tile, the dot print and the sizes are the kit's (kit/scripts/app_icon.py).
Needs Pillow and NumPy.
"""

import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "kit" / "scripts"))
from app_icon import bell, fbm, glint, mix, smooth, stars, turn, write  # noqa: E402

OUT = Path(__file__).resolve().parents[1] / "assets" / "icon"

VIOLET, PALE = (126, 134, 226), (236, 239, 255)
HEAD = (0.30, 0.30)
STARS = stars(10, 4, lambda x, y: abs(x - y) < 0.42)


def art(x, y, small):
    dx, dy = x - HEAD[0], y - HEAD[1]
    # Along the trail (0 at the head, 1 at its far end) and across it.
    back, side = turn(-dx, -dy, -45)
    t = np.clip(back / 1.45, 0, 1)
    smoke = fbm(back * 3.2, side * 15 + 4, 11)
    wide = (0.22 if small else 0.20) * (1 - t) ** 0.75 + 0.012
    ahead = smooth(-0.02, 0.03, back)
    core = bell(side, wide * 0.42) * (1 - t) ** 0.62
    veil = 0.86 * bell(side, wide * 1.15) * (1 - t) ** 0.9
    trail = np.maximum(core, veil * (0.85 if small else 0.45 + 1.0 * smooth(0.3, 0.7, smoke)))
    d = np.hypot(dx, dy)
    halo = 0.80 * np.exp(-((d / (0.25 if small else 0.27)) ** 2) * 1.5)
    light = np.maximum(trail * ahead, halo)
    if not small:
        # Two fainter ones falling with it.
        for px, py, long in [(0.52, -0.38, 0.55), (-0.40, 0.46, 0.50)]:
            b, s = turn(-(x - px), -(y - py), -45)
            q = np.clip(b / long, 0, 1)
            light = np.maximum(light, 0.62 * bell(s, 0.012) * (1 - q) * (b > 0) * (b < long))
        for sx, sy, p in STARS:
            light = np.maximum(light, p * (np.hypot(x - sx, y - sy) < 0.010))
    hue = mix(VIOLET, PALE, np.clip(light * 1.2 - 0.35, 0, 1))
    top = glint(dx, dy, 0.50 if small else 0.52, 0.17 if small else 0.13)
    return light, hue, np.ones_like(x), top


if __name__ == "__main__":
    write(art, OUT, "reach")
