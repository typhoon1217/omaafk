"""Brings a picture of a betta to life (build-time tool; the screensaver itself is Rust).

    python3 scenes/blender/cut.py betta.png fish.png; python3 scenes/blender/cut.py fin.png pec.png
    blender -b -P scenes/blender/betta.py -- fish.png pec.png OUT_DIR [one|half] [clip,...]

The cut-out betta is laid on a fine mesh: a rounded body with a left and a right side, and thin
fins round it; its two breast fins are meshes of their own, rowing at its sides. The mesh then
swims, every scale and fin ray with it. Four clips: swim (16 frames, one tail beat), hover (16,
holding still, fins drifting), turn (24, from heading right to heading left: the head comes round
toward the viewer first, body and tail follow) and flare (12, every fin spread wide), as
OUT_DIR/<clip>_<nn>.png, 768x576 with a transparent background.

A frame mirrored left to right is the fish turned half way round, which is how the screensaver
draws it heading left. The body's middle sits BODY_OFFSET right of the centre, in frame widths.
"""

import math
import os
import sys

import bpy
import numpy as np

ARGS = sys.argv[sys.argv.index("--") + 1 :]
PHOTO, FIN, OUT = os.path.abspath(ARGS[0]), os.path.abspath(ARGS[1]), ARGS[2]
ONE = "one" in ARGS
ONLY = next((a.split(",") for a in ARGS[3:] if a not in ("one", "half")), None)
CLIPS = [("swim", 16), ("hover", 16), ("turn", 24), ("flare", 12)]

# places in the picture, in units of its pixels times K
K = 0.6394
CX, CY, SCALE = 1165 * K, 880 * K, 1400.0  # the frame's centre and width
SNOUT_X, TAIL_X, AXIS_Y = 2073 * K, 860 * K, 820 * K
BODY = [(2073, 828), (2037, 800), (1955, 748), (1850, 698), (1750, 647), (1650, 620), (1550, 600), (1350, 593), (1152, 626), (1040, 655), (940, 683),
        (865, 735), (850, 826), (870, 890), (922, 930), (1040, 968), (1152, 995), (1320, 1018), (1460, 1032), (1560, 1032), (1680, 1033), (1790, 1003),
        (1890, 985), (1990, 930), (2050, 870)]
BODY = [(x * K, y * K) for x, y in BODY]
for _ in range(3):  # round the corners off
    BODY = [((3 * a + b) / 4, (3 * c + d) / 4) if s else ((a + 3 * b) / 4, (c + 3 * d) / 4) for (a, c), (b, d) in zip(BODY, BODY[1:] + BODY[:1]) for s in (1, 0)]
STEP = 6

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
img = bpy.data.images.load(PHOTO)
IW, IH = img.size[0] * K, img.size[1] * K

# ---- the mesh at rest ------------------------------------------------------------------

gx, gy = np.meshgrid(np.arange(0, IW, STEP, dtype=float), np.arange(0, IH, STEP, dtype=float))
NY, NX = gx.shape
px, py = gx.ravel(), gy.ravel()


def body_distance():
    """distance to the body's outline, whether a point is inside it, and the outline's nearest point"""
    d, inside = np.full(px.shape, 1e9), np.zeros(px.shape, bool)
    ox, oy = px.copy(), py.copy()
    for (x0, y0), (x1, y1) in zip(BODY, BODY[1:] + BODY[:1]):
        ex, ey = x1 - x0, y1 - y0
        t = np.clip(((px - x0) * ex + (py - y0) * ey) / (ex * ex + ey * ey), 0, 1)
        dd = np.hypot(px - x0 - t * ex, py - y0 - t * ey)
        ox, oy, d = np.where(dd < d, x0 + t * ex, ox), np.where(dd < d, y0 + t * ey, oy), np.minimum(d, dd)
        cross = (y0 > py) != (y1 > py)
        with np.errstate(divide="ignore", invalid="ignore"):
            inside ^= cross & (px < (x1 - x0) * (py - y0) / (y1 - y0) + x0)
    return d, inside, ox, oy


dist, inside, ox, oy = body_distance()
# along the back and brow there is no fin: the mesh ends on the outline itself
brow = (px > 875) & (py < AXIS_Y) & ~inside
rim = brow & (dist < 1.5 * STEP)
px, py, dist = np.where(rim, ox, px), np.where(rim, oy, py), np.where(rim, 0.0, dist)
u = (SNOUT_X - px) / (SNOUT_X - TAIL_X)  # 0 snout, 1 tail root, more in the tail fin
fin = np.where(inside, 0.0, np.clip(dist / 380.0, 0, 1))  # 0 at the body .. 1 at the fins' edge
fin = fin * fin * (3 - 2 * fin) * 0.5 + fin * 0.5
angle = np.arctan2(py - AXIS_Y, px - TAIL_X - 245.0)

