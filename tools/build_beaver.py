import bpy
import math
import random
import bisect
import json
import sys
from pathlib import Path
from mathutils import Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).parent))
import beaver_anatomy as anatomy
from build_art import OUT, SOURCE, active, paint, material, rgb, mix, smooth, ellipsoid, tube, join, setup_studio
from woodland_surface import beaver_atlas

PALETTES = {
    'north_american_beaver': {
        'dark': '341C11', 'mid': '6C3B1F', 'light': 'A2744C', 'belly': '563622',
        'skin': '4A372B', 'tail_dark': '2A1F1A', 'tail_light': '523D32',
        'ear_dark': '3D271B', 'ear_light': '7D5538', 'paw': '4C3427', 'claw': '876E53',
        'web_dark': '3A2720', 'web_light': '634636', 'nose': '241A15', 'whisker': '7C6650',
        'incisor': 'D88C3A',
    },
    'eurasian_beaver': {
        'dark': '4A3B2C', 'mid': '876E4E', 'light': 'C5AF89', 'belly': '7B654B',
        'skin': '58493D', 'tail_dark': '362E28', 'tail_light': '64564A',
        'ear_dark': '4C3E30', 'ear_light': '9B8363', 'paw': '594638', 'claw': '968268',
        'web_dark': '47382E', 'web_light': '755E4C', 'nose': '2C231D', 'whisker': '9C8970',
        'incisor': 'D99442',
    },
}

def palette_for(species='north_american_beaver'):
    return PALETTES.get(species, PALETTES['north_american_beaver'])

def weighted(obj, bone):
    obj.vertex_groups.new(name=bone).add(list(range(len(obj.data.vertices))), 1, 'REPLACE')
    return obj

def coat_fn(species='north_american_beaver'):
    pal = palette_for(species)
    dark = rgb(pal['dark'])
    mid = rgb(pal['mid'])
    light = rgb(pal['light'])
    belly = rgb(pal['belly'])
    skin = rgb(pal['skin'])
    def coat(p, n):
        saddle = smooth(0.42, 0.96, p.y) * (1.0 - smooth(0.45, 0.85, p.z))
        color = mix(mid, dark, saddle * 0.56)
        muzzle = smooth(0.62, 1.02, p.z) * (1.0 - smooth(0.68, 0.86, p.y))
        color = mix(color, light, muzzle * 0.72)
        cheek = smooth(0.46, 0.78, p.z) * smooth(0.62, 0.42, p.y) * smooth(0.18, 0.34, abs(p.x))
        color = mix(color, light, cheek * 0.34)
        under = smooth(0.05, -0.65, n.y) * (1.0 - smooth(0.48, 0.78, p.z))
        color = mix(color, belly, under * 0.52)
        crease = smooth(0.18, -0.55, n.y) * 0.28
        color = mix(color, dark, crease)
        brush = math.sin(p.x * 16 + p.y * 21 + math.sin(p.z * 13)) * math.sin(p.z * 17 + p.x * 8)
        color = tuple(max(0.0, c * (1.0 + brush * 0.08)) for c in color)
        bare = smooth(0.135, 0.058, p.y)
        return mix(color, skin, bare * 0.92)
    return coat

