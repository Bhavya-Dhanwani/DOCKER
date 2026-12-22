"""The launch film's shots, filmed in Blender with the page's own whale (renders/whale.json, see whale.ts).

    blender -b --factory-startup -P shots.py -- <shot> [--still SECONDS] [--size 1280] [--last FRAME] [--paths 12, or 0 for a quick look in Eevee] [--samples 14]

Each shot is a function: it builds its set and returns move(t), which places things t seconds in.
Frames go to renders/<shot>/0001.jpg and on; those already there are kept, so a stopped render carries on.
"""
import json
import math
import os
import random
import sys

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector, noise

HERE = os.path.dirname(os.path.abspath(__file__))
ARGS = sys.argv[sys.argv.index('--') + 1:]
opt = lambda name, d: type(d)(ARGS[ARGS.index(name) + 1]) if name in ARGS else d
FPS, SECONDS = 24, 4.0
LIME, PAPER, NIGHT = (0.62, 1.0, 0.045), (0.86, 0.86, 0.82), (0.004, 0.0045, 0.006)
WHALE = json.load(open(os.path.join(HERE, 'renders', 'whale.json')))
W, H, D = 2.3, 1.5, 1.7  # a crate: wide, high, deep

random.seed(4)
S = bpy.context.scene
for o in list(bpy.data.objects):
    bpy.data.objects.remove(o)
moving, swarms = [], []

ease = lambda x: (lambda x: x * x * (3 - 2 * x))(min(1, max(0, x)))
mix = lambda a, b, x: a + (b - a) * x


def bounce(x):
    x = min(1, max(0, x))
    for a, b, c in ((1 / 2.75, 0, 0), (2 / 2.75, 1.5, 0.75), (2.5 / 2.75, 2.25, 0.9375), (9, 2.625, 0.984375)):
        if x < a:
            return 7.5625 * (x - b / 2.75) ** 2 + c


# ---------------------------------------------------------------- things
def material(name, color, rough=0.5, metal=0.0, glow=0.0, coat=0.0, bump=0.0, scale=6.0, vertex=False, grime=0.0):
    m = bpy.data.materials.new(name)
    n, l = m.node_tree.nodes, m.node_tree.links
    p = n['Principled BSDF']
    p.inputs['Base Color'].default_value = (*color, 1)
    p.inputs['Roughness'].default_value = rough
    p.inputs['Metallic'].default_value = metal
    p.inputs['Coat Weight'].default_value = coat
    p.inputs['Coat Roughness'].default_value = 0.08
    if glow:
        p.inputs['Emission Color'].default_value = (*color, 1)
        p.inputs['Emission Strength'].default_value = glow
    if vertex:
        a = n.new('ShaderNodeAttribute')
        a.attribute_name = 'shade'
        mul = n.new('ShaderNodeVectorMath')
        mul.operation = 'MULTIPLY'
        mul.inputs[0].default_value = color
        l.new(a.outputs['Color'], mul.inputs[1])
        l.new(mul.outputs[0], p.inputs['Base Color'])
    if bump or grime:
        c = n.new('ShaderNodeTexCoord')
        t = n.new('ShaderNodeTexNoise')
        t.inputs['Scale'].default_value = scale
        t.inputs['Detail'].default_value = 8
        l.new(c.outputs['Object'], t.inputs['Vector'])
        if bump:
            b = n.new('ShaderNodeBump')
            b.inputs['Strength'].default_value = bump
            l.new(t.outputs[0], b.inputs['Height'])
            l.new(b.outputs[0], p.inputs['Normal'])
        if grime:  # rust and streaks: darker, rougher patches
            r = n.new('ShaderNodeMapRange')
            r.inputs['From Min'].default_value, r.inputs['From Max'].default_value = 0.42, 0.62
            l.new(t.outputs[0], r.inputs[0])
            x = n.new('ShaderNodeMix')
            x.data_type = 'RGBA'
            x.inputs[6].default_value = (*color, 1)
            x.inputs[7].default_value = (*[c * (1 - grime) for c in color], 1)
            l.new(r.outputs[0], x.inputs[0])
            l.new(x.outputs[2], p.inputs['Base Color'])
    return m


def obj(name, data, parent=None, mat=None, at=(0, 0, 0)):
    o = bpy.data.objects.new(name, data)
    S.collection.objects.link(o)
    o.parent = parent
    o.location = at
    if mat:
        data.materials.clear()
        data.materials.append(mat)
    return o


def mesh(name, part, smooth=True):
    v = np.array(part['v'], np.float32).reshape(-1, 3)
    f = np.array(part['f'], np.int32).reshape(-1, 3)
    m = bpy.data.meshes.new(name)
    m.from_pydata(v.tolist(), [], f.tolist())
    if 'c' in part:
        a = m.attributes.new('shade', 'FLOAT_COLOR', 'POINT')
        c = np.repeat(np.array(part['c'], np.float32)[:, None], 4, 1)
        a.data.foreach_set('color', c.ravel())
    m.shade_smooth() if smooth else m.shade_flat()
    m.validate()
    return m


def box(name, w, d, h, mat, at=(0, 0, 0), parent=None, bevel=0.0):
    m = bpy.data.meshes.new(name)
    x, y, z = w / 2, d / 2, h / 2
    m.from_pydata([(-x, -y, -z), (x, -y, -z), (x, y, -z), (-x, y, -z), (-x, -y, z), (x, -y, z), (x, y, z), (-x, y, z)], [],
                  [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)])
    o = obj(name, m, parent, mat, at)
    if bevel:
        b = o.modifiers.new('b', 'BEVEL')
        b.width, b.segments = bevel, 3
        b.harden_normals = True
        m.shade_smooth()
    return o


def empty(at=(0, 0, 0), parent=None):
    o = obj('empty', None, parent, at=at)
    moving.append(o)
    return o


INK = material('ink', (0.006, 0.006, 0.007), 0.22, coat=0.6)
SKIN = material('skin', PAPER, 0.32, coat=0.8, vertex=True, bump=0.02, scale=3)
SKIN2 = material('skin2', PAPER, 0.32, coat=0.8)
GLINT = material('glint', (1, 1, 1), 0.3, glow=1.2)
STEEL = material('steel', (0.05, 0.052, 0.058), 0.45, 0.8, bump=0.15, scale=9)
CRATE = {
    'paper': material('crate', PAPER, 0.42, coat=0.2, bump=0.05, scale=4, grime=0.35),
    'lime': material('lime', (0.52, 0.95, 0.03), 0.4, coat=0.3, bump=0.05, scale=4, grime=0.3),
    'grey': material('grey', (0.045, 0.046, 0.052), 0.55, 0.3, bump=0.1, scale=4, grime=0.6),
    'dark': material('dark', (0.014, 0.015, 0.018), 0.5, 0.3, bump=0.1, scale=4, grime=0.5),
}
LAMP = material('lamp', LIME, glow=9)
SLOTS = mesh('slots', WHALE['slots'])


