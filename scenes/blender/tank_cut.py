"""Prepares the aquarium's backdrop from a photo (build-time tool): python3 tank_cut.py PHOTO.jpg OUT_DIR

The photo is "Forests Underwater" by Georg Pirrung, CC BY 3.0, from Wikimedia Commons (see
src/wl/aquarium/CREDITS.md). The small fish in it are painted out (the tank is the betta's), its
plants and sand are lifted off the water, which the shader draws itself:

  front.png  plants and sand, see-through where there is water, 2048x1152
  aux.png    R = where ripples of light fall, G = how much the water sways it (a quarter size)
"""

import os
import sys

import numpy as np
from PIL import Image, ImageFilter

TOP = 135  # rows of the photo above this (the tank's rim) are cropped; the rest is squeezed to 16:9
# fish in front of plants or the surface, patched over with what's beside them: box, offset
PATCH = [((210, 116, 254, 152), 60), ((1035, 45, 1115, 112), 95), ((1865, 85, 1912, 132), 60), ((1795, 110, 1845, 138), -70), ((1795, 450, 1890, 485), 100),
         ((1990, 455, 2025, 485), -45), ((1975, 645, 2030, 680), -65), ((1725, 668, 1805, 710), -85), ((85, 588, 135, 616), 55),
         ((1280, 835, 1335, 868), 60), ((1865, 272, 1905, 300), 45), ((1938, 218, 1968, 246), -34), ((1565, 1245, 1615, 1278), -60),
         ((1545, 1338, 1580, 1362), 45), ((1345, 1222, 1385, 1255), -48), ((1240, 1240, 1275, 1270), 44), ((1145, 905, 1185, 932), 45),
         ((175, 650, 220, 682), -52), ((55, 725, 88, 755), 40), ((470, 940, 505, 970), 42), ((1510, 520, 1530, 540), 25),
         ((332, 1274, 368, 1296), 60), ((388, 1262, 420, 1286), 70), ((470, 1274, 508, 1298), 60), ((608, 1264, 650, 1292), 70),
         ((678, 1282, 714, 1306), 60), ((340, 1345, 390, 1364), 160), ((690, 1345, 725, 1364), 60)]
# fish in open water that touch a plant or another fish, so small_parts misses them
OPEN = [(32, 336, 86, 372), (250, 382, 294, 424), (690, 434, 728, 458), (1366, 408, 1402, 430), (1548, 204, 1690, 292),
        (966, 1050, 994, 1080)]