def groom(body, species='north_american_beaver'):
    rng = random.Random(4679 if species == 'north_american_beaver' else 7123)
    coat = coat_fn(species)
    lm = anatomy.landmarks_for(species)
    ex, ey, ez = lm['eye']
    nz = lm['nose'][2]
    body.data.calc_loop_triangles()
    triangles = list(body.data.loop_triangles)
    areas = []
    total = 0.0
    for tri in triangles:
        total += tri.area
        areas.append(total)
    verts = []
    faces = []
    colors = []
    weights = []
    normals = []
    for _ in range(5600):
        tri = triangles[bisect.bisect_left(areas, rng.random() * total)]
        a = math.sqrt(rng.random())
        b = rng.random()
        bary = (1.0 - a, a * (1.0 - b), a * b)
        vertices = [body.data.vertices[i] for i in tri.vertices]
        center = sum((v.co * w for v, w in zip(vertices, bary)), Vector())
        normal = sum((v.normal * w for v, w in zip(vertices, bary)), Vector()).normalized()
        p = Vector((center.x, center.z, -center.y))
        n = Vector((normal.x, normal.z, -normal.y))
        if p.y < 0.115 or p.z > nz - 0.055:
            continue
        if p.z > ez - 0.14 and abs(p.x) > ex * 0.65 and ((p.z - ez) / 0.085) ** 2 + ((p.y - ey) / 0.068) ** 2 < 1.35:
            continue
        scores = {}
        for v, w in zip(vertices, bary):
            for g in v.groups:
                scores[g.group] = scores.get(g.group, 0.0) + g.weight * w
        if p.y < 0.16 and any(body.vertex_groups[g].name.startswith(('Foot', 'Shin')) and w > 0.35 for g, w in scores.items()):
            continue
        is_belly = n.y < -0.45 and p.z < 0.45
        direction = Vector((p.x * 0.25, -0.26, -1.0)) if p.z < 0.35 or p.y > 0.85 else Vector((p.x * 0.60, -0.72, -0.52))
        direction -= n * direction.dot(n)
        if direction.length < 0.01:
            continue
        direction.normalize()
        across = n.cross(direction).normalized()
        facial = smooth(0.58, nz - 0.04, p.z)
        leg_short = smooth(0.14, 0.28, p.y)
        belly_scale = 0.52 if is_belly else 1.0
        length = rng.uniform(0.075, 0.155) * (1.0 - 0.72 * facial) * (0.42 + 0.58 * leg_short) * belly_scale
        width = rng.uniform(0.0055, 0.0135) * (1.0 - 0.62 * facial) * (0.55 + 0.45 * leg_short) * (1.25 if is_belly else 1.0)
        lift = rng.uniform(0.006, 0.018) * (1.0 - 0.65 * facial) * belly_scale
        influence = sorted(scores.items(), key=lambda x: -x[1])[:4]
        mass = sum(w for _, w in influence)
        influence = [(g, w / mass) for g, w in influence]
        color = coat(p, n)
        shade = rng.uniform(0.84, 1.18)
        base = len(verts)
        for j in range(3):
            t = j / 2.0
            half = width * (math.sin(math.pi * (t * 0.82 + 0.12)) if j < 2 else 0.08)
            for side in [-1, 1]:
                q = p + direction * (length * t) + n * (lift * math.sin(t * math.pi * 0.75) - 0.003) + across * (side * half)
                tilt = (n * 0.74 + across * (side * 0.20) + direction * (0.14 * (t - 0.3))).normalized()
                verts.append(anatomy.xyz(q))
                normals.append(anatomy.xyz(tilt))
                weights.append(influence)
                gain = shade * (0.82 + 0.26 * t + 0.04 * side)
                colors.append((*[min(1.0, c * gain) for c in color], 1.0))
        for j in range(2):
            k = base + j * 2
            faces.extend([(k, k + 2, k + 1), (k + 1, k + 2, k + 3)])
    mesh = bpy.data.meshes.new('Painted directional locks')
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    for face in mesh.polygons:
        face.use_smooth = True
    mesh.normals_split_custom_set_from_vertices(normals)
    obj = bpy.data.objects.new('Painted directional locks', mesh)
    bpy.context.scene.collection.objects.link(obj)
    for group in body.vertex_groups:
        obj.vertex_groups.new(name=group.name)
    for i, items in enumerate(weights):
        for group, w in items:
            obj.vertex_groups[group].add([i], w, 'REPLACE')
    attribute = mesh.color_attributes.new(name='Color', type='FLOAT_COLOR', domain='POINT')
    attribute.data.foreach_set('color', [c for color in colors for c in color])
    mesh.color_attributes.active_color = attribute
    return obj

