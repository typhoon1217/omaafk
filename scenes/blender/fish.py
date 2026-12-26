"""Renders the aquarium's fish sprite atlas (build-time tool; the screensaver itself is Rust).

    blender -b -P scenes/blender/fish.py -- OUT_DIR

Four species (goldfish, gourami, neon tetra, betta), each a 16-frame swim cycle seen from the
side, head to +x, on a transparent background. Frames are OUT_DIR/<kind>_<frame>.png at 256x128;
`scenes/blender/atlas.sh` packs them into src/wl/fish.png (8 columns, 2 rows per species).

A sprite cell spans x in [-1, 1] and z in [-0.5, 0.5] in fish units: the nose at x = 0.5 and
the tail root at x = -0.45, as the shader's draw_fish expects.
"""

import math
import os
import random
import sys

import bpy
from mathutils import Vector, noise

OUT = sys.argv[sys.argv.index("--") + 1] if "--" in sys.argv else "/tmp/fish"
FRAMES = 16
W, H = 256, 128
NOSE, ROOT = 0.5, -0.45

SPECIES = [
    # name, body depth, width ratio, fin scale, tail kind
    dict(name="goldfish", bh=0.23, wr=0.62, fin=1.0, tail="fork"),
    dict(name="gourami", bh=0.25, wr=0.45, fin=1.05, tail="round"),
    dict(name="tetra", bh=0.15, wr=0.55, fin=0.75, tail="fork"),
    dict(name="betta", bh=0.16, wr=0.55, fin=1.0, tail="veil"),
]


def lin(c):
    """sRGB 0..1 to linear"""
    return tuple(x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in c)


def mix(a, b, t):
    return tuple(x * (1 - t) + y * t for x, y in zip(a, b))


def smooth(e0, e1, x):
    t = max(0.0, min(1.0, (x - e0) / (e1 - e0)))
    return t * t * (3 - 2 * t)


def clear():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def height(u, bh):
    """Body half-height, u = 0 nose .. 1 tail root"""
    u = max(0.0, min(1.0, u))
    body = bh * 2.25 * (u + 0.012) ** 0.55 * (1 - u) ** 0.75
    # the narrow stalk before the tail, blended in, not stepped
    stalk = bh * 0.34 * smooth(0.5, 0.95, u)
    k = 0.06
    return (body + stalk + math.sqrt((body - stalk) ** 2 + k * k * bh * bh)) / 2


def center(u, bh):
    """The body's midline: the snout sits a little low, the mouth under the eye"""
    return -bh * 0.12 * (1 - smooth(0.0, 0.45, u)) - bh * 0.04


def body_color(sp, u, v, side):
    """Albedo (sRGB) on the body: u along, v = -1 belly .. 1 back, side = lateral position"""
    n = sp["name"]
    if n == "goldfish":
        top, belly = (0.93, 0.33, 0.05), (1.0, 0.72, 0.38)
        c = mix(belly, top, smooth(-0.7, 0.5, v))
        # white patches, a little red on the back
        w = noise.noise(Vector((u * 5.0, v * 2.2, side * 2.0 + 3.1)))
        c = mix(c, (1.0, 0.96, 0.9), smooth(0.18, 0.32, w) * 0.85)
        c = mix(c, (0.75, 0.12, 0.03), smooth(0.4, 0.9, v) * 0.35)
    elif n == "gourami":
        top, belly = (0.30, 0.42, 0.58), (0.80, 0.84, 0.86)
        c = mix(belly, top, smooth(-0.6, 0.6, v))
        stripe = smooth(0.55, 0.85, math.sin(u * 26.0 + v * 2.0))
        c = mix(c, (0.20, 0.28, 0.45), stripe * 0.35 * smooth(0.1, 0.3, u))
        c = mix(c, (0.95, 0.55, 0.30), smooth(-0.1, -0.7, v) * 0.35)
        spot = math.exp(-(((u - 0.55) / 0.06) ** 2 + (v / 0.18) ** 2))
        c = mix(c, (0.08, 0.1, 0.16), spot * 0.8)
    elif n == "tetra":
        top, belly = (0.38, 0.40, 0.30), (0.88, 0.88, 0.85)
        c = mix(belly, top, smooth(-0.4, 0.8, v))
        band = smooth(0.13, 0.03, abs(v - 0.15)) * smooth(0.12, 0.22, u) * smooth(1.0, 0.75, u)
        c = mix(c, (0.15, 0.75, 1.0), band)
        red = smooth(0.0, -0.25, v) * smooth(0.42, 0.55, u)
        c = mix(c, (0.92, 0.10, 0.08), red * 0.95)
    else:
        top, belly = (0.50, 0.03, 0.06), (0.75, 0.10, 0.12)
        c = mix(belly, top, smooth(-0.5, 0.7, v))
        w = noise.noise(Vector((u * 8.0, v * 3.0, side * 3.0 + 9.0)))
        c = mix(c, (0.15, 0.22, 0.75), smooth(0.2, 0.5, w) * 0.5)
    return c


