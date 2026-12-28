"""The 3D pieces of BMP, modelled in code. See README.md in this folder."""
import math

import bpy
import numpy as np
from mathutils import Vector
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import distance_transform_edt, gaussian_filter, zoom
from skimage.measure import marching_cubes

TEAL = "#12C6BE"
DEEP = "#007F84"
YELLOW = "#FFB515"
PEARL = "#F4F6F5"
INK = "#10181A"
CORAL = "#FF6B57"


def linear(code):
    c = [int(code[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    return [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in c]


def reset(res=512, samples=48, scale=2.5, res_y=None):
    """An empty scene with the light every piece shares: a warm key from the top
    left, a cool rim from the right."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    s.render.engine = "CYCLES"
    s.cycles.samples = samples
    s.cycles.use_denoising = True
    s.cycles.max_bounces = 6
    s.render.film_transparent = True
    s.render.resolution_x, s.render.resolution_y = res, res_y or res
    s.render.image_settings.file_format = "PNG"
    s.render.image_settings.color_mode = "RGBA"
    s.view_settings.view_transform = "Standard"
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
    s.collection.objects.link(cam)
    s.camera = cam
    cam.data.lens = 90
    cam.location = (0, -scale * 2.5, 0)
    cam.rotation_euler = (math.pi / 2, 0, 0)
    w = bpy.data.worlds.new("w")
    s.world = w
    w.use_nodes = True
    bg = w.node_tree.nodes["Background"].inputs
    bg[0].default_value = (0.80, 0.90, 1.0, 1)
    bg[1].default_value = 0.42

    def area(loc, size, power, colour, size_y=None):
        light = bpy.data.lights.new("a", "AREA")
        light.energy, light.color, light.size = power, colour, size
        if size_y:
            light.shape, light.size_y = "RECTANGLE", size_y
        o = bpy.data.objects.new("a", light)
        s.collection.objects.link(o)
        o.location = loc
        o.rotation_euler = (-Vector(loc)).to_track_quat("-Z", "Y").to_euler()

    area((-3.2, -4.2, 4.6), 2.6, 250, (1, 0.97, 0.92))
    area((4.5, -0.6, 1.8), 1.0, 170, (0.75, 0.95, 1), 5)
    area((0.5, -5, -3.5), 4, 38, (0.9, 0.95, 1))
    area((0, 3.2, 4.5), 3.5, 190, (1, 1, 1))
    return s


def material(colour, rough=0.28, metal=0.0, coat=0.6, glow=0.0, bleed=0.12):
    m = bpy.data.materials.new("m")
    m.use_nodes = True
    i = m.node_tree.nodes["Principled BSDF"].inputs
    c = (*linear(colour), 1)
    i["Base Color"].default_value = c
    i["Roughness"].default_value = rough
    i["Metallic"].default_value = metal
    i["Coat Weight"].default_value = coat
    i["Coat Roughness"].default_value = 0.08
    i["Subsurface Weight"].default_value = bleed
    i["Subsurface Radius"].default_value = c[:3]
    i["Subsurface Scale"].default_value = 0.2
    if glow:
        i["Emission Color"].default_value = c
        i["Emission Strength"].default_value = glow
    return m


def link(o):
    bpy.context.scene.collection.objects.link(o)
    return o


def group(objects, rot=(0, 0, 0), loc=(0, 0, 0), scale=1.0):
    e = link(bpy.data.objects.new("e", None))
    for o in objects:
        o.parent = e
    e.rotation_euler = [math.radians(a) for a in rot]
    e.location = loc
    e.scale = (scale,) * 3
    return e


def curve(depth, bevel):
    cu = bpy.data.curves.new("c", "CURVE")
    cu.dimensions, cu.fill_mode = "2D", "BOTH"
    cu.resolution_u = 16
    cu.extrude = max(depth / 2 - bevel, 0.0005)
    cu.bevel_depth, cu.bevel_resolution, cu.offset = bevel, 8, -bevel
    return cu


def polygon(points, depth, bevel, mat, y=0.0):
    """A closed outline in the XZ plane, extruded towards the camera."""
    cu = curve(depth, bevel)
    sp = cu.splines.new("POLY")
    sp.points.add(len(points) - 1)
    for p, (x, z) in zip(sp.points, points):
        p.co = (x, z, 0, 1)
    sp.use_cyclic_u = True
    cu.materials.append(mat)
    o = link(bpy.data.objects.new("p", cu))
    o.rotation_euler = (math.pi / 2, 0, 0)
    o.location.y = y
    return o


def rounded(points, r, steps=12):
    """Rounds the corners of a polygon."""
    out, n = [], len(points)
    for i, p in enumerate(points):
        p = Vector(p)
        a = (Vector(points[i - 1]) - p).normalized()
        b = (Vector(points[(i + 1) % n]) - p).normalized()
        half = a.angle(b) / 2
        reach = r / math.tan(half)
        centre = p + (a + b).normalized() * (r / math.sin(half))
        s, e = p + a * reach - centre, p + b * reach - centre
        turn = s.angle_signed(e)
        for k in range(steps + 1):
            t = -turn * k / steps
            c, si = math.cos(t), math.sin(t)
            q = centre + Vector((s.x * c - s.y * si, s.x * si + s.y * c))
            out.append((q.x, q.y))
    return out


def slab(w, h, depth, r, mat, bevel=0.03, y=0.0):
    x, z = w / 2, h / 2
    return polygon(rounded([(x, -z), (x, z), (-x, z), (-x, -z)], r), depth, bevel, mat, y)


def balloon(font, char, size, depth, mat, y=0.0, swell=0.0, baseline=False, dome=0.3):
    """A character blown up like a balloon, so that light has something to roll
    over. [depth] is half its thickness. It is [size] large, or with [baseline]
    has capitals [size] high and stands where it would in a line of text."""
    px = 260
    f = ImageFont.truetype(font, px)
    code = chr(char) if isinstance(char, int) else char
    box = f.getbbox(code, anchor="ls")
    pad = 60
    w, h = box[2] - box[0] + pad * 2, box[3] - box[1] + pad * 2
    im = Image.new("L", (int(w), int(h)))
    ImageDraw.Draw(im).text((pad - box[0], pad - box[1]), code, 255, f, anchor="ls")
    cap = f.getbbox("H", anchor="ls")
    ink = im.getbbox()
    unit = size / ((cap[3] - cap[1]) if baseline else max(ink[2] - ink[0], ink[3] - ink[1]))
    solid_at = np.asarray(im) > 127
    inside = distance_transform_edt(solid_at) - distance_transform_edt(~solid_at)
    d = gaussian_filter(inside, 1.2) * unit + swell
    d = zoom(d, 0.6, order=1)
    step = unit / 0.6
    broad = gaussian_filter(d, 9)
    near = np.clip(d, 0, depth)
    height = np.where(d > 0, np.sqrt(np.maximum(depth**2 - (depth - near) ** 2, 0)) + np.maximum(broad - depth, 0) * dome, d * 2)
    layers = int(height.max() / step) + 4
    level = np.arange(-layers, layers + 1) * step
    field = height[None, :, :] - np.abs(level)[:, None, None]
    verts, faces, _, _ = marching_cubes(gaussian_filter(field, 0.8), 0, spacing=(step,) * 3)
    if baseline:
        ox, oz = (pad - box[0]) * unit, (pad - box[1]) * unit
    else:
        ox, oz = (ink[0] + ink[2]) / 2 * unit, (ink[1] + ink[3]) / 2 * unit
    points = [(v[2] - ox, v[0] - layers * step, oz - v[1]) for v in verts]
    mesh = bpy.data.meshes.new("balloon")
    mesh.from_pydata(points, [], [tuple(map(int, t)) for t in faces])
    mesh.materials.append(mat)
    o = link(bpy.data.objects.new("balloon", mesh))
    o.location.y = y
    k = o.modifiers.new("s", "SMOOTH")
    k.factor, k.iterations = 0.5, 4
    for p in mesh.polygons:
        p.use_smooth = True
    bpy.context.view_layer.update()
    return o


def lathe(profile, mat, steps=128):
    """Spins (radius, y) points around the axis that points at the camera."""
    verts, faces = [], []
    n = len(profile)
    for i in range(steps):
        a = i / steps * math.tau
        verts += [(r * math.cos(a), y, r * math.sin(a)) for r, y in profile]
    for i in range(steps):
        j = (i + 1) % steps
        faces += [(i * n + k, j * n + k, j * n + k + 1, i * n + k + 1) for k in range(n - 1)]
    mesh = bpy.data.meshes.new("l")
    mesh.from_pydata(verts, [], faces)
    mesh.validate()
    o = link(bpy.data.objects.new("l", mesh))
    mesh.materials.append(mat)
    bpy.context.view_layer.objects.active = o
    o.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.mesh.remove_doubles(threshold=1e-5)
    bpy.ops.mesh.normals_make_consistent(inside=False)
    bpy.ops.object.mode_set(mode="OBJECT")
    for p in mesh.polygons:
        p.use_smooth = True
    return o


def arc(cx, cy, r, a0, a1, n=10):
    return [
        (cx + r * math.cos(math.radians(a0 + (a1 - a0) * i / n)),
         cy + r * math.sin(math.radians(a0 + (a1 - a0) * i / n)))
        for i in range(n + 1)
    ]


TRIANGLE = [(0.50, 0.0), (-0.34, 0.50), (-0.34, -0.50)]


def play_shape(size, depth, mat, y=0.0):
    pts = rounded([(x * size, z * size) for x, z in TRIANGLE], 0.11 * size)
    return polygon(pts, depth, depth * 0.42, mat, y)


def pause_shape(size, depth, mat, y=0.0):
    bars = [slab(0.26 * size, 0.86 * size, depth, 0.12 * size, mat, depth * 0.42, y) for _ in range(2)]
    bars[0].location.x, bars[1].location.x = -0.235 * size, 0.235 * size
    return bars


def coin(body, sign=PEARL):
    """A thick button with a dish on both sides: play in front, pause behind."""
    d = 0.17
    side = arc(0.93, -d, 0.07, -90, 0, 8)
    half = [(0.0, -d + 0.045), (0.735, -d + 0.045), (0.775, -d + 0.02), (0.80, -d - 0.03),
            (0.84, -d - 0.065), (0.89, -d - 0.07)] + side
    profile = half + [(r, -y) for r, y in reversed(half)]
    disc = lathe(profile, material(body, 0.25, coat=0.8))
    raised = material(sign, 0.22, coat=0.8, bleed=0.05)
    front = play_shape(0.86, 0.2, raised, -d)
    front.location.x = 0.03
    back = pause_shape(0.86, 0.2, raised, d)
    return group([disc, front, *back])


def tube(points, r, mat, flat=1.0):
    """A pipe through [points] with round ends."""
    cu = bpy.data.curves.new("t", "CURVE")
    cu.dimensions, cu.bevel_depth, cu.bevel_resolution, cu.use_fill_caps = "3D", r, 10, True
    sp = cu.splines.new("NURBS")
    sp.points.add(len(points) - 1)
    for p, q in zip(sp.points, points):
        p.co = (*q, 1)
    sp.use_endpoint_u, sp.order_u, cu.resolution_u = True, 4, 24
    cu.materials.append(mat)
    out = [link(bpy.data.objects.new("t", cu))]
    for end in (points[0], points[-1]):
        bpy.ops.mesh.primitive_uv_sphere_add(radius=r * 0.998, segments=32, ring_count=16, location=end)
        out.append(bpy.context.object)
        bpy.ops.object.shade_smooth()
        out[-1].data.materials.append(mat)
    for o in out:
        o.scale.y = flat
    return out


def sound(x, mat, r=0.10):
    """The two waves in front of a speaker whose cone ends at [x]."""
    out = []
    for reach in (0.34, 0.68):
        points = [(x + reach * math.cos(a), 0, reach * 1.05 * math.sin(a))
                  for a in (math.radians(k * 11 - 55) for k in range(11))]
        out += tube(points, r, mat)
    return out


def headphones():
    shell = material(PEARL, 0.22, coat=0.8, bleed=0.05)
    pad = material(INK, 0.55, coat=0.1, bleed=0)
    accent = material(YELLOW, 0.25, coat=0.8)
    parts = []

    band = [(0.80 * math.cos(a), 0, 0.12 + 0.86 * math.sin(a))
            for a in (math.radians(180 - k * 180 / 14) for k in range(15))]
    parts.extend(tube([(-0.80, 0, -0.18), *band, (0.80, 0, -0.18)], 0.085, shell, 1.7))
    inner = [(0.70 * math.cos(a), 0, 0.14 + 0.74 * math.sin(a))
             for a in (math.radians(150 - k * 120 / 10) for k in range(11))]
    parts.extend(tube(inner, 0.075, pad, 1.8))
    for side in (-1, 1):
        cup = [(0.0, -0.22), (0.14, -0.22)] + arc(0.23, -0.02, 0.2, -90, 0, 14) + arc(0.36, 0.02, 0.07, 0, 90, 6) + [(0.0, 0.09)]
        ring = [(0.0, -0.265), (0.17, -0.265)] + arc(0.17, -0.225, 0.04, -90, 0, 6) + [(0.21, -0.15), (0.0, -0.15)]
        soft = arc(0.31, 0.15, 0.115, -90, 180, 20)
        soft = [(0.0, 0.08)] + soft + [(0.0, 0.15)]
        for profile, mat in ((cup, shell), (ring, accent), (soft, pad)):
            o = lathe(profile, mat, 96)
            o.rotation_euler = (0, 0, math.radians(90 if side > 0 else -90))
            o.scale = (0.98, 1, 1.18)
            o.location = (side * 0.76, 0, -0.42)
            parts.append(o)
    return group(parts)


def bars(w, h, colour, y, tall):
    heights = (0.30, 0.62, 1.0, 0.72, 0.42)
    out = []
    bw = w * 0.095
    for k, share in enumerate(heights):
        b = slab(bw, max(h * tall * share, bw * 1.02), 0.03, bw / 2 - 0.001, material(colour, 0.3, glow=0.35, bleed=0), 0.008, y)
        b.location.x = (k - 2) * w * 0.165
        out.append(b)
    return out


def phone(body, screen, lit):
    parts = [
        slab(1.12, 2.16, 0.26, 0.27, material(body, 0.25, coat=0.8), 0.09),
        slab(0.96, 2.0, 0.05, 0.19, material(screen, 0.12, coat=1, bleed=0), 0.012, -0.13),
        *bars(0.96, 2.0, lit, -0.165, 0.36),
        slab(0.30, 0.085, 0.03, 0.042, material(INK, 0.3), 0.008, -0.155),
    ]
    parts[-1].location.z = 0.86
    key = slab(0.07, 0.42, 0.12, 0.03, material(body, 0.25, coat=0.8), 0.02)
    key.location = (0.58, 0, 0.36)
    return group([*parts, key])


def laptop(body, screen, lit):
    shell = material(body, 0.25, coat=0.8)
    lid = group([
        slab(2.16, 1.46, 0.13, 0.15, shell, 0.055),
        slab(1.98, 1.28, 0.03, 0.09, material(screen, 0.12, coat=1, bleed=0), 0.01, -0.068),
        *bars(1.5, 1.28, lit, -0.095, 0.5),
    ], (-13, 0, 0), (0, 0.17, 0.74))
    base = slab(2.24, 1.44, 0.17, 0.17, shell, 0.07)
    base.rotation_euler = (0, 0, 0)
    base.location = (0, -0.70, -0.02)
    well = slab(1.86, 0.66, 0.03, 0.07, material(INK, 0.5, bleed=0), 0.008)
    well.rotation_euler = (0, 0, 0)
    well.location = (0, -0.47, 0.062)
    keys = []
    white = material(PEARL, 0.35, bleed=0)
    for row in range(3):
        for k in range(9):
            q = slab(0.158, 0.158, 0.05, 0.035, white, 0.014)
            q.rotation_euler = (0, 0, 0)
            q.location = (-0.8 + k * 0.2, -0.27 - row * 0.2, 0.088)
            keys.append(q)
    pad = slab(0.62, 0.36, 0.02, 0.07, material(screen, 0.4, bleed=0), 0.006)
    pad.rotation_euler = (0, 0, 0)
    pad.location = (0, -1.10, 0.066)
    return group([lid, base, well, pad, *keys], loc=(0, 0, 0))


def melt(objects, voxel, smooth):
    """One closed skin around several overlapping solids."""
    bpy.context.view_layer.update()
    bpy.ops.object.select_all(action="DESELECT")
    for o in objects:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]
    if len(objects) > 1:
        bpy.ops.object.join()
    o = bpy.context.view_layer.objects.active
    r = o.modifiers.new("r", "REMESH")
    r.mode, r.voxel_size = "VOXEL", voxel
    bpy.ops.object.modifier_apply(modifier="r")
    if smooth:
        k = o.modifiers.new("s", "SMOOTH")
        k.factor, k.iterations = 0.5, smooth
        bpy.ops.object.modifier_apply(modifier="s")
    for p in o.data.polygons:
        p.use_smooth = True
    return o


def cloud(seed, worn=0.0, colour=PEARL):
    """A puff of smoke. As it is [worn] from 0 to 1 it breaks up into wisps."""
    import random
    rnd = random.Random(seed)
    lobes = [((0, 0, 0), 0.62, 1.15)]
    turn = rnd.uniform(0, math.tau)
    for i in range(7):
        a = turn + i / 7 * math.tau + rnd.uniform(-0.15, 0.15)
        d = rnd.uniform(0.50, 0.62)
        lobes.append(((d * math.cos(a), rnd.uniform(-0.25, 0.1), d * math.sin(a)),
                      rnd.uniform(0.27, 0.42), rnd.uniform(0.7, 1.7)))
    lobes.append(((rnd.uniform(-0.2, 0.2), -0.42, rnd.uniform(-0.1, 0.25)), 0.36, 1.5))
    skin = material(colour, 0.65, coat=0.0, bleed=0.35)
    parts = []
    for (x, y, z), r, rate in lobes:
        left = 1 - worn * rate * 0.9
        if left < 0.12:
            continue
        out = 1 + worn * 0.35
        bpy.ops.mesh.primitive_uv_sphere_add(
            radius=r * left, segments=48, ring_count=24, location=(x * out, y, z * out + worn * 0.12))
        parts.append(bpy.context.object)
        parts[-1].scale = (1 + worn * 0.5, 1, 1 - worn * 0.15)
        parts[-1].rotation_euler.y = rnd.uniform(-0.6, 0.6)
        parts[-1].data.materials.append(skin)
    return melt(parts, 0.022, 7)


def star(points, inner, mat, peak=0.42, seed=None):
    """A star folded along its spikes, so that every spike has a light side."""
    import random
    rnd = random.Random(seed)
    verts = [(0, -peak, 0), (0, peak, 0)]
    n = points * 2
    for i in range(n):
        a = i / points * math.pi + math.pi / 2
        r = (rnd.uniform(0.82, 1.06) if seed is not None else 1.0) if i % 2 == 0 else inner
        verts.append((r * math.cos(a), 0, r * math.sin(a)))
    faces = []
    for i in range(n):
        j, k = 2 + i, 2 + (i + 1) % n
        faces += [(0, k, j), (1, j, k)]
    mesh = bpy.data.meshes.new("star")
    mesh.from_pydata(verts, [], faces)
    mesh.materials.append(mat)
    o = link(bpy.data.objects.new("star", mesh))
    b = o.modifiers.new("b", "BEVEL")
    b.width, b.segments, b.limit_method = 0.03, 4, "NONE"
    return o


def solid(kind, mat):
    add = bpy.ops.mesh
    if kind == "cube":
        add.primitive_cube_add(size=1.15)
    elif kind == "gem":
        add.primitive_ico_sphere_add(subdivisions=1, radius=0.82)
    elif kind == "ring":
        add.primitive_torus_add(major_radius=0.56, minor_radius=0.22, major_segments=64, minor_segments=24)
    else:
        add.primitive_uv_sphere_add(radius=0.8, segments=64, ring_count=32)
    o = bpy.context.object
    if kind == "cube":
        b = o.modifiers.new("b", "BEVEL")
        b.width, b.segments = 0.16, 6
    if kind != "gem":
        bpy.ops.object.shade_smooth()
    o.data.materials.append(mat)
    return o


def note(mat):
    parts = []
    for x in (-0.38, 0.42):
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.27, segments=48, ring_count=24, location=(x, 0, -0.55 + (0.08 if x > 0 else 0)))
        head = bpy.context.object
        head.scale = (1.15, 0.8, 0.88)
        head.rotation_euler = (0, math.radians(-20), 0)
        bpy.ops.object.shade_smooth()
        head.data.materials.append(mat)
        stem = slab(0.13, 1.15, 0.2, 0.06, mat, 0.06)
        stem.location = (x + 0.22, 0, 0.0 + (0.08 if x > 0 else 0))
        parts += [head, stem]
    beam = slab(0.93, 0.28, 0.22, 0.07, mat, 0.07)
    beam.location = (0.24, 0, 0.55)
    beam.rotation_euler = (math.pi / 2, math.radians(-6), 0)
    return group([*parts, beam], loc=(-0.1, 0, 0))


def shoot(path):
    bpy.context.scene.render.filepath = path
    bpy.ops.render.render(write_still=True)
