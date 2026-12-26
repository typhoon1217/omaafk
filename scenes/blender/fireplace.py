# omaafk 실사풍 벽난로 영상을 만드는 Blender 장면 (제작용 도구, 런타임에는 쓰이지 않는다)
#
#   blender -b -P fireplace.py -- build  OUT_DIR     장면을 만들어 OUT_DIR/fireplace.blend 로 저장
#   blender -b OUT_DIR/fireplace.blend -P fireplace.py -- bake
#   blender -b OUT_DIR/fireplace.blend -P fireplace.py -- render [START END]
#
# 반복 재생용 이음새는 scenes/make-loop.sh 가 마지막 1초를 처음에 겹쳐서 없앤다.

import math
import os
import sys

import bpy
from mathutils import Vector

argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
STAGE = argv[0] if argv else "build"

FPS = 30
FRAMES = 11 * FPS + 30  # 10초 + 겹칠 1초 + 불이 자리 잡는 예열 1초
PREROLL = 30


def node(nt, kind, loc=(0, 0), **inputs):
    n = nt.nodes.new(kind)
    n.location = loc
    for k, v in inputs.items():
        n.inputs[k].default_value = v
    return n


def link(nt, a, b):
    nt.links.new(a, b)


def material_bricks(wall=True):
    m = bpy.data.materials.new("bricks_wall" if wall else "bricks_floor")
    m.use_nodes = True
    nt = m.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    coord = node(nt, "ShaderNodeTexCoord", (-900, 0))
    brick = node(nt, "ShaderNodeTexBrick", (-600, 100), Scale=1.0, **{"Mortar Size": 0.012, "Brick Width": 0.24, "Row Height": 0.07})
    brick.inputs["Color1"].default_value = (0.16, 0.06, 0.04, 1)
    brick.inputs["Color2"].default_value = (0.10, 0.045, 0.035, 1)
    brick.inputs["Mortar"].default_value = (0.03, 0.03, 0.03, 1)
    soot = node(nt, "ShaderNodeTexNoise", (-600, -200), Scale=3.0, Detail=8.0)
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.location = (-350, -200)
    ramp.color_ramp.elements[0].position = 0.35
    ramp.color_ramp.elements[1].position = 0.75
    mix = node(nt, "ShaderNodeMix", (-150, 100))
    mix.data_type = "RGBA"
    # 벽은 (가로, 높이), 바닥은 (x, y) 평면에 벽돌을 놓는다
    sep = node(nt, "ShaderNodeSeparateXYZ", (-800, 250))
    comb = node(nt, "ShaderNodeCombineXYZ", (-700, 250))
    link(nt, coord.outputs["Object"], sep.inputs["Vector"])
    if wall:
        add = node(nt, "ShaderNodeMath", (-750, 350))
        link(nt, sep.outputs["X"], add.inputs[0])
        link(nt, sep.outputs["Y"], add.inputs[1])
        link(nt, add.outputs[0], comb.inputs["X"])
        link(nt, sep.outputs["Z"], comb.inputs["Y"])
    else:
        link(nt, sep.outputs["X"], comb.inputs["X"])
        link(nt, sep.outputs["Y"], comb.inputs["Y"])
    link(nt, comb.outputs["Vector"], brick.inputs["Vector"])
    link(nt, coord.outputs["Object"], soot.inputs["Vector"])
    link(nt, soot.outputs["Fac"], ramp.inputs["Fac"])
    link(nt, ramp.outputs["Color"], mix.inputs["Factor"])
    mix.inputs["A"].default_value = (0.012, 0.010, 0.010, 1)  # 그을음
    link(nt, brick.outputs["Color"], mix.inputs["B"])
    link(nt, mix.outputs["Result"], bsdf.inputs["Base Color"])
    bsdf.inputs["Roughness"].default_value = 0.9
    bump = node(nt, "ShaderNodeBump", (-150, -250), Strength=0.6)
    link(nt, brick.outputs["Fac"], bump.inputs["Height"])
    link(nt, bump.outputs["Normal"], bsdf.inputs["Normal"])
    return m


