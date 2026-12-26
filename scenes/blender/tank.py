"""Plants the aquarium (build-time tool): python3 tank.py PICTURES_DIR OUT_DIR

Each plant is a picture of its own (see src/wl/aquarium/CREDITS.md). They are cut out and set at
different depths, one 2048x1152 see-through layer a depth, which the shader sways one by one:

  layer_0 far, out of focus    layer_1 back row         layer_2 middle clumps
  layer_3 driftwood            layer_4 front clumps     layer_5 carpet
  layer_6 floating plants      layer_7 leaves against the lens, out of focus
  water.png  the empty tank    aux.png  R = the driftwood's leaves, which sway though it doesn't
"""

import os
import sys

import numpy as np
from PIL import Image, ImageFilter

from cut import cut

W, H = 2048, 1152
SRC, OUT = sys.argv[1:3]
cache = {}


def picture(name, box=(0, 0, 1, 1)):
    """the cut-out, premultiplied, trimmed to what is there within box (fractions)"""
    if (name, box) not in cache:
        im = Image.open(os.path.join(SRC, name + ".png"))
        w, h = im.size
        x = cut(im.crop((int(box[0] * w), int(box[1] * h), int(box[2] * w), int(box[3] * h))), 1.0, True)
        if name not in ("front", "plants1"):
            x[int(h * 0.8) :, int(w * 0.88) - int(box[0] * w) :] = 0  # the corner, outside the subject
        x[..., :3] *= x[..., 3:]
        ys, xs = np.nonzero(x[..., 3] > 0.3)
        cache[name, box] = x[ys.min() : ys.max() + 1, xs.min() : xs.max() + 1]
    return cache[name, box]


def channels(x, fn):
    return np.dstack([np.asarray(fn(Image.fromarray(x[..., k].astype(np.float32), "F"))) for k in range(x.shape[2])])


def put(layer, x, cx, base, height, flip=False, light=1.0, width=None):
    """sets x on layer: its middle at cx, its foot at base (fractions, y up), so tall"""
    h = int(height * H)
    w = int(width * W) if width else int(x.shape[1] * h / x.shape[0])
    x = channels(x, lambda im: im.resize((w, h), Image.LANCZOS))
    if flip:
        x = x[:, ::-1]
    x = np.clip(x, 0, 1) * np.array([light, light, light, 1])
    x0, y0 = int(cx * W - w / 2), int((1 - base) * H - h)
    a0, b0, a1, b1 = max(x0, 0), max(y0, 0), min(x0 + w, W), min(y0 + h, H)
    part = x[b0 - y0 : b1 - y0, a0 - x0 : a1 - x0]
    layer[b0:b1, a0:a1] = part + layer[b0:b1, a0:a1] * (1 - part[..., 3:])


def blur8(a, r):
    return np.asarray(Image.fromarray((a * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(r)), dtype=np.float32) / 255


def soft(x, r):
    return np.dstack([blur8(np.clip(x[..., k], 0, 1), r) for k in range(4)])


layers = [np.zeros((H, W, 4), dtype=np.float32) for _ in range(8)]
far, back, middle, wood, front, carpet, floating, lens = layers

put(far, picture("plants1"), 0.5, 0.06, 0.60, flip=True, width=1.12)
layers[0] = far = soft(far, 5)

put(back, picture("vallis"), 0.155, 0.10, 0.70)
put(back, picture("cabomba"), 0.045, 0.10, 0.60)
put(back, picture("ludwigia"), 0.29, 0.12, 0.44)
put(back, picture("cabomba"), 0.70, 0.12, 0.42, flip=True)
put(back, picture("vallis"), 0.83, 0.10, 0.66, flip=True)
put(back, picture("ludwigia"), 0.955, 0.10, 0.62, flip=True)
layers[1] = back = soft(back, 0.9)

put(middle, picture("sword"), 0.93, 0.08, 0.50)
put(middle, picture("plants0"), 0.02, 0.06, 0.755)
put(middle, picture("fern"), 0.735, 0.12, 0.27)

put(wood, picture("wood"), 0.345, 0.10, 0.56)

put(front, picture("crypt"), 0.60, 0.11, 0.21)
put(front, picture("fern"), 0.12, 0.08, 0.30, flip=True)
put(front, picture("crypt"), 0.86, 0.06, 0.28, flip=True)

put(carpet, picture("front", (0.04, 0, 0.945, 1)), 0.5, -0.06, 0.33, width=1.02)

put(floating, picture("float"), 0.21, 0.70, 0.27)
put(floating, picture("float"), 0.86, 0.76, 0.21, flip=True)

put(lens, picture("vallis"), -0.015, -0.25, 0.95, light=0.55)
put(lens, picture("crypt"), 1.02, -0.22, 0.46, light=0.5)
layers[7] = soft(lens, 13)

os.makedirs(OUT, exist_ok=True)
for i, x in enumerate(layers):
    a = x[..., 3:]
    straight = np.dstack([x[..., :3] / np.maximum(a, 1e-3), a])
    Image.fromarray((np.clip(straight, 0, 1) * 255 + 0.5).astype(np.uint8), "RGBA").save(os.path.join(OUT, f"layer_{i}.png"))

Image.open(os.path.join(SRC, "water.png")).convert("RGB").resize((W, H), Image.LANCZOS).save(os.path.join(OUT, "water.png"))
green = np.clip((wood[..., 1] - np.maximum(wood[..., 0], wood[..., 2]) - 0.05) * 6, 0, 1)
leaves = np.clip(blur8(green, 14) * 1.6, 0, 1)
aux = np.dstack([leaves, np.zeros_like(leaves), np.zeros_like(leaves)])
Image.fromarray((aux * 255).astype(np.uint8)).resize((512, 288), Image.LANCZOS).save(os.path.join(OUT, "aux.png"))
