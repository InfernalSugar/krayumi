"""Build the native app's start-up screen data (apps/native/assets/loader/) from the approved
loading-screen art (the knight picture, its line art and the ordered pen strokes `a.json`,
made by krayumi-loader-art's trace.py).

    python tools/loader/build.py <art dir>

Writes:
  knight.webp  the painted picture, W x H
  map.png      R = the line art's ink (0-255)
               G = when each line pixel is drawn, as a fraction of the sketch (0-254; 255 never)
               B = when the colour wash reaches each pixel, as a fraction of the wash (0-255)
The app mixes these each frame (apps/native/src/shell/splash.rs), so the animation costs no
vector drawing at start-up.
"""
import json, sys
from pathlib import Path

import cv2
import numpy as np
from PIL import Image
from scipy import ndimage

W, H = 600, 900
art = Path(sys.argv[1])
out = Path(__file__).resolve().parents[2] / "apps/native/assets/loader"
out.mkdir(parents=True, exist_ok=True)

knight = Image.open(art / "knight_a.webp").convert("RGB")
k = knight.width / W
knight.resize((W, H), Image.LANCZOS).save(out / "knight.webp", quality=88, method=6)

line = Image.open(art / "lineart.webp").convert("RGBA").resize((W, H), Image.LANCZOS)
la = np.asarray(line).astype(np.float32)
# ink = how dark the line is where it's opaque
lum = la[..., :3].mean(axis=2) / 255.0
ink = (la[..., 3] / 255.0) * (1.0 - lum)
ink = np.clip(ink * 1.6, 0, 1)

# the pen's order: each stroke's points, timed by length along the whole drawing
data = json.load(open(art / "a.json"))
strokes = [np.array(s["p"], np.float32) / k for s in data["strokes"]]
lens = [float(np.sum(np.linalg.norm(np.diff(s, axis=0), axis=1))) if len(s) > 1 else 0.0 for s in strokes]
total = sum(lens) or 1.0
tmap = np.full((H, W), np.inf, np.float32)
acc = 0.0
for s, L in zip(strokes, lens):
    seg = np.linalg.norm(np.diff(s, axis=0), axis=1) if len(s) > 1 else np.zeros(0)
    cum = np.concatenate([[0.0], np.cumsum(seg)])
    for i in range(max(len(s) - 1, 1)):
        a = s[i]
        b = s[min(i + 1, len(s) - 1)]
        t = (acc + cum[min(i + 1, len(cum) - 1)]) / total
        m = np.zeros((H, W), np.uint8)
        cv2.line(m, tuple(int(v) for v in a), tuple(int(v) for v in b), 1, 5)
        tmap[m > 0] = np.minimum(tmap[m > 0], t)
    acc += L
# line pixels the strokes missed take the time of the nearest stroke
covered = np.isfinite(tmap)
_, (iy, ix) = ndimage.distance_transform_edt(~covered, return_indices=True)
near = tmap[iy, ix]
g = np.where(ink > 0.03, np.clip(near * 254, 0, 254), 255).astype(np.uint8)

# the wash: eight bands from her head down, each swept across in turn (alternate ways)
ys = np.linspace(90, 1470, 8) / k
band = np.clip(np.searchsorted(ys, np.arange(H), side="right") - 1, 0, len(ys) - 1)
x = np.arange(W) / (W - 1)
wash = np.zeros((H, W), np.float32)
for y in range(H):
    b = band[y]
    f = x if b % 2 == 0 else 1 - x
    wash[y] = (b + f) / len(ys)
wash = ndimage.gaussian_filter(wash, 14)
wash = (wash - wash.min()) / (wash.max() - wash.min())
bch = np.clip(wash * 255, 0, 255).astype(np.uint8)

rgba = np.dstack([np.clip(ink * 255, 0, 255).astype(np.uint8), g, bch, np.full((H, W), 255, np.uint8)])
Image.fromarray(rgba, "RGBA").save(out / "map.png", optimize=True)
print("wrote", out, "strokes", len(strokes))