def crate(kind='paper', at=(0, 0, 0), s=1.0, parent=None, lit=None, still=False, squash=1.0):
    g = obj('crate', None, parent, at=at)
    g.scale = (s, s, s * squash)
    if not still:
        moving.append(g)
    box('box', W, D, H, CRATE[kind], parent=g, bevel=0.07)
    o = obj('slots', SLOTS, g)
    o.material_slots[0].link = 'OBJECT' if o.material_slots else 'DATA'
    if o.material_slots:
        o.material_slots[0].material = lit or INK
    return g


SLOTS.materials.append(INK)


def whale(at=(0, 0, 0), s=1.0, cargo=3, kind='paper', turn=0.0):
    """Looks along -x. Returns its parts by name."""
    g = empty(at)
    g.scale = (s,) * 3
    g.rotation_euler = (0, 0, turn)
    obj('body', mesh('body', WHALE['body']), g, SKIN)
    rx, ry = WHALE['root']
    tail = empty((rx, 0, ry), g)
    obj('flukes', mesh('tail', WHALE['tail']), tail, SKIN2)
    shades = empty((0, 0, 0), g)
    obj('ink', mesh('ink', WHALE['ink'], False), shades, INK)
    obj('glint', mesh('glint', WHALE['glint'], False), shades, GLINT)
    obj('smile', mesh('smile', WHALE['smile']), g, INK)
    deck = lambda x: 1.72 - 0.045 * (x + 3.7) - 0.02 * max(0, x - 1) ** 2
    spots = [(-1.55, deck(-1.55) + 0.73), (0.98, deck(0.98) + 0.73), (-0.25, deck(-0.25) + 2.27)]
    crates = [crate(kind, (x, 0, z), parent=g) for x, z in spots[:cargo]]
    return dict(g=g, tail=tail, shades=shades, crates=crates, spots=spots, at=Vector(at), turn=turn)


def swim(w, t, lift=0.0, phase=0.0, rough=1.0):
    g = w['g']
    g.location = w['at'] + Vector((0, 0, lift + rough * 0.28 * math.sin(t * 1.5 + phase)))
    g.rotation_euler = (rough * 0.05 * math.sin(t * 1.1 + phase), rough * 0.06 * math.cos(t * 1.5 + phase), w['turn'] + 0.02 * math.sin(t * 0.7))
    w['tail'].rotation_euler = (0.3 * math.sin(t * 2.4 + phase), 0, 0.16 * math.sin(t * 2.4 + phase))


def words(text, size, mat, at, turn=(math.pi / 2, 0, 0), deep=0.12, face='ExtendedBold', parent=None):
    c = bpy.data.curves.new(text, 'FONT')
    c.font = bpy.data.fonts.load(os.path.join(HERE, '..', 'src', 'fonts', f'PPFormula-{face}.ttf'), check_existing=True)
    c.body, c.size, c.extrude, c.space_character = text, size, deep * size, 0.94
    c.bevel_depth, c.bevel_resolution = 0.008 * size, 2
    c.align_x, c.align_y = 'CENTER', 'CENTER'
    o = obj(text, c, parent, mat, at)
    o.rotation_euler = turn
    return o


def sea(size=70, wave=1.0, res=14, copies=3, chop=1.1, at=(0, 0, 0), speed=1.0, foam=0.0):
    copies = min(3, copies)  # more of it does not show through the fog
    m = bpy.data.meshes.new('sea')
    m.from_pydata([(0, 0, 0)], [], [])
    o = obj('sea', m, at=(at[0] - size * (copies - 1) / 2, at[1] - size * (copies - 1) / 2, at[2]))
    k = o.modifiers.new('ocean', 'OCEAN')
    k.geometry_mode = 'GENERATE'
    k.repeat_x = k.repeat_y = copies
    k.resolution = k.viewport_resolution = min(13, res)
    k.spatial_size, k.wave_scale, k.choppiness, k.wind_velocity = size, wave, chop, 9
    k.wave_scale_min = 0.02
    k.random_seed = 3
    k.use_foam, k.foam_layer_name, k.foam_coverage = True, 'foam', foam
    w = bpy.data.materials.new('water')
    n, l = w.node_tree.nodes, w.node_tree.links
    p = n['Principled BSDF']
    p.inputs['Base Color'].default_value = (0.0035, 0.009, 0.013, 1)
    p.inputs['Roughness'].default_value = 0.09
    p.inputs['IOR'].default_value = 1.34
    g = n.new('ShaderNodeNewGeometry')
    t = n.new('ShaderNodeTexNoise')
    t.inputs['Scale'].default_value, t.inputs['Detail'].default_value = 1.6, 6
    t.noise_dimensions = '4D'
    t.name = 'ripple'
    l.new(g.outputs['Position'], t.inputs['Vector'])
    b = n.new('ShaderNodeBump')
    b.inputs['Strength'].default_value, b.inputs['Distance'].default_value = 0.35, 0.25
    l.new(t.outputs[0], b.inputs['Height'])
    l.new(b.outputs[0], p.inputs['Normal'])
    a = n.new('ShaderNodeAttribute')
    a.attribute_name = 'foam'
    x = n.new('ShaderNodeMix')
    x.data_type = 'RGBA'
    x.inputs[6].default_value, x.inputs[7].default_value = (0.0035, 0.009, 0.013, 1), (0.55, 0.6, 0.62, 1)
    f = n.new('ShaderNodeMath')
    f.operation = 'MULTIPLY'
    f.use_clamp = True
    l.new(a.outputs['Fac'], f.inputs[0])
    l.new(t.outputs[0], f.inputs[1])
    l.new(f.outputs[0], x.inputs[0])
    l.new(x.outputs[2], p.inputs['Base Color'])
    m.materials.append(w)
    end = int(SECONDS * FPS) + 1
    for v, fr in ((1.0, 1), (1.0 + SECONDS * speed, end)):
        k.time = v
        k.keyframe_insert('time', frame=fr)
        t.inputs['W'].default_value = v * 0.35
        t.inputs['W'].keyframe_insert('default_value', frame=fr)
    return o


def straight():
    """Everything runs at an even pace: the easing is in the numbers."""
    for a in bpy.data.actions:
        for lay in a.layers:
            for st in lay.strips:
                for bag in st.channelbags:
                    for c in bag.fcurves:
                        for k in c.keyframe_points:
                            k.interpolation = 'LINEAR'


