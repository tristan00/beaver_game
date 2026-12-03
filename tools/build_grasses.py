import bpy
import math
import random
import sys
from pathlib import Path
from mathutils import Vector

sys.path.insert(0,str(Path(__file__).parent))
from build_art import OUT,SOURCE,xyz,rgb,mix,paint,tube,join,active,material,ellipsoid

bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene
scene.name='Meadow and Shore Grasses'
green=material('Grass')
seed=material('Seedheads')
library=[]

def blades(name,count,height,width,spread,curve,rng,lod):
    vertices=[];faces=[];colors=[]
    segments=5 if lod==0 else 3
    for k in range(count):
        angle=k*2.399+rng.uniform(-.25,.25)
        direction=Vector((math.cos(angle),0,math.sin(angle)))
        side=Vector((-direction.z,0,direction.x))
        root=direction*rng.uniform(0,spread)
        h=height*rng.uniform(.55,1.12)
        length=curve*rng.uniform(.65,1.3)
        start=len(vertices)
        for j in range(segments+1):
            t=j/segments
            center=root+Vector((0,h*t*(1-.18*length*t),0))+direction*length*h*t*t
            w=width*(math.sin(math.pi*t*.85)*.7+.3)*(1-t)**.6
            for offset,ridge in [(-1,0),(0,.012),(1,0)]:
                vertices.append(xyz(center+side*w*offset+Vector((0,ridge*math.sin(math.pi*t),0))))
                shade=.20+.65*t+rng.uniform(-.08,.08)
                c=mix(rgb('365D32'),rgb('A8BD67'),shade)
                colors.append((*c,1))
        for j in range(segments):
            for a in range(2):
                v=start+j*3+a
                faces.extend([(v,v+1,v+4),(v,v+4,v+3)])
    mesh=bpy.data.meshes.new(name)
    mesh.from_pydata(vertices,[],faces);mesh.update()
    obj=bpy.data.objects.new(name,mesh);scene.collection.objects.link(obj)
    attr=mesh.color_attributes.new(name='Color',type='FLOAT_COLOR',domain='POINT')
    attr.data.foreach_set('color',[v for c in colors for v in c]);mesh.color_attributes.active_color=attr
    mesh.materials.append(green)
    return obj

specs=[('MeadowTuft',12,.30,.021,.10,.75),('MeadowSeedheads',10,.42,.018,.12,.56),('DryTuft',14,.38,.018,.14,.95),('Sedge',26,.48,.025,.11,.80),('CanaryGrass',24,.94,.029,.16,.35),('Horsetail',12,.68,.013,.14,.12),('Cattail',18,1.05,.033,.17,.40)]
for index,(name,count,height,width,spread,curve) in enumerate(specs):
    for lod in range(2):
        rng=random.Random(171+index)
        objects=[blades(name,count if lod==0 else max(5,count//2),height,width*(1.0 if lod==0 else 1.2),spread,curve,rng,lod)]
        stems=4 if name in ['MeadowSeedheads','CanaryGrass','Cattail'] else 0
        if name=='Horsetail':
            stems=8 if lod==0 else 4
        for k in range(stems):
            angle=k*2.399;root=Vector((math.cos(angle)*spread,0,math.sin(angle)*spread))
            tip=root+Vector((math.cos(angle)*height*.12,height*rng.uniform(.80,1.08),math.sin(angle)*height*.12))
            stem=tube('Stem',[root,root.lerp(tip,.55),tip],[.010,.008,.004],None,'66844B',6)
            stem.data.materials.append(green);objects.append(stem)
            if name=='Horsetail':
                for ring in range(2,6):
                    center=root.lerp(tip,ring/7)
                    for branch in range(5 if lod==0 else 3):
                        a=branch*math.tau/(5 if lod==0 else 3)+ring
                        end=center+Vector((math.cos(a)*.085,.035,math.sin(a)*.085))
                        twig=tube('Jointed branch',[center,end],[.004,.0015],None,'78904D',4)
                        twig.data.materials.append(green);objects.append(twig)
            elif name=='Cattail':
                head=ellipsoid('Cattail head',tuple(tip-Vector((0,.10,0))),(.033,.13,.033),color='755238',seg=12)
                head.data.materials.append(seed);objects.append(head)
            else:
                for branch in range(5 if lod==0 else 3):
                    a=branch*2.399
                    p=tip+Vector((math.cos(a)*.035,-branch*.022,math.sin(a)*.035))
                    head=ellipsoid('Seed panicle',tuple(p),(.016,.045,.016),color='B6A771',seg=8)
                    head.data.materials.append(seed);objects.append(head)
        obj=join(objects,name+'_'+str(lod))
        if name=='DryTuft':
            paint(obj,lambda p,n:mix(rgb('776341'),rgb('C4B17D'),min(1,p.y/height)))
        obj.data.validate(clean_customdata=False)
        obj.asset_mark();obj.asset_data.description='Root-pinned meadow or riparian grass; seasonal palette and wind deformation applied in game.'
        library.append(obj)
bpy.ops.object.select_all(action='SELECT')
bpy.ops.export_scene.gltf(filepath=str(OUT/'grasses.glb'),export_format='GLB',use_selection=True,export_animations=False,export_yup=True)
for i,obj in enumerate(library):
    obj.location=((i//2)*1.4,0,0)
    if i%2:obj.hide_set(True);obj.hide_render=True
scene.render.engine='BLENDER_WORKBENCH'
scene.display.shading.color_type='VERTEX';scene.display.shading.show_cavity=True
scene.world=bpy.data.worlds.new('Grass studio');scene.world.color=(.16,.18,.16)
scene.view_settings.view_transform='Standard'
camdata=bpy.data.cameras.new('Grass lineup');camera=bpy.data.objects.new('Grass lineup',camdata);scene.collection.objects.link(camera)
camera.location=(4,-10,5);camera.rotation_euler=(Vector((4,0,.4))-camera.location).to_track_quat('-Z','Y').to_euler()
camdata.type='ORTHO';camdata.ortho_scale=10.5;scene.camera=camera
scene.render.resolution_x=1600;scene.render.resolution_y=650;scene.render.resolution_percentage=100
for screen in bpy.data.screens:
    for area in screen.areas:
        if area.type=='VIEW_3D':
            area.spaces.active.shading.color_type='VERTEX'
            area.spaces.active.region_3d.view_location=(4,0,.4)
            area.spaces.active.region_3d.view_distance=11
            area.spaces.active.region_3d.view_rotation=camera.rotation_euler.to_quaternion()
bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE/'grasses.blend'))
scene.render.filepath=str(SOURCE/'grasses.png');bpy.ops.render.render(write_still=True)
print([(o.name,sum(len(p.vertices)-2 for p in o.data.polygons)) for o in library])
