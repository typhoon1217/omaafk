"""Packs the aquarium's pictures: the room with the empty tank, a season each, and the sheet of
all that stands in the tank, every leaf, stalk and stone cut out on its own.

  python3 scenes/blender/tank.py PICTURES OUT_DIR PIECES.rs     # needs numpy and Pillow

PICTURES has room_tank.png (the tank as it is set up, in winter, from glass.py), room_{spring,summer,autumn}.png
(the same room, for the view through the window) and, on flat blue or green, turf.png, leaves.png,
stems.png, bamboo.png, shoots.png, lantern.png and gear.png (of which only the fallen leaves are used).
Writes OUT_DIR/*.png for pack.sh, and where each piece is on the sheet to PIECES.rs.
"""
import sys
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SRC, OUT, TABLE = sys.argv[1:4]
CROP = (346, 50, 2358, 1375)  # of 2688x1512: the tank, from glass to glass
SIZE = (2048, 1152)
SHEET = (4096, 2048)


def load(name):
    return np.asarray(Image.open(f"{SRC}/{name}.png").convert("RGB"), np.float32) / 255


def image(a):
    return Image.fromarray((np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8))


def filtered(a, f):
    return np.asarray(image(a).filter(f), np.float32) / 255


def ramp(x, a, b):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


# ---- the rooms, with what is window and what is floor in the alpha
rooms = {s: load(f"room_{s}") for s in ("tank", "spring", "summer", "autumn")}
H, W = rooms["tank"].shape[:2]
yy, xx = np.mgrid[0:H, 0:W]
# the panes: across; down, over the water, in its surface and under it
def panes(rects, soft):
    m = Image.new("L", (W, H), 0)
    for x0, x1 in [(830, 1047), (1067, 1288), (1397, 1621), (1641, 1856)]:
        for y0, y1 in rects:
            ImageDraw.Draw(m).rectangle((x0, y0, x1, y1), fill=255)
    return np.asarray(m.filter(ImageFilter.GaussianBlur(soft)), np.float32) / 255


view = panes([(0, 270), (284, 509), (533, 881)], 3)
# the other seasons are edits of this picture: only what is seen through the window is taken
# from them, and the light on the water's surface
tank = rooms["tank"]
wide = np.maximum(panes([(0, 512), (528, 890)], 5), 0)
band = ramp(yy, 272, 284) * (1 - ramp(yy, 346, 354)) * ramp(xx, 520, 700) * (1 - ramp(xx, 1960, 2080))
wide = np.maximum(wide, band)[..., None]
rooms = {s: tank if s == "tank" else tank * (1 - wide) + rgb * wide for s, rgb in rooms.items()}
rooms["winter"] = rooms.pop("tank")
# light plays on the floor
inside = ramp(xx, 380 + (1310 - yy) * 0.6, 420 + (1310 - yy) * 0.6) * (1 - ramp(xx, 2290 - (1310 - yy) * 0.6, 2330 - (1310 - yy) * 0.6))
floor = 0.75 * ramp(yy, 1115, 1160) * (1 - ramp(yy, 1300, 1325)) * inside
alpha = np.maximum(view, floor)
def smooth(v, lo, hi):
    k = ramp(v, lo, hi)
    return k * k * (3 - 2 * k)


# made as wide as the screen where the window is, so that filter and heater keep their shape
x0, y0, x1, y1 = CROP
wide = (y1 - y0) * SIZE[0] / SIZE[1]
xs = np.arange(x0, x1 + 1, dtype=np.float64)
more = smooth(xs, 765, 880) * (1 - smooth(xs, 1940, 2050))
step = 1 + more * (wide - (x1 - x0)) / ((more[1:] + more[:-1]) / 2).sum()
across = np.concatenate([[0], np.cumsum((step[1:] + step[:-1]) / 2)])
source = np.interp((np.arange(round(wide)) + 0.5), across, xs) - 0.5


