import bpy
import bmesh
import math
from mathutils import Vector

SPECIES_PARAMS = {
    'north_american_beaver': {
        'head_len': 1.00, 'head_w': 1.04, 'head_h': 1.03, 'cheek': 1.08,
        'body_len': 1.00, 'arch': 1.00, 'rump_w': 1.04,
        'tail_len': 1.00, 'tail_w': 1.04, 'snout_slope': 1.00,
    },
    'eurasian_beaver': {
        'head_len': 1.15, 'head_w': 0.90, 'head_h': 0.95, 'cheek': 0.78,
        'body_len': 1.06, 'arch': 1.03, 'rump_w': 0.94,
        'tail_len': 1.14, 'tail_w': 0.74, 'snout_slope': 0.80,
    },
}

BASE_PROFILE = [
    (-1.08, .11, .35, .20),
    (-0.98, .25, .52, .16),
    (-0.84, .41, .73, .14),
    (-0.66, .52, .91, .14),
    (-0.46, .56, 1.01, .14),
    (-0.24, .54, 1.02, .15),
    (-0.02, .48, .98, .17),
    ( 0.16, .42, .93, .21),
    ( 0.30, .37, .88, .27),
    ( 0.42, .33, .86, .34),
    ( 0.54, .34, .89, .38),
    ( 0.66, .35, .92, .40),
    ( 0.78, .32, .89, .42),
    ( 0.89, .26, .84, .45),
    ( 0.97, .19, .78, .48),
    ( 1.02, .12, .72, .51),
    ( 1.04, .05, .67, .55),
    ( 1.05, .01, .63, .58),
]

FRONT_DIGITS = [
    (-.042, .405, -.086, .478),
    (-.030, .435, -.050, .558),
    (-.007, .448, -.013, .585),
    ( .017, .442,  .027, .568),
    ( .038, .428,  .060, .522),
]

def params_for(species='north_american_beaver'):
    return SPECIES_PARAMS.get(species, SPECIES_PARAMS['north_american_beaver'])

def xyz(p):
    return (p[0], -p[2], p[1])

def smooth(a, b, x):
    t = max(0.0, min(1.0, (x - a) / (b - a)))
    return t * t * (3.0 - 2.0 * t)

def interpolate(values, t):
    i = min(len(values) - 2, int(t))
    u = t - i
    a = values[max(0, i - 1)]
    b = values[i]
    c = values[i + 1]
    d = values[min(len(values) - 1, i + 2)]
    return tuple(
        0.5 * ((2 * b[k]) + (-a[k] + c[k]) * u + (2 * a[k] - 5 * b[k] + 4 * c[k] - d[k]) * u * u + (-a[k] + 3 * b[k] - 3 * c[k] + d[k]) * u * u * u)
        for k in range(len(b))
    )

def finish(name, verts, faces):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata([xyz(v) for v in verts], [], faces)
    mesh.update()
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    for face in mesh.polygons:
        face.use_smooth = True
    return obj

def profile_for(species='north_american_beaver'):
    sp = params_for(species)
    out = []
    for z, w, t, b in BASE_PROFILE:
        nz = 0.44 + (z - 0.44) * sp['head_len'] if z > 0.44 else z * sp['body_len']
        head_m = smooth(0.42, 0.64, z)
        rump_m = smooth(0.10, -0.50, z)
        nw = w * (1.0 + (sp['head_w'] - 1.0) * head_m) * (1.0 + (sp['rump_w'] - 1.0) * rump_m)
        nt = t + (sp['arch'] - 1.0) * 0.45 * math.exp(-((z + 0.32) / 0.38) ** 2)
        if z > 0.44:
            nt = b + (nt - b) * sp['head_h']
            nt -= (1.0 - sp['snout_slope']) * 0.08 * smooth(0.68, 0.98, z)
        out.append((nz, nw, nt, b))
    return out