def wet_ground(size=300, rough=0.22):
    m = material('ground', (0.012, 0.0125, 0.014), rough, bump=0.12, scale=0.9)
    n, l = m.node_tree.nodes, m.node_tree.links
    # puddles
    t = n.new('ShaderNodeTexNoise')
    t.inputs['Scale'].default_value = 0.16
    c = n.new('ShaderNodeTexCoord')
    l.new(c.outputs['Object'], t.inputs['Vector'])
    r = n.new('ShaderNodeMapRange')
    r.inputs[1].default_value, r.inputs[2].default_value, r.inputs[3].default_value, r.inputs[4].default_value = 0.42, 0.6, 0.03, 0.42
    l.new(t.outputs[0], r.inputs[0])
    l.new(r.outputs[0], n['Principled BSDF'].inputs['Roughness'])
    return box('ground', size, size, 0.2, m, (0, 0, -0.1))


def light(kind, at, power, color=(1, 1, 1), size=1.0, aim=None, spot=0.8, blend=0.4):
    d = bpy.data.lights.new('light', kind)
    d.energy, d.color = power, color
    if kind == 'AREA':
        d.shape, d.size = 'DISK', size
    elif kind == 'SPOT':
        d.spot_size, d.spot_blend, d.shadow_soft_size = spot, blend, size
    elif kind == 'SUN':
        d.angle = size
    else:
        d.shadow_soft_size = size
    o = obj('light', d, at=at)
    if aim is not None:
        o.rotation_euler = (Vector(aim) - Vector(at)).to_track_quat('-Z', 'Y').to_euler()
    moving.append(o)
    return o


def night(sky=0.02, fog=0.012, tint=(0.5, 0.62, 0.8), glow=0.3):
    w = bpy.data.worlds.new('night')
    S.world = w
    n, l = w.node_tree.nodes, w.node_tree.links
    bg = n['Background']
    c = n.new('ShaderNodeTexCoord')
    s = n.new('ShaderNodeSeparateXYZ')
    r = n.new('ShaderNodeValToRGB')
    l.new(c.outputs['Generated'], s.inputs[0])
    l.new(s.outputs['Z'], r.inputs[0])
    r.color_ramp.elements[0].color = (*[x * glow for x in tint], 1)
    r.color_ramp.elements[1].position = 0.35
    r.color_ramp.elements[1].color = (*[x * 0.03 for x in tint], 1)
    l.new(r.outputs[0], bg.inputs['Color'])
    bg.inputs['Strength'].default_value = sky / 0.02 * 0.2
    S['fog'], S['haze'] = fog, [x * glow * sky / 0.02 * 0.2 for x in tint]


def haze():
    """Everything fades into the colour of the horizon the further off it is (far quicker than real fog)."""
    for m in bpy.data.materials:
        if not m.node_tree or m.name.startswith('beam'):
            continue
        n, l = m.node_tree.nodes, m.node_tree.links
        out = next((x for x in n if x.type == 'OUTPUT_MATERIAL'), None)
        if not out or not out.inputs[0].links:
            continue
        far, fall, power, inv = n.new('ShaderNodeCameraData'), n.new('ShaderNodeMath'), n.new('ShaderNodeMath'), n.new('ShaderNodeMath')
        fall.operation, power.operation, inv.operation = 'MULTIPLY', 'EXPONENT', 'SUBTRACT'
        fall.inputs[1].default_value, inv.inputs[0].default_value = -S['fog'], 1
        l.new(far.outputs['View Distance'], fall.inputs[0])
        l.new(fall.outputs[0], power.inputs[0])
        l.new(power.outputs[0], inv.inputs[1])
        air, both = n.new('ShaderNodeEmission'), n.new('ShaderNodeMixShader')
        air.inputs[0].default_value = (*S['haze'], 1)
        l.new(inv.outputs[0], both.inputs[0])
        l.new(out.inputs[0].links[0].from_socket, both.inputs[1])
        l.new(air.outputs[0], both.inputs[2])
        l.new(both.outputs[0], out.inputs[0])


def beam(lamp, length, wide, power, color=(1, 1, 0.85)):
    """The light of a lamp seen in the air: a cone that is brightest at the lamp and has no edge."""
    k = 48
    m = bpy.data.meshes.new('beam')
    turn = [i / k * math.tau for i in range(k)]
    m.from_pydata([(0.1 * math.cos(a), 0.1 * math.sin(a), 0) for a in turn] + [(wide * math.cos(a), wide * math.sin(a), -length) for a in turn], [],
                  [(i, (i + 1) % k, k + (i + 1) % k, k + i) for i in range(k)])
    m.shade_smooth()
    x = bpy.data.materials.new('beam')
    x.surface_render_method = 'BLENDED'
    n, l = x.node_tree.nodes, x.node_tree.links
    c, s, r, e, f, g, t, add = [n.new('ShaderNode' + z) for z in ('TexCoord', 'SeparateXYZ', 'MapRange', 'Emission', 'LayerWeight', 'Math', 'BsdfTransparent', 'AddShader')]
    l.new(c.outputs['Object'], s.inputs[0])
    l.new(s.outputs['Z'], r.inputs[0])
    r.interpolation_type = 'SMOOTHERSTEP'
    r.inputs[1].default_value, r.inputs[2].default_value, r.inputs[3].default_value, r.inputs[4].default_value = -length, 0, 0, power
    soft = n.new('ShaderNodeMath')
    soft.operation, soft.inputs[1].default_value = 'POWER', 3
    face = n.new('ShaderNodeMath')
    face.operation, face.inputs[0].default_value = 'SUBTRACT', 1
    f.inputs[0].default_value = 0.5
    l.new(f.outputs['Facing'], face.inputs[1])
    l.new(face.outputs[0], soft.inputs[0])
    g.operation = 'MULTIPLY'
    l.new(r.outputs[0], g.inputs[0])
    l.new(soft.outputs[0], g.inputs[1])
    e.inputs[0].default_value = (*color, 1)
    l.new(g.outputs[0], e.inputs[1])
    l.new(e.outputs[0], add.inputs[0])
    l.new(t.outputs[0], add.inputs[1])
    l.new(add.outputs[0], next(z for z in n if z.type == 'OUTPUT_MATERIAL').inputs[0])
    o = obj('beam', m, lamp, x)
    o.visible_shadow = False


