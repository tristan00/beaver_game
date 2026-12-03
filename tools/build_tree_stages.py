import bpy
import math
import random
import sys
import tomllib
from pathlib import Path
from mathutils import Vector

sys.path.insert(0,str(Path(__file__).parent))
from build_art import ROOT,OUT,SOURCE,xyz,rgb,paint,tube,join,active,material,ellipsoid

bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene;scene.name='Tree Growth Stages'
woodmat=material('Bark');leafmat=material('Foliage')
records=tomllib.loads((ROOT/'crates/world/content/trees.toml').read_text())['tree']
objects=[]
for index,row in enumerate(records):
    look=row['look'];name=row['key'];height=look['centre']+look['radius'][1]
    evergreen=look.get('evergreen',False)
    bark=f'{look["bark"]:06X}'
    for stage in ['Seedling','Young','Old']:
        rng=random.Random(look['seed']);pieces=[]
        if stage=='Old':
            bpy.ops.import_scene.gltf(filepath=str(OUT/'trees.glb'))
            imported=list(bpy.context.selected_objects)
            chosen=next(o for o in imported if o.name==name+'_0')
            obj=chosen.copy();obj.data=chosen.data.copy();scene.collection.objects.link(obj)
            for o in imported:bpy.data.objects.remove(o,do_unlink=True)
            obj.name=name+'_'+stage+'_0'
            leaf_slots={i for i,m in enumerate(obj.data.materials) if m and m.name.startswith('Foliage')}
            bark_vertices={i for p in obj.data.polygons if p.material_index not in leaf_slots for i in p.vertices}
            for v in obj.data.vertices:
                if v.index in bark_vertices:
                    h=v.co.z;factor=1.20+.22*max(0,1-h/height)
                    v.co.x*=factor;v.co.y*=factor
            color=obj.data.color_attributes.active_color
            if color:
                for c in color.data:c.color=(*[v*.84 for v in c.color[:3]],c.color[3])
        else:
            r=look['trunk_r']*(.42 if stage=='Seedling' else .66)
            stem=tube(name+' stem',[(0,0,0),(.035,height*.45,0),(-.025,height*.82,.02),(0,height,0)],[r,r*.70,r*.35,.008],None,bark,7)
            stem.data.materials.append(woodmat);pieces.append(stem)
            levels=3 if stage=='Seedling' else 5
            for level in range(levels):
                y=height*(.28+.60*level/max(1,levels-1))
                for side in range(2 if not evergreen else 4):
                    a=side*math.tau/(2 if not evergreen else 4)+level*2.399
                    radius=look['radius'][0]*(.42 if stage=='Seedling' else .70)*(1-(.95 if evergreen else .5)*level/levels)
                    start=Vector((0,y,0));end=start+Vector((math.cos(a)*radius,height*.09,math.sin(a)*radius))
                    branch=tube('Shoot',[start,end],[r*.35,.003],None,bark,5)
                    branch.data.materials.append(woodmat);pieces.append(branch)
                    for k in range(3 if stage=='Seedling' else 6):
                        p=end+Vector((rng.uniform(-.25,.25),rng.uniform(-.05,.22),rng.uniform(-.25,.25)))
                        size=(.10,.025,.38) if evergreen else (.09,.025,.38) if name=='Willow' else (.24,.045,.35)
                        leaf=ellipsoid('Leaf shoot',tuple(p),size,color='789F52',seg=8)
                        leaf.rotation_euler.z=-a
                        leaf.data.materials.append(leafmat);pieces.append(leaf)
            obj=join(pieces,name+'_'+stage+'_0')
        obj.data.validate(clean_customdata=False);obj.asset_mark();objects.append(obj)
        for lod,ratio in [(1,.45),(2,.17)]:
            copy=obj.copy();copy.data=obj.data.copy();scene.collection.objects.link(copy);copy.name=name+'_'+stage+'_'+str(lod)
            active(copy);d=copy.modifiers.new('Growth LOD','DECIMATE');d.ratio=ratio;bpy.ops.object.modifier_apply(modifier=d.name)
            copy.data.validate(clean_customdata=False);objects.append(copy)
bpy.ops.object.select_all(action='DESELECT')
for o in objects:o.select_set(True)
bpy.ops.export_scene.gltf(filepath=str(OUT/'tree_stages.glb'),export_format='GLB',use_selection=True,export_animations=False,export_yup=True)
for i,o in enumerate(objects):
    species=i//9;stage=(i%9)//3;lod=i%3
    scale=[.11,.48,1.12][stage];o.scale=(scale,scale,scale);o.location=(species*6,stage*7,0)
    if lod:o.hide_set(True);o.hide_render=True
bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE/'tree_stages.blend'))
print('Exported',len(objects),'growth-stage meshes')