def landmarks_for(species='north_american_beaver'):
    sp = params_for(species)
    hz = lambda z: 0.44 + (z - 0.44) * sp['head_len']
    bz = lambda z: z * sp['body_len']
    hw = sp['head_w']
    hh = sp['head_h']
    rw = sp['rump_w']
    return {
        'eye': (0.242 * hw, 0.770 * hh + 0.012, hz(0.775)),
        'ear': (0.278 * hw, 0.854 * hh + 0.008, hz(0.575)),
        'nose': (0.0, 0.678 * hh - (1.0 - sp['snout_slope']) * 0.042, hz(1.042)),
        'mouth': (0.0, 0.500 * hh, hz(0.985)),
        'incisor': (0.024, 0.486 * hh, hz(0.985)),
        'lower_incisor': (0.019, 0.458 * hh, hz(0.952)),
        'jaw': (0.0, 0.495 * hh, hz(0.745)),
        'head': (0.0, 0.640, hz(0.455)),
        'chest': (0.0, 0.560, bz(0.155)),
        'torso': (0.0, 0.500, bz(-0.270)),
        'tail_root': (0.0, 0.275, bz(-1.000)),
        'hips': [
            (-0.270, 0.410, bz(0.215)), (0.270, 0.410, bz(0.215)),
            (-0.405 * rw, 0.425, bz(-0.550)), (0.405 * rw, 0.425, bz(-0.550)),
        ],
        'knees': [
            (-0.295, 0.235, bz(0.165)), (0.295, 0.235, bz(0.165)),
            (-0.435 * rw, 0.255, bz(-0.370)), (0.435 * rw, 0.255, bz(-0.370)),
        ],
        'feet': [
            (-0.285, 0.068, bz(0.345)), (0.285, 0.068, bz(0.345)),
            (-0.430 * rw, 0.064, bz(-0.525)), (0.430 * rw, 0.064, bz(-0.525)),
        ],
    }