# how thick the body is: an ellipse between back and belly, thinning toward the tail
poly = np.array(BODY, float)
cols = np.arange(0, IW, STEP, dtype=float)
top, bot = np.zeros(cols.shape), np.zeros(cols.shape)
for i, x in enumerate(cols):
    ys = [y0 + (y1 - y0) * (x - x0) / (x1 - x0) for (x0, y0), (x1, y1) in zip(BODY, BODY[1:] + BODY[:1]) if (x0 > x) != (x1 > x)]
    top[i], bot[i] = (min(ys), max(ys)) if ys else (AXIS_Y, AXIS_Y)
it = np.clip((px / STEP).round().astype(int), 0, len(cols) - 1)
half = np.maximum((bot[it] - top[it]) / 2, 1.0)
v = np.clip((py - (bot[it] + top[it]) / 2) / half, -1, 1)
thick = np.where(inside, half * 0.52 * np.sqrt(1 - v * v) * np.clip((1.02 - u) / 0.45, 0, 1) ** 0.7, 0.0)

# the breast fins: r along the fin from its root, w across it, in the fin picture's pixels
fin_img = bpy.data.images.load(FIN)
FW, FH = fin_img.size
PEC_ROOT, PEC_IMG, PEC_K = (1672 * K, 905 * K), (1690.0, 905.0), 245 * K / 1130
fx, fy = [a.ravel() for a in np.meshgrid(np.arange(560, 1691, 30, dtype=float), np.arange(290, 1451, 30, dtype=float))]
FNX = len(np.arange(560, 1691, 30))
FNY = len(np.arange(290, 1451, 30))
FQ = [(j * FNX + i, j * FNX + i + 1, (j + 1) * FNX + i + 1, (j + 1) * FNX + i) for j in range(FNY - 1) for i in range(FNX - 1)]

quads = [(j * NX + i, j * NX + i + 1, (j + 1) * NX + i + 1, (j + 1) * NX + i) for j in range(NY - 1) for i in range(NX - 1)]
quads = [q for q in quads if not (any(brow[k] for k in q) and not any(inside[k] for k in q))]
FAR = [q[::-1] for q in quads if any(inside[k] for k in q)]  # meets the near side on the outline


def smooth01(t):
    return t * t * (3 - 2 * t)


def finish(clip, f, n, x, y, z):
    """from the fish's own coordinates to the scene's, curled round while it turns"""
    X, Y, Z = (x - CX) / SCALE, z / SCALE, (CY - y) / SCALE
    if clip == "turn":
        k = f / (n - 1)
        X, Y = curl(X, Y, k)
        # it dips its nose going round, so the tail shows over its back instead of hiding behind
        e = math.radians(23) * math.sin(math.pi * k) ** 1.5
        Y, Z = Y * math.cos(e) - Z * math.sin(e), Y * math.sin(e) + Z * math.cos(e)
    return np.stack([X, Y, Z], axis=1)


def breast_fin(clip, f, n, side):
    """a breast fin rowing: it sweeps out and forward, then feathers back to the side"""
    beats, mean, sweep = {"swim": (2, 24, 13), "hover": (3, 42, 24), "turn": (3, 48, 26), "flare": (2, 56, 16)}[clip]
    ph = 2 * math.pi * beats * f / (n if clip != "turn" else n - 1) + (0.0 if side < 0 else 1.3)
    r, w = (PEC_IMG[0] - fx) * PEC_K, (fy - PEC_IMG[1]) * PEC_K
    far = r / (1130 * PEC_K)
    out = np.radians(mean + sweep * np.sin(ph - 1.5 * far))  # the tip lags the root
    twist = 0.55 * math.cos(ph) * far
    ripple = 5.0 * far**1.5 * np.sin(5.0 * w / 60.0 + ph)
    droop = math.radians(12)
    x = PEC_ROOT[0] - r * np.cos(out) * math.cos(droop) - w * math.sin(droop) * 0.6
    y = PEC_ROOT[1] + w * np.cos(twist) * (0.80 + 0.12 * math.cos(ph)) + r * math.sin(droop)
    z = side * (52.0 + r * np.sin(out) + w * np.sin(twist) * 0.8 + ripple)
    return finish(clip, f, n, x, y, z)