def fin_color(sp, r, a):
    """Fin albedo and alpha: r = 0 root .. 1 edge, a = across the fin 0..1"""
    n = sp["name"]
    if n == "goldfish":
        c = mix((1.0, 0.40, 0.08), (1.0, 0.70, 0.45), r)
        al = 0.95 - 0.4 * r
    elif n == "gourami":
        c = mix((0.45, 0.55, 0.68), (0.75, 0.80, 0.85), r)
        dots = smooth(0.6, 0.8, noise.noise(Vector((r * 9, a * 9, 1.0))) * 0.5 + 0.5)
        c = mix(c, (0.95, 0.75, 0.4), dots * 0.5)
        al = 0.75 - 0.35 * r
    elif n == "tetra":
        c = mix((0.85, 0.85, 0.82), (0.95, 0.95, 0.95), r)
        al = 0.45 - 0.25 * r
    else:
        c = mix((0.70, 0.03, 0.06), (0.35, 0.10, 0.75), smooth(0.45, 1.0, r))
        al = 0.92 - 0.3 * r
    rays = 0.82 + 0.18 * math.sin(a * 60.0) ** 2
    return tuple(x * rays for x in c), al


class Mesh:
    def __init__(self):
        self.v, self.f, self.col, self.mat = [], [], [], []

    def add(self, verts, faces, cols, mat):
        base = len(self.v)
        self.v += verts
        self.col += cols
        for f in faces:
            self.f.append(tuple(i + base for i in f))
            self.mat.append(mat)


def build_body(m, sp):
    bh, wr = sp["bh"], sp["wr"]
    NX, NA = 90, 40
    verts, cols, faces = [], [], []
    for i in range(NX + 1):
        u = i / NX
        x = NOSE + (ROOT - NOSE) * u
        h = height(u, bh)
        w = h * wr * (1.0 - 0.45 * u)
        for j in range(NA):
            a = 2 * math.pi * j / NA
            s, c = math.sin(a), math.cos(a)
            # rounder belly, sharper back
            z = h * s * (1.0 if s > 0 else 0.92) + center(u, bh)
            y = w * c * (1.0 - 0.25 * max(s, 0.0) ** 3)
            verts.append((x, y, z))
            cols.append(body_color(sp, u, s, c))
    for i in range(NX):
        for j in range(NA):
            a, b = i * NA + j, i * NA + (j + 1) % NA
            faces.append((a, b, b + NA, a + NA))
    # caps
    nose = len(verts)
    verts.append((NOSE + 0.006, 0, center(0, bh)))
    cols.append(body_color(sp, 0, 0, 0))
    tail = len(verts)
    verts.append((ROOT - 0.005, 0, 0))
    cols.append(body_color(sp, 1, 0, 0))
    for j in range(NA):
        faces.append((nose, (j + 1) % NA, j))
        faces.append((tail, NX * NA + j, NX * NA + (j + 1) % NA))
    m.add(verts, faces, cols, 0)


def fin(m, sp, outline, nr=14, na=24, mat=1):
    """A fin from outline(a, r) -> (x, y, z) over a in [0,1] across and r in [0,1] root to edge"""
    verts, cols, faces = [], [], []
    for i in range(na + 1):
        for k in range(nr + 1):
            a, r = i / na, k / nr
            verts.append(outline(a, r))
            c, al = fin_color(sp, r, a)
            cols.append(c + (al,))
    for i in range(na):
        for k in range(nr):
            p = i * (nr + 1) + k
            faces.append((p, p + 1, p + nr + 2, p + nr + 1))
    m.add(verts, faces, cols, mat)


