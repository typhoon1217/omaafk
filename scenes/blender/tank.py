"""Takes one photograph-like picture of the tank apart into the layers the betta swims between.

  python3 scenes/blender/tank.py SCENE.png FERN_BLUE.png LANTERN_GREEN.png OUT_DIR

SCENE is the whole tank; FERN_BLUE and LANTERN_GREEN are the same picture with all but the fern
or the lantern keyed out, and give only their outlines (and what the bushes hide of the
lantern). Every layer keeps its place, so laid over each other they are the scene again.
Writes tank.png (the scene, filled in behind what moves), fern, lantern, bamboo, bushes (RGBA)
and aux.png (G: sand that takes the light, B: feathery plants that stir). Then run pack.sh.
"""
import sys
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SCENE, FERN, LANTERN, OUT = sys.argv[1:5]
CROP = (0, 0, 2522, 1419)  # 16:9 out of 2688x1512
SIZE = (2048, 1152)


def load(f):
    return np.asarray(Image.open(f).convert("RGB"), np.float32) / 255


def blur(a, r):
    im = Image.fromarray((np.clip(a, 0, 1) * 255).astype(np.uint8))
    return np.asarray(im.filter(ImageFilter.GaussianBlur(r)), np.float32) / 255


def grow(a, r):
    im = Image.fromarray((np.clip(a, 0, 1) * 255).astype(np.uint8))
    return np.asarray(im.filter(ImageFilter.MaxFilter(2 * r + 1)), np.float32) / 255


def ramp(x, a, b):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def fill(rgb, hole):
    """Fills the hole from its surroundings, coarse to fine."""
    w = 1 - hole[..., None]
    levels = [(rgb * w, w)]
    while min(levels[-1][0].shape[:2]) > 4:
        c, k = levels[-1]
        h, v = c.shape[0] // 2 * 2, c.shape[1] // 2 * 2
        half = lambda x: (x[0:h:2, 0:v:2] + x[1:h:2, 0:v:2] + x[0:h:2, 1:v:2] + x[1:h:2, 1:v:2]) / 4
        levels.append((half(c), half(k)))
    c, k = levels[-1]
    out = c / np.maximum(k, 1e-4)
    for c, k in reversed(levels[:-1]):
        size = (c.shape[1], c.shape[0])
        up = np.stack([np.asarray(Image.fromarray(out[..., i]).resize(size, Image.BILINEAR)) for i in range(3)], -1)
        k1 = np.clip(k, 0, 1)
        out = c + up * (1 - k1)
    return out


scene, fern, lantern = load(SCENE), load(FERN), load(LANTERN)
H, W = scene.shape[:2]
yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)

fern_a = 1 - ramp(fern[..., 2] - np.maximum(fern[..., 0], fern[..., 1]), 0.05, 0.45)
lantern_a = 1 - ramp(lantern[..., 1] - np.maximum(lantern[..., 0], lantern[..., 2]), 0.05, 0.40)
for a in (fern_a, lantern_a):  # not the mark in the corner
    a[(yy > 1330) & (xx > 2480)] = 0
lantern_a *= ramp(yy, 232, 262)  # its top is up among the reflections, and stays there

# the bushes: the greenest things low in front
green = scene[..., 1] - np.maximum(scene[..., 0], scene[..., 2])
where = np.zeros((H, W), np.float32)
where[1000:1320, 1232:1600] = 1
where[1000:1375, 1880:2400] = 1
leafy = ramp(green, 0.035, 0.10)
closed = 1 - grow(1 - grow(leafy, 3), 3)  # with the stems and shaded leaves between
bushes_a = np.maximum(leafy, closed * ramp(blur(leafy, 12), 0.25, 0.5)) * blur(where, 6)