def material_log():
    """껍질은 거의 검고, 갈라진 틈에서 숯불이 빛난다."""
    m = bpy.data.materials.new("log")
    m.use_nodes = True
    nt = m.node_tree
    bsdf = nt.nodes["Principled BSDF"]
    coord = node(nt, "ShaderNodeTexCoord", (-1000, 0))
    mapping = node(nt, "ShaderNodeMapping", (-800, 0))
    mapping.inputs["Scale"].default_value = (1.0, 1.0, 2.5)
    link(nt, coord.outputs["Object"], mapping.inputs["Vector"])
    cracks = node(nt, "ShaderNodeTexVoronoi", (-600, 0), Scale=7.0, Randomness=1.0)
    cracks.feature = "DISTANCE_TO_EDGE"
    link(nt, mapping.outputs["Vector"], cracks.inputs["Vector"])
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.location = (-350, 0)
    ramp.color_ramp.elements[0].position = 0.0
    ramp.color_ramp.elements[0].color = (1, 1, 1, 1)
    ramp.color_ramp.elements[1].position = 0.018
    ramp.color_ramp.elements[1].color = (0, 0, 0, 1)
    link(nt, cracks.outputs["Distance"], ramp.inputs["Fac"])
    # 천천히 숨쉬는 숯불 (4D 노이즈의 W 를 시간으로)
    glow = node(nt, "ShaderNodeTexNoise", (-600, -300), Scale=2.5, Detail=3.0)
    glow.noise_dimensions = "4D"
    glow.inputs["W"].driver_add("default_value").driver.expression = "frame / 90"
    link(nt, mapping.outputs["Vector"], glow.inputs["Vector"])
    gate = nt.nodes.new("ShaderNodeMapRange")
    gate.location = (-350, -300)
    gate.inputs["From Min"].default_value = 0.55
    gate.inputs["From Max"].default_value = 0.72
    link(nt, glow.outputs["Fac"], gate.inputs["Value"])
    mul = node(nt, "ShaderNodeMath", (-150, -100))
    mul.operation = "MULTIPLY"
    link(nt, ramp.outputs["Color"], mul.inputs[0])
    link(nt, gate.outputs["Result"], mul.inputs[1])
    bsdf.inputs["Base Color"].default_value = (0.035, 0.025, 0.018, 1)
    bsdf.inputs["Roughness"].default_value = 0.85
    bark = node(nt, "ShaderNodeTexNoise", (-600, 250), Scale=18.0, Detail=10.0)
    link(nt, mapping.outputs["Vector"], bark.inputs["Vector"])
    bb = node(nt, "ShaderNodeBump", (-150, 200), Strength=0.8)
    link(nt, bark.outputs["Fac"], bb.inputs["Height"])
    link(nt, bb.outputs["Normal"], bsdf.inputs["Normal"])
    bsdf.inputs["Emission Color"].default_value = (1.0, 0.28, 0.04, 1)
    em = node(nt, "ShaderNodeMath", (50, -100))
    em.operation = "MULTIPLY"
    em.inputs[1].default_value = 6.0
    link(nt, mul.outputs[0], em.inputs[0])
    link(nt, em.outputs[0], bsdf.inputs["Emission Strength"])
    return m


def use_gpu(scene):
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for backend in ("OPTIX", "CUDA", "HIP"):
        try:
            prefs.compute_device_type = backend
        except TypeError:
            continue
        prefs.get_devices()
        if any(d.type == backend for d in prefs.devices):
            for d in prefs.devices:
                d.use = d.type == backend
            scene.cycles.device = "GPU"
            print("render device:", backend)
            return