def body(species='north_american_beaver'):
    sp = params_for(species)
    prof = profile_for(species)
    lm = landmarks_for(species)
    sections = [interpolate(prof, i / 3.0) for i in range((len(prof) - 1) * 3 + 1)]
    around = 48
    verts = []
    faces = []
    weights = []
    eye_x, eye_y, eye_z = lm['eye']
    head_z0 = lm['head'][2]
    for z, width, top, bottom in sections:
        z_norm = (z - 0.44) / sp['head_len'] + 0.44 if z > 0.44 else z / sp['body_len']
        for j in range(around):
            a = math.tau * j / around
            c = math.cos(a)
            s = math.sin(a)
            head_f = smooth(0.44, 0.70, z_norm)
            muzzle_f = smooth(0.76, 0.96, z_norm)
            torso_f = 1.0 - smooth(0.18, 0.46, z_norm)
            power = 0.78 if muzzle_f > 0.3 else 0.85 if head_f > 0.3 else 0.93
            pear = 1.0 + 0.08 * torso_f * max(0.0, -s) * (1.0 - 0.45 * max(0.0, -s))
            spine_taper = 1.0 - 0.09 * torso_f * max(0.0, s) ** 2
            x = width * pear * spine_taper * math.copysign(abs(c) ** power, c)
            mid_ratio = 0.46 if torso_f > 0.5 else 0.49
            middle = bottom + (top - bottom) * mid_ratio
            if s >= 0.0:
                y = middle + (top - middle) * (s ** (0.86 if head_f > 0.4 else 0.95))
                if head_f > 0.2 and s > 0.55:
                    crown_flat = smooth(0.50, 0.78, z_norm) * (1.0 - smooth(0.80, 0.96, z_norm))
                    y -= 0.012 * crown_flat * ((s - 0.55) / 0.45) ** 2 * (1.0 - 0.6 * abs(c))
            else:
                belly_flat = 0.86 if torso_f > 0.4 else 0.92
                y = middle - (middle - bottom) * ((-s) ** belly_flat)
            neck_pinch = math.exp(-((z_norm - 0.41) / 0.095) ** 2)
            x *= 1.0 - 0.065 * neck_pinch * (abs(c) ** 1.6)
            y -= 0.020 * neck_pinch * max(0.0, s) ** 2
            haunch = math.exp(-((z_norm + 0.52) / 0.24) ** 2 - ((y - 0.48) / 0.28) ** 2)
            x += math.copysign(0.036 * sp['rump_w'] * haunch * (abs(c) ** 2.0), x)
            flank_hollow = math.exp(-((z_norm + 0.12) / 0.12) ** 2 - ((y - 0.46) / 0.22) ** 2)
            x -= math.copysign(0.022 * flank_hollow * (abs(c) ** 2.0), x)
            shoulder = math.exp(-((z_norm - 0.20) / 0.14) ** 2 - ((y - 0.52) / 0.22) ** 2)
            x += math.copysign(0.030 * shoulder * (abs(c) ** 2.0), x)
            cheek = math.exp(-((z_norm - 0.66) / 0.12) ** 2 - ((y - 0.57) / 0.13) ** 2)
            x += math.copysign(0.032 * sp['cheek'] * cheek * (abs(c) ** 2.4), x)
            brow = math.exp(-((z - (eye_z - 0.015)) / 0.075) ** 2 - ((y - (eye_y + 0.055)) / 0.034) ** 2)
            if abs(x) > 0.13:
                x += math.copysign(0.024 * brow, x)
            orbit = math.exp(-((z - eye_z) / 0.060) ** 2 - ((y - eye_y) / 0.050) ** 2)
            if z > head_z0 and abs(x) > 0.15:
                x -= math.copysign(0.035 * orbit, x)
            whisker_pad = math.exp(-((abs(x) - 0.110 * sp['head_w']) / 0.082) ** 2 - ((y - (lm['nose'][1] - 0.068)) / 0.078) ** 2) * smooth(0.76, 0.96, z_norm)
            philtrum = math.exp(-(x / 0.030) ** 2 - ((y - (lm['nose'][1] - 0.075)) / 0.068) ** 2) * smooth(0.84, 0.98, z_norm)
            nz = z + 0.062 * whisker_pad - 0.022 * philtrum
            chin_w = smooth(0.74, 0.90, z_norm) * smooth(lm['mouth'][1] + 0.03, lm['mouth'][1] - 0.05, y)
            if chin_w > 0.0:
                y -= 0.022 * chin_w * (1.0 - abs(c) * 0.5)
            verts.append((x, y, nz))
            head_w = smooth(0.32, 0.55, z_norm)
            chest_w = smooth(-0.18, 0.24, z_norm) * (1.0 - head_w)
            torso_w = max(0.0, 1.0 - head_w - chest_w)
            jaw_w = head_w * smooth(0.64, 0.82, z_norm) * smooth(lm['mouth'][1] + 0.025, lm['mouth'][1] - 0.045, y)
            w_dict = {}
            if torso_w > 0.001:
                w_dict['Torso'] = torso_w
            if chest_w > 0.001:
                w_dict['Chest'] = chest_w
            if head_w - jaw_w > 0.001:
                w_dict['Head'] = head_w - jaw_w
            if jaw_w > 0.001:
                w_dict['Jaw'] = jaw_w
            weights.append(w_dict)
    holes = []
    bz = lambda v: v * sp['body_len']
    for side in [-1, 1]:
        angles = (27, 34) if side < 0 else (38, 45)
        for front, zrange in [(True, (bz(0.06), bz(0.35))), (False, (bz(-0.80), bz(-0.36)))]:
            r0 = min(range(len(sections)), key=lambda i: abs(sections[i][0] - zrange[0]))
            r1 = min(range(len(sections)), key=lambda i: abs(sections[i][0] - zrange[1]))
            holes.append((r0, r1, *angles, side, front))
    for i in range(len(sections) - 1):
        for j in range(around):
            if any(r0 <= i < r1 and a0 <= j < a1 for r0, r1, a0, a1, _, _ in holes):
                continue
            faces.append((i * around + j, i * around + (j + 1) % around, (i + 1) * around + (j + 1) % around, (i + 1) * around + j))
    faces.extend([tuple(reversed(range(around))), tuple((len(sections) - 1) * around + j for j in range(around))])
    socket_verts = set()
    rw = sp['rump_w']
    for r0, r1, a0, a1, side, front in holes:
        upper = ('Front' if front else 'Hind') + ('.L' if side < 0 else '.R')
        lower = 'Shin' + upper
        foot = 'Foot' + upper
        boundary = [i * around + a0 for i in range(r0, r1 + 1)]
        boundary += [r1 * around + j for j in range(a0 + 1, a1 + 1)]
        boundary += [i * around + a1 for i in range(r1 - 1, r0 - 1, -1)]
        boundary += [r0 * around + j for j in range(a1 - 1, a0, -1)]
        socket_verts.update(boundary)
        if front:
            path = [
                (0.305, 0.365, bz(0.215), 0.138, 0.148),
                (0.298, 0.235, bz(0.178), 0.105, 0.112),
                (0.290, 0.140, bz(0.260), 0.068, 0.072),
                (0.285, 0.068, bz(0.345), 0.050, 0.036),
                (0.285, 0.044, bz(0.405), 0.056, 0.026),
                (0.285, 0.038, bz(0.440), 0.058, 0.023),
                (0.285, 0.034, bz(0.460), 0.036, 0.017),
                (0.285, 0.032, bz(0.470), 0.010, 0.008),
            ]
        else:
            path = [
                (0.430 * rw, 0.390, bz(-0.545), 0.172, 0.188),
                (0.440 * rw, 0.258, bz(-0.395), 0.132, 0.128),
                (0.432 * rw, 0.138, bz(-0.505), 0.088, 0.080),
                (0.430 * rw, 0.064, bz(-0.520), 0.070, 0.044),
                (0.445 * rw, 0.046, bz(-0.400), 0.106, 0.034),
                (0.468 * rw, 0.038, bz(-0.265), 0.132, 0.027),
                (0.482 * rw, 0.033, bz(-0.195), 0.120, 0.022),
                (0.488 * rw, 0.030, bz(-0.170), 0.055, 0.014),
                (0.488 * rw, 0.030, bz(-0.160), 0.012, 0.009),
            ]
        centers = [Vector((side * x, y, z)) for x, y, z, _, _ in path]
        count = len(boundary)
        previous = boundary
        def ring(k, shift, reverse):
            if not front and k == 3:
                tangent = Vector((0.0, -0.55, 0.83)).normalized()
            else:
                tangent = (centers[min(k + 1, len(path) - 1)] - centers[max(0, k - 1)]).normalized()
            across = (Vector((1, 0, 0)) - tangent * tangent.x).normalized()
            other = tangent.cross(across).normalized()
            return [
                centers[k]
                + across * (path[k][3] * math.cos(math.tau * (shift + (-j if reverse else j)) / count))
                + other * (path[k][4] * math.sin(math.tau * (shift + (-j if reverse else j)) / count))
                for j in range(count)
            ]
        shift, reverse = min(
            ((i, r) for i in range(count) for r in [False, True]),
            key=lambda q: sum((Vector(verts[v]) - p).length_squared for v, p in zip(boundary, ring(0, *q))),
        )
        bridge = [Vector(verts[v]).lerp(p, 0.45) for v, p in zip(boundary, ring(0, shift, reverse))]
        current = list(range(len(verts), len(verts) + count))
        socket_verts.update(current)
        verts.extend(tuple(p) for p in bridge)
        anchor = 'Chest' if front else 'Torso'
        weights.extend([{**{name: w * 0.78 for name, w in weights[v].items()}, upper: 0.22} for v in boundary])
        for j in range(count):
            faces.append((previous[j], previous[(j + 1) % count], current[(j + 1) % count], current[j]))
        previous = current
        for k in range(len(path)):
            points = ring(k, shift, reverse)
            current = list(range(len(verts), len(verts) + count))
            if k == 0:
                socket_verts.update(current)
            verts.extend(tuple(p) for p in points)
            influence = (
                {anchor: 0.45, upper: 0.55} if k == 0
                else {upper: 0.40, lower: 0.60} if k == 1
                else {lower: 0.80, foot: 0.20} if k == 2
                else {foot: 1.0}
            )
            weights.extend([influence] * count)
            for j in range(count):
                faces.append((previous[j], previous[(j + 1) % count], current[(j + 1) % count], current[j]))
            previous = current
        faces.append(tuple(reversed(previous)))
    obj = finish('Beaver anatomical surface', verts, faces)
    groups = {name: obj.vertex_groups.new(name=name) for name in dict.fromkeys(n for w in weights for n in w)}
    for i, weight in enumerate(weights):
        for name, value in weight.items():
            if value > 0.0001:
                groups[name].add([i], value, 'REPLACE')
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bm.verts.ensure_lookup_table()
    smooth_targets = [bm.verts[i] for i in socket_verts if i < len(bm.verts)]
    for _ in range(2):
        bmesh.ops.smooth_vert(bm, verts=smooth_targets, factor=0.55, use_axis_x=True, use_axis_y=True, use_axis_z=True)
    unused = [v for v in bm.verts if not v.link_faces]
    bmesh.ops.delete(bm, geom=unused, context='VERTS')
    bm.to_mesh(obj.data)
    bm.free()
    return obj

