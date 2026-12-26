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
     2380 + (xx - 362) * 0.60, None, 0),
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

# the pump, hung on the outside of the left wall, with its cord; and the hook over the rim
pump = np.asarray(Image.open(sys.argv[2]).convert("RGB"), np.float32)
m = mask(lambda d: d.rectangle((196, 120, 361, 1215), fill=255), 1.0) * ramp(xx, 194, 206)[..., None]
m = np.maximum(m, mask(lambda d: d.polygon([(358, 150), (384, 152), (400, 166), (400, 243), (377, 243), (377, 178), (358, 172)], fill=255), 0.8))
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


# its hose, on from the rim to where the one in the picture comes out of the water
a = tube(a, [(358, 146), (378, 148), (404, 156), (430, 168), (456, 184), (480, 202), (503, 224)], 7.5, (146, 138, 130), (100, 102, 103),
         lambda x, y: 0.66 * ramp(x, 354, 364) * (1 - ramp(x, 494, 503)))
# the heater's, seen through the side wall
a = tube(a, [(2234, 268), (2246, 310), (2262, 430), (2280, 720), (2286, 990), (2284, 1186)], 6, (30, 29, 30), (34, 33, 32),
         lambda x, y: 0.90 * ramp(y, 266, 274) * (1 - ramp(y, 1174, 1176)))
Image.fromarray(np.clip(a + 0.5, 0, 255).astype(np.uint8)).save(sys.argv[3])
