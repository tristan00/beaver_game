import bpy
import bmesh
import json
import sys
from pathlib import Path
from mathutils import Vector

root=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(root/'tools'))
import wildlife_anatomy as anatomy
from build_art import active,ellipsoid,setup_studio

args=sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else ['v1','wolf','deer','rabbit','bird']
version=args[0];names=args[1:] or ['wolf','deer','rabbit','bird']
out=root/'art/source/wildlife-anatomy'/version;out.mkdir(parents=True,exist_ok=True)
for species in names:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    objects=anatomy.create(species);skin=objects[0];d=anatomy.DATA[species]
    if species=='wolf':
        from wolf_anatomy import landmarks
        objects += landmarks(skin)
    else:
        for side in [-1,1]:
            x,y,z=d['eyes'];point,normal=anatomy.surface_point(skin,(side*x,y,z));objects.append(ellipsoid('Eye placement',point+normal*.005,(.027,.027,.027),'Eye.'+('L' if side<0 else 'R')))
        if species!='bird':objects.append(ellipsoid('Nose plane',d['nose'],(.08,.05,.04) if species!='rabbit' else (.035,.024,.023),'Head'))
    mat=bpy.data.materials.new('Neutral clay');mat.use_nodes=True
    bs=mat.node_tree.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(.18,.20,.21,1);bs.inputs['Roughness'].default_value=.85
    marker=bpy.data.materials.new('Anatomical landmarks');marker.use_nodes=True
    marker.node_tree.nodes.get('Principled BSDF').inputs['Base Color'].default_value=(.035,.04,.045,1)
    for obj in objects:
        active(obj)
        for modifier in list(obj.modifiers):bpy.ops.object.modifier_apply(modifier=modifier.name)
        obj.data.materials.clear();obj.data.materials.append(mat)
        if obj.name.startswith(('Eye placement','Nose plane')):obj.data.materials.clear();obj.data.materials.append(marker)
        if (obj==skin and species!='wolf') or obj.name.startswith(('Tail primary','Ear','Folded wing')):
            active(obj);mod=obj.modifiers.new('Continuous anatomy polish','SUBSURF');mod.levels=1;bpy.ops.object.modifier_apply(modifier=mod.name)
    rig=anatomy.rig(species,objects)
    bm=bmesh.new();bm.from_mesh(skin.data)
    remaining=set(bm.verts);components=0
    while remaining:
        components+=1;stack=[remaining.pop()]
        while stack:
            for edge in stack.pop().link_edges:
                for v in edge.verts:
                    if v in remaining:remaining.remove(v);stack.append(v)
    report={'species':species,'body_components':components,'body_closed':all(e.is_manifold for e in bm.edges),'normalized_weights':all(abs(sum(g.weight for g in v.groups)-1)<.001 for v in skin.data.vertices),'vertices':len(skin.data.vertices),'lowest_body_point':min(v.co.z for v in skin.data.vertices)}
    assert report['body_components']==1 and report['body_closed'] and report['normalized_weights'],report
    bm.free();(out/(species+'-geometry.json')).write_text(json.dumps(report,indent=2))
    scene=bpy.context.scene;setup_studio(scene,rig,skin,species)
    for light in [o for o in scene.objects if o.type=='LIGHT']:
        if light.location.x<0:light.data.energy*=.35
    rig.animation_data.action=None
    for b in rig.pose.bones:b.matrix_basis.identity()
    scene.frame_set(1)
    bpy.ops.mesh.primitive_plane_add(size=200,location=(0,0,0));floor=bpy.context.object
    floor_mat=bpy.data.materials.new('Ground');floor_mat.diffuse_color=(.16,.18,.18,1);floor.data.materials.append(floor_mat)
    scene.render.engine='CYCLES';scene.cycles.samples=16;scene.cycles.use_denoising=True;scene.view_settings.view_transform='AgX'
    scene.render.resolution_x=1000;scene.render.resolution_y=800
    focus=1.25 if species=='deer' else 1.05 if species=='wolf' else .58 if species=='rabbit' else .46
    scale=3.9 if species=='deer' else 4.1 if species=='wolf' else 2.2 if species=='rabbit' else 1.65
    camera=scene.camera;camera.data.ortho_scale=scale
    bpy.ops.wm.save_as_mainfile(filepath=str(out/(species+'.blend')))
    views=[('side',(5,.1,focus),(0,.05,focus),scale),('front',(0,-6,focus),(0,.05,focus),scale),('three-quarter',(4,-6,3),(0,.05,focus),scale)]
    if species=='wolf':views += [('head',(3,-5,2.5),(0,-1.03,1.79),1.30),('head-side',(5,-1.03,1.79),(0,-1.03,1.79),1.30),('rear',(3,5,2),(0,.45,.85),2.9),('paws',(2,-4,.8),(0,-.42,.14),.85)]
    for view,position,target,zoom in views:
        camera.data.ortho_scale=zoom
        camera.location=position;camera.rotation_euler=(Vector(target)-camera.location).to_track_quat('-Z','Y').to_euler()
        scene.render.filepath=str(out/(species+'-'+view+'.png'));bpy.ops.render.render(write_still=True)
    print(json.dumps(report),flush=True)
