"""Reach's app icon, drawn in Orbit's style as Moon's is: the same rounded
tile, Orbit's square dot print, and a shooting star where Orbit has its
planet and Moon its crescent. The tail is printed in dots, thinning up and
away; the head is a four-point glint with Orbit's soft bloom.

Writes apps/reach/assets/icon/reach-1024.png and apps/reach/assets/icon/reach.ico (16 to 256 px).

    python apps/reach/scripts/make-icon.py

Needs Pillow and NumPy.
"""

from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

OUT = Path(__file__).resolve().parent.parent / "assets" / "icon"
S = 2048  # drawn at twice the size, then reduced for clean edges
K = S / 1024  # 1024-pixel units to drawing pixels

# Reach's palette: Starlight, a pale silver for the brightest light, and a
# deep Starlight for the faint end of the tail.
STARLIGHT = np.array([0xA9, 0xB8, 0xFF], float)
SILVER = np.array([0xEE, 0xF1, 0xFF], float)
DEEP = np.array([0x3E, 0x47, 0x86], float)

BAYER = np.array(
    [
        [0, 32, 8, 40, 2, 34, 10, 42],
        [48, 16, 56, 24, 50, 18, 58, 26],
        [12, 44, 4, 36, 14, 46, 6, 38],
        [60, 28, 52, 20, 62, 30, 54, 22],
        [3, 35, 11, 43, 1, 33, 9, 41],
        [51, 19, 59, 27, 49, 17, 57, 25],
        [15, 47, 7, 39, 13, 45, 5, 37],
        [63, 31, 55, 23, 61, 29, 53, 21],
    ],
    float,
) / 64.0


def smooth(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3 - 2 * t)


def tile_mask(xx, yy):
    """Orbit's tile: a superellipse (n = 4) from 100 to 923 px, antialiased."""
    c, half = 511.5 * K, 412.0 * K
    nx, ny = np.abs(xx - c) / half, np.abs(yy - c) / half
    r = (nx**4 + ny**4) ** 0.25
    return np.clip((1.0 - r) * half / 1.5, 0.0, 1.0)


def streak(px, py, head, tail):
    """The tail's light at (px, py): widest and brightest at the head."""
    (hx, hy), (tx, ty) = head, tail
    vx, vy = tx - hx, ty - hy
    length = np.hypot(vx, vy)
    ux, uy = vx / length, vy / length
    rx, ry = px - hx, py - hy
    s = (rx * ux + ry * uy) / length  # 0 at the head, 1 at the tail's end
    d = np.abs(rx * uy - ry * ux)
    width = (10 + 105 * np.clip(1 - s, 0, 1) ** 2.2) * K
    body = np.exp(-((d / width) ** 2)) * np.clip(1 - s, 0, 1) ** 1.3
    return np.where((s > -0.02) & (s < 1.0), body, 0.0)


# Windows shows .ico files edge to edge, so the tile fills them as it fills
# Orbit's: about 94% of the frame (8 px of margin at 256), not the 80% of
# the 1024 master, which looked a size smaller beside Orbit on the desktop.
ICO_CROP = (72, 72, 951, 951)


def save_ico(icon, path):
    framed = icon.crop(ICO_CROP)
    sizes = [16, 24, 32, 48, 64, 128, 256]
    framed.save(path, sizes=[(s, s) for s in sizes])


def main():
    yy, xx = np.mgrid[0:S, 0:S].astype(float)
    tile = tile_mask(xx, yy)

    # Tile: Orbit's soft dark gradient, a touch cooler, with a faint top light.
    t = (yy / S - 0.1) / 0.8
    top, bottom = np.array([27, 28, 34], float), np.array([10, 11, 16], float)
    rgb = top[None, None] * (1 - t[..., None]) + bottom[None, None] * t[..., None]
    rgb += 6 * np.exp(-(((yy - 140 * K) / (140 * K)) ** 2))[..., None]

    head = (640 * K, 640 * K)
    tail = (40 * K, 60 * K)

    # Dots: Orbit's square print, on its fine 7.5 px grid (in 1024 units),
    # each dot all on or all off from the light at its centre.
    pitch, dot = 7.5 * K, 5.6 * K
    gx, gy = np.floor(xx / pitch), np.floor(yy / pitch)
    cxs, cys = (gx + 0.5) * pitch, (gy + 0.5) * pitch
    inside_dot = (np.abs(xx - cxs) < dot / 2) & (np.abs(yy - cys) < dot / 2)
    cell = streak(cxs, cys, head, tail)
    halo = np.exp(-np.hypot(cxs - head[0], cys - head[1]) / (55 * K)) * 0.8
    cell = np.maximum(cell, halo)
    th = BAYER[(gy % 8).astype(int), (gx % 8).astype(int)]
    on = inside_dot & (cell > th * 0.92 + 0.04)
    tone = np.clip(cell, 0, 1)[..., None]
    dot_col = DEEP * (1 - tone) + (STARLIGHT * 0.6 + SILVER * 0.4) * tone
    dot_col = np.where(tone > 0.8, dot_col * 0.55 + SILVER * 0.45, dot_col)
    rgb = np.where(on[..., None], dot_col, rgb)

    # A few faint stars in the open sky, away from the streak.
    rng = np.random.default_rng(7)
    for _ in range(9):
        sx, sy = rng.uniform(170, 860) * K, rng.uniform(170, 860) * K
        if streak(np.array(sx), np.array(sy), head, tail) > 0.02:
            continue
        if np.hypot(sx - head[0], sy - head[1]) < 220 * K:
            continue
        cxp = (np.floor(sx / pitch) + 0.5) * pitch
        cyp = (np.floor(sy / pitch) + 0.5) * pitch
        star = (np.abs(xx - cxp) < dot / 2) & (np.abs(yy - cyp) < dot / 2)
        rgb = np.where(star[..., None], STARLIGHT * 0.55, rgb)

    # The head: a four-point glint, long thin spikes on a bright core, with
    # Orbit's soft bloom.
    dx, dy = (xx - head[0]) / K, (yy - head[1]) / K
    spikes = np.exp(-np.abs(dx) / 3.2) * np.exp(-np.abs(dy) / 52) + np.exp(
        -np.abs(dy) / 3.2
    ) * np.exp(-np.abs(dx) / 52)
    r = np.hypot(dx, dy)
    core = np.exp(-((r / 14.0) ** 2))
    bloom = np.exp(-((r / 60.0) ** 2)) * 0.6
    light = np.clip(spikes + core, 0, 1)
    rgb = rgb * (1 - light[..., None]) + SILVER * light[..., None]
    rgb += (bloom * 200)[..., None] * (STARLIGHT / 255)[None, None]

    rgb = np.clip(rgb, 0, 255)
    alpha = tile * 255

    # Orbit's soft shadow just outside the tile.
    shadow = Image.fromarray((tile * 255).astype(np.uint8)).filter(
        ImageFilter.GaussianBlur(18 * K)
    )
    sh = np.array(shadow, float) / 255 * 70
    out_a = np.maximum(alpha, sh)
    out_rgb = np.where(alpha[..., None] > 0, rgb, 0)

    img = np.dstack([out_rgb, out_a]).astype(np.uint8)
    big = Image.fromarray(img, "RGBA")
    icon = big.resize((1024, 1024), Image.LANCZOS)
    icon.save(OUT / "reach-1024.png")
    save_ico(icon, OUT / "reach.ico")
    print(f"wrote {OUT / 'reach-1024.png'} and {OUT / 'reach.ico'}")


if __name__ == "__main__":
    main()
