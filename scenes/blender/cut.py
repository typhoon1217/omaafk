"""Lifts a picture off its pure blue backdrop (build-time tool): python3 cut.py IN.png OUT.png

The aquarium's pictures were made on a flat #0000FF, so what shows of it through clear fins and
between leaves can be worked out and taken away, leaving them as see-through as they were.
"""

import sys

import numpy as np
from PIL import Image


def cut(im, blue=1.06, leafy=False):
    """RGBA floats of a picture made on blue; `blue` is how blue the subject may be, `leafy`
    that its reds are plant reds, not purples"""
    c = np.asarray(im.convert("RGB"), dtype=np.float32) / 255
    top = np.maximum(c[..., 0], c[..., 1])
    # nothing in the subject is bluer than it is red or green: the excess is backdrop
    a = 1 - np.clip((c[..., 2] - top * blue - 0.02) / 0.93, 0, 1)
    a = np.clip((a - 0.05) / 0.93, 0, 1)
    f = c.copy()
    f[..., 2] -= 1 - a
    f = np.clip(f / np.maximum(a[..., None], 0.08), 0, 1)
    f[..., 2] = np.minimum(f[..., 2], np.maximum(f[..., 0], f[..., 1]) * blue)
    thin = a < 0.85  # what is left of the blue shows most where the subject is thin
    f[..., 2] = np.where(thin, np.minimum(f[..., 2], (f[..., 0] + f[..., 1]) / 2), f[..., 2])
    if leafy:
        f[..., 2] = np.minimum(f[..., 2], np.minimum(0.3 * f[..., 0] + 0.72 * f[..., 1], np.maximum(f[..., 0], 0.5 * f[..., 1])))
    return np.dstack([f, a])


def save(x, path):
    Image.fromarray((np.clip(x, 0, 1) * 255 + 0.5).astype(np.uint8), "RGBA").save(path)


if __name__ == "__main__":
    out = cut(Image.open(sys.argv[1]))
    h, w = out.shape[:2]
    out[int(h * 0.9) :, int(w * 0.9) :] = 0  # the corner is outside the subject
    save(out, sys.argv[2])