def swarm(n, mat, place):
    """n drops as one mesh: place(t) gives where each is, how it moves and how big it is; they stretch the way they fly."""
    m = bpy.data.meshes.new('swarm')
    ball = bpy.data.meshes.new('ball')
    b = bmesh.new()
    bmesh.ops.create_icosphere(b, subdivisions=2 if n < 400 else 1, radius=1)
    b.to_mesh(ball)
    unit = np.array([v.co for v in ball.vertices])
    tri = np.array([p.vertices for p in ball.polygons])
    k = len(unit)
    m.from_pydata(np.zeros((n * k, 3)).tolist(), [], (tri[None] + np.arange(n)[:, None, None] * k).reshape(-1, 3).tolist())
    o = obj('swarm', m, mat=mat)
    m.shade_smooth()

    def tell(t):
        at, vel, r, long = place(t)
        sp = np.linalg.norm(vel, axis=1, keepdims=True) + 1e-6
        d = vel / sp
        u = np.cross(d, [0.31, 0.95, 0.02])
        u /= np.linalg.norm(u, axis=1, keepdims=True) + 1e-6
        v = np.cross(d, u)
        r = np.asarray(r).reshape(-1, 1)
        L = r + sp * long
        pts = at[:, None] + (u * r)[:, None] * unit[None, :, :1] + (v * r)[:, None] * unit[None, :, 1:2] + (d * L)[:, None] * unit[None, :, 2:]
        m.vertices.foreach_set('co', pts.astype(np.float32).ravel())
        m.update()

    swarms.append(tell)
    return o


def rain(n=1500, area=(40, 40, 22), centre=(0, 0, 8), wind=(-3, 1, -26)):
    rng = np.random.default_rng(1)
    base = rng.random((n, 3)) * area
    wind = np.array(wind, float)
    mat = material('rain', (0.6, 0.7, 0.85), 0.2, glow=0.35)

    def place(t):
        p = (base + wind * t) % area
        return p - np.array(area) / 2 + centre, np.repeat(wind[None], n, 0), np.full(n, 0.008), 0.011

    return swarm(n, mat, place)


def dust(n=350, area=(14, 14, 8), centre=(0, 0, 3), size=0.012, glow=1.0, color=(1, 1, 0.9)):
    rng = np.random.default_rng(2)
    base, drift = rng.random((n, 3)) * area, (rng.random((n, 3)) - 0.5) * 0.5
    r = size * (0.4 + rng.random(n))
    mat = material('dust', color, glow=glow)
    return swarm(n, mat, lambda t: ((base + drift * t) % area - np.array(area) / 2 + centre, drift, r, 0))


WATERDROP = material('drop', (0.75, 0.85, 0.95), 0.05, glow=0.12, coat=1)


def splash(n, at, born=0.0, up=11.0, out=5.0, size=0.05, ring=1.6, seed=5, last=0.5):
    """Water thrown up from `at`: each drop leaves within `last` seconds and falls back."""
    rng = np.random.default_rng(seed)
    a = rng.random(n) * 2 * np.pi
    way = np.stack([np.cos(a), np.sin(a), np.zeros(n)], 1)
    force = rng.random(n) ** 1.6
    v = way * (out * (0.25 + 0.75 * rng.random(n)))[:, None]
    v[:, 2] = up * (0.25 + 0.75 * force)
    from_ = np.array(at) + way * (ring * (0.6 + 0.6 * rng.random(n)))[:, None]
    go = born + rng.random(n) * last
    r = size * (0.25 + rng.random(n) ** 3 * 1.6)

    def place(t):
        s = np.clip(t - go, 0, None)[:, None]
        p = from_ + v * s + np.array([0, 0, -4.9]) * s * s
        vel = v + np.array([0, 0, -9.8]) * s
        gone = (t < go) | (p[:, 2] < at[2] - 1.5)
        return p, vel, np.where(gone, 0, r), np.where(gone, 0, 0.012)[:, None]

    return swarm(n, WATERDROP, place)


CAM = bpy.data.cameras.new('camera')
cam = obj('camera', CAM)
S.camera = cam


def film(at, to, lens=50, stop=2.8, focus=None, shake=0.02, t=0.0, roll=0.0):
    """The camera, held by hand: it breathes a little."""
    k = lambda s: noise.noise(Vector((t * 0.7, s, 1.7)))
    at = Vector(at) + Vector((k(1), k(2), k(3))) * shake * 4
    aim = Vector(to) + Vector((k(4), k(5), k(6))) * shake * 6
    cam.location = at
    cam.rotation_euler = ((aim - at).to_track_quat('-Z', 'Y').to_matrix() @ Matrix.Rotation(roll + k(7) * shake * 0.3, 3, 'Z')).to_euler()
    CAM.lens = lens
    CAM.dof.use_dof = True
    CAM.dof.aperture_fstop = stop
    CAM.dof.focus_distance = (Vector(focus if focus is not None else to) - at).length


# ---------------------------------------------------------------- shots
def heavy():
    """A freighter so loaded that it sits to its rail in a storm: what Docker Desktop takes on a disk."""
    night(0.03, 0.013, (0.45, 0.5, 0.6), glow=0.5)
    sea(60, 2.1, 15, 4, 1.35, speed=1.5, foam=0.25)
    ship = empty()
    hull = material('hull', (0.02, 0.021, 0.024), 0.5, 0.4, bump=0.25, scale=2.2, grime=0.75)
    box('hull', 34, 7.4, 5, hull, (0, 0, 0.2), ship, 0.5)
    box('rail', 34.2, 7.6, 0.25, STEEL, (0, 0, 2.7), ship)
    box('bridge', 3.2, 7, 6.4, hull, (15, 0, 5.6), ship, 0.15)
    for y in (-2.2, 0, 2.2):
        box('window', 0.1, 1.2, 0.5, material('win', (1, 0.55, 0.2), glow=7), (13.36, y, 7.6), ship)
    for i in range(37):
        layer, n = divmod(i, 14)
        col, row = divmod(n, 2)
        c = crate('grey' if (i * 7) % 5 else 'dark', (-12.4 + col * 3.7, -1.55 + row * 3.1, 3.95 + layer * 2.35), 1.55, ship, still=True)
        c.rotation_euler = (0, 0, random.uniform(-0.02, 0.02))
    words('3,670 MB', 3.7, material('paint', PAPER, 0.6, glow=0.10, grime=0.5), (-2.4, -3.72, 0.75), deep=0.004, parent=ship)
    rain(2600, (60, 50, 30), (0, -12, 10), (-9, 2, -27))
    light('AREA', (-26, 26, 26), 60000, (0.6, 0.75, 1), 14, (0, 0, 2))
    light('AREA', (-20, -34, 13), 11000, (0.75, 0.85, 1), 9, (-3, 0, 1))
    light('SPOT', (13, -1, 11), 9000, (1, 0.5, 0.18), 0.3, (0, -2, 4), 1.2)
    red = light('POINT', (15, -1, 11), 900, (1, 0.06, 0.03), 0.2)

    def move(t):
        ship.location = (mix(1.5, -1.5, t / 4), 0, -0.55 + 0.55 * math.sin(t * 1.3))
        ship.rotation_euler = (0.07 * math.sin(t * 1.05 + 0.6), 0.05 * math.sin(t * 1.3 + 1.2), 0.02)
        red.data.energy = 2500 if (t * 1.1) % 1 < 0.25 else 60
        film((mix(-13, -9, t / 4), -30, 1.9), (-2, 0, 3.2), 34, 2.8, (-3, -3.7, 1), 0.07, t)

    return move