def eye_and_lid(body, side, species='north_american_beaver'):
    lm = anatomy.landmarks_for(species)
    pal = palette_for(species)
    ex, ey, ez = lm['eye']
    tree = BVHTree.FromPolygons([v.co for v in body.data.vertices], [list(f.vertices) for f in body.data.polygons])
    hit, normal, _, _ = tree.ray_cast(Vector(anatomy.xyz((side * (ex + 0.6), ey, ez))), Vector((-side, 0, 0)))
    p = Vector((hit.x, hit.z, -hit.y))
    n = Vector((normal.x, normal.z, -normal.y)).normalized()
    center = p - n * 0.008
    bpy.ops.mesh.primitive_uv_sphere_add(segments=16, ring_count=10, location=anatomy.xyz(center))
    eyeball = bpy.context.object
    eyeball.name = 'Glossy eye ' + str(side)
    eyeball.scale = (0.036, 0.036, 0.035)
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    for face in eyeball.data.polygons:
        face.use_smooth = True
    weighted(eyeball, 'Eye.' + ('L' if side < 0 else 'R'))
    paint(eyeball, lambda q, qn: mix(rgb('080504'), rgb('2A180E'), smooth(0.45, 0.92, (q - center).normalized().dot(n))))
    up = (Vector((0, 1, 0)) - n * n.y).normalized()
    across = up.cross(n).normalized()
    lverts = []
    lfaces = []
    lcols = []
    u_n = 12
    v_n = 6
    lid_col = rgb(pal['mid'])
    rim_col = rgb(pal['dark'])
    for vi in range(v_n):
        vf = vi / (v_n - 1)
        phi = 0.04 + 0.42 * vf * math.pi
        for ui in range(u_n):
            theta = -0.62 * math.pi + 1.24 * math.pi * (ui / (u_n - 1))
            r = 0.042
            local = across * (math.sin(theta) * math.sin(phi) * r) + up * (math.cos(phi) * r) + n * (math.cos(theta) * math.sin(phi) * r)
            lverts.append(tuple(center + local))
            lcols.append((*mix(lid_col, rim_col, smooth(0.65, 1.0, vf)), 1.0))
    for vi in range(v_n - 1):
        for ui in range(u_n - 1):
            k = vi * u_n + ui
            lfaces.append((k, k + 1, k + 1 + u_n, k + u_n))
    lid = anatomy.finish('Upper eyelid ' + str(side), lverts, lfaces)
    weighted(lid, 'Eyelid.' + ('L' if side < 0 else 'R'))
    attr = lid.data.color_attributes.new(name='Color', type='FLOAT_COLOR', domain='POINT')
    attr.data.foreach_set('color', [c for col in lcols for c in col])
    lid.data.color_attributes.active_color = attr
    return eyeball, lid, center

def digit(points, radii, bone, front, pal, split=False, finger=None):
    tip = Vector(points[-1])
    pieces = [tube('Grasping finger' if front else 'Hind toe', points, radii, bone, pal['paw'], 8)]
    if finger:
        toe = pieces[0]
        group = toe.vertex_groups.new(name=finger)
        root = Vector(points[0])
        axis = (tip - root).normalized()
        for v in toe.data.vertices:
            p = Vector((v.co.x, v.co.z, -v.co.y))
            weight = smooth(0.0, 0.042, (p - root).dot(axis))
            toe.vertex_groups[bone].add([v.index], 1.0 - weight, 'REPLACE')
            group.add([v.index], weight, 'REPLACE')
    direction = (tip - Vector(points[-2])).normalized()
    direction.y = 0.0
    direction.normalize()
    length = 0.025 if front else 0.024
    for offset in ([-0.005, 0.005] if split else [0.0]):
        start = tip + Vector((offset, 0.0, 0.0))
        end = start + direction * length
        end.y = 0.011
        middle = start.lerp(end, 0.60)
        middle.y += 0.007
        radius = 0.0065 if front or split else 0.012
        pieces.append(tube('Split grooming claw' if split else 'Front claw' if front else 'Hind nail', [start, middle, end], [radius, radius * 0.72, 0.001 if front else radius * 0.35], finger or bone, pal['claw'], 6))
    return pieces

