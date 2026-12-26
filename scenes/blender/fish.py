"""Cuts the betta out for the aquarium.

    python3 scenes/blender/fish.py CLEAR.png AGED.png OUT.png

CLEAR is the betta with a transparent background. AGED is the same picture on blue, repainted:
no breast fin, and silver on the scales toward the tail. The colours come from AGED, the outline
(and the colours right at it, free of blue) from CLEAR. The tail's outer rays are faded to cream.
"""

import sys

import numpy as np
from PIL import Image, ImageFilter

clear, aged, out = sys.argv[1:4]
a = np.asarray(Image.open(clear).convert("RGBA")).astype(np.float32) / 255
c = np.asarray(Image.open(aged).convert("RGB")).astype(np.float32) / 255
alpha = a[..., 3].copy()
alpha[1500:, 2050:] = 0  # the generator's mark, away from the fish
h, w = alpha.shape
y, x = np.mgrid[0:h, 0:w].astype(np.float32)


def step(e0, e1, v):
    t = np.clip((v - e0) / (e1 - e0), 0, 1)
    return t * t * (3 - 2 * t)


# well inside the outline?
solid = Image.fromarray(((alpha > 0.98) * 255).astype(np.uint8))
inner = solid.filter(ImageFilter.MinFilter(9)).filter(ImageFilter.GaussianBlur(2))
k = np.asarray(inner).astype(np.float32)[..., None] / 255
rgb = a[..., :3] * (1 - k) + c * k

# the tail fin, short of the dorsal fin that lies over it
tail = step(30, -30, x - np.where(y < 700, 640 + (y - 370) * 0.44, 900))
far = np.hypot(x - 886, y - 820)
lum = rgb @ np.array([0.3, 0.59, 0.11], np.float32)
warm = step(0.12, 0.35, rgb[..., 0] - rgb[..., 2])
fade = (0.62 * tail * step(330, 600, far) * warm)[..., None]
cream = np.clip(lum[..., None] * 1.18, 0, 1) * np.array([1.0, 0.955, 0.84], np.float32)
rgb = rgb * (1 - fade) + cream * fade

rgb[alpha == 0] = 0
res = np.dstack([rgb, alpha])
Image.fromarray((np.clip(res, 0, 1) * 255 + 0.5).astype(np.uint8), "RGBA").save(out)