def points(clip, f, n, side):
    """where the mesh's points are in a frame (x right, y away, z up, in frame widths)"""
    t = f / n
    ph = 2 * math.pi * t
    beat, drift, fold, shiver, drag = 0.0, 0.0, 0.0, 0.0, 0.0
    if clip == "swim":
        beat, drift, fold = 62.0, 1.0, 0.26
    elif clip == "hover":
        beat, drift, fold = 9.0, 0.75, 0.14
    elif clip == "flare":
        beat, drift, fold, shiver = 5.0, 0.30, -0.05, 1.0
    else:
        k = f / (n - 1)
        beat, drift, fold = 9.0, 0.75, 0.18 + 0.08 * math.sin(math.pi * k)
        drag = -90.0 * math.sin(math.pi * k) ** 1.5
    x, y = px.copy(), py.copy()

    # fins fold toward the axis and trail back as it swims
    dy = y - AXIS_Y
    x = x - fold * 0.42 * fin * np.abs(dy)
    y = AXIS_Y + dy * (1 - fold * fin)

    # a slow wave runs out through the fins, in their plane ...
    x = x + drift * 15.0 * fin**1.2 * np.cos(ph - 4.6 * fin - 2.0 * u)
    y = y + drift * 21.0 * fin**1.2 * np.sin(ph - 4.0 * fin - 2.6 * u)
    y = y + (shiver * 3.0 + drift * 3.0) * fin**2 * np.sin(2 * ph + 16.0 * angle)

    # ... and sideways, with the body's own beat
    z = beat * (0.12 + np.maximum(u, 0)) ** 2 * np.sin(ph - 3.0 * u)
    z = z + drift * 46.0 * fin**1.3 * np.sin(ph - 4.4 * fin - 2.2 * u)
    z = z + (9.0 + 26.0 * max(fold, 0)) * fin * np.sin(26.0 * angle + 0.8 * np.sin(ph))  # pleats
    z = z - drag * fin**1.2 * (0.75 + 0.35 * np.sin(angle))  # the fins swing wide as it turns
    z = z + side * thick

    return finish(clip, f, n, x, y, z)


def curl(X, Y, k):
    """bends the fish along its length as it turns round: k 0 heading right .. 1 heading left"""
    length = (SNOUT_X - TAIL_X) / SCALE
    along = ((SNOUT_X - CX) / SCALE - X) / length  # 0 snout, 1 tail root, 1.5 the fins' tips
    table = np.linspace(-0.1, 1.8, 400)
    lag = 0.5
    t = np.clip((k * (1 + lag) - lag * (np.clip(table, 0, 1.6) / 1.6) ** 1.2), 0, 1)
    heading = math.pi * (0.6 * smooth01(t) + 0.4 * t)
    step = (table[1] - table[0]) * length
    sx, sy = -np.cumsum(np.cos(heading)) * step, np.cumsum(np.sin(heading)) * step
    # the body's middle keeps to the path betta.rs expects of it
    mid = ((SNOUT_X + TAIL_X) / 2 - CX) / SCALE * math.cos(math.pi * smooth01(k))
    sx, sy = sx - np.interp(0.5, table, sx) + mid, sy - np.interp(0.5, table, sy)
    h = np.interp(along, table, heading)
    return np.interp(along, table, sx) + Y * np.sin(h), np.interp(along, table, sy) + Y * np.cos(h)


# ---- looks -------------------------------------------------------------------------------


def material(name, image, glow, seen, gloss):
    """a picture's own light, for the most part; the rest answers to the tank's lamps"""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()
    N, L = nt.nodes.new, nt.links.new
    tex = N("ShaderNodeTexImage")
    tex.image, tex.interpolation = image, "Cubic"
    shine, skin, thru = N("ShaderNodeEmission"), N("ShaderNodeBsdfPrincipled"), N("ShaderNodeBsdfTranslucent")
    shine.inputs["Strength"].default_value = glow
    skin.inputs["Roughness"].default_value = 0.36
    skin.inputs["Specular IOR Level"].default_value = gloss
    both, add, clear, mix, out = N("ShaderNodeMixShader"), N("ShaderNodeAddShader"), N("ShaderNodeBsdfTransparent"), N("ShaderNodeMixShader"), N("ShaderNodeOutputMaterial")
    both.inputs[0].default_value = 0.4
    dim = N("ShaderNodeMath")
    dim.operation, dim.inputs[1].default_value = "MULTIPLY", seen
    # the scales catch the light: their relief is read from the picture
    bump = N("ShaderNodeBump")
    bump.inputs["Strength"].default_value, bump.inputs["Distance"].default_value = 0.25, 0.004
    L(tex.outputs["Color"], bump.inputs["Height"])
    L(bump.outputs[0], skin.inputs["Normal"])
    for node, key in ((shine, "Color"), (skin, "Base Color"), (thru, "Color")):
        L(tex.outputs["Color"], node.inputs[key])
    L(skin.outputs[0], both.inputs[1])
    L(thru.outputs[0], both.inputs[2])
    L(shine.outputs[0], add.inputs[0])
    L(both.outputs[0], add.inputs[1])
    L(tex.outputs["Alpha"], dim.inputs[0])
    L(dim.outputs[0], mix.inputs[0])
    L(clear.outputs[0], mix.inputs[1])
    L(add.outputs[0], mix.inputs[2])
    L(mix.outputs[0], out.inputs["Surface"])
    return mat