def front_paw(side, species='north_american_beaver'):
    sp = anatomy.params_for(species)
    pal = palette_for(species)
    bz = sp['body_len']
    bone = 'FootFront.' + ('L' if side < 0 else 'R')
    pieces = []
    for i, (rootx, rootz, tipx, tipz) in enumerate(anatomy.FRONT_DIGITS):
        root = Vector((side * (0.285 + rootx), 0.042, rootz * bz))
        tip = Vector((side * (0.285 + tipx), 0.022, tipz * bz))
        knuckle = root.lerp(tip, 0.43)
        knuckle.y = 0.054
        joint = root.lerp(tip, 0.76)
        joint.y = 0.040
        radius = 0.013 if i == 0 else 0.0155
        pieces.extend(digit([root, knuckle, joint, tip], [radius, radius * 0.88, radius * 0.90, 0.0075], bone, True, pal, finger='FingerFront' + str(i) + ('.L' if side < 0 else '.R')))
    return pieces

def hind_paw(side, species='north_american_beaver'):
    sp = anatomy.params_for(species)
    pal = palette_for(species)
    bz = sp['body_len']
    rw = sp['rump_w']
    bone = 'FootHind.' + ('L' if side < 0 else 'R')
    pieces = []
    rays = []
    layout = [
        (0.415, -0.34, 0.315, -0.075),
        (0.448, -0.30, 0.398,  0.005),
        (0.484, -0.28, 0.510,  0.055),
        (0.522, -0.29, 0.635,  0.025),
        (0.555, -0.32, 0.720, -0.055),
    ]
    for i, (rootx, rootz, tipx, tipz) in enumerate(layout):
        root = Vector((side * rootx * rw, 0.044, rootz * bz))
        tip = Vector((side * tipx * rw, 0.022, tipz * bz))
        rays.append((root, tip))
        knuckle = root.lerp(tip, 0.52)
        knuckle.y = 0.042
        joint = root.lerp(tip, 0.80)
        joint.y = 0.031
        pieces.extend(digit([root, knuckle, joint, tip], [0.022, 0.020, 0.017, 0.011], bone, False, pal, i == 1))
    verts = []
    faces = []
    columns = 7
    rows = 6
    layer = columns * rows
    for left, right in zip(rays, rays[1:]):
        base = len(verts)
        for underside in [False, True]:
            for r in range(rows):
                for c in range(columns):
                    u = c / (columns - 1)
                    t = r / (rows - 1) * (0.91 - 0.17 * math.sin(math.pi * u))
                    p = left[0].lerp(left[1], t).lerp(right[0].lerp(right[1], t), u)
                    p.y += (-0.008 if underside else 0.002) - 0.004 * math.sin(math.pi * u) * math.sin(math.pi * t)
                    verts.append(tuple(p))
            start = base + (layer if underside else 0)
            for r in range(rows - 1):
                for c in range(columns - 1):
                    k = start + r * columns + c
                    face = (k, k + 1, k + 1 + columns, k + columns)
                    faces.append(tuple(reversed(face)) if underside else face)
        boundary = list(range(columns)) + [r * columns + columns - 1 for r in range(1, rows)] + list(range(layer - 2, layer - columns - 1, -1)) + [r * columns for r in range(rows - 2, 0, -1)]
        for a, b in zip(boundary, boundary[1:] + boundary[:1]):
            faces.append((base + a, base + b, base + b + layer, base + a + layer))
    web = anatomy.finish('Hind interdigital webbing', verts, faces)
    weighted(web, bone)
    paint(web, lambda p, n: mix(rgb(pal['web_dark']), rgb(pal['web_light']), 0.35 + 0.30 * max(0.0, n.y)))
    pieces.append(web)
    return pieces