def framed(a):
    k = np.floor(source).astype(int)
    t = (source - k)[None, :, None]
    return (a[y0:y1, k] * (1 - t) + a[y0:y1, k + 1] * t).astype(np.float32)


for s, rgb in rooms.items():
    im = image(framed(np.dstack([rgb, alpha])))
    im = Image.merge("RGBA", [c.resize(SIZE, Image.LANCZOS) for c in im.split()])
    im.save(f"{OUT}/{s}.png")


# ---- the pieces
def key(rgb, c):
    """Cuts the picture out of its flat backdrop (c: its channel) and takes the backdrop's colour off the rim."""
    others = np.max(np.delete(rgb, c, -1), -1)
    a = 1 - ramp(rgb[..., c] - others, 0.06, 0.50)
    a[(yy > 1330) & (np.mgrid[0:H, 0:W][1] > 2480)] = 0
    rgb = rgb.copy()
    rgb[..., c] = np.minimum(rgb[..., c], others)
    return rgb, a


def bleed(rgb, a):
    """Colour carried out past the rim, so that no backdrop shows in the smaller mips."""
    known = (a > 0.85).astype(np.float32)[..., None]
    out = rgb * known
    for r in (2, 6, 18):
        c = np.stack([filtered(out[..., i], ImageFilter.BoxBlur(r)) for i in range(3)], -1)
        k = filtered(known[..., 0], ImageFilter.BoxBlur(r))[..., None]
        out = np.where(known > 0, out, c / np.maximum(k, 1e-3) * (k > 0.004))
        known = np.maximum(known, k > 0.004)
    return out