def build_fins(m, sp):
    bh, fs = sp["bh"], sp["fin"]
    kind = sp["tail"]
    # tail, from the root, fanning out
    if kind == "veil":
        L, A = 0.5, math.radians(48)
    elif kind == "round":
        L, A = 0.30 * fs, math.radians(42)
    else:
        L, A = 0.34 * fs, math.radians(38)

    def tail(a, r):
        ang = (a * 2 - 1) * A
        if kind == "fork":
            R = L * (0.62 + 0.38 * abs(a * 2 - 1) ** 1.6)
        elif kind == "round":
            R = L * (1.0 - 0.12 * (a * 2 - 1) ** 2)
        else:
            # a round veil with a ruffled edge
            R = L * (0.55 + 0.45 * math.cos((a * 2 - 1) * 1.2)) * (1 + 0.05 * math.sin(a * 23) * r)
        rr = 0.015 + r * R
        lift = 1.0 if kind == "veil" else 1.0 + 0.3 * r
        z = rr * math.sin(ang) * lift
        return (ROOT + 0.03 - rr * math.cos(ang), 0.0, max(-0.47, min(0.47, z)))

    fin(m, sp, tail)

    # dorsal
    big = 2.2 if kind == "veil" else 1.0
    u0, u1 = (0.30, 0.78) if kind != "veil" else (0.38, 0.92)

    def dorsal(a, r):
        u = u0 + (u1 - u0) * a
        x = NOSE + (ROOT - NOSE) * u
        h = height(u, bh)
        fh = bh * (0.55 * fs * big) * math.sin(math.pi * a ** 0.75) * (1 - 0.4 * a * a)
        # the fin leans back
        return (x - r * fh * 0.6, 0.0, h * 0.96 + r * fh)

    fin(m, sp, dorsal)

    # anal
    au0, au1 = (0.58, 0.9) if kind != "veil" else (0.35, 0.95)

    def anal(a, r):
        u = au0 + (au1 - au0) * a
        x = NOSE + (ROOT - NOSE) * u
        h = height(u, bh)
        fh = bh * (0.42 * fs * (2.6 if kind == "veil" else 1.0)) * math.sin(math.pi * a ** 0.8)
        return (x - r * fh * 0.5, 0.0, -h * 0.93 - r * fh)

    fin(m, sp, anal)

    # pelvic, a pair under the belly
    def pelvic(a, r):
        u = 0.36 + 0.06 * a
        x = NOSE + (ROOT - NOSE) * u
        h = height(u, bh)
        fl = bh * (0.6 if kind != "veil" else 1.4)
        return (x - r * fl * 0.6, -h * 0.2, -h * 0.85 - r * fl * (0.6 + 0.4 * a))

    fin(m, sp, pelvic, mat=2)


def pectoral_outline(sp, flap):
    bh = sp["bh"]

    def pec(a, r):
        u = 0.27
        x = NOSE + (ROOT - NOSE) * u
        h = height(u, bh)
        ang = math.radians(-35 + 30 * a + 25 * flap)
        L = bh * 0.85 * sp["fin"]
        rr = r * L * (1 - 0.3 * (a * 2 - 1) ** 2)
        return (x - rr * math.cos(ang), -h * 0.62 * sp["wr"] - 0.01 - rr * 0.25, -h * 0.25 + rr * math.sin(ang))

    return pec