def blur(a, r):
    return np.asarray(Image.fromarray((np.clip(a, 0, 1) * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(r)), dtype=np.float32) / 255


def grow(a, n):
    return np.asarray(Image.fromarray((a * 255).astype(np.uint8)).filter(ImageFilter.MaxFilter(n))) > 127


def small_parts(mask, most):
    """connected bits of mask that fit in a box `most` across: (y0, y1, x0, x1)"""
    seen = ~mask
    for y, x in zip(*np.nonzero(mask)):
        if seen[y, x]:
            continue
        seen[y, x] = True
        todo, box, n = [(y, x)], [y, y, x, x], 0
        while todo:
            b, a = todo.pop()
            n += 1
            box = [min(box[0], b), max(box[1], b), min(box[2], a), max(box[3], a)]
            for v, u in ((b + 1, a), (b - 1, a), (b, a + 1), (b, a - 1)):
                if 0 <= v < mask.shape[0] and 0 <= u < mask.shape[1] and not seen[v, u]:
                    seen[v, u] = True
                    todo.append((v, u))
        if box[1] - box[0] < most and box[3] - box[2] < most and n > 6:
            yield box


def main(src, out):
    c = np.asarray(Image.open(src).convert("RGB"), dtype=np.float32) / 255
    c = c.copy()
    h, w, _ = c.shape
    for (x0, y0, x1, y1), dx in PATCH:
        yy, xx = np.mgrid[y0:y1, x0:x1]
        ry, rx = (yy - (y0 + y1) / 2) / ((y1 - y0) / 2), (xx - (x0 + x1) / 2) / ((x1 - x0) / 2)
        k = np.clip((1 - np.maximum(abs(ry), abs(rx))) * 5, 0, 1)[..., None]
        c[y0:y1, x0:x1] = c[y0:y1, x0:x1] * (1 - k) + c[y0:y1, x0 + dx : x1 + dx] * k

    # open water is a smooth glow: its colour row by row, from the clear middle
    water = np.median(c[:, 880:1060], axis=1)
    pad = np.pad(water, ((12, 12), (0, 0)), mode="edge")
    pad[1240:] = pad[1240]  # below that the middle is sand
    water = np.stack([np.convolve(pad[:, k], np.ones(25) / 25, "valid") for k in range(3)], axis=1)

    # fish in open water: small things that stand out from their surroundings
    near = np.asarray(Image.fromarray((c * 255).astype(np.uint8)).resize((w // 4, h // 4)).filter(ImageFilter.MedianFilter(31)).resize((w, h)), dtype=np.float32) / 255
    odd = grow(np.abs(c - near).max(axis=2) > 0.045, 7)
    odd[:140] = False
    odd[1262:] = False
    known = [(y0, y1, x0, x1) for x0, y0, x1, y1 in OPEN]
    for y0, y1, x0, x1 in list(small_parts(odd, 95)) + known:
        listed = (y0, y1, x0, x1) in known
        y0, y1, x0, x1 = max(y0 - 4, 0), min(y1 + 5, h), max(x0 - 4, 0), min(x1 + 5, w)
        if not listed and np.abs(np.median(c[y0:y1, x0:x1], axis=(0, 1)) - water[(y0 + y1) // 2]).max() > 0.22:
            continue  # a leaf, not a fish in the open
        # the water's own colour for the row, shifted to meet what's to the left and right
        ty = (np.arange(y0, y1) - (y0 + y1 - 1) / 2) / ((y1 - y0) / 2)
        tx = np.linspace(0, 1, x1 - x0)
        dl = np.median(c[y0:y1, max(x0 - 6, 0) : x0 + 1] - water[y0:y1, None], axis=(0, 1))
        dr = np.median(c[y0:y1, x1 - 1 : x1 + 6] - water[y0:y1, None], axis=(0, 1))
        new = water[y0:y1, None] + dl * (1 - tx)[None, :, None] + dr * tx[None, :, None]
        k = np.clip((1 - np.maximum(abs(ty)[:, None], abs(2 * tx - 1)[None])) * 6, 0, 1)[..., None]
        c[y0:y1, x0:x1] = c[y0:y1, x0:x1] * (1 - k) + new * k

    # what differs from open water is plant (or wood)
    diff = np.abs(c - water[:, None]).max(axis=2)
    a = np.clip((diff - 0.10) / 0.22, 0, 1)
    a = a * a * (3 - 2 * a)
    solid = blur((a > 0.5).astype(np.float32), 9)
    a = np.maximum(a, np.clip((solid - 0.62) / 0.2, 0, 1))
    fade = np.clip((np.arange(h) - 150) / 60, 0, 1)[:, None]  # not the surface
    a = a * fade
    sand = np.clip((np.arange(h) - 1262) / 12, 0, 1)[:, None] * np.clip((c.min(axis=2) - 0.32) / 0.15, 0, 1)
    sand = blur(sand, 3) * (np.arange(w)[None] < 1000)
    # over the sand and its far edge only what is dark is plant
    x = np.arange(w)[None]
    low = np.clip((np.arange(h) - 1225) / 10, 0, 1)[:, None] * np.clip((x - 230) / 20, 0, 1) * np.clip((930 - x) / 30, 0, 1)
    a = a * (1 - low) + low * np.clip(np.maximum((0.30 - c.max(axis=2)) / 0.12, (c[..., 1] - c[..., 2] - 0.14) / 0.08), 0, 1)
    a[875:952, 466:526] = 0  # a leaf tip whose stalk is too thin to keep
    a = a * (1 - sand)

    # the sand fades into the water at its far edge
    haze = np.clip((np.arange(h) - 1262) / 75, 0, 1)[:, None]
    floor = sand * haze**0.7
    f = np.clip((c - (1 - a[..., None]) * water[:, None]) / np.maximum(a[..., None], 0.15), 0, 1)

    # plants keep the photo's light, their shadows opened a little; the sand loses its green cast
    leaf = 0.93 * f**0.92
    ground = np.clip(c.mean(axis=2, keepdims=True) * 0.55 + c * 0.45, 0, 1) ** 1.15 * np.array([0.92, 0.93, 0.84])
    alpha = np.clip(a + floor, 0, 1)
    k = (floor / np.maximum(alpha, 1e-3))[..., None]
    front = leaf * (1 - k) + ground * k

    plants = blur(blur((a > 0.3).astype(np.float32), 6), 6)
    up = np.clip(1.15 - np.arange(h) / h, 0.15, 1)[:, None]
    aux = np.dstack([np.clip(floor * 0.7 + 0.30 * a * c.max(axis=2), 0, 1), np.clip(plants * 1.3, 0, 1) * up, np.zeros((h, w))])

    os.makedirs(out, exist_ok=True)

    def save(name, x, size=(2048, 1152)):
        im = Image.fromarray((np.clip(x[TOP:], 0, 1) * 255 + 0.5).astype(np.uint8))
        im.resize(size, Image.LANCZOS).save(os.path.join(out, name))

    save("front.png", np.dstack([front, alpha]))
    save("aux.png", aux, (512, 288))


if __name__ == "__main__":
    main(*sys.argv[1:3])