def tail(species='north_american_beaver'):
    sp = params_for(species)
    bz = sp['body_len']
    tl = sp['tail_len']
    tw = sp['tail_w']
    base_z = -0.96 * bz
    rows = [
        (0.00, .280, .175, .072),
        (0.14, .235, .190, .056),
        (0.30, .162, .265 * tw, .044),
        (0.50, .108, .375 * tw, .034),
        (0.70, .072, .425 * tw, .027),
        (0.88, .048, .385 * tw, .022),
        (1.02, .034, .275 * tw, .018),
        (1.12, .028, .135 * tw, .013),
        (1.16, .026, .020 * tw, .009),
    ]
    verts = []
    faces = []
    weights = []
    count = 24
    for d, y, width, height in rows:
        z = base_z - d * tl
        w_tip = smooth(0.60, 0.96, d / 1.16)
        w_mid = smooth(0.22, 0.60, d / 1.16) * (1.0 - w_tip)
        w_root = max(0.0, 1.0 - w_mid - w_tip)
        for i in range(count):
            a = math.tau * i / count
            c = math.cos(a)
            s = math.sin(a)
            edge = math.copysign(abs(c) ** 0.88, c)
            verts.append((edge * width, y + s * height, z))
            weights.append((w_root, w_mid, w_tip))
    for r in range(len(rows) - 1):
        for i in range(count):
            faces.append((r * count + i, r * count + (i + 1) % count, (r + 1) * count + (i + 1) % count, (r + 1) * count + i))
    faces.extend([tuple(reversed(range(count))), tuple((len(rows) - 1) * count + i for i in range(count))])
    obj = finish('Tail primary shape', verts, faces)
    g0 = obj.vertex_groups.new(name='Tail')
    g1 = obj.vertex_groups.new(name='TailMid')
    g2 = obj.vertex_groups.new(name='TailTip')
    for i, (wr, wm, wt) in enumerate(weights):
        if wr > 0.001:
            g0.add([i], wr, 'REPLACE')
        if wm > 0.001:
            g1.add([i], wm, 'REPLACE')
        if wt > 0.001:
            g2.add([i], wt, 'REPLACE')
    return obj