def material(name, fin_like):
    mt = bpy.data.materials.new(name)
    mt.use_nodes = True
    nt = mt.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    attr = nt.nodes.new("ShaderNodeVertexColor")
    attr.layer_name = "col"
    nt.links.new(attr.outputs["Color"], bsdf.inputs["Base Color"])
    if fin_like:
        nt.links.new(attr.outputs["Alpha"], bsdf.inputs["Alpha"])
        bsdf.inputs["Roughness"].default_value = 0.35
        bsdf.inputs["Transmission Weight"].default_value = 0.0
        bsdf.inputs["Subsurface Weight"].default_value = 0.0
    else:
        bsdf.inputs["Roughness"].default_value = 0.38
        bsdf.inputs["Coat Weight"].default_value = 0.3
        bsdf.inputs["Coat Roughness"].default_value = 0.18
        if "Thin Film Thickness" in bsdf.inputs:
            # the faint rainbow on fish scales
            bsdf.inputs["Thin Film Thickness"].default_value = 320.0
            bsdf.inputs["Thin Film IOR"].default_value = 1.4
        bsdf.inputs["Subsurface Weight"].default_value = 0.08
        bsdf.inputs["Subsurface Radius"].default_value = (0.02, 0.01, 0.005)
        bsdf.inputs["Specular IOR Level"].default_value = 0.6
        # scales: a fine voronoi bump
        coord = nt.nodes.new("ShaderNodeTexCoord")
        vor = nt.nodes.new("ShaderNodeTexVoronoi")
        vor.inputs["Scale"].default_value = 70.0
        vor.feature = "DISTANCE_TO_EDGE"
        bump = nt.nodes.new("ShaderNodeBump")
        bump.inputs["Strength"].default_value = 0.25
        bump.inputs["Distance"].default_value = 0.004
        nt.links.new(coord.outputs["Object"], vor.inputs["Vector"])
        nt.links.new(vor.outputs["Distance"], bump.inputs["Height"])
        # scale edges a shade darker
        edge = nt.nodes.new("ShaderNodeMapRange")
        edge.inputs["From Min"].default_value = 0.0
        edge.inputs["From Max"].default_value = 0.12
        edge.inputs["To Min"].default_value = 0.78
        edge.inputs["To Max"].default_value = 1.0
        nt.links.new(vor.outputs["Distance"], edge.inputs["Value"])
        mul = nt.nodes.new("ShaderNodeMix")
        mul.data_type = "RGBA"
        mul.blend_type = "MULTIPLY"
        mul.inputs["Factor"].default_value = 1.0
        nt.links.new(attr.outputs["Color"], mul.inputs[6])
        nt.links.new(edge.outputs["Result"], mul.inputs[7])
        nt.links.new(mul.outputs[2], bsdf.inputs["Base Color"])
        nt.links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])
        nt.links.new(bump.outputs["Normal"], bsdf.inputs["Coat Normal"])
    return mt


def eye_material():
    mt = bpy.data.materials.new("eye")
    mt.use_nodes = True
    nt = mt.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    coord = nt.nodes.new("ShaderNodeTexCoord")
    sep = nt.nodes.new("ShaderNodeSeparateXYZ")
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    nt.links.new(coord.outputs["Normal"], sep.inputs["Vector"])
    # the pupil looks out sideways (-y, toward the camera): an iris ring around it
    mathn = nt.nodes.new("ShaderNodeMath")
    mathn.operation = "MULTIPLY"
    mathn.inputs[1].default_value = -1.0
    nt.links.new(sep.outputs["Y"], mathn.inputs[0])
    nt.links.new(mathn.outputs[0], ramp.inputs["Fac"])
    ramp.color_ramp.elements[0].position = 0.55
    ramp.color_ramp.elements[0].color = (0.55, 0.38, 0.10, 1)
    ramp.color_ramp.elements[1].position = 0.80
    ramp.color_ramp.elements[1].color = (0.003, 0.003, 0.004, 1)
    nt.links.new(ramp.outputs["Color"], bsdf.inputs["Base Color"])
    bsdf.inputs["Roughness"].default_value = 0.08
    bsdf.inputs["Coat Weight"].default_value = 1.0
    return mt


def spine(phase, amp):
    """Arc length s along the fish -> (x, y, angle): a travelling wave, the tail swinging most"""
    pts = []
    x = y = 0.0
    n = 400
    total = 2.2
    ds = total / n
    for i in range(n + 1):
        s = i * ds
        k = max(0.0, s - 0.18) / 1.1
        # the tail fin swings further than the body: seen from the side it narrows as it sweeps
        tk = min(max(0.0, s - (NOSE - ROOT)) / 0.3, 1.0)
        th = amp * k * k * math.sin(6.0 * s - phase) * (1.0 + 0.9 * tk)
        pts.append((x, y, th))
        x += math.cos(th) * ds
        y += math.sin(th) * ds
    return pts, ds


def bend(co, pts, ds):
    """A rest point (nose at NOSE, the fish along -x) moved onto the bent spine"""
    s = NOSE - co[0]
    f = max(0.0, min(len(pts) - 1.001, s / ds))
    i = int(f)
    t = f - i
    (x0, y0, a0), (x1, y1, a1) = pts[i], pts[i + 1]
    sx, sy, th = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, a0 + (a1 - a0) * t
    # beyond the nose (s < 0) the head is rigid
    if s < 0:
        sx = s
    l = co[1]
    return (NOSE - sx + l * math.sin(th), sy + l * math.cos(th), co[2])


