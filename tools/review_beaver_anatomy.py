import bpy
import bmesh
import json
import struct
import sys
from pathlib import Path
from mathutils import Vector

sys.path.insert(0,str(Path(__file__).parent))
import beaver_anatomy

root=Path(__file__).resolve().parents[1]
out=root/'art/source/beaver-anatomy';out.mkdir(parents=True,exist_ok=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene;scene.name='Beaver anatomy review'
objects=beaver_anatomy.create()
material=bpy.data.materials.new('Neutral anatomical study');material.use_nodes=True
shader=material.node_tree.nodes.get('Principled BSDF');shader.inputs['Base Color'].default_value=(.29,.32,.34,1);shader.inputs['Roughness'].default_value=.82
for obj in objects:
    obj.data.materials.append(material)
    sub=obj.modifiers.new('Anatomical surface subdivision','SUBSURF');sub.levels=1;sub.render_levels=2
    obj.asset_mark()
arm=beaver_anatomy.rig(objects)
body=objects[0];bm=bmesh.new();bm.from_mesh(body.data)
assert all(e.is_manifold for e in bm.edges),'Body must be closed'
remaining=set(bm.verts);components=0
while remaining:
    components+=1;stack=[remaining.pop()]
    while stack:
        for e in stack.pop().link_edges:
            for v in e.verts:
                if v in remaining:remaining.remove(v);stack.append(v)
assert components==1,'The head, torso and limbs must share one surface'
assert all(abs(sum(g.weight for g in v.groups)-1)<.001 for v in body.data.vertices),'Normalized body skin weights'
report={'body_control_vertices':len(bm.verts),'body_control_faces':len(bm.faces),'connected_body_components':components,'body_closed':True,'skin_weights_normalized':True,'deformation_clips':[a.name for a in bpy.data.actions]}
bm.free()
(out/'geometry-check.json').write_text(json.dumps(report,indent=2))
bpy.ops.wm.save_as_mainfile(filepath=str(out/'beaver-anatomy.blend'))
bpy.ops.object.select_all(action='DESELECT');arm.select_set(True)
for obj in objects:obj.select_set(True)
bpy.context.view_layer.objects.active=body
bpy.ops.export_scene.gltf(filepath=str(out/'beaver-anatomy.glb'),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_force_sampling=True,export_anim_single_armature=True,export_apply=True,export_yup=True)
data_bytes=(out/'beaver-anatomy.glb').read_bytes();json_length=struct.unpack_from('<I',data_bytes,12)[0]
document=json.loads(data_bytes[20:20+json_length]);binary=data_bytes[28+json_length:]
report['export_triangles']=sum(document['accessors'][p['indices']]['count']//3 for m in document['meshes'] for p in m['primitives'])
for mesh in document['meshes']:
    for primitive in mesh['primitives']:
        a=document['accessors'][primitive['attributes']['WEIGHTS_0']];view=document['bufferViews'][a['bufferView']]
        assert a['componentType']==5126
        for i in range(a['count']):
            w=struct.unpack_from('<4f',binary,view.get('byteOffset',0)+a.get('byteOffset',0)+i*view.get('byteStride',16))
            assert abs(sum(w)-1)<.002,'Exported weights must remain normalized'
report['export_skin_weights_normalized']=True
(out/'geometry-check.json').write_text(json.dumps(report,indent=2))
bpy.ops.mesh.primitive_plane_add(size=200,location=(0,0,-.012))
floor=bpy.context.object;floor.name='Review ground'
ground=bpy.data.materials.new('Ground');ground.diffuse_color=(.19,.20,.21,1);floor.data.materials.append(ground)
scene.world=bpy.data.worlds.new('Review world');scene.world.use_nodes=True
scene.world.node_tree.nodes.get('Background').inputs[0].default_value=(.18,.18,.18,1)
scene.world.node_tree.nodes.get('Background').inputs[1].default_value=.45
for p,power,size in [((3,-4,6),500,5),((-4,-2,3),220,4),((0,4,5),400,4)]:
    data=bpy.data.lights.new('Soft studio light','AREA');data.energy=power;data.size=size
    light=bpy.data.objects.new('Soft studio light',data);scene.collection.objects.link(light);light.location=p
    light.rotation_euler=(Vector((0,0,.5))-light.location).to_track_quat('-Z','Y').to_euler()
data=bpy.data.cameras.new('Anatomy camera');camera=bpy.data.objects.new('Anatomy camera',data);scene.collection.objects.link(camera);scene.camera=camera
data.type='ORTHO';data.ortho_scale=4.25
scene.render.engine='CYCLES';scene.cycles.samples=48;scene.view_settings.view_transform='AgX'
scene.render.resolution_x=1500;scene.render.resolution_y=1000;scene.render.resolution_percentage=100
for name,p,target,scale in [('side',(5,.45,.60),(0,.45,.60),3.7),('front',(0,-6,.55),(0,0,.55),2.2),('three-quarter',(3.6,-5,2.5),(0,.30,.50),3.7),('top',(0,.45,7),(0,.45,0),3.7)]:
    camera.location=p;camera.rotation_euler=(Vector(target)-camera.location).to_track_quat('-Z','Y').to_euler();data.ortho_scale=scale
    scene.render.filepath=str(out/f'{name}.png');bpy.ops.render.render(write_still=True)
arm.animation_data.action=bpy.data.actions['Walk'];scene.frame_set(15)
camera.location=(3.6,-5,2.5);camera.rotation_euler=(Vector((0,.30,.50))-camera.location).to_track_quat('-Z','Y').to_euler();data.ortho_scale=3.7
scene.render.filepath=str(out/'walk.png');bpy.ops.render.render(write_still=True)
arm.animation_data.action=None
for bone in arm.pose.bones:bone.matrix_basis.identity()
scene.frame_set(1)
camera.location=(3.6,-5,2.5);camera.rotation_euler=(Vector((0,.30,.50))-camera.location).to_track_quat('-Z','Y').to_euler()
arm.pose.bones['Head'].rotation_mode='XYZ';arm.pose.bones['Head'].rotation_euler.x=-.42
bpy.context.view_layer.update()
scene.render.filepath=str(out/'alert.png');bpy.ops.render.render(write_still=True)
arm.pose.bones['Head'].matrix_basis.identity()
bpy.ops.wm.save_as_mainfile(filepath=str(out/'beaver-anatomy.blend'))
print(json.dumps(report))