mat = material("betta", img, 0.62, 1.0, 0.45)
fin_mat = material("fin", fin_img, 0.42, 0.5, 0.3)


def light(loc, energy, size, color):
    d = bpy.data.lights.new("l", "AREA")
    d.energy, d.size, d.color, d.shape = energy, size, color, "DISK"
    o = bpy.data.objects.new("l", d)
    o.location = loc
    con = o.constraints.new("TRACK_TO")
    con.target, con.track_axis, con.up_axis = aim, "TRACK_NEGATIVE_Z", "UP_Y"
    scene.collection.objects.link(o)


aim = bpy.data.objects.new("aim", None)
scene.collection.objects.link(aim)
light((0.2, -0.9, 2.2), 34, 1.6, (1.0, 0.98, 0.94))
light((0.3, -2.6, 0.1), 13, 2.0, (0.85, 0.95, 1.0))
light((-0.4, 1.8, 1.0), 12, 1.5, (0.85, 1.0, 1.0))

cam_d = bpy.data.cameras.new("cam")
cam_d.sensor_width, cam_d.lens = 36.0, 36.0 * 3.0  # a frame is 1 wide at the fish, 3 away
cam = bpy.data.objects.new("cam", cam_d)
cam.location, cam.rotation_euler = (0, -3, 0), (math.pi / 2, 0, 0)
scene.collection.objects.link(cam)
scene.camera = cam

scene.render.engine = "CYCLES"
scene.cycles.device = "CPU"
scene.cycles.samples = 64
scene.cycles.use_denoising = True
scene.cycles.transparent_max_bounces = 24
scene.render.film_transparent = True
scene.render.resolution_x, scene.render.resolution_y = 768, 576
scene.render.filter_size = 1.1
scene.view_settings.view_transform = "Standard"
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGBA"
os.makedirs(OUT, exist_ok=True)


def sheet(name, faces, uvs, look):
    me = bpy.data.meshes.new(name)
    me.from_pydata([(0, 0, 0)] * len(uvs), [], faces)
    uv = me.uv_layers.new(name="uv")
    idx = np.empty(len(me.loops), dtype=np.int32)
    me.loops.foreach_get("vertex_index", idx)
    uv.data.foreach_set("uv", uvs[idx].ravel().astype(np.float32))
    me.shade_smooth()
    me.materials.append(look)
    scene.collection.objects.link(bpy.data.objects.new(name, me))
    return me


# along the back and brow, where the two sides meet, take the colour from just inside the outline
edge = np.clip(12 - dist, 0, 12) * (inside | rim) * np.clip((px - 875) / 25, 0, 1) * (py < AXIS_Y)
skin_uv = np.stack([(px - 0.6 * edge * np.clip((px - 1150) / 150, 0, 1)) / IW, 1 - (py + edge) / IH], axis=1)
fin_uv = np.stack([fx / FW, 1 - fy / FH], axis=1)
near, far = sheet("near", quads, skin_uv, mat), sheet("far", FAR, skin_uv, mat)
fin_near, fin_far = sheet("fin near", FQ, fin_uv, fin_mat), sheet("fin far", FQ, fin_uv, fin_mat)
for clip, n in CLIPS:
    if ONLY and clip not in ONLY:
        continue
    for f in ([n // 3] if ONE else range(0, n, 2) if "half" in ARGS else range(n)):
        for me, side, shape in ((near, -1, points), (far, 1, points), (fin_near, -1, breast_fin), (fin_far, 1, breast_fin)):
            me.vertices.foreach_set("co", shape(clip, f, n, side).ravel().astype(np.float32))
            me.update()
        scene.render.filepath = os.path.join(OUT, f"{clip}_{f:02d}.png")
        bpy.ops.render.render(write_still=True)
print("BODY_OFFSET", round(((SNOUT_X + TAIL_X) / 2 - CX) / SCALE, 4))