def parts(a, n, cell):
    """The n biggest separate things in the picture, left to right, each as a mask."""
    small = a[: H // cell * cell, : W // cell * cell].reshape(H // cell, cell, W // cell, cell).max((1, 3)) > 0.3
    label = np.zeros(small.shape, int)
    found = []
    for start in zip(*np.nonzero(small)):
        if label[start]:
            continue
        k = len(found) + 1
        label[start], todo, count = k, [start], 0
        while todo:
            y, x = todo.pop()
            count += 1
            for q in ((y - 1, x), (y + 1, x), (y, x - 1), (y, x + 1)):
                if 0 <= q[0] < small.shape[0] and 0 <= q[1] < small.shape[1] and small[q] and not label[q]:
                    label[q] = k
                    todo.append(q)
        found.append((count, k))
    assert len(found) >= n, f"found {len(found)} of {n}"
    masks = []
    for _, k in sorted(found, reverse=True)[:n]:
        m = np.kron((label == k).astype(np.float32), np.ones((cell, cell), np.float32))
        masks.append(np.pad(m, ((0, H - m.shape[0]), (0, W - m.shape[1]))))
    return sorted(masks, key=lambda m: np.flatnonzero(m.any(0)).mean())


pieces = []


def take(picture, names, c, height, whole=False, only=None, cell=8, colour=1.0, light=1.0, ends=None, gaps=()):
    """names: how many of each kind; only: those to keep; colour, light: how much of it is kept;
    gaps: where two that touch are parted;
    ends: where long strips are cut off, softly"""
    rgb, a = key(load(picture), c)
    grey = (rgb @ np.float32([0.3, 0.6, 0.1]))[..., None]
    rgb = (grey + (rgb - grey) * colour) * light
    for x in gaps:
        a = a * (np.abs(xx - x) > 5)
    if ends:
        # fine blades have taken on the backdrop's blue: grass has none of it
        a = ramp(a, 0.25, 0.85)
        rgb = np.dstack([rgb[..., 0] * 1.12, rgb[..., 1] * 1.10, np.minimum(rgb[..., 2], rgb[..., 1] * 0.42)])
        ragged = 50 * np.sin(yy * 0.11) + 35 * np.sin(yy * 0.31 + 2)
        a = a * ramp(xx + ragged, ends[0], ends[0] + 260) * (1 - ramp(xx + ragged, ends[1] - 260, ends[1]))
    counts = {}
    for mask in parts(a, sum(names.values()), cell):
        cut = a * mask
        rows, cols = np.flatnonzero((cut > 0.3).any(1)), np.flatnonzero((cut > 0.3).any(0))
        y0, y1 = (0, H) if whole else (rows[0], rows[-1] + 1)
        x0, x1 = max(cols[0] - 3, 0), min(cols[-1] + 4, W)
        # of two kinds in one picture, the taller comes first
        name = list(names)[len(counts) if len(names) > 2 else 0 if y1 - y0 > H * 0.4 or len(names) == 1 else 1]
        counts[name] = counts.get(name, 0) + 1
        if only and (name if names[name] == 1 else f"{name}_{counts[name]}") not in only:
            continue
        p = image(np.dstack([bleed(rgb[y0:y1, x0:x1], cut[y0:y1, x0:x1]), cut[y0:y1, x0:x1]]))
        k = min(height / H, 1.0)
        size = (max(round(p.width * k), 1), max(round(p.height * k), 1))
        piece = name if names[name] == 1 else f"{name}_{counts[name]}"
        pieces.append((piece, Image.merge("RGBA", [b.resize(size, Image.LANCZOS) for b in p.split()])))


take("bamboo", {"BAMBOO": 6}, 2, 1150, whole=True, only=("BAMBOO_2", "BAMBOO_3", "BAMBOO_4"), colour=0.78, light=0.86)
take("shoots", {"SHOOT": 4}, 2, 700, cell=4, colour=0.92)
take("leaves", {"LEAF": 8}, 2, 960, cell=4)
stems = ("ROTALA", "LIMNOPHILA", "LUDWIGIA", "HYGROPHILA", "CRYPT", "ANUBIAS", "MOSS", "STAUROGYNE")
take("stems", dict.fromkeys(stems, 1), 2, 1512, cell=4, colour=0.95, light=0.94, gaps=(360, 1014, 1311))
take("turf", {"TURF": 4}, 2, 850, ends=(110, 2480))
take("lantern", {"LANTERN": 1}, 1, 1100, colour=0.40)
# fallen leaves of Indian almond, for soft brown water
gear = ("FILTER", "HEATER", "THERMOMETER", "ALMOND_1", "ALMOND_2", "FALLEN_1", "FALLEN_2")
take("gear", dict.fromkeys(gear, 1), 2, 1100, only=("FALLEN_1", "FALLEN_2"))

# onto the sheet, in shelves, tallest first
sheet = Image.new("RGBA", SHEET)
shelves = []  # top, height, how far filled
rects = {}
for name, p in sorted(pieces, key=lambda q: -q[1].height):
    w, h = p.width + 16, p.height + 16
    shelf = next((k for k in shelves if k[1] >= h and k[2] + w <= SHEET[0]), None)
    if shelf is None:
        shelf = [sum(k[1] for k in shelves), h, 0]
        assert shelf[0] + h <= SHEET[1], f"the sheet is full at {name}"
        shelves.append(shelf)
    x, y = shelf[2], shelf[0]
    sheet.paste(p, (x + 8, y + 8))
    rects[name] = (x + 8, y + 8, p.width, p.height)
    shelf[2] += w
sheet.save(f"{OUT}/things.png")
with open(TABLE, "w") as f:
    f.write("//! Where each piece is on aquarium/things.webp; written by scenes/blender/tank.py.\n\n")
    f.write("#[derive(Clone, Copy)]\npub struct Piece {\n    /// left, top, right, bottom\n    pub uv: [f32; 4],\n")
    f.write("    /// width over height\n    pub aspect: f32,\n}\n\n")
    for n in sorted(rects):
        a, b, pw, ph = rects[n]
        uv = [a / SHEET[0], b / SHEET[1], (a + pw) / SHEET[0], (b + ph) / SHEET[1]]
        f.write(f"pub const {n}: Piece = Piece {{ uv: [{', '.join(f'{v:.5f}' for v in uv)}], aspect: {pw / ph:.4f} }};\n")
print({n: r[2:] for n, r in rects.items()}, "shelves", shelves)
