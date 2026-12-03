import bpy
import sys
from pathlib import Path
from mathutils import Vector

root=Path(__file__).resolve().parents[1]
names=sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else ['beaver']
for name in names:
    bpy.ops.wm.open_mainfile(filepath=str(root/'art/source'/f'{name}.blend'))
    scene=bpy.context.scene
    scene.render.engine='CYCLES';scene.cycles.samples=24
    scene.view_settings.view_transform='AgX'
    scene.render.resolution_x=1400;scene.render.resolution_y=1000;scene.render.resolution_percentage=100
    bpy.ops.mesh.primitive_plane_add(size=200,location=(0,0,-.025))
    floor=bpy.context.object;floor.name='Review ground'
    mat=bpy.data.materials.new('Warm grey studio');mat.use_nodes=True
    shader=mat.node_tree.nodes.get('Principled BSDF');shader.inputs['Base Color'].default_value=(.20,.18,.15,1);shader.inputs['Roughness'].default_value=.9
    floor.data.materials.append(mat)
    camera=scene.camera;camera.data.type='ORTHO';camera.data.ortho_scale=4.5 if name=='deer' else 4.1
    rig=next(o for o in scene.objects if o.type=='ARMATURE')
    poses=[('three-quarter',(3.6,-5.3,2.35),'Idle',1),('side',(5.5,.4,1.7),'Idle',1),('walk',(3.6,-5.3,2.35),'Walk',15)]
    if name!='beaver':poses += [('forage',(3.6,-5.3,2.35),'Forage',16),('rest',(3.6,-5.3,2.35),'Rest',1)]
    if name=='bird':poses += [('flight',(3.6,-5.3,2.35),'Fly',1)]
    if name=='beaver':poses += [('gnaw',(3.6,-5.3,2.35),'Gnaw',12),('rest',(3.6,-5.3,2.35),'Rest',1),('swim',(3.6,-5.3,2.35),'Swim',12),('paws',(3,-.7,2.3),'Idle',1),('paws-lod',(3,-.7,2.3),'Idle',1)]
    for label,position,action,frame in poses:
        floor.location.z=-.65 if action=='Swim' else -.025
        rig.animation_data.action=bpy.data.actions[action];scene.frame_set(frame)
        close=label.startswith('paws')
        target=(.55,.05,.08) if close else (0,.05,1.25 if name=='deer' else 1.05 if name=='wolf' else .58 if name=='rabbit' else .46 if name=='bird' else .52)
        camera.data.ortho_scale=1.8 if close else 3.9 if name=='deer' else 3.6 if name=='wolf' else 2.2 if name=='rabbit' else 1.65 if name=='bird' else 4.1
        if name=='beaver':
            scene.objects['Beaver_Mesh'].hide_render=label=='paws-lod'
            scene.objects['Beaver_LOD'].hide_render=label!='paws-lod'
        camera.location=position;camera.rotation_euler=(Vector(target)-camera.location).to_track_quat('-Z','Y').to_euler()
        scene.render.filepath=str(root/'art/source'/f'{name}-{label}.png')
        bpy.ops.render.render(write_still=True)