def breach():
    """The whale comes out of the sea with its load, against the moon."""
    night(0.03, 0.009, (0.4, 0.55, 0.8), glow=0.55)
    sea(60, 1.1, 15, 4, 1.2, speed=1.1, foam=0.12)
    w = whale((0, 0, 0), 1.0, 3)
    words('20 MB', 6.4, material('sign', (0.42, 0.95, 0.0), 0.35, glow=1.4), (-1.8, 15, 3.1), deep=0.08)
    splash(9000, (0.2, 0, 0), 0.35, 12.5, 5.5, 0.03, 2.3, last=0.9)
    splash(9000, (-6.6, 0, 0), 2.72, 10.5, 8.5, 0.033, 2.6, seed=9, last=0.5)
    light('AREA', (-3, 34, 15), 52000, (0.65, 0.8, 1), 9, (0, 0, 3))
    light('AREA', (-14, -16, 9), 2300, (0.9, 0.95, 1), 7, (0, 0, 4))
    light('AREA', (12, -6, 2), 1500, LIME, 4, (0, 0, 4))

    def move(t):
        s = (t - 0.3) / 2.55  # in the air
        x = mix(3.4, -6.4, min(1.25, max(-0.2, s)))
        z = -4.6 + 11.6 * (1 - (2 * s - 1) ** 2) if s > -0.1 else -9
        w['g'].location = (x, 0, z)
        w['g'].rotation_euler = (0.12 * math.sin(t * 2), mix(0.95, -0.85, min(1.2, max(0, s))), 0.18)
        w['tail'].rotation_euler = (0, 0.3 * math.sin(t * 5), 0.25 * math.sin(t * 6))
        for i, c in enumerate(w['crates']):  # the load lifts off its back a little at the top
            x0, z0 = w['spots'][i]
            c.location = (x0, 0, z0 + 0.35 * (1 + i * 0.4) * max(0, math.sin(min(1, max(0, s)) * math.pi)) ** 3)
        film((mix(-3.5, -5, t / 4), -20, 1.3), (mix(0.6, -3.2, ease(t / 3.6)), 0, mix(2.6, 4.9, ease(t / 1.5)) - 2.4 * ease((t - 2.1) / 1.4)), 27, 2.8, (x, 0, 2), 0.05, t)

    return move


def containers():
    """A crane sets a crate down on its back."""
    night(0.02, 0.022, (0.4, 0.5, 0.62), glow=0.35)
    sea(50, 0.45, 14, 3, 1.0)
    w = whale((0, 0, 1.3), 1.0, 2)
    load = crate('lime', (0, 0, 9))
    hook = empty((0, 0, 9))
    for x in (-0.95, 0.95):
        for y in (-0.65, 0.65):
            v = Vector((x, y, -1.55))
            c = box('chain', 0.05, 0.05, v.length, STEEL, v / 2, hook)
            c.rotation_euler = v.to_track_quat('Z', 'Y').to_euler()
    box('block', 0.5, 0.4, 0.55, STEEL, (0, 0, 0.2), hook, 0.05)
    box('stripe', 0.52, 0.42, 0.14, LAMP, (0, 0, 0.2), hook)
    box('rope', 0.06, 0.06, 40, STEEL, (0, 0, 20.4), hook)
    for i in range(7):  # the quay behind, out of focus
        box('post', 0.4, 0.4, 26, STEEL, (-22 + i * 8, 26, 9))
        light('POINT', (-22 + i * 8, 25, 9 + (i % 3) * 3), 900, (1, 0.62, 0.28) if i % 3 else LIME, 0.35)
    rain(900, (24, 24, 16), (0, -3, 6), (-2, 1, -22))
    beam(light('SPOT', (1.5, 3, 17), 9000, (0.95, 1, 0.85), 0.5, (0, 0, 1), 0.55), 18, 5, 0.12)
    light('AREA', (-9, -11, 7), 1300, (0.75, 0.85, 1), 5, (0, 0, 2))
    light('AREA', (9, 7, 5), 2200, LIME, 3, (0, 0, 2))

    def move(t):
        x0, z0 = w['spots'][2]
        down = ease(t / 2.15)
        land = max(0, t - 2.1)
        dip = -0.32 * math.exp(-land * 2.4) * math.sin(land * 7) if land else 0
        swim(w, t, 0.1 + dip, rough=0.35)
        sway = 0.07 * (1 - down) * math.sin(t * 3)
        top = w['g'].location.z + z0
        z = mix(8.4, top, down) if t < 2.15 else top
        load.location = (x0 + sway * 5, 0, z)
        load.rotation_euler = (0, sway, 0.25 * (1 - down))
        off = ease((t - 2.7) / 1.2)
        hook.location = (x0 + sway * 5, 0, z + 2.25 + off * 6)
        hook.rotation_euler = (0, sway, 0.25 * (1 - down) + off * 0.5)
        film((mix(-6.6, -5, t / 4), mix(-10.5, -9.2, t / 4), mix(4.2, 2.6, ease(t / 3))), (-0.4, 0, mix(3.9, 2.6, ease(t / 2.4))), 26, 1.6, (-0.3, -0.9, 3), 0.02, t)

    return move


