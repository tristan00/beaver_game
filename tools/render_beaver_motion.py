import bpy
import sys
from pathlib import Path
from mathutils import Vector

root=Path(__file__).resolve().parents[1]
names=sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else ['Walk','Swim','Gnaw','Dig']
bpy.ops.wm.open_mainfile(filepath=str(root/'art/source/beaver.blend'))
scene=bpy.context.scene;rig=next(o for o in scene.objects if o.type=='ARMATURE')
scene.render.engine='CYCLES';scene.cycles.samples=12;scene.cycles.use_denoising=True
scene.render.resolution_x=640;scene.render.resolution_y=480;scene.render.resolution_percentage=100
scene.render.image_settings.media_type='VIDEO';scene.render.image_settings.file_format='FFMPEG'
scene.render.ffmpeg.format='MPEG4';scene.render.ffmpeg.codec='H264';scene.render.ffmpeg.constant_rate_factor='MEDIUM'
scene.render.fps=15;scene.frame_step=2
bpy.ops.mesh.primitive_plane_add(size=200,location=(0,0,-.025))
floor=bpy.context.object;mat=bpy.data.materials.new('Motion review ground');mat.use_nodes=True
shader=mat.node_tree.nodes.get('Principled BSDF');shader.inputs['Base Color'].default_value=(.20,.18,.15,1);shader.inputs['Roughness'].default_value=.9
floor.data.materials.append(mat)
camera=scene.camera;camera.location=(3.6,-5.3,2.35);camera.data.ortho_scale=3.8
camera.rotation_euler=(Vector((0,.20,.52))-camera.location).to_track_quat('-Z','Y').to_euler()
for name in names:
    action=bpy.data.actions[name];rig.animation_data.action=action
    scene.frame_start=1;scene.frame_end=round(action.frame_range[1])
    floor.location.z=-.65 if name=='Swim' else -.025
    scene.render.filepath=str(root/'art/source'/('beaver-'+name.lower()+'.mp4'))
    bpy.ops.render.render(animation=True)