def scene_setup():
    sc = bpy.context.scene
    sc.render.engine = "CYCLES"
    sc.cycles.device = "CPU"
    sc.cycles.samples = 64
    sc.cycles.use_denoising = True
    sc.render.resolution_x, sc.render.resolution_y = W, H
    sc.render.film_transparent = True
    sc.render.image_settings.file_format = "PNG"
    sc.render.image_settings.color_mode = "RGBA"
    sc.view_settings.view_transform = "Standard"
    sc.cycles.transparent_max_bounces = 16
    world = bpy.data.worlds.new("w")
    world.use_nodes = True
    bg = world.node_tree.nodes["Background"]
    bg.inputs["Color"].default_value = (0.05, 0.16, 0.18, 1)
    bg.inputs["Strength"].default_value = 0.9
    sc.world = world

    cam = bpy.data.cameras.new("cam")
    cam.type = "ORTHO"
    cam.ortho_scale = 2.0
    co = bpy.data.objects.new("cam", cam)
    co.location = (0, -6, 0)
    co.rotation_euler = (math.radians(90), 0, 0)
    sc.collection.objects.link(co)
    sc.camera = co

    def light(name, kind, energy, rot, color, size=1.0, loc=(0, 0, 3)):
        ld = bpy.data.lights.new(name, kind)
        ld.energy = energy
        ld.color = color
        if kind == "SUN":
            ld.angle = math.radians(size)
        else:
            ld.size = size
        lo = bpy.data.objects.new(name, ld)
        lo.rotation_euler = rot
        lo.location = loc
        sc.collection.objects.link(lo)

    # light through the water surface, a soft fill from the viewer, a cool rim from behind
    light("key", "SUN", 4.0, (math.radians(-25), math.radians(10), 0), (1.0, 0.97, 0.88), 8)
    light("fill", "AREA", 60.0, (math.radians(90), 0, 0), (0.75, 0.9, 1.0), 4, (0, -4, -0.5))
    light("rim", "SUN", 2.5, (math.radians(140), 0, 0), (0.55, 0.85, 1.0), 10)


def render_species(idx, sp):
    m = Mesh()
    build_body(m, sp)
    build_fins(m, sp)
    rest_v = list(m.v)
    rest_f = list(m.f)
    rest_c = list(m.col)
    rest_m = list(m.mat)
    mats = [material("body", False), material("fin", True), material("pelvic", True)]
    eye = eye_material()
    bh = sp["bh"]
    eu = 0.1
    ex = NOSE + (ROOT - NOSE) * eu
    eh = height(eu, bh)
    er = bh * 0.2
    amp = 0.85 if sp["tail"] != "veil" else 0.6

    for f in range(FRAMES):
        phase = 2 * math.pi * f / FRAMES
        flap = math.sin(phase * 2)
        mm = Mesh()
        mm.v, mm.f, mm.col, mm.mat = list(rest_v), list(rest_f), list(rest_c), list(rest_m)
        fin(mm, sp, pectoral_outline(sp, flap), mat=2)
        pts, ds = spine(phase, amp)
        verts = [bend(v, pts, ds) for v in mm.v]
        me = bpy.data.meshes.new(f"fish{f}")
        me.from_pydata(verts, [], mm.f)
        for mt in mats:
            me.materials.append(mt)
        for poly, mi in zip(me.polygons, mm.mat):
            poly.material_index = mi
            poly.use_smooth = True
        ca = me.color_attributes.new("col", "FLOAT_COLOR", "POINT")
        for i, c in enumerate(mm.col):
            ca.data[i].color = lin(c[:3]) + ((c[3] if len(c) > 3 else 1.0),)
        ob = bpy.data.objects.new(f"fish{f}", me)
        bpy.context.scene.collection.objects.link(ob)
        sub = ob.modifiers.new("sub", "SUBSURF")
        sub.levels = sub.render_levels = 1
        # eye, riding the head
        ex2, ey2, _ = bend((ex, -eh * sp["wr"] * 0.62, 0), pts, ds)
        bpy.ops.mesh.primitive_uv_sphere_add(radius=er, location=(ex2, ey2 - er * 0.3, eh * 0.18), segments=24, ring_count=12)
        eo = bpy.context.active_object
        eo.data.materials.append(eye)
        bpy.ops.object.shade_smooth()

        bpy.context.scene.render.filepath = os.path.join(OUT, f"{idx}_{f:02d}.png")
        bpy.ops.render.render(write_still=True)
        bpy.data.objects.remove(ob)
        bpy.data.objects.remove(eo)


def main():
    os.makedirs(OUT, exist_ok=True)
    clear()
    scene_setup()
    only = os.environ.get("FISH_ONLY")
    for i, sp in enumerate(SPECIES):
        if only and sp["name"] != only:
            continue
        render_species(i, sp)


random.seed(1)
main()