def builds():
    """Layers slam down on each other under one hard lamp."""
    night(0.01, 0.03, (0.3, 0.34, 0.4), 0.12)
    wet_ground()
    n, h = 8, 0.36
    slabs = [crate('lime' if i % 3 == 1 else 'paper', s=1.25, squash=h / H) for i in range(n)]
    dust(900, (12, 12, 8), (0, 0, 3.4), 0.006, 1.6)
    rng = np.random.default_rng(3)
    puff = [(rng.random(150) * 2 * np.pi, 1 + rng.random(150) * 3.2, rng.random(150)) for _ in range(n)]
    at = [0.15 + i * 0.4 for i in range(n)]

    def grit(t):
        P, V, R = [], [], []
        for i, (a, v, u) in enumerate(puff):
            s = max(0, t - at[i] - 0.2)
            way = np.stack([np.cos(a), np.sin(a), 0.5 * u], 1)
            far = (1 - np.exp(-3.2 * s)) / 3.2
            P.append(way * [1.45, 1.05, 0] + way * (v * far * 2)[:, None] + [0, 0, (i + 0.1) * h * 1.25])
            V.append(way * (v * math.exp(-3.2 * s))[:, None])
            R.append((0.006 + 0.014 * u) * (0 < s < 1.1) * max(0, 1 - s / 1.1))
        return np.concatenate(P), np.concatenate(V), np.concatenate(R), 0.02

    swarm(150 * n, material('spark', (1, 0.9, 0.55), glow=22), grit)
    beam(light('SPOT', (1.5, -2.5, 12.5), 15000, (1, 0.98, 0.9), 0.25, (0, 0, 0.8), 0.5, 0.25), 13, 3.2, 0.12)
    light('AREA', (-8, 6, 2.4), 700, LIME, 3, (0, 0, 1.4))
    light('AREA', (7, -8, 5), 900, (0.6, 0.75, 1), 4, (0, 0, 1.4))

    def move(t):
        hit = 0
        for i, s in enumerate(slabs):
            x = (t - at[i]) / 0.2
            s.location = (0, 0, (i + 0.5) * h * 1.26 + 9 * (1 - min(1, max(0, x)) ** 2))
            s.rotation_euler = (0, 0, (0.5 if i % 2 else -0.5) * (1 - min(1, max(0, x))) + 0.05 * noise.noise(Vector((i * 9.1, 0, 0))))
            if x > 1:
                hit += math.exp(-(t - at[i] - 0.2) * 9) * math.sin((t - at[i]) * 70)
        a = -1.15 + t * 0.16
        r = mix(8.4, 7, t / 4)
        film((r * math.cos(a), r * math.sin(a), mix(0.8, 2.6, ease(t / 4)) + hit * 0.05), (0, 0, mix(0.7, 1.9, ease(t / 3.4)) + hit * 0.03), 40, 1.4, (0.8, -0.9, 1.6), 0.02, t)

    return move


def compose():
    """Three crates on a dark quay; one switch and they light up in turn."""
    night(0.012, 0.03, (0.3, 0.4, 0.5), 0.2)
    wet_ground()
    lamps, crates, glow = [], [], []
    for i, x in enumerate((-3.6, 0, 3.6)):
        m = material(f'lit{i}', LIME, glow=0.01)
        crates.append(crate('dark', (x, 0.4 * (i % 2), 0.95), 1.25, lit=m))
        lamps.append(m.node_tree.nodes['Principled BSDF'].inputs['Emission Strength'])
        glow.append([light('POINT', (x, -2 + 0.4 * (i % 2), 0.9), 0, LIME, 0.5), light('POINT', (x, 2.4, 1), 0, LIME, 0.6)])
    for i in range(9):
        crate('dark', (-16 + i * 4, 9 + (i % 3), 0.95), 1.25, still=True)
        if i % 2:
            crate('dark', (-16 + i * 4, 9 + (i % 3), 2.85), 1.25, still=True)
    rain(1500, (26, 26, 14), (0, -3, 6), (-1.5, 0.5, -20))
    light('AREA', (-5, 16, 14), 2600, (0.55, 0.7, 1), 8, (0, 0, 1))
    light('AREA', (0, -14, 9), 130, (0.6, 0.7, 1), 8, (0, 0, 1))

    def move(t):
        for i in range(3):
            s = t - (0.7 + i * 0.6)
            on = 0 if s < 0 else (0.15 if 0.06 < s < 0.12 or 0.2 < s < 0.24 else 1)  # a tube that flickers on
            lamps[i].default_value = 0.01 + 9 * on
            lamps[i].keyframe_insert('default_value', frame=S.frame_current)
            for g in glow[i]:
                g.data.energy = 330 * on
        film((mix(-4.6, 1.4, ease(t / 4)), mix(-7.6, -11.4, ease(t / 4)), mix(0.9, 1.5, t / 4)), (mix(-2.4, 0, ease(t / 3)), 0, 1.05), 35, 1.4, (mix(-2.6, 0, ease(t / 3)), -1, 1), 0.02, t)

    return move


def networks():
    """Crates adrift, tied together by lines of light."""
    night(0.02, 0.012, (0.35, 0.5, 0.62), glow=0.3)
    sea(50, 0.75, 14, 4, 1.0)
    spots = [(-7, 1, 0.3), (-1, -3, -0.2), (5.4, 0.5, 0.5), (-3.5, 8, 0.9), (3.5, 8.6, -0.5), (11.5, 6.5, 0.2), (-12.5, 7.5, 0.6), (0.5, 16, 0.4), (9.5, 16.5, 0.1), (-9, 17, -0.4)]
    boxes = [crate('paper', (x, y, 0), 1.0) for x, y, _ in spots]
    for b in boxes:
        box('lamp', 0.12, 0.12, 0.5, LAMP, (0, 0, 1), b)
    ties = [(0, 1), (1, 2), (0, 3), (2, 4), (3, 4), (4, 5), (3, 6), (4, 7), (5, 8), (6, 9), (7, 8), (1, 4), (7, 9)]
    k = 46
    ends = lambda t: [Vector((x, y, 1.15 + 0.35 * math.sin(t * 1.3 + p * 7))) for x, y, p in spots]

    def beads(t, pulses):
        e, P, R = ends(t), [], []
        for j, (a, b) in enumerate(ties):
            for i in range(k if not pulses else 3):
                u = ((i + 0.5) / k) if not pulses else (i / 3 + t * 0.42 + j * 0.13) % 1
                p = e[a].lerp(e[b], u)
                p.z += 0.25 + (0.9 if pulses else 0.9) * 4 * u * (1 - u)
                P.append(p)
                R.append((0.15 if pulses else 0.028) * (1 if not pulses else math.sin(u * math.pi) ** 0.3))
        P = np.array(P)
        return P, np.zeros_like(P) + [0, 0, 1e-3], np.array(R), 0

    swarm(len(ties) * k, material('line', LIME, glow=5), lambda t: beads(t, False))
    swarm(len(ties) * 3, material('pulse', (0.85, 1, 0.5), glow=40), lambda t: beads(t, True))
    shine = [light('POINT', (0, 0, 2), 130, LIME, 0.3) for _ in range(8)]
    light('AREA', (-20, 34, 20), 26000, (0.6, 0.78, 1), 12, (0, 6, 0))
    light('AREA', (-12, -14, 10), 700, (0.8, 0.9, 1), 6, (0, 0, 0))

    def move(t):
        e = ends(t)
        for i, b in enumerate(boxes):
            b.location = e[i] - Vector((0, 0, 0.75))
            b.rotation_euler = (0.1 * math.sin(t * 1.1 + i), 0.1 * math.cos(t * 1.3 + i * 2), i * 0.7 + 0.05 * t)
        for j, g in enumerate(shine):
            a, b = ties[j]
            u = (t * 0.42 + j * 0.13) % 1
            g.location = e[a].lerp(e[b], u) + Vector((0, 0, 0.3 + 3.6 * u * (1 - u)))
        film((mix(-9, -3.5, t / 4), -14, mix(5.4, 4.2, t / 4)), (mix(-1, 0.8, t / 4), 3, 0.6), 34, 2, (-0.5, -2, 1), 0.03, t)

    return move