def build(out_dir):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps = FPS
    scene.frame_start = 1
    scene.frame_end = FRAMES

    # 벽난로: 바닥, 뒷벽, 양 옆벽
    walls, floor = material_bricks(True), material_bricks(False)

    def slab(name, loc, size, mat=walls):
        bpy.ops.mesh.primitive_cube_add(location=loc)
        o = bpy.context.object
        o.name = name
        o.scale = size
        bpy.ops.object.transform_apply(scale=True)
        o.data.materials.append(mat)
        return o

    slab("floor", (0, 0, -0.05), (1.6, 1.0, 0.05), floor)
    slab("back", (0, 0.85, 0.9), (1.6, 0.05, 1.0))
    slab("left", (-1.15, 0.2, 0.9), (0.05, 0.8, 1.0))
    slab("right", (1.15, 0.2, 0.9), (0.05, 0.8, 1.0))

    # 장작 세 개를 엇갈려 쌓는다
    log_mat = material_log()
    logs = []
    for i, (loc, rot) in enumerate([
        ((-0.15, 0.05, 0.11), (0, math.radians(90), math.radians(12))),
        ((0.2, -0.05, 0.11), (0, math.radians(90), math.radians(-18))),
        ((0.0, 0.15, 0.3), (0, math.radians(90), math.radians(3))),
    ]):
        bpy.ops.mesh.primitive_cylinder_add(vertices=24, radius=0.1 - i * 0.01, depth=1.05, location=loc, rotation=rot)
        o = bpy.context.object
        o.name = f"log{i}"
        o.data.materials.append(log_mat)
        bpy.ops.object.shade_smooth()
        logs.append(o)

    # 불을 내는 판: 장작 사이에 숨긴 납작한 판
    bpy.ops.mesh.primitive_cube_add(location=(0.02, 0.05, 0.2))
    emitter = bpy.context.object
    emitter.name = "emitter"
    emitter.scale = (0.45, 0.12, 0.06)
    bpy.ops.object.transform_apply(scale=True)
    bpy.ops.object.modifier_add(type="SUBSURF")
    emitter.modifiers[-1].levels = 2
    bpy.ops.object.modifier_apply(modifier=emitter.modifiers[-1].name)

    # 빠른 불 효과 → 영역(domain)과 불 셰이더를 만들어 준다
    bpy.ops.object.select_all(action="DESELECT")
    emitter.select_set(True)
    bpy.context.view_layer.objects.active = emitter
    bpy.ops.object.quick_smoke(style="FIRE")
    domain = bpy.context.scene.objects["Smoke Domain"]
    domain.name = "domain"
    domain.location = (0.0, 0.1, 0.95)
    domain.scale = (0.95, 0.55, 1.0)
    ds = domain.modifiers["Fluid"].domain_settings
    ds.resolution_max = int(os.environ.get("OMAAFK_RES", "128"))
    ds.cache_frame_start = 1
    ds.cache_frame_end = FRAMES
    ds.cache_type = "ALL"
    ds.cache_directory = os.path.join(out_dir, "cache")
    ds.use_noise = False
    ds.vorticity = 0.12
    ds.burning_rate = 0.85
    ds.flame_smoke = 0.25
    ds.flame_vorticity = 0.6
    ds.flame_max_temp = 2.2
    ds.use_adaptive_domain = False
    ds.use_dissolve_smoke = True
    ds.dissolve_speed = 25
    fs = emitter.modifiers["Fluid"].flow_settings
    fs.flow_type = "FIRE"
    fs.flow_behavior = "INFLOW"
    fs.surface_distance = 0.6
    fs.fuel_amount = 1.3
    fs.use_initial_velocity = True
    fs.velocity_normal = 0.4
    # 판 표면에서 연료가 고르지 않게 나오도록 무작위 텍스처
    tex = bpy.data.textures.new("fuel", type="CLOUDS")
    tex.noise_scale = 0.18
    fs.use_texture = True
    fs.noise_texture = tex
    fs.texture_map_type = "AUTO"
    fs.texture_offset = 0.0
    fs.keyframe_insert("texture_offset", frame=1)
    fs.texture_offset = 1.0
    fs.keyframe_insert("texture_offset", frame=FRAMES)
    emitter.hide_render = True

    # 불 셰이더: 연기는 옅고 어둡게, 불꽃은 flame 속성으로 또렷하게 빛낸다
    nt = domain.active_material.node_tree
    pv = next(n for n in nt.nodes if n.type == "PRINCIPLED_VOLUME")
    pv.inputs["Density"].default_value = 0.35
    pv.inputs["Color"].default_value = (0.02, 0.02, 0.02, 1)
    pv.inputs["Blackbody Intensity"].default_value = 0.0
    attr = nt.nodes.new("ShaderNodeAttribute")
    attr.attribute_name = "flame"
    attr.location = (-700, -200)
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.location = (-450, -100)
    els = ramp.color_ramp.elements
    els[0].position, els[0].color = 0.0, (0.25, 0.02, 0.0, 1)
    els[1].position, els[1].color = 1.0, (1.0, 0.85, 0.55, 1)
    e = els.new(0.35); e.color = (0.9, 0.18, 0.01, 1)
    e = els.new(0.65); e.color = (1.0, 0.45, 0.06, 1)
    link(nt, attr.outputs["Fac"], ramp.inputs["Fac"])
    link(nt, ramp.outputs["Color"], pv.inputs["Emission Color"])
    pw = nt.nodes.new("ShaderNodeMath"); pw.operation = "POWER"; pw.inputs[1].default_value = 1.6
    pw.location = (-450, -350)
    gain = nt.nodes.new("ShaderNodeMath"); gain.operation = "MULTIPLY"; gain.inputs[1].default_value = 45.0
    gain.location = (-250, -350)
    link(nt, attr.outputs["Fac"], pw.inputs[0])
    link(nt, pw.outputs[0], gain.inputs[0])
    link(nt, gain.outputs[0], pv.inputs["Emission Strength"])

    # 불이 벽을 비추는 빛 (천천히 일렁인다)
    bpy.ops.object.light_add(type="POINT", location=(0.0, -0.1, 0.55))
    light = bpy.context.object
    light.data.color = (1.0, 0.45, 0.15)
    light.data.shadow_soft_size = 0.35
    d = light.data.driver_add("energy").driver
    d.expression = "40 + 9*sin(frame/7.3) + 6*sin(frame/3.1 + 1.7)"
    bpy.ops.object.light_add(type="AREA", location=(0, -2.5, 1.2))
    fill = bpy.context.object
    fill.data.energy = 1.5
    fill.data.color = (0.5, 0.55, 0.7)
    fill.data.size = 3
    fill.rotation_euler = (math.radians(80), 0, 0)

    # 카메라: 앞에서 살짝 내려다본다
    bpy.ops.object.camera_add(location=(0, -3.3, 1.0))
    cam = bpy.context.object
    cam.data.lens = 46
    target = Vector((0, 0.2, 0.58))
    cam.rotation_euler = (target - cam.location).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam

    world = bpy.data.worlds.new("world")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs["Color"].default_value = (0, 0, 0, 1)
    scene.world = world

    # 렌더: Cycles + GPU + 노이즈 제거
    scene.render.engine = "CYCLES"
    use_gpu(scene)
    scene.cycles.samples = int(os.environ.get("OMAAFK_SAMPLES", "16"))
    scene.cycles.use_denoising = True
    scene.cycles.volume_step_rate = 4.0
    scene.cycles.volume_max_steps = 256
    scene.cycles.max_bounces = 4
    scene.render.resolution_x = 1280  # make-loop.sh 가 1080p 로 키운다 (불은 원래 부드럽다)
    scene.render.resolution_y = 720
    scene.render.resolution_percentage = int(os.environ.get("OMAAFK_PCT", "100"))
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.look = "AgX - Punchy"
    scene.render.image_settings.file_format = "PNG"
    scene.render.filepath = os.path.join(out_dir, "frames", "f_")
    bpy.ops.wm.save_as_mainfile(filepath=os.path.join(out_dir, "fireplace.blend"))
    print("built", os.path.join(out_dir, "fireplace.blend"))


def bake():
    domain = bpy.data.objects["domain"]
    with bpy.context.temp_override(object=domain, active_object=domain, selected_objects=[domain]):
        bpy.ops.fluid.bake_all()
    bpy.ops.wm.save_mainfile()
    print("baked")


def render(start, end):
    scene = bpy.context.scene
    scene.frame_start = start
    scene.frame_end = end
    use_gpu(scene)
    bpy.ops.render.render(animation=True)


if STAGE == "build":
    build(os.path.abspath(argv[1] if len(argv) > 1 else "."))
elif STAGE == "bake":
    bake()
elif STAGE == "render":
    s = int(argv[1]) if len(argv) > 1 else PREROLL + 1
    e = int(argv[2]) if len(argv) > 2 else FRAMES
    render(s, e)