def ear(side, species='north_american_beaver'):
    lm = landmarks_for(species)
    ex, ey, ez = lm['ear']
    center = Vector((side * ex, ey, ez))
    normal = Vector((side * 0.66, 0.24, 0.71)).normalized()
    up = (Vector((0, 1, 0)) - normal * normal.y).normalized()
    across = up.cross(normal)
    verts = []
    faces = []
    n = 14
    for r, lift in [(0.1, -.018), (.58, -.008), (1.0, .016), (.94, .036), (.48, .026), (.1, .012)]:
        for i in range(n):
            a = math.tau * i / n
            p = center + across * (math.cos(a) * 0.072 * r) + up * (math.sin(a) * 0.078 * r) + normal * lift
            verts.append(tuple(p))
    for k in range(5):
        for i in range(n):
            faces.append((k * n + i, k * n + (i + 1) % n, (k + 1) * n + (i + 1) % n, (k + 1) * n + i))
    faces.extend([tuple(reversed(range(n))), tuple(5 * n + i for i in range(n))])
    return finish('Ear silhouette ' + str(side), verts, faces)

def landmark(name, center, scale):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=14, ring_count=8, location=xyz(center))
    obj = bpy.context.object
    obj.name = name
    obj.scale = (scale[0], scale[2], scale[1])
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    for face in obj.data.polygons:
        face.use_smooth = True
    return obj

