"""Draws an original night desktop in the loserlabs.dev Reach style (halftone comet over dithered
hills under Starlight blue) and docks each Reach screenshot on its right edge, the way Reach sits on
a real desktop.

Usage, from apps/reach: python scripts/make-desktop.py
It reads assets/screenshots/{panel,rail,settings,panel-blue,panel-light}.png and writes
assets/screenshots/desktop{,-rail,-settings,-blue,-light}.png. Needs numpy, scipy and Pillow.
Rerun it after scripts/screenshots.ps1 retakes the screenshots.
"""
import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import gaussian_filter

W, H = 1920, 1200          # one screen, at the panel screenshot's scale
rng = np.random.default_rng(7)

BG_TOP = np.array([7, 8, 20], float)
BG_LOW = np.array([16, 19, 54], float)       # the sky near the horizon
ACCENT = np.array([169, 184, 255], float)    # Starlight
INK = np.array([236, 237, 247], float)
LAND = np.array([5, 6, 13], float)

yy, xx = np.mgrid[0:H, 0:W].astype(float)

# Sky: a smooth gradient, ordered-dithered between its two ends so it reads as printed, not airbrushed.
BAYER8 = np.array([[0, 32, 8, 40, 2, 34, 10, 42], [48, 16, 56, 24, 50, 18, 58, 26], [12, 44, 4, 36, 14, 46, 6, 38],
                   [60, 28, 52, 20, 62, 30, 54, 22], [3, 35, 11, 43, 1, 33, 9, 41], [51, 19, 59, 27, 49, 17, 57, 25],
                   [15, 47, 7, 39, 13, 45, 5, 37], [63, 31, 55, 23, 61, 29, 53, 21]]) / 64.0