# the near stalks, traced down both sides (y, left, right) and drawn to the nearest edge
STALKS = [
    [(124, 200, 316), (470, 270, 380), (850, 340, 448), (1150, 380, 476), (1335, 408, 496)],
    [(124, 410, 520), (450, 428, 537), (650, 464, 560), (990, 486, 583), (1250, 500, 602)],
    [(140, 2344, 2448), (330, 2334, 2440), (580, 2318, 2420), (810, 2280, 2386), (1040, 2270, 2366), (1180, 2262, 2350)],
    [(140, 2472, 2586), (330, 2462, 2580), (620, 2436, 2544), (950, 2404, 2512), (1290, 2394, 2484)],
]
grad = np.abs(np.diff(blur(scene.mean(-1), 2), axis=1, append=0))
stalks = Image.new("L", (W, H), 0)
for s in STALKS:
    ys = np.arange(s[0][0], s[-1][0])
    sides = []
    for k in (1, 2):
        guess = np.interp(ys, [p[0] for p in s], [p[k] for p in s])
        near = np.arange(-12, 13)
        cost = np.stack([grad[ys, np.clip((guess + d).astype(int), 0, W - 1)] - 0.0006 * abs(d) for d in near])
        off = near[cost.argmax(0)].astype(np.float32)
        off = np.array([np.median(off[max(0, i - 35):i + 36]) for i in range(len(off))])
        sides.append(guess + np.convolve(np.pad(off, 15, mode="edge"), np.ones(31) / 31, "valid"))
    left, right = sides
    ImageDraw.Draw(stalks).polygon(
        [(float(x) + 1.5, float(y)) for x, y in zip(left, ys)] + [(float(x) - 1.5, float(y)) for x, y in zip(right[::-1], ys[::-1])], fill=255)
bamboo_a = blur(np.asarray(stalks, np.float32) / 255, 1.0) * (1 - fern_a) * (1 - bushes_a)

# what the bushes hide of the lantern comes from its own picture
under = grow(bushes_a, 5)[..., None]
lantern_rgb = scene * (1 - under) + lantern * under
base = scene * (1 - lantern_a[..., None] * under) + lantern * lantern_a[..., None] * under
hole = np.maximum(grow(fern_a, 2), grow(bushes_a, 2) * (1 - lantern_a)) * (1 - np.clip(bamboo_a * 2, 0, 1))
base = fill(base, np.clip(hole * 1.5, 0, 1))

sand = ramp(scene.min(-1), 0.42, 0.62) * ramp(yy, 1010, 1120) * (1 - ramp(yy, 1370, 1400))
sand = np.maximum(blur(sand, 5), blur(np.clip(hole, 0, 1) * (yy > 1150), 5))
sand *= (1 - blur(lantern_a, 3)) * (1 - bamboo_a)
stir = np.zeros((H, W), np.float32)
stir[680:1180, 0:350] = 1
stir[340:900, 2590:] = 1
stir = blur(stir, 45) * (1 - blur(grow(np.asarray(stalks, np.float32) / 255, 8), 6))


def save(name, a):
    im = Image.fromarray((np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)).crop(CROP)
    if a.shape[-1] == 4:  # shrunk with its colour weighted by alpha, and the colour bled outward
        p = np.asarray(im, np.float32) / 255
        rgb = fill(p[..., :3], 1 - (p[..., 3] > 0.6))
        im = Image.merge("RGBA", (*Image.fromarray((np.clip(rgb, 0, 1) * 255).astype(np.uint8)).split(), im.getchannel("A")))
        c = im.convert("RGB").resize(SIZE, Image.LANCZOS)
        im = Image.merge("RGBA", (*c.split(), im.getchannel("A").resize(SIZE, Image.LANCZOS)))
    else:
        im = im.resize(SIZE, Image.LANCZOS)
    im.save(f"{OUT}/{name}.png")


rgba = lambda c, a: np.dstack([c, a])
save("tank", base)
save("fern", rgba(scene, fern_a))
save("lantern", rgba(lantern_rgb, lantern_a))
save("bamboo", rgba(scene, bamboo_a))
save("bushes", rgba(scene, bushes_a))
save("aux", np.dstack([np.zeros_like(sand), sand, stir]))
