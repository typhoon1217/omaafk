"""Cuts the betta out of its pure green backdrop for the aquarium.

    python3 scenes/blender/fish.py PORTRAIT.png OUT.png

What green shines through the thin edges of the fins becomes transparency there.
"""

import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

# roughly the scaled body, inside src/wl/fish.rs' outline
BODY = [(2042, 734), (1960, 686), (1800, 616), (1600, 551), (1440, 534), (1345, 535), (1250, 550), (1110, 600), (900, 700), (865, 768),
        (900, 838), (1100, 870), (1400, 905), (1600, 940), (1690, 940), (1850, 899), (1970, 832), (2030, 768)]

c = np.asarray(Image.open(sys.argv[1]).convert("RGB")).astype(np.float32) / 255
r, g, b = c[..., 0], c[..., 1], c[..., 2]
# how much green there is beyond what the fish's own colours (black, orange, cream, blue) have
extra = np.clip(g - np.maximum(0.97 * r, b), 0, 1)
alpha = np.clip((1 - extra * 1.04 - 0.03) / 0.95, 0, 1)
alpha[1500:, 2050:] = 0  # the generator's mark, away from the fish
fish = c - (1 - alpha)[..., None] * np.array([0, 1, 0], np.float32)
fish = np.clip(fish / np.maximum(alpha, 0.05)[..., None], 0, 1)
# the membranes back from lemon to peach: the green in them was the backdrop's
r, b = fish[..., 0], fish[..., 2]
b = np.maximum(b, 0.40 * r)
fish[..., 1] = np.minimum(fish[..., 1], np.maximum(0.66 * r + 0.32 * b, fish[..., 2]))
fish[..., 2] = b
# the body is plain black: take out the blue flecks. Toward the tail age has greyed it a little
body = Image.new("L", alpha.shape[::-1])
ImageDraw.Draw(body).polygon(BODY, fill=255)
k = np.asarray(body.filter(ImageFilter.GaussianBlur(9))).astype(np.float32)[..., None] / 255
age = 0.85 + 0.95 * np.clip((1350 - np.arange(alpha.shape[1], dtype=np.float32)) / 420, 0, 1)[None, :, None]
grey = (fish @ np.array([0.3, 0.6, 0.1], np.float32))[..., None]
fish = fish * (1 - k) + (grey + (fish - grey) * 0.35) * age * k
fish[alpha == 0] = 0
res = np.dstack([fish, alpha])
Image.fromarray((res * 255 + 0.5).astype(np.uint8), "RGBA").save(sys.argv[2])
