import bpy
import sys
from pathlib import Path

root=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(root/'tools'))
from build_art import make_actions,active

bpy.ops.wm.open_mainfile(filepath=str(root/'art/source/beaver.blend'))
scene=bpy.context.scene
rig=next(o for o in scene.objects if o.type=='ARMATURE')
rig.animation_data_clear()
for action in list(bpy.data.actions):bpy.data.actions.remove(action)
def point(name):
    p=rig.data.bones[name].head_local
    return (p.x,p.z,-p.y)
limbs=['Front.L','Front.R','Hind.L','Hind.R']
make_actions(rig,'beaver',[point(n) for n in limbs],[point('Foot'+n) for n in limbs],[point('Shin'+n) for n in limbs],anatomical=True)
rig.animation_data.action=None
for bone in rig.pose.bones:bone.matrix_basis.identity()
scene.frame_set(1)
active(rig)
for obj in scene.objects:
    if obj.type=='MESH' and any(m.type=='ARMATURE' and m.object==rig for m in obj.modifiers):
        obj.hide_set(False);obj.select_set(True)
bpy.ops.export_scene.gltf(filepath=str(root/'crates/game/assets/models/beaver.glb'),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_force_sampling=True,export_anim_single_armature=True,export_apply=False,export_yup=True,export_vertex_color='NAME',export_vertex_color_name='Color',export_all_vertex_colors=False)
for obj in scene.objects:
    if obj.name=='Beaver_LOD':obj.hide_set(True)
bpy.ops.wm.save_as_mainfile(filepath=str(root/'art/source/beaver.blend'))
