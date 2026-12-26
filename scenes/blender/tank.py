"""Packs the aquarium's pictures: the room with the empty tank, a season each, and the sheet of
all that stands in the tank, every leaf, stalk and stone cut out on its own.

  python3 scenes/blender/tank.py PICTURES OUT_DIR PIECES.rs     # needs numpy and Pillow

PICTURES has room_{winter,spring,summer,autumn}.png (one picture, edited so that only the view
through the window differs) and, on flat blue or green, leaves.png, bamboo.png, stems.png,
lantern.png and gear.png. Writes OUT_DIR/*.png for pack.sh, and where each piece is on the sheet to PIECES.rs.
"""
import sys
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SRC, OUT, TABLE = sys.argv[1:4]
CROP = (0, 0, 2522, 1419)  # 16:9 out of 2688x1512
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


# ---- the rooms, with what is window and what is sand in the alpha
rooms = {s: load(f"room_{s}") for s in ("winter", "spring", "summer", "autumn")}
H, W = rooms["winter"].shape[:2]
yy = np.mgrid[0:H, 0:W][0]
# the panes: across (the last mirrored in the side glass); down, over the water, in its surface and under it
view = Image.new("L", (W, H), 0)
for x0, x1 in [(838, 1046), (1072, 1285), (1402, 1615), (1641, 1849), (2362, 2514)]:
    for y0, y1 in [(0, 112), (138, 507), (533, 871)][x0 > 2000:]:
        ImageDraw.Draw(view).rectangle((x0, y0, x1, y1), fill=255)
view = np.asarray(view.filter(ImageFilter.GaussianBlur(3)), np.float32) / 255
w = rooms["winter"]
sand = ramp(w.min(-1), 0.38, 0.62) * ramp(yy, 1140, 1200) * (1 - ramp(yy, 1360, 1400))
alpha = np.maximum(view, filtered(sand, ImageFilter.GaussianBlur(4)))
for s, rgb in rooms.items():
    im = image(np.dstack([rgb, alpha])).crop(CROP)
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


def parts(a, n):
    """The n biggest separate things in the picture, left to right, each as a mask."""
    cell = 8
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


def take(picture, names, c, height, whole=False):
    rgb, a = key(load(picture), c)
    counts = {}
    for mask in parts(a, sum(names.values())):
        cut = a * mask
        rows, cols = np.flatnonzero((cut > 0.3).any(1)), np.flatnonzero((cut > 0.3).any(0))
        y0, y1 = (0, H) if whole else (rows[0], rows[-1] + 1)
        x0, x1 = max(cols[0] - 3, 0), min(cols[-1] + 4, W)
        # of two kinds in one picture, the taller comes first
        name = list(names)[len(counts) if len(names) > 2 else 0 if y1 - y0 > H * 0.4 or len(names) == 1 else 1]
        counts[name] = counts.get(name, 0) + 1
        p = image(np.dstack([bleed(rgb[y0:y1, x0:x1], cut[y0:y1, x0:x1]), cut[y0:y1, x0:x1]]))
        k = min(height / H, 1.0)
        size = (max(round(p.width * k), 1), max(round(p.height * k), 1))
        piece = name if names[name] == 1 else f"{name}_{counts[name]}"
        pieces.append((piece, Image.merge("RGBA", [b.resize(size, Image.LANCZOS) for b in p.split()])))


take("bamboo", {"BAMBOO": 6}, 2, 1300, whole=True)
take("leaves", {"LEAF": 8}, 2, 1200)
take("stems", {"HORNWORT": 4, "BUSH": 4}, 2, 1200)
take("lantern", {"LANTERN": 1}, 1, 1100)
# left to right, one of each: fallen leaves are of Indian almond, for soft brown water
gear = ("FILTER", "HEATER", "THERMOMETER", "ALMOND_1", "ALMOND_2", "FALLEN_1", "FALLEN_2")
take("gear", dict.fromkeys(gear, 1), 2, 1300)

# the heater's cable, up out of the water: round, dark, and not quite straight
cw, ch = 56, 1100
u, v = np.meshgrid(np.arange(cw) + 0.5, np.linspace(0, 1, ch))
off = (u - cw / 2 - 9 * np.sin(v * 5.0) * np.sin(v * np.pi)) / 12
tone = 0.17 + 0.16 * np.exp(-(((off + 0.35) / 0.3) ** 2)) - 0.06 * np.abs(off)
pieces.append(("CABLE", image(np.dstack([tone, tone, tone * 1.02, 1 - ramp(np.abs(off), 0.90, 1.06)]))))

# onto the sheet, in shelves, tallest first
sheet = Image.new("RGBA", SHEET)
x = y = shelf = 0
rects = {}
for name, p in sorted(pieces, key=lambda q: -q[1].height):
    if x + p.width + 16 > SHEET[0]:
        x, y, shelf = 0, y + shelf, 0
    assert y + p.height + 16 <= SHEET[1], "the sheet is full"
    sheet.paste(p, (x + 8, y + 8))
    rects[name] = (x + 8, y + 8, p.width, p.height)
    x, shelf = x + p.width + 16, max(shelf, p.height + 16)
sheet.save(f"{OUT}/things.png")
with open(TABLE, "w") as f:
    f.write("//! Where each piece is on aquarium/things.webp; written by scenes/blender/tank.py.\n\n")
    f.write("#[derive(Clone, Copy)]\npub struct Piece {\n    /// left, top, right, bottom\n    pub uv: [f32; 4],\n")
    f.write("    /// width over height\n    pub aspect: f32,\n}\n\n")
    for n in sorted(rects):
        a, b, pw, ph = rects[n]
        uv = [a / SHEET[0], b / SHEET[1], (a + pw) / SHEET[0], (b + ph) / SHEET[1]]
        f.write(f"pub const {n}: Piece = Piece {{ uv: [{', '.join(f'{v:.5f}' for v in uv)}], aspect: {pw / ph:.4f} }};\n")
print({n: r[2:] for n, r in rects.items()}, "shelves to", y + shelf)
