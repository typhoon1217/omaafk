"""Cuts the betta out of its photo (build-time tool): python3 betta_cut.py PHOTO.jpg OUT.png

The photo is "Betta Half Moon" by Lerdsuwa, CC BY-SA 3.0, from Wikimedia Commons (see
src/wl/aquarium/CREDITS.md). Its backdrop is plain blue, so what shows of it through the clear
fins can be worked out and taken away, leaving the fins as see-through as they were.
"""

import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

# the body and head, in the photo's pixels; always solid
BODY = [(1264, 468), (1225, 444), (1180, 424), (1110, 385), (1030, 355), (940, 336), (850, 330), (760, 333), (680, 345), (600, 365),
        (530, 388), (480, 408), (445, 440), (440, 480), (460, 520), (500, 545), (560, 572), (640, 590), (740, 602), (830, 610),
        (930, 612), (1040, 600), (1100, 590), (1135, 583), (1180, 555), (1220, 520), (1255, 488)]
# nothing outside this is fish (the glass on the right holds its reflection)
KEEP = [(1265, 466), (1250, 453), (1225, 441), (1180, 420), (1110, 381), (1000, 310), (780, 310), (640, 150), (400, 110), (270, 160), (150, 190), (40, 330), (25, 560),
        (90, 720), (220, 860), (250, 930), (320, 990), (420, 1030), (700, 990), (900, 900), (1060, 700), (1050, 610), (1112, 600), (1142, 584), (1183, 556), (1222, 522), (1257, 489)]


def poly(size, pts, blur):
    m = Image.new("L", size, 0)
    ImageDraw.Draw(m).polygon(pts, fill=255)
    return np.asarray(m.filter(ImageFilter.GaussianBlur(blur)), dtype=np.float32) / 255


def main(src, dst):
    im = Image.open(src).convert("RGB")
    # the photo is grainy; a light median keeps the fin rays and loses the speckle
    c = np.asarray(im.filter(ImageFilter.MedianFilter(3)), dtype=np.float32) / 255
    keep, body = poly(im.size, KEEP, 1.5), poly(im.size, BODY, 1.5)
    # the backdrop is stripes across: its colour row by row, from the open part at the left
    # and between the fins and the glass, blended by position
    left, right = np.median(c[:, 2:30], axis=1), np.median(c[:, 1080:1160], axis=1)
    fish = keep[:, 1080:1160].mean(axis=1) > 0.02
    ys = np.arange(len(right))
    for k in range(3):
        right[:, k] = np.interp(ys, ys[~fish], right[~fish, k])
    x = np.linspace(0, 1, c.shape[1])[None, :, None]
    bg = left[:, None] * (1 - x) + right[:, None] * x
    # blue beyond red is backdrop showing through; fins are white, cream or red, never blue
    blue = (c[..., 2] - c[..., 0]) / (bg[..., 2] - bg[..., 0])
    a = 1 - np.clip((blue - 0.10) / 0.60, 0, 1)
    a = np.maximum(a, body) * keep
    f = (c - (1 - a[..., None]) * bg) / np.maximum(a[..., None], 0.12)
    # what blue is left in the clear parts is spill
    f[..., 2] = np.minimum(f[..., 2], np.maximum(f[..., 0], f[..., 1]) * (1 + 0.25 * body))
    out = np.dstack([np.clip(f, 0, 1), a])
    Image.fromarray((out * 255 + 0.5).astype(np.uint8), "RGBA").save(dst)


if __name__ == "__main__":
    main(*sys.argv[1:3])