def build_species(species='north_american_beaver', tex_dir=None):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.name = species.replace('_', ' ').title()
    pal = palette_for(species)
    lm = anatomy.landmarks_for(species)
    sp = anatomy.params_for(species)
    coatmat = material('Woodland coat')
    coatmat.use_backface_culling = False
    hidemat = material('Beaver hide')
    eyemat = material('Beaver eyes')
    nosemat = material('Beaver nose')
    for mat, rough in [(coatmat, 0.86), (hidemat, 0.66), (eyemat, 0.08), (nosemat, 0.32)]:
        mat.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = rough
    body = anatomy.body(species)
    active(body)
    sub = body.modifiers.new('Body surface', 'SUBSURF')
    sub.levels = 1
    bpy.ops.object.modifier_apply(modifier=sub.name)
    paint(body, coat_fn(species))
    body.data.materials.append(coatmat)
    locks = groom(body, species)
    locks.data.materials.append(coatmat)
    skin_pieces = [body]
    tail = anatomy.tail(species)
    active(tail)
    sub = tail.modifiers.new('Tail surface', 'SUBSURF')
    sub.levels = 1
    bpy.ops.object.modifier_apply(modifier=sub.name)
    paint(tail, lambda p, n: mix(rgb(pal['tail_dark']), rgb(pal['tail_light']), 0.22 + 0.32 * max(0.0, n.y)))
    tail.data.materials.append(hidemat)
    skin_pieces.append(tail)
    nx, ny, nz = lm['nose']
    eye_centers = {}
    for side in [-1, 1]:
        ear = anatomy.ear(side, species)
        weighted(ear, 'Ear.' + ('L' if side < 0 else 'R'))
        active(ear)
        sub = ear.modifiers.new('Ear rim', 'SUBSURF')
        sub.levels = 1
        bpy.ops.object.modifier_apply(modifier=sub.name)
        paint(ear, lambda p, n: mix(rgb(pal['ear_dark']), rgb(pal['ear_light']), max(0.0, n.y) * 0.58))
        ear.data.materials.append(hidemat)
        skin_pieces.append(ear)
        e, lid, ec = eye_and_lid(body, side, species)
        eye_centers['L' if side < 0 else 'R'] = tuple(ec)
        e.data.materials.append(eyemat)
        lid.data.materials.append(coatmat)
        skin_pieces.extend([e, lid])
        for i in range(4):
            wy = ny - 0.075 + i * 0.017
            wz = nz - 0.068 - i * 0.016
            wx = 0.165 * sp['head_w']
            whisker = tube('Whisker', [(side * wx, wy, wz), (side * (wx + 0.13 + i * 0.01), wy + 0.008, wz + 0.045), (side * (wx + 0.26 + i * 0.01), wy + 0.014 + (i - 1.5) * 0.018, wz + 0.032)], [0.0038, 0.0024, 0.0010], 'Head', pal['whisker'], 5)
            whisker.data.materials.append(hidemat)
            skin_pieces.append(whisker)
        for paw in front_paw(side, species) + hind_paw(side, species):
            paw.data.materials.append(hidemat)
            skin_pieces.append(paw)
    nose = ellipsoid('Leathery nose', (nx, ny, nz), (0.098 * sp['head_w'], 0.064 * sp['head_h'], 0.050), 'Head', pal['nose'], 14)
    for v in nose.data.vertices:
        v.co.x *= 0.72 + 0.28 * smooth(ny - 0.06, ny + 0.04, v.co.z)
    nose.data.materials.append(nosemat)
    skin_pieces.append(nose)
    for side in [-1, 1]:
        nostril = ellipsoid('Nostril', (side * 0.048 * sp['head_w'], ny + 0.008, nz + 0.038), (0.017, 0.012, 0.007), 'Head', '0C0907', 10)
        nostril.data.materials.append(nosemat)
        skin_pieces.append(nostril)
        seam = tube('Upper lip seam', [(0, ny - 0.048, nz + 0.012), (0, ny - 0.125, nz - 0.018), (side * 0.045, ny - 0.145, nz - 0.028), (side * 0.125 * sp['head_w'], ny - 0.132, nz - 0.038)], [0.004, 0.0045, 0.004, 0.002], 'Head', pal['ear_dark'], 6)
        seam.data.materials.append(hidemat)
        skin_pieces.append(seam)
        ix, iy, iz = lm['incisor']
        bpy.ops.mesh.primitive_cube_add(size=1, location=anatomy.xyz((side * ix, iy, iz)))
        tooth = bpy.context.object
        tooth.name = 'Upper incisor'
        tooth.scale = (0.044, 0.024, 0.078)
        bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
        edge = tooth.modifiers.new('Enamel edges', 'BEVEL')
        edge.width = 0.004
        edge.segments = 1
        bpy.ops.object.modifier_apply(modifier=edge.name)
        weighted(tooth, 'Head')
        paint(tooth, lambda p, n: rgb(pal['incisor']))
        tooth.data.materials.append(hidemat)
        skin_pieces.append(tooth)
        lx, ly, lz = lm['lower_incisor']
        bpy.ops.mesh.primitive_cube_add(size=1, location=anatomy.xyz((side * lx, ly, lz)))
        ltooth = bpy.context.object
        ltooth.name = 'Lower incisor'
        ltooth.scale = (0.032, 0.018, 0.048)
        bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
        weighted(ltooth, 'Jaw')
        paint(ltooth, lambda p, n: rgb(pal['incisor']))
        ltooth.data.materials.append(hidemat)
        skin_pieces.append(ltooth)
    skin = join(skin_pieces, species + '_Skin')
    active(skin)
    bpy.ops.object.vertex_group_limit_total(limit=4)
    bpy.ops.object.vertex_group_normalize_all(lock_active=False)
    skin.data.validate(clean_customdata=False)
    tdir = Path(tex_dir) if tex_dir else SOURCE
    tdir.mkdir(parents=True, exist_ok=True)
    beaver_atlas(skin, locks, tdir / f'{species}_brushwork.png', tdir / f'{species}_normal.png', 1024, tail_cut=0.92 * sp['body_len'])
    lod = skin.copy()
    lod.data = skin.data.copy()
    scene.collection.objects.link(lod)
    lod.name = species + '_LOD'
    active(lod)
    dec = lod.modifiers.new('Distant silhouette', 'DECIMATE')
    dec.ratio = 0.075
    bpy.ops.object.modifier_apply(modifier=dec.name)
    bpy.ops.object.vertex_group_limit_total(limit=4)
    bpy.ops.object.vertex_group_normalize_all(lock_active=False)
    lod.data.validate(clean_customdata=False)
    model = join([skin, locks], species + '_Mesh')
    active(model)
    bpy.ops.object.vertex_group_limit_total(limit=4)
    bpy.ops.object.vertex_group_normalize_all(lock_active=False)
    model.data.validate(clean_customdata=False)
    rig = anatomy.rig([model, lod], study=False, species=species)
    active(rig)
    bpy.ops.object.mode_set(mode='EDIT')
    for s_key, ec in eye_centers.items():
        for bname in ('Eye.' + s_key, 'Eyelid.' + s_key):
            eb = rig.data.edit_bones[bname]
            eb.head = Vector(anatomy.xyz(ec))
            eb.tail = eb.head + Vector((0, 0, 0.18))
    bpy.ops.object.mode_set(mode='OBJECT')
    return rig, model, lod

def build():
    rig, model, lod = build_species('north_american_beaver', SOURCE)
    scene = bpy.context.scene
    active(rig)
    model.select_set(True)
    lod.select_set(True)
    bpy.ops.export_scene.gltf(filepath=str(OUT / 'beaver.glb'), export_format='GLB', use_selection=True, export_animations=True, export_animation_mode='ACTIONS', export_force_sampling=True, export_anim_single_armature=True, export_apply=False, export_yup=True, export_vertex_color='NAME', export_vertex_color_name='Color', export_all_vertex_colors=False)
    lod.hide_set(True)
    lod.hide_render = True
    setup_studio(scene, rig, model, 'beaver')
    scene.view_settings.view_transform = 'AgX'
    bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE / 'beaver.blend'))
    return {'name': 'beaver', 'vertices': len(model.data.vertices), 'triangles': sum(len(p.vertices) - 2 for p in model.data.polygons), 'lod_triangles': sum(len(p.vertices) - 2 for p in lod.data.polygons), 'bones': len(rig.data.bones), 'clips': [a.name for a in bpy.data.actions]}
