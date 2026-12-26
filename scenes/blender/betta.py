"""Brings the photographed betta to life (build-time tool; the screensaver itself is Rust).

    python3 scenes/blender/betta_cut.py PHOTO.jpg cut.png
    blender -b -P scenes/blender/betta.py -- cut.png OUT_DIR [one] [clip,...]

The cut-out photo is laid on a fine mesh: a rounded body with a left and a right side, and thin
fins round it. The mesh then swims, so every scale and fin ray is the real fish's. Four clips:
swim (16 frames, one tail beat), hover (16, holding still, fins drifting), turn (24, from heading
right to heading left: the head comes round toward the viewer first, body and tail follow) and flare (12, every fin spread wide), as
OUT_DIR/<clip>_<nn>.png, 512x512 with a transparent background.

A frame mirrored left to right is the fish turned half way round, which is how the screensaver
draws it heading left. The body's middle sits BODY_OFFSET right of the centre, in frame widths.
"""

import math
import os
import sys

import bpy
import numpy as np

ARGS = sys.argv[sys.argv.index("--") + 1 :]
PHOTO, OUT = os.path.abspath(ARGS[0]), ARGS[1]
ONE = "one" in ARGS
ONLY = next((a.split(",") for a in ARGS[2:] if a not in ("one", "half")), None)
CLIPS = [("swim", 16), ("hover", 16), ("turn", 24), ("flare", 12)]

# in the photo's pixels
CX, CY, SCALE = 655.0, 500.0, 1330.0  # the frame's centre and width
SNOUT_X, TAIL_X, AXIS_Y = 1264.0, 455.0, 478.0
BODY = [(1264, 468), (1225, 444), (1180, 424), (1110, 385), (1030, 355), (940, 336), (850, 330), (760, 333), (680, 345), (600, 365),
        (530, 388), (480, 408), (445, 440), (440, 480), (460, 520), (500, 545), (560, 572), (640, 590), (740, 602), (830, 610),
        (930, 612), (1040, 600), (1100, 590), (1135, 583), (1180, 555), (1220, 520), (1255, 488)]
STEP = 6

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
img = bpy.data.images.load(PHOTO)
IW, IH = img.size

# ---- the mesh at rest ------------------------------------------------------------------

gx, gy = np.meshgrid(np.arange(0, IW, STEP, dtype=float), np.arange(0, IH, STEP, dtype=float))
NY, NX = gx.shape
px, py = gx.ravel(), gy.ravel()


def body_distance():
    """distance to the body's outline, and whether a point is inside it"""
    d, inside = np.full(px.shape, 1e9), np.zeros(px.shape, bool)
    for (x0, y0), (x1, y1) in zip(BODY, BODY[1:] + BODY[:1]):
        ex, ey = x1 - x0, y1 - y0
        t = np.clip(((px - x0) * ex + (py - y0) * ey) / (ex * ex + ey * ey), 0, 1)
        d = np.minimum(d, np.hypot(px - x0 - t * ex, py - y0 - t * ey))
        cross = (y0 > py) != (y1 > py)
        with np.errstate(divide="ignore", invalid="ignore"):
            inside ^= cross & (px < (x1 - x0) * (py - y0) / (y1 - y0) + x0)
    return d, inside


dist, inside = body_distance()
u = (SNOUT_X - px) / (SNOUT_X - TAIL_X)  # 0 snout, 1 tail root, more in the tail fin
fin = np.where(inside, 0.0, np.clip(dist / 380.0, 0, 1))  # 0 at the body .. 1 at the fins' edge
fin = fin * fin * (3 - 2 * fin) * 0.5 + fin * 0.5
angle = np.arctan2(py - AXIS_Y, px - 700.0)

# how thick the body is: an ellipse between back and belly, thinning toward the tail
poly = np.array(BODY, float)
cols = np.unique(px)
top, bot = np.zeros(cols.shape), np.zeros(cols.shape)
for i, x in enumerate(cols):
    ys = [y0 + (y1 - y0) * (x - x0) / (x1 - x0) for (x0, y0), (x1, y1) in zip(BODY, BODY[1:] + BODY[:1]) if (x0 > x) != (x1 > x)]
    top[i], bot[i] = (min(ys), max(ys)) if ys else (AXIS_Y, AXIS_Y)
it = (px / STEP).round().astype(int)
half = np.maximum((bot[it] - top[it]) / 2, 1.0)
v = np.clip((py - (bot[it] + top[it]) / 2) / half, -1, 1)
thick = np.where(inside, half * 0.52 * np.sqrt(1 - v * v) * np.clip((1.02 - u) / 0.45, 0, 1) ** 0.7, 0.0)

# the near breast fin, which lies over the body in the photo, beats about its root
PEC = (1058.0, 540.0)
pec = np.exp(-(((px - 992) / 42) ** 4) - ((py - 575) / 105) ** 4)

quads = [(j * NX + i, j * NX + i + 1, (j + 1) * NX + i + 1, (j + 1) * NX + i) for j in range(NY - 1) for i in range(NX - 1)]
FAR = [q[::-1] for q in quads if any(inside[k] for k in q)]  # meets the near side on the outline


