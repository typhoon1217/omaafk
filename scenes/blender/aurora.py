"""Cuts the aurora's landscape out of its magenta sky, and lets the sky through where the water mirrors it.

  python3 scenes/blender/aurora.py fjord.png land.png     # needs numpy and Pillow
  magick land.png -quality 90 -define webp:method=6 -define webp:exact=true src/wl/aurora/land.webp

Alpha is how much of the picture there is over the sky. Rows are given as parts of the picture's height.
"""
import sys
import numpy as np
from PIL import Image

TOP, SHORE, BOTTOM = 0.200, 0.6225, 0.866  # scene.wgsl's LAND_* follow from these
im = Image.open(sys.argv[1]).convert("RGB")
a = np.asarray(im, np.float32) / 255
H, W = a.shape[:2]
y = (np.arange(H) / H)[:, None]
r, g, b = a[..., 0], a[..., 1], a[..., 2]
magenta = np.maximum(np.minimum(r, b) - g, 0)
# the water gives back less of the sky than there is
full = np.where(y < SHORE, 0.80, 0.40)
sky = np.clip((magenta - 0.05) / (full - 0.05), 0, 1)
rgb = np.stack([r - magenta, g, b - magenta], -1)
# the veil of magenta on the water has left the mountains' reflection a little green
grey = rgb.mean(-1, keepdims=True)
rgb = np.where((magenta > 0.02)[..., None], grey + (rgb - grey) * 0.3, rgb)
# twigs and ridges against the sky are part sky: they take the colour of the land beside them
def blur(v, n):
    """The mean over 2n+1 pixels each way"""
    for axis in (0, 1):
        v = sum(np.roll(v, k, axis) for k in range(-n, n + 1)) / (2 * n + 1)
    return v


solid = ((sky < 0.02) & (magenta < 0.01)).astype(np.float32)
near = np.stack([blur(rgb[..., i].astype(np.float32) * solid, 3) for i in range(3)], -1) / np.maximum(blur(solid, 3), 1e-3)[..., None]
edge = (solid < 1) & (y < SHORE) & (blur(solid, 3) > 0.02)
rgb = np.where(edge[..., None], near, rgb)
out = np.dstack([rgb, 1 - sky])[round(TOP * H):round(BOTTOM * H)]
out = Image.fromarray((np.clip(out, 0, 1) * 255 + 0.5).astype(np.uint8))
out.resize((2560, round(2560 * out.height / out.width)), Image.LANCZOS).save(sys.argv[2])
print(out.size, "of", (W, H))