def create(species='north_american_beaver'):
    lm = landmarks_for(species)
    ex, ey, ez = lm['eye']
    objects = [body(species), tail(species), ear(-1, species), ear(1, species)]
    objects += [landmark('Eye placement ' + str(s), (s * ex, ey, ez), (.035, .033, .033)) for s in [-1, 1]]
    objects.append(landmark('Nose plane', lm['nose'], (.095, .060, .038)))
    return objects

def rig(objects, study=True, species='north_american_beaver'):
    from build_art import active, bone_add, make_actions
    sp = params_for(species)
    lm = landmarks_for(species)
    bz = sp['body_len']
    tl = sp['tail_len']
    hips = lm['hips']
    knees = lm['knees']
    feet = lm['feet']
    ex, ey, ez = lm['eye']
    earx, eary, earz = lm['ear']
    tr_z = lm['tail_root'][2]
    nodes = [
        ('Root', (0, 0, 0), None),
        ('Torso', lm['torso'], 'Root'),
        ('Chest', lm['chest'], 'Torso'),
        ('Head', lm['head'], 'Chest'),
        ('Jaw', lm['jaw'], 'Head'),
        ('Mouth', lm['mouth'], 'Head'),
        ('Tail', (0, 0.275, tr_z), 'Torso'),
        ('TailMid', (0, 0.140, tr_z - 0.42 * tl), 'Tail'),
        ('TailTip', (0, 0.055, tr_z - 0.84 * tl), 'TailMid'),
    ]
    for k in range(4):
        name = ('Front' if k < 2 else 'Hind') + ('.L' if k % 2 == 0 else '.R')
        nodes += [
            (name, hips[k], 'Chest' if k < 2 else 'Torso'),
            ('Shin' + name, knees[k], name),
            ('Foot' + name, feet[k], 'Shin' + name),
        ]
    if not study:
        for side in [-1, 1]:
            suffix = '.L' if side < 0 else '.R'
            for i, (dx, dz, _, _) in enumerate(FRONT_DIGITS):
                nodes.append(('FingerFront' + str(i) + suffix, (side * (0.285 + dx), 0.044, dz * bz), 'FootFront' + suffix))
    for side in [-1, 1]:
        suffix = '.L' if side < 0 else '.R'
        nodes += [
            ('Ear' + suffix, (side * earx, eary, earz), 'Head'),
            ('Eye' + suffix, (side * ex, ey, ez), 'Head'),
            ('Eyelid' + suffix, (side * ex, ey, ez), 'Head'),
        ]
    data = bpy.data.armatures.new('Beaver anatomical skeleton')
    arm = bpy.data.objects.new('Beaver anatomical rig', data)
    bpy.context.scene.collection.objects.link(arm)
    active(arm)
    bpy.ops.object.mode_set(mode='EDIT')
    for name, p, parent in nodes:
        bone_add(data, name, p, parent)
    bpy.ops.object.mode_set(mode='OBJECT')
    for obj in objects:
        if obj is not objects[0] and not obj.vertex_groups:
            bone = (
                'Tail' if obj.name.startswith('Tail')
                else ('Ear.' if obj.name.startswith('Ear') else 'Eye.') + ('L' if obj.name.endswith('-1') else 'R')
                if obj.name.startswith(('Ear', 'Eye'))
                else 'Head'
            )
            obj.vertex_groups.new(name=bone).add(list(range(len(obj.data.vertices))), 1, 'REPLACE')
        modifier = obj.modifiers.new('Anatomical deformation', 'ARMATURE')
        modifier.object = arm
        obj.parent = arm
    if study:
        make_actions(arm, 'beaver', hips, feet, knees, anatomical=False)
        arm.animation_data.action = None
        for action in list(bpy.data.actions):
            if action.name not in ['Idle', 'Walk', 'Run']:
                bpy.data.actions.remove(action)
    for bone in arm.pose.bones:
        bone.matrix_basis.identity()
    bpy.context.scene.frame_set(1)
    return arm
