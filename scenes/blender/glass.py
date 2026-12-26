"""Finishes the aquarium's picture. The side walls are glass, so the wall and the table behind
them show, not what is in the tank; the air pump hangs on the outside of the left one, its hose
goes over the rim, and its cord and the heater's go down behind the tank and the table.

  python3 scenes/blender/glass.py IN.png PUMP.png OUT.png     # needs numpy and Pillow

Measured on room_tank.png as it came (2688x1512).
"""
import sys
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

im = Image.open(sys.argv[1]).convert("RGB")
a = np.asarray(im, np.float32)
H, W = a.shape[:2]
xx = np.mgrid[0:H, 0:W][1]


def ramp(v, lo, hi):
    return np.clip((v - lo) / (hi - lo), 0, 1)


def mask(draw, soft):
    m = Image.new("L", (W, H), 0)
    draw(ImageDraw.Draw(m))
    return np.asarray(m.filter(ImageFilter.GaussianBlur(soft)), np.float32)[..., None] / 255


def path(points, soft=12):
    """A smooth line through these points"""
    p = np.float32(points)
    t = np.linspace(0, len(p) - 1, 200)
    k = np.arange(len(p))
    s = np.stack([np.interp(t, k, p[:, i]) for i in (0, 1)], -1)
    for _ in range(soft):
        s[1:-1] = (s[:-2] + 2 * s[1:-1] + s[2:]) / 4
    return [tuple(q) for q in s]


# each wall: over the water and under it; the picture just outside, stretched across, for what is
# behind; and the hose or cable that goes over the rim there, to be kept
walls = [
    ([(362, 164), (497, 233), (497, 273), (362, 273)], [(362, 286), (482, 345), (482, 1122), (372, 1312), (362, 1312)],
     2380 + (xx - 362) * 0.60, [(530, 275), (522, 253), (510, 230), (489, 216), (469, 218), (446, 230), (428, 250), (417, 272)], 13),
    ([(2344, 164), (2204, 234), (2204, 273), (2344, 273)], [(2343, 286), (2219, 345), (2219, 1122), (2338, 1296), (2343, 1296)],
     2380 + (2343 - xx) * 0.60, [(2148, 274), (2160, 245), (2176, 225), (2194, 220), (2212, 232), (2224, 253), (2234, 272)], 17),
]
rows = np.mgrid[0:H, 0:W][0]
for over, under, source, line, thick in walls:
    x = np.clip(source, 0, W - 2)
    i = x.astype(int)
    k = (x - i)[..., None]
    behind = (a[rows, i] * (1 - k) + a[rows, i + 1] * k) * np.float32([0.93, 0.955, 0.945])
    m = mask(lambda d: (d.polygon(over, fill=255), d.polygon(under, fill=255)), 1.6)
    if line:
        m = m * (1 - mask(lambda d: d.line(path(line), fill=255, width=thick, joint="curve"), 1.2))
    a = a * (1 - m) + behind * m

# the pump hangs on the outside of the left wall, under the end of that hose, and is seen
# through the glass: not where the water's surface is in front of it
pump = Image.open(sys.argv[2]).convert("RGB")
body = [(273, 222), (298, 222), (299, 246), (325, 252), (337, 262), (337, 522), (272, 523), (246, 518), (229, 505), (217, 474),
        (210, 430), (207, 380), (207, 325), (211, 285), (219, 262), (232, 252), (250, 248), (272, 247)]
K, AT = 0.95, (417, 268)  # its size there, and where its nozzle is
move = (1 / K, 0, 285 - AT[0] / K, 0, 1 / K, 222 - AT[1] / K)
pump = np.asarray(pump.transform((W, H), Image.AFFINE, move, Image.BICUBIC), np.float32)
body = [(AT[0] + (x - 285) * K, AT[1] + (y - 222) * K) for x, y in body]
seen = mask(lambda d: [d.polygon(q, fill=255) for w in walls[:1] for q in w[:2]], 1.2)
shade = mask(lambda d: d.polygon([(x - 6, y + 14) for x, y in body], fill=255), 12) * seen
a = a * (1 - 0.25 * shade)
m = mask(lambda d: d.polygon(body, fill=255), 0.9) * seen * 0.94
a = a * (1 - m) + pump * m

# a scratch on the back glass
m = mask(lambda d: d.line(path([(556, 352), (580, 400), (604, 460), (622, 565)]), fill=255, width=9), 2)
a = a * (1 - m) + np.roll(a, -16, 1) * m


def tube(a, points, r, base, light, strength):
    """A round cable along these points; strength(x, y) says how much of it shows"""
    line = np.float32(path(points, 160))
    x0, y0 = np.maximum(line.min(0) - r - 3, 0).astype(int)
    x1, y1 = (line.max(0) + r + 3).astype(int)
    y, x = np.mgrid[y0:y1, x0:x1].astype(np.float32)
    best, side = np.full(x.shape, 1e9, np.float32), np.zeros(x.shape, np.float32)
    for p, q in zip(line[:-1], line[1:]):
        d = q - p
        n = max(np.hypot(*d), 1e-3)
        k = np.clip(((x - p[0]) * d[0] + (y - p[1]) * d[1]) / (n * n), 0, 1)
        far = np.hypot(x - p[0] - k * d[0], y - p[1] - k * d[1])
        near = far < best
        best = np.where(near, far, best)
        side = np.where(near, ((x - p[0]) * d[1] - (y - p[1]) * d[0]) / n / r, side)
    cover = np.clip(r + 0.6 - best, 0, 1.2) / 1.2 * strength(x, y)
    shine = np.exp(-((side - 0.35) / 0.28) ** 2) + 0.35 * np.exp(-((side + 0.75) / 0.2) ** 2)
    colour = np.float32(base) + np.float32(light) * shine[..., None]
    out = a.copy()
    out[y0:y1, x0:x1] = a[y0:y1, x0:x1] * (1 - cover[..., None]) + colour * cover[..., None]
    return out


# the pump's cord, through the glass as well
a = tube(a, [(422, 552), (422, 572), (422, 592)], 9.5, (32, 31, 33), (34, 33, 33), lambda x, y: 0.92 * ramp(y, 552, 554) * (1 - 0.35 * (np.sin(y * 0.75) > 0.55)))
a = tube(a, [(422, 588), (423, 660), (429, 760), (420, 870), (416, 960), (424, 1060), (430, 1186)], 5.5, (28, 27, 29), (36, 34, 33),
         lambda x, y: 0.92 * ramp(y, 586, 590) * (1 - ramp(y, 1173, 1176)))
# and the strap it hangs by, over the rim
m = mask(lambda d: d.polygon([(441, 203), (457, 211), (457, 262), (441, 258)], fill=255), 0.8)
a = a * (1 - m) + (np.float32([40, 40, 43]) + 26 * np.exp(-((xx - 445) / 3.0) ** 2)[..., None]) * m
# the heater's, seen through the side wall
a = tube(a, [(2234, 268), (2246, 310), (2262, 430), (2280, 720), (2286, 990), (2284, 1186)], 6, (30, 29, 30), (34, 33, 32),
         lambda x, y: 0.90 * ramp(y, 266, 274) * (1 - ramp(y, 1174, 1176)))
Image.fromarray(np.clip(a + 0.5, 0, 255).astype(np.uint8)).save(sys.argv[3])