def kubernetes():
    """A fleet from the air: one leads, and one drops back into line."""
    night(0.03, 0.006, (0.4, 0.55, 0.7), glow=0.5)
    sea(70, 0.9, 15, 4, 1.1, speed=1.1, foam=0.1)
    line = [(0, 0), (7.5, 6.4), (7.5, -6.4), (15, 12.8), (15, -12.8), (15.5, 0), (23, 6.4), (23, -6.4)]
    pod = [whale((x, y, 0.2), 1.0, 3, 'lime' if not i else 'paper') for i, (x, y) in enumerate(line)]
    light('AREA', (-26, 30, 26), 60000, (0.65, 0.8, 1), 12, (6, 0, 0))
    light('AREA', (-16, -24, 18), 9000, (0.9, 0.95, 1), 10, (4, 0, 0))
    rng = np.random.default_rng(6)
    m = 900
    u, side, far = rng.random((8, m)), np.sign(rng.random((8, m)) - 0.5), rng.random((8, m))

    def wake(t):  # foam sliding back along both sides
        P, R = [], []
        for i, w in enumerate(pod):
            back_ = (u[i] + t * 0.42) % 1
            x = w['g'].location.x - 3.9 + back_ * 13
            y = w['g'].location.y + side[i] * (0.35 + 1.55 * np.minimum(1, back_ * 4) + back_ * 2.2 + far[i] * 0.4)
            z = 0.15 + 0.5 * far[i] * np.exp(-back_ * 7) + 0.1 * np.sin(x + t)
            P.append(np.stack([x, y, z], 1))
            R.append((0.016 + 0.03 * far[i] ** 3) * (1 - back_))
        P = np.concatenate(P)
        return P, np.zeros_like(P) + [6, 0, 0], np.concatenate(R), 0.02

    swarm(8 * m, material('foam', (0.8, 0.86, 0.9), 0.8, glow=0.25), wake)

    def move(t):
        for i, w in enumerate(pod):
            late = 5 * (1 - ease((t - 0.2) / 2.8)) if i == 2 else 0
            w['at'] = Vector((line[i][0] + late, line[i][1] - late * 0.7, 0.95))
            w['turn'] = 0.25 * (late / 5)
            swim(w, t, 0, i * 1.7, 0.8)
        film((mix(-17, -13, t / 4), mix(-15, -9, t / 4), mix(9, 12.5, ease(t / 4))), (mix(4, 7.5, t / 4), 0, 0.4), 30, 4, (0, 0, 1), 0.05, t, roll=mix(0.05, -0.03, t / 4))

    return move


def images():
    """Down an alley of stacked containers, every one an image that runs."""
    night(0.02, 0.022, (0.4, 0.5, 0.6), 0.5)
    wet_ground(400)
    names = ['nginx', 'postgres', 'redis', 'node', 'python', 'mongo', 'mysql', 'alpine', 'ubuntu', 'golang', 'rabbitmq', 'grafana', 'traefik', 'rust', 'php', 'debian', 'mariadb', 'caddy']
    white, black = material('w', PAPER, 0.6, glow=0.05), material('b', (0.012, 0.012, 0.013), 0.6)
    kinds = ['paper', 'grey', 'lime', 'dark', 'paper', 'grey', 'dark', 'paper']
    k = 0
    for row in range(17):
        for way in (-1, 1):
            for level in range(4):
                kind = random.choice(kinds)
                y, z = -6 + row * 6.3, 1.36 + level * 2.72
                b = box('box', 2.5, 5.9, 2.62, CRATE[kind], (way * 4.6, y, z), bevel=0.06)
                for i in range(13):  # its ribs
                    box('rib', 0.08, 0.16, 2.2, CRATE[kind], (-way * 1.27, -2.6 + i * 0.433, 0), b)
                if level < 3 and row < 13:
                    words(names[k % len(names)], 1.25, black if kind in ('paper', 'lime') else white, (way * 3.24, y, z), (math.pi / 2, 0, -way * math.pi / 2), 0.004)
                k += 1
    for i in range(6):
        light('POINT', (0.8 * (-1) ** i, 6 + i * 15, 10.5), 2600, (1, 0.93, 0.8) if i % 2 else LIME, 0.4)
    light('AREA', (0, 104, 8), 60000, (0.7, 0.85, 1), 9, (0, 0, 2))
    light('AREA', (0, -16, 7), 500, (0.8, 0.9, 1), 5, (0, 6, 2))
    rain(1600, (14, 60, 14), (0, 16, 6), (0, -3, -22))

    def move(t):
        y = -13 + 17 * (0.4 * t / 4 + 0.6 * ease(t / 4.6))
        film((mix(-1.3, 0.9, ease(t / 4)), y, mix(1.1, 2.1, ease(t / 4))), (mix(1.5, -0.5, ease(t / 3.6)), y + 12, 3.1), 24, 2.2, (2, y + 8, 3), 0.03, t, roll=mix(-0.05, 0.04, ease(t / 4)))

    return move


