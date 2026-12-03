import bpy
import math
import random
import tomllib
import sys
from pathlib import Path
from mathutils import Vector

sys.path.insert(0,str(Path(__file__).parent))
from build_art import ROOT,OUT,SOURCE,xyz,rgb,mix,paint,tube,join,active,material

TAU=math.tau
bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene
scene.name='Tree Species Library'
bark_mat=material('Bark')
leaf_mat=material('Foliage')
records=tomllib.loads((ROOT/'crates/world/content/trees.toml').read_text())['tree']
library=[]

def leaves(name,tips,color,rng,willow=False,conifer=False):
    verts=[];faces=[];colors=[]
    for tip,scale in tips:
        for k in range(6 if willow else 8 if not conifer else 6):
            angle=rng.uniform(0,TAU)
            radius=rng.uniform(.12,.65)*scale
            center=Vector(tip)+Vector((math.cos(angle)*radius,rng.uniform(-.25,.35)*scale,math.sin(angle)*radius))
            long=(.30 if not willow else .43)*scale*rng.uniform(.8,1.3)
            width=long*(.50 if not willow else .19)
            direction=Vector((math.cos(angle),-.22 if willow else rng.uniform(-.1,.5),math.sin(angle))).normalized()
            side=Vector((-math.sin(angle),0,math.cos(angle)))
            n=len(verts)
            for a,b,h in [(0,0,.035),(-1,0,0),(-.35,-1,0),(.55,-.66,0),(1,0,0),(.55,.66,0),(-.35,1,0)]:
                verts.append(xyz(center+direction*(a*long)+side*(b*width)+Vector((0,h*scale,0))))
                c=mix(color,rgb('D0D88A'),rng.uniform(.0,.22))
                colors.append((*c,1))
            for j in range(1,7):
                faces.append((n,n+j,n+(j%6)+1))
    mesh=bpy.data.meshes.new(name)
    mesh.from_pydata(verts,[],faces)
    mesh.update()
    obj=bpy.data.objects.new(name,mesh)
    scene.collection.objects.link(obj)
    attr=mesh.color_attributes.new(name='Color',type='FLOAT_COLOR',domain='POINT')
    attr.data.foreach_set('color',[v for c in colors for v in c])
    mesh.color_attributes.active_color=attr
    mesh.materials.append(leaf_mat)
    return obj

