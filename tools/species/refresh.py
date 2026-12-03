import sys,json
from pathlib import Path
sys.path.insert(0,str(Path(__file__).parent))
from models import *
from motion import animate
from build import render
keys=sys.argv[sys.argv.index('--')+1:]
for key in keys:
    bpy.ops.wm.open_mainfile(filepath=str(SOURCE/f'{key}.blend'));scene=bpy.context.scene;rig=next(o for o in scene.objects if o.type=='ARMATURE');model=scene.objects[key+'_Mesh'];lod=scene.objects[key+'_LOD']
    for o in list(scene.objects):
        if o.type in ['CAMERA','LIGHT'] or o.name=='Review ground':bpy.data.objects.remove(o,do_unlink=True)
    rig.animation_data_clear()
    for a in list(bpy.data.actions):bpy.data.actions.remove(a)
    for b in rig.pose.bones:b.matrix_basis.identity()
    clips=animate(rig,model,key,SPECIES[key][2]);export_asset(key,rig,model,lod,clips)
    path=SOURCE/f'{key}.json';meta=json.loads(path.read_text());meta['clips']=clips;path.write_text(json.dumps(meta,indent=2));render(rig,model,key,clips);print('REFRESHED',key,flush=True)