threshold = BAYER8[(yy.astype(int) // 2) % 8, (xx.astype(int) // 2) % 8]
t = np.clip((yy / H) ** 1.8 * 1.15, 0, 1)
steps = 14
level = t * steps
band = np.floor(level) + (level % 1 > threshold)
t_q = np.clip(band / steps, 0, 1)[..., None]
img = BG_TOP * (1 - t_q) + BG_LOW * t_q

# A faint glow along the horizon, also dithered.
glow = np.exp(-((yy - 1000) / 170) ** 2) * (0.5 + 0.5 * np.exp(-((xx - 700) / 800) ** 2))
glow_on = (glow * 0.55 > threshold)[..., None] * (glow[..., None] > 0.12)
img = img * (1 - 0.09 * glow_on) + ACCENT * 0.09 * glow_on


def halftone(intensity, cell=6.0, angle=45.0):
    """A rotated dot screen: each cell's dot area follows the mean intensity there. Anti-aliased."""
    a = np.deg2rad(angle)
    u = (xx * np.cos(a) + yy * np.sin(a)) / cell
    v = (-xx * np.sin(a) + yy * np.cos(a)) / cell
    du, dv = u - np.round(u), v - np.round(v)
    d = np.sqrt(du * du + dv * dv) * cell                       # distance to the cell centre, in px
    r = cell * 0.56 * np.sqrt(np.clip(intensity, 0, 1))         # radius for that intensity
    return np.clip(r - d + 0.5, 0, 1) * np.clip(r / 0.9, 0, 1)  # 1 inside the dot, soft 1px edge, none at zero


def strands(head, tail, count, spread_head, spread_tail, curve, width, seed):
    """Comet strands drawn as soft lines from the head out to the tail, fanning as they go."""
    r = np.random.default_rng(seed)
    S = 2                                                        # drawn at 2x, then reduced
    canvas = Image.new("F", (W * S, H * S), 0.0)
    draw = ImageDraw.Draw(canvas)
    hx, hy = head
    tx, ty = tail
    nx, ny = -(ty - hy), (tx - hx)
    n = np.hypot(nx, ny)
    nx, ny = nx / n, ny / n
    for k in range(count):
        off = (k / (count - 1) - 0.5) * 2 + r.normal(0, 0.08)
        bright = 0.55 + 0.45 * (1 - abs(off)) * r.uniform(0.7, 1.0)
        wob = r.uniform(-1, 1)
        pts = []
        for i in range(181):
            s = i / 180
            spread = spread_head + (spread_tail - spread_head) * s ** 0.85
            bend = curve * np.sin(np.pi * s) + wob * 10 * np.sin(3 * np.pi * s + k)
            x = hx + (tx - hx) * s + nx * (off * spread + bend)
            y = hy + (ty - hy) * s + ny * (off * spread + bend)
            pts.append((x * S, y * S, bright * (1 - s) ** 1.35))
        for (x0, y0, b0), (x1, y1, b1) in zip(pts, pts[1:]):
            draw.line([(x0, y0), (x1, y1)], fill=float((b0 + b1) / 2), width=int(width * S))
    a = gaussian_filter(np.asarray(canvas, np.float32), 3 * S)
    return a.reshape(H, S, W, S).mean(axis=(1, 3)).astype(float)


# The comet: head left of centre, tail sweeping up to the top-left corner, like the site's frame art.
head = (1030, 360)
comet = strands(head, (-160, -120), 15, 6, 230, 46, 3.0, 11)
comet += 0.55 * strands(head, (-120, -60), 9, 4, 150, 30, 1.6, 12)
coma = np.exp(-(((xx - head[0]) ** 2 + (yy - head[1]) ** 2) / (2 * 26 ** 2)))
comet = np.clip(comet * 1.15 + coma * 1.1, 0, 1)
dots = halftone(comet, cell=5.0)[..., None]
img = img * (1 - dots) + ACCENT * dots
nucleus = np.clip(1.6 - np.hypot(xx - head[0], yy - head[1]) / 7.0, 0, 1)[..., None]
img = img * (1 - nucleus) + INK * nucleus

# Stars: many faint single pixels, a few brighter ones with a small cross, none below the hills.
for _ in range(1500):
    x, y = int(rng.uniform(0, W)), int(rng.uniform(0, 1020))
    b = rng.uniform(0, 1) ** 3
    c = INK * (0.25 + 0.75 * b) + img[y, x] * (0.75 - 0.75 * b) * 0
    img[y, x] = img[y, x] * (1 - (0.35 + 0.65 * b)) + c * (0.35 + 0.65 * b)
    if b > 0.7:
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            if 0 <= x + dx < W and 0 <= y + dy < H:
                img[y + dy, x + dx] = img[y + dy, x + dx] * 0.55 + INK * 0.45 * b


def ridge(base, amp, seed, octaves=3):
    r = np.random.default_rng(seed)
    x = np.arange(W, dtype=float)
    h = np.zeros(W)
    for o in range(octaves):
        f = (o + 1) ** 1.6 / W * 1.3
        h += amp / (o + 1) ** 1.6 * np.sin(2 * np.pi * f * x + r.uniform(0, 6.28))
    return base - h


# Hills: a far range lit along its crest, a near range nearly black, both printed as halftone.
far = ridge(1035, 58, 3)
near = ridge(1110, 40, 8)
for crest, tone, light in ((far, 0.30, 0.55), (near, 0.10, 0.25)):
    below = yy >= crest[None, :]
    depth = np.clip((yy - crest[None, :]) / 140, 0, 1)
    img[below] = LAND * 0.6 + BG_LOW * 0.4 * (1 - tone) if tone > 0.2 else LAND
    rim = below * np.exp(-((yy - crest[None, :]) / 9) ** 2) * light
    fill = below * (tone * (1 - depth) * 0.6)
    d = halftone(np.maximum(rim, fill), cell=4.0, angle=30.0)[..., None]
    img = img * (1 - d * 0.85) + ACCENT * d * 0.85

img = np.clip(img, 0, 255).astype(np.uint8)
scene = Image.fromarray(img, "RGB")

# Reach docked on the right edge, as it sits on a desktop: a soft shadow and a hairline edge.
def dock(shot_path, out_path):
    shot = Image.open(shot_path).convert("RGB")
    if shot.height != H:
        shot = shot.resize((round(shot.width * H / shot.height), H), Image.LANCZOS)
    px = W - shot.width
    reach = np.clip((xx - (px - 60)) / 60, 0, 1) * (xx < px)
    shade = (reach ** 2.2 * 0.55)[..., None]
    out = Image.fromarray(np.clip(img.astype(float) * (1 - shade), 0, 255).astype(np.uint8), "RGB")
    out.paste(shot, (px, 0))
    ImageDraw.Draw(out).line([(px, 0), (px, H)], fill=(44, 47, 66), width=1)
    out.save(out_path, optimize=True)
    print(out_path, out.size)


SHOTS = "assets/screenshots"
for name, out in (("panel", "desktop"), ("rail", "desktop-rail"), ("settings", "desktop-settings"),
                  ("panel-blue", "desktop-blue"), ("panel-light", "desktop-light")):
    dock(f"{SHOTS}/{name}.png", f"{SHOTS}/{out}.png")