def api():
    """A lighthouse calls; the whale turns up, and the beam goes over its glasses."""
    night(0.02, 0.04, (0.35, 0.45, 0.6), glow=0.32)
    sea(60, 0.9, 15, 4, 1.1, foam=0.05)
    rock = material('rock', (0.02, 0.02, 0.022), 0.8, bump=0.8, scale=1.2)
    for i in range(16):
        b = box('rock', random.uniform(2, 5), random.uniform(2, 5), random.uniform(1.5, 3.2), rock, (19 + random.uniform(-4, 4), 9 + random.uniform(-4, 4), random.uniform(0, 1)), bevel=0.3)
        b.rotation_euler = [random.random() for _ in 'xyz']
    white = material('tower', (0.5, 0.5, 0.48), 0.6, grime=0.5, bump=0.1)
    for i in range(6):
        r = 1.75 - i * 0.14
        bpy.ops.mesh.primitive_cylinder_add(vertices=40, radius=r, depth=1.5, location=(19, 9, 2.2 + i * 1.5))
        bpy.context.object.data.materials.append(white if i % 2 else CRATE['dark'])
    bpy.ops.mesh.primitive_cylinder_add(vertices=24, radius=0.75, depth=1.5, location=(19, 9, 11.4))
    bpy.context.object.data.materials.append(material('bulb', (1, 1, 0.8), glow=60))
    bpy.ops.mesh.primitive_cone_add(vertices=24, radius1=1.35, depth=1.2, location=(19, 9, 12.7))
    bpy.context.object.data.materials.append(CRATE['dark'])
    beams = [light('SPOT', (19, 9, 11.4), 1500000, (1, 1, 0.82), 0.12, (0, 0, 0), 0.13, 0.3) for _ in range(2)]
    for b in beams:
        beam(b, 70, 5, 0.9)
    light('POINT', (19, 9, 11.4), 5000, (1, 1, 0.8), 0.5)
    w = whale((0, 0, 0.9), 1.0, 3, turn=0.35)
    light('AREA', (-16, 26, 14), 15000, (0.55, 0.72, 1), 9, (0, 0, 1))
    light('AREA', (-10, -10, 6), 420, (0.7, 0.85, 1), 5, (0, 0, 1))
    flash = light('SPOT', (-5, -16, 8), 0, (1, 1, 0.82), 0.4, (-2.5, 0, 1), 0.5)

    def move(t):
        up = ease(t / 1.7)
        swim(w, t, mix(-5.2, 0.1, up), rough=0.8)
        a = -2.7 + (t - 2.45) * 0.95  # over the whale as the flash comes
        for i, b in enumerate(beams):
            q = a + i * math.pi
            b.rotation_euler = Vector((math.cos(q), math.sin(q), -0.13)).to_track_quat('-Z', 'Y').to_euler('XYZ', b.rotation_euler)  # the near turn, or the blur smears a full one
        flash.data.energy = 26000 * math.exp(-((t - 2.45) / 0.28) ** 2)
        film((mix(-9.6, -8.4, t / 4), mix(-11.5, -10.2, t / 4), 1.7), (mix(2.4, 0.4, ease(t / 2.4)), 2, mix(4.6, 2.8, ease(t / 2.4))), 28, 2.4, (-2.4, -1, 1), 0.04, t)

    return move


def end():
    """The last shot: the whale, its name, and the glasses coming down."""
    night(0.03, 0.012, (0.42, 0.55, 0.75), glow=0.6)
    sea(60, 0.55, 15, 4, 1.0, foam=0.03)
    w = whale((0, 0, 1.15), 1.0, 3, turn=0.32)
    word = [words(s, 4.6, material(s, (0.42, 0.95, 0.0), 0.35, glow=1.1), (x, 9, 5.6), deep=0.07) for s, x in (('Sasta', -8.6), ('Docker', 8.9))]
    moving.extend(word)
    light('AREA', (4, 40, 22), 60000, (0.7, 0.84, 1), 12, (0, 0, 3))
    light('AREA', (-10, -14, 9), 3000, (1, 0.98, 0.94), 6, (0, 0, 1.5))
    light('AREA', (0, 6, 5), 900, LIME, 7, (0, 0, 1))
    dust(500, (30, 24, 12), (0, -2, 6), 0.02, 0.8)

    def move(t):
        swim(w, t, 0, rough=0.5)
        down = min(1, max(0, (t - 0.6) / 1.5))
        step = math.floor(down * 14) / 14  # in steps, as in the video everyone knows
        w['shades'].location = (0, 0, (1 - step) * 7)
        w['shades'].rotation_euler = (0, -(1 - step) * 1.4, 0)
        for i, o in enumerate(word):
            o.location.z = mix(-3.2, 5.7, ease((t - 0.1 - i * 0.25) / 1.7)) + 0.1 * math.sin(t * 1.4 + i)
        film((mix(-1.2, 0, ease(t / 4)), mix(-19.5, -22.5, ease(t / 4)), mix(1.7, 2.2, t / 4)), (0, 0, mix(2.6, 3.5, ease(t / 3))), 30, 2.8, (-2, -1, 1.2), 0.02, t)

    return move


# ---------------------------------------------------------------- filming
shot = ARGS[0]
move = globals()[shot]()
haze()
wide = opt('--size', 1280)
S.render.engine = 'BLENDER_EEVEE'
S.render.resolution_x, S.render.resolution_y, S.render.resolution_percentage = wide, wide * 9 // 16, 100
S.render.fps, S.frame_start, S.frame_end = FPS, 1, int(SECONDS * FPS)
S.render.image_settings.file_format = 'JPEG'
S.render.image_settings.quality = 95
S.view_settings.view_transform = 'AgX'
S.view_settings.look = 'AgX - Medium High Contrast'
S.view_settings.exposure = opt('--exposure', 0.2)
e = S.eevee
e.taa_render_samples = opt('--samples', 14)
e.use_raytracing = opt('--trace', 1) > 0
e.ray_tracing_method = 'SCREEN'
e.ray_tracing_options.resolution_scale = '2'
S.render.use_motion_blur = 'blur' in dir(e) or True
S.render.motion_blur_shutter = 0.35
if opt('--paths', 12) > 0:  # Cycles, on the processor: real light, and no graphics driver to spoil frames. 0 is Eevee, for a quick look
    if os.name == 'nt':  # whoever is at the computer goes first
        import ctypes
        ctypes.windll.kernel32.SetPriorityClass(ctypes.c_void_p(-1), 0x4000)
    S.render.engine = 'CYCLES'
    S.cycles.device, S.cycles.samples, S.cycles.use_denoising = 'CPU', int(opt('--paths', 12)), True
    S.cycles.max_bounces, S.cycles.transparent_max_bounces = 4, 12
    S.cycles.caustics_reflective = S.cycles.caustics_refractive = False

still = opt('--still', -1.0)
frames = [round(still * FPS) + 1] if still >= 0 else range(1, int(opt('--last', S.frame_end)) + 1)
for f in ([frames[0] - 1, frames[0], frames[0] + 1] if still >= 0 else range(0, S.frame_end + 2)):
    S.frame_set(f)
    move((f - 1) / FPS)
    for o in moving + [cam]:
        o.keyframe_insert('location', frame=f)
        o.keyframe_insert('rotation_euler', frame=f)
        if isinstance(o.data, bpy.types.Light):
            o.data.keyframe_insert('energy', frame=f)
    CAM.dof.keyframe_insert('focus_distance', frame=f)
straight()
bpy.app.handlers.frame_change_pre.append(lambda s, *_: [tell((s.frame_current - 1) / FPS) for tell in swarms])

folder = os.path.join(HERE, 'renders', opt('--to', shot))
os.makedirs(folder, exist_ok=True)
for f in frames:
    path = os.path.join(folder, f'still{still:g}.jpg' if still >= 0 else f'{f:04d}.jpg')
    if still < 0 and os.path.exists(path):
        continue
    S.frame_set(f)
    S.render.filepath = os.path.join(folder, 'now.jpg')  # a frame cut short by a crash must not count as made
    bpy.ops.render.render(write_still=True)
    os.replace(S.render.filepath, path)