def smooth01(t):
    return t * t * (3 - 2 * t)


def points(clip, f, n, side):
    """where the mesh's points are in a frame (x right, y away, z up, in frame widths)"""
    t = f / n
    ph = 2 * math.pi * t
    beat, drift, fold, shiver, flap, drag = 0.0, 0.0, 0.0, 0.0, 0.0, 0.0
    if clip == "swim":
        beat, drift, fold, flap = 62.0, 1.0, 0.30, 0.16 * math.sin(2 * ph)
    elif clip == "hover":
        beat, drift, fold, flap = 9.0, 0.75, 0.10, 0.20 * math.sin(3 * ph)
    elif clip == "flare":
        beat, drift, fold, shiver, flap = 5.0, 0.30, -0.05, 1.0, 0.10 * math.sin(2 * ph)
    else:
        k = f / (n - 1)
        beat, drift, fold = 9.0, 0.75, 0.10 + 0.14 * math.sin(math.pi * k)
        flap, drag = 0.35 * math.sin(3 * ph), -90.0 * math.sin(math.pi * k) ** 1.5
    x, y = px.copy(), py.copy()

    # breast fin
    c, s = np.cos(flap * pec), np.sin(flap * pec)
    x, y = PEC[0] + (x - PEC[0]) * c - (y - PEC[1]) * s, PEC[1] + (x - PEC[0]) * s + (y - PEC[1]) * c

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

    X, Y, Z = (x - CX) / SCALE, z / SCALE, (CY - y) / SCALE
    if clip == "turn":
        k = f / (n - 1)
        X, Y = curl(X, Y, k)
        # it dips its nose going round, so the tail shows over its back instead of hiding behind
        e = math.radians(23) * math.sin(math.pi * k) ** 1.5
        Y, Z = Y * math.cos(e) - Z * math.sin(e), Y * math.sin(e) + Z * math.cos(e)
    return np.stack([X, Y, Z], axis=1)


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

mat = bpy.data.materials.new("betta")
mat.use_nodes = True
nt = mat.node_tree
nt.nodes.clear()
N, L = nt.nodes.new, nt.links.new
tex = N("ShaderNodeTexImage")
tex.image, tex.interpolation = img, "Cubic"
# the photo brings its own light; most of it shows as it is, the rest answers to the tank's lamp
glow = N("ShaderNodeEmission")
glow.inputs["Strength"].default_value = 0.50
skin = N("ShaderNodeBsdfPrincipled")
skin.inputs["Roughness"].default_value = 0.42
skin.inputs["Specular IOR Level"].default_value = 0.35
thru = N("ShaderNodeBsdfTranslucent")
both, add, clear, cut, out = N("ShaderNodeMixShader"), N("ShaderNodeAddShader"), N("ShaderNodeBsdfTransparent"), N("ShaderNodeMixShader"), N("ShaderNodeOutputMaterial")
both.inputs[0].default_value = 0.4
for node, key in ((glow, "Color"), (skin, "Base Color"), (thru, "Color")):
    L(tex.outputs["Color"], node.inputs[key])
L(skin.outputs[0], both.inputs[1])
L(thru.outputs[0], both.inputs[2])
L(glow.outputs[0], add.inputs[0])
L(both.outputs[0], add.inputs[1])
L(tex.outputs["Alpha"], cut.inputs[0])
L(clear.outputs[0], cut.inputs[1])
L(add.outputs[0], cut.inputs[2])
L(cut.outputs[0], out.inputs["Surface"])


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
scene.render.resolution_x = scene.render.resolution_y = 512
scene.render.filter_size = 1.1
scene.view_settings.view_transform = "Standard"
scene.render.image_settings.file_format = "PNG"
scene.render.image_settings.color_mode = "RGBA"
os.makedirs(OUT, exist_ok=True)


def sheet(name, faces):
    me = bpy.data.meshes.new(name)
    me.from_pydata([(0, 0, 0)] * len(px), [], faces)
    uv = me.uv_layers.new(name="uv")
    idx = np.empty(len(me.loops), dtype=np.int32)
    me.loops.foreach_get("vertex_index", idx)
    uv.data.foreach_set("uv", np.stack([(px[idx] + 0.5) / IW, 1 - (py[idx] + 0.5) / IH], axis=1).ravel().astype(np.float32))
    me.shade_smooth()
    me.materials.append(mat)
    scene.collection.objects.link(bpy.data.objects.new(name, me))
    return me


near, far = sheet("near", quads), sheet("far", FAR)
for clip, n in CLIPS:
    if ONLY and clip not in ONLY:
        continue
    for f in ([n // 3] if ONE else range(0, n, 2) if "half" in ARGS else range(n)):
        for me, side in ((near, -1), (far, 1)):
            me.vertices.foreach_set("co", points(clip, f, n, side).ravel().astype(np.float32))
            me.update()
        scene.render.filepath = os.path.join(OUT, f"{clip}_{f:02d}.png")
        bpy.ops.render.render(write_still=True)
print("BODY_OFFSET", round(((SNOUT_X + TAIL_X) / 2 - CX) / SCALE, 4))