for row in records:
    name=row['key'];look=row['look'];rng=random.Random(look['seed'])
    conifer=name in ['Pine','Spruce']
    willow=name=='Willow'
    pieces=[];tips=[]
    bark=f'{look["bark"]:06X}'
    trunk_r=look['trunk_r']
    height=look['centre']+look['radius'][1]
    stem_count=3 if name=='Alder' else 2 if name=='Birch' else 1
    for stem in range(stem_count):
        dx=(stem-(stem_count-1)/2)*.24
        top=height*(.94-.08*stem)
        pts=[(dx,-.08,0),(dx,.28,0),(dx+.06,top*.35,.04),(dx-.09,top*.68,.10),(dx+.10,top,.03)]
        pieces.append(tube(name+' trunk',pts,[trunk_r*1.35,trunk_r,trunk_r*.72,trunk_r*.40,.018],None,bark,10))
        for r in range(5):
            a=r*TAU/5+stem
            pieces.append(tube('Root',[(dx,.22,0),(dx+math.cos(a)*.32,.06,math.sin(a)*.32),(dx+math.cos(a)*.60,-.02,math.sin(a)*.60)],[trunk_r*.56,.065,.009],None,bark,6))
        levels=9 if conifer else 6
        for level in range(levels):
            if conifer:
                y=(.8+level*(top-.9)/(levels-1)) if name=='Spruce' else (top*.48+level*top*.48/(levels-1))
                spread=look['radius'][0]*(1-(y/top)**1.7)*1.3+.12
            else:
                y=look['fork']*.55+level*(top*.84-look['fork']*.55)/(levels-1)
                q=(y-look['centre'])/look['radius'][1]
                spread=look['radius'][0]*math.sqrt(max(.15,1-q*q))
            for branch in range(4 if not conifer else 6):
                angle=(branch/(4 if not conifer else 6))*TAU+level*2.399+rng.uniform(-.16,.16)
                dxz=Vector((math.cos(angle),0,math.sin(angle)))
                start=Vector((dx,y,.05))
                elbow=start+dxz*spread*.48+Vector((0,.22 if not conifer else -.03,0))
                end=start+dxz*spread+Vector((0,.38 if not conifer else -.12,0))
                radius=trunk_r*(.32 if not conifer else .26)*(1-.6*level/levels)
                pieces.append(tube('Branch',[start,elbow,end],[radius,radius*.62,.008],None,bark,6))
                if willow:
                    for k in range(3):
                        base=end+Vector((rng.uniform(-.22,.22),0,rng.uniform(-.22,.22)))
                        length=rng.uniform(.85,1.65)
                        strand=[base,base+dxz*.12+Vector((0,-length*.4,0)),base+dxz*.08+Vector((0,-length,0))]
                        pieces.append(tube('Hanging branch',strand,[.022,.012,.003],None,bark,5))
                        for j in range(3):
                            tips.append((base+Vector((0,-j*length/3,0)),.62))
                else:
                    for fork in [-1,1]:
                        side=Vector((-dxz.z,0,dxz.x))*fork
                        twig=elbow+dxz*spread*.35+side*.30+Vector((0,.32 if not conifer else .03,0))
                        pieces.append(tube('Twig',[elbow,twig],[radius*.48,.004],None,bark,5))
                        tips.append((twig,.85 if not conifer else .78))
                    tips.append((end,.95 if not conifer else .9))
    wood=join(pieces,name+' Bark')
    wood.data.materials.clear();wood.data.materials.append(bark_mat)
    def bark_paint(p,n):
        base=rgb(bark)
        foot=max(0,1-p.y/.7)*.4
        stripe=.94+.06*math.sin(math.atan2(p.z,p.x)*9+p.y*.7)
        c=mix(base,rgb('635C42'),foot)
        if name in ['Birch','Aspen']:
            dash=math.sin(p.y*16+math.atan2(p.z,p.x)*2)*math.sin(p.y*4+math.atan2(p.z,p.x)*7)
            if dash>.72:
                c=mix(c,rgb('4B4540'),.8)
        return tuple(v*stripe for v in c)
    paint(wood,bark_paint)
    color=rgb('557F58' if conifer else '72964E')
    foliage=leaves(name+' foliage',tips,color,rng,willow,conifer)
    obj=join([wood,foliage],name+'_0')
    for face in obj.data.polygons:
        if face.material_index==1:
            face.use_smooth=False
    obj.data.validate(clean_customdata=False)
    obj.asset_mark()
    obj.asset_data.description=name+' with separate bark and foliage material regions; seasonal colors and leaf cover are applied in game.'
    library.append(obj)
    for lod,ratio in [(1,.38),(2,.11)]:
        copy=obj.copy();copy.data=obj.data.copy();scene.collection.objects.link(copy)
        copy.name=name+'_'+str(lod)
        active(copy)
        dec=copy.modifiers.new('Distant canopy','DECIMATE');dec.ratio=ratio
        bpy.ops.object.modifier_apply(modifier=dec.name)
        copy.data.validate(clean_customdata=False)
        library.append(copy)
bpy.ops.object.select_all(action='DESELECT')
for obj in library:obj.select_set(True)
bpy.ops.export_scene.gltf(filepath=str(OUT/'trees.glb'),export_format='GLB',use_selection=True,export_animations=False,export_yup=True,export_extras=True)
for i,obj in enumerate(library):
    obj.location=(i//3*5,0,0)
    if i%3:
        obj.hide_set(True);obj.hide_render=True
scene.render.engine='BLENDER_WORKBENCH'
scene.display.shading.color_type='VERTEX'
scene.display.shading.show_shadows=True
scene.display.shading.show_cavity=True
scene.world=bpy.data.worlds.new('Forest studio');scene.world.color=(.13,.16,.19)
scene.view_settings.view_transform='Standard'
camdata=bpy.data.cameras.new('Species lineup')
camera=bpy.data.objects.new('Species lineup',camdata);scene.collection.objects.link(camera)
camera.location=(18,-30,13)
camera.rotation_euler=(Vector((18,0,2.4))-camera.location).to_track_quat('-Z','Y').to_euler()
camdata.type='ORTHO';camdata.ortho_scale=42
scene.camera=camera
scene.render.resolution_x=1800;scene.render.resolution_y=600;scene.render.resolution_percentage=100
for screen in bpy.data.screens:
    for area in screen.areas:
        if area.type=='VIEW_3D':
            area.spaces.active.shading.color_type='VERTEX'
            area.spaces.active.region_3d.view_location=(17,0,2.4)
            area.spaces.active.region_3d.view_distance=40
            area.spaces.active.region_3d.view_rotation=camera.rotation_euler.to_quaternion()
bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE/'trees.blend'))
scene.render.filepath=str(SOURCE/'trees.png')
bpy.ops.render.render(write_still=True)
print([(o.name,sum(len(p.vertices)-2 for p in o.data.polygons)) for o in library])
