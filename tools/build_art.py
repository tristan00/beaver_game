import bpy
import math
import random
import json
import sys
from pathlib import Path
from mathutils import Vector, Quaternion
sys.path.insert(0,str(Path(__file__).parent))
from woodland_surface import fur_layers,painted_atlas,combed_coat

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'crates/game/assets/models'
SOURCE = ROOT / 'art/source'
OUT.mkdir(parents=True, exist_ok=True)
SOURCE.mkdir(parents=True, exist_ok=True)
TAU = math.tau

def xyz(p):
    return Vector((p[0], -p[2], p[1]))

def linear(v):
    return v / 12.92 if v < 0.04045 else ((v + 0.055) / 1.055) ** 2.4

def rgb(hexcode):
    return tuple(linear(int(hexcode[i:i+2], 16) / 255) for i in (0,2,4))

def mix(a,b,t):
    return tuple(x+(y-x)*t for x,y in zip(a,b))

def smooth(a,b,x):
    t = max(0,min(1,(x-a)/(b-a)))
    return t*t*(3-2*t)

def material(name):
    m = bpy.data.materials.get(name) or bpy.data.materials.new(name)
    m.use_nodes = True
    bs = m.node_tree.nodes.get('Principled BSDF')
    bs.inputs['Roughness'].default_value = 0.86
    v = m.node_tree.nodes.new('ShaderNodeVertexColor')
    v.layer_name = 'Color'
    m.node_tree.links.new(v.outputs['Color'],bs.inputs['Base Color'])
    return m

def active(obj):
    bpy.ops.object.select_all(action='DESELECT')
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj

def ellipsoid(name,p,r,bone=None,color=None,seg=20):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=seg,ring_count=12 if seg>=16 else 6,location=xyz(p))
    obj = bpy.context.object
    obj.name = name
    obj.scale = (r[0],r[2],r[1])
    bpy.ops.object.transform_apply(location=True,rotation=True,scale=True)
    for face in obj.data.polygons:
        face.use_smooth = True
    if bone:
        g = obj.vertex_groups.new(name=bone)
        g.add(list(range(len(obj.data.vertices))),1,'REPLACE')
    if color:
        paint(obj,lambda p,n:rgb(color))
    return obj

def paint(obj, fn):
    attr = obj.data.color_attributes.get('Color') or obj.data.color_attributes.new(name='Color',type='FLOAT_COLOR',domain='POINT')
    for v,c in zip(obj.data.vertices,attr.data):
        p,n = v.co,v.normal
        c.color = (*fn(Vector((p.x,p.z,-p.y)),Vector((n.x,n.z,-n.y))),1)
    obj.data.color_attributes.active_color = attr

def join(objects,name):
    bpy.ops.object.select_all(action='DESELECT')
    for o in objects:
        o.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]
    bpy.ops.object.join()
    obj = bpy.context.object
    obj.name = name
    return obj

def tube(name,points,radii,bone,color,segments=8):
    verts=[]
    faces=[]
    for i,p in enumerate(points):
        tangent=xyz(points[min(i+1,len(points)-1)])-xyz(points[max(i-1,0)])
        q=tangent.to_track_quat('Z','Y')
        for k in range(segments):
            a=k*TAU/segments
            verts.append(xyz(p)+q@Vector((math.cos(a)*radii[i],math.sin(a)*radii[i],0)))
    for i in range(len(points)-1):
        for k in range(segments):
            a=i*segments+k;b=i*segments+(k+1)%segments
            faces.append((a,b,b+segments,a+segments))
    faces.append(tuple(reversed(range(segments))))
    faces.append(tuple((len(points)-1)*segments+k for k in range(segments)))
    mesh=bpy.data.meshes.new(name)
    mesh.from_pydata(verts,[],faces)
    mesh.update()
    obj=bpy.data.objects.new(name,mesh)
    bpy.context.scene.collection.objects.link(obj)
    for p in mesh.polygons:
        p.use_smooth=True
    if bone:
        obj.vertex_groups.new(name=bone).add(list(range(len(verts))),1,'REPLACE')
    paint(obj,lambda p,n:rgb(color))
    return obj

def bone_add(arm,name,p,parent=None):
    b = arm.edit_bones.new(name)
    b.head = xyz(p)
    b.tail = b.head+Vector((0,0,0.18))
    if parent:
        b.parent = arm.edit_bones[parent]
    return b

def inset_eye(p,side,bone,size):
    center=Vector(p);normal=Vector((side*.82,.12,.56)).normalized()
    up=(Vector((0,1,0))-normal*normal.y).normalized();across=up.cross(normal).normalized()
    points=[xyz(center+normal*.008)];colors=[(*rgb('1C140F'),1)]
    for radius in [1,1.16]:
        for i in range(20):
            a=i*TAU/20
            q=center+across*(math.cos(a)*size*radius)+up*(math.sin(a)*size*.57*radius)
            points.append(xyz(q));colors.append((*rgb('1C140F' if radius==1 else '5B3D28'),1))
    faces=[(0,1+i,1+(i+1)%20) for i in range(20)]
    faces += [(1+i,21+i,21+(i+1)%20,1+(i+1)%20) for i in range(20)]
    mesh=bpy.data.meshes.new('Inset almond eye');mesh.from_pydata(points,[],faces);mesh.update()
    obj=bpy.data.objects.new('Inset almond eye',mesh);bpy.context.scene.collection.objects.link(obj)
    obj.vertex_groups.new(name=bone).add(list(range(len(points))),1,'REPLACE')
    attr=mesh.color_attributes.new(name='Color',type='FLOAT_COLOR',domain='POINT');attr.data.foreach_set('color',[v for c in colors for v in c]);mesh.color_attributes.active_color=attr
    return obj,tuple(center+normal*.010+up*.007+across*.008)

def hoof(p,bone):
    bpy.ops.mesh.primitive_cube_add(size=1,location=xyz(p))
    obj=bpy.context.object;obj.name='Cloven hoof';obj.scale=(.061,.18,.14)
    bpy.ops.object.transform_apply(location=True,rotation=True,scale=True)
    bevel=obj.modifiers.new('Hoof edge','BEVEL');bevel.width=.015;bevel.segments=2
    bpy.ops.object.modifier_apply(modifier=bevel.name)
    obj.vertex_groups.new(name=bone).add(list(range(len(obj.data.vertices))),1,'REPLACE')
    paint(obj,lambda p,n:rgb('514333'));return obj

def make_animal(species):
    if species=='beaver':
        from build_beaver import build
        return build()
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.name = species.title()+' Studio'
    wolf = species == 'wolf'
    deer = species == 'deer'
    rabbit = species == 'rabbit'
    bird = species == 'bird'
    if wolf:
        volumes = [('Torso',(0,1.12,-.25),(.23,.31,.69)),('Chest',(0,1.19,.40),(.30,.43,.38)),('Chest',(0,1.48,.64),(.26,.37,.29)),('Head',(0,1.72,.88),(.23,.22,.29)),('Head',(0,1.64,1.16),(.135,.115,.27))]
        hip = [(-.19,.98,.47),(.19,.98,.47),(-.19,1.04,-.65),(.19,1.04,-.65)]
        feet = [(-.19,.08,.55),(.19,.08,.55),(-.19,.08,-.60),(.19,.08,-.60)]
        head,tail = (0,1.62,.72),(0,1.26,-.83)
        eyes = [(-.17,1.77,1.07),(.17,1.77,1.07)]
        ears = [(-.16,1.99,.80),(.16,1.99,.80)]
        coat = ('3C4145','7C807E','D5D2C0')
    elif deer:
        volumes = [('Torso',(0,.99,-.18),(.29,.32,.63)),('Chest',(0,1.10,.40),(.22,.34,.30)),('Chest',(0,1.40,.54),(.16,.38,.18)),('Head',(0,1.70,.73),(.18,.20,.25)),('Head',(0,1.60,.95),(.12,.12,.20))]
        hip = [(-.16,.86,.40),(.16,.86,.40),(-.18,.88,-.50),(.18,.88,-.50)]
        feet = [(-.16,.065,.44),(.16,.065,.44),(-.18,.065,-.48),(.18,.065,-.48)]
        head,tail = (0,1.60,.59),(0,1.05,-.72)
        eyes = [(-.155,1.75,.85),(.155,1.75,.85)]
        ears = [(-.22,1.91,.63),(.22,1.91,.63)]
        coat = ('73503A','AF7E50','E4CF9E')
    elif rabbit:
        volumes = [('Torso',(0,.38,-.18),(.32,.34,.42)),('Chest',(0,.43,.20),(.22,.28,.27)),('Head',(0,.63,.40),(.23,.23,.22)),('Head',(0,.54,.58),(.19,.11,.14))]
        hip = [(-.14,.27,.24),(.14,.27,.24),(-.22,.29,-.24),(.22,.29,-.24)]
        feet = [(-.14,.045,.36),(.14,.045,.36),(-.22,.055,-.05),(.22,.055,-.05)]
        head,tail = (0,.58,.27),(0,.35,-.52)
        eyes = [(-.186,.67,.50),(.186,.67,.50)]
        ears = [(-.12,.94,.35),(.12,.94,.35)]
        coat = ('786B5A','A99C83','E9E1C9')
    else:
        volumes = [('Torso',(0,.47,0),(.24,.31,.34)),('Chest',(0,.60,.17),(.21,.25,.23)),('Head',(0,.80,.29),(.20,.20,.20))]
        hip = [(-.10,.27,.02),(.10,.27,.02),(-.10,.27,-.08),(.10,.27,-.08)]
        feet = [(-.10,.035,.12),(.10,.035,.12),(-.10,.035,.12),(.10,.035,.12)]
        head,tail = (0,.73,.21),(0,.44,-.25)
        eyes = [(-.16,.83,.39),(.16,.83,.39)]
        ears = []
        coat = ('39494C','677C7A','D9B68C')
    nodes = [('Root',(0,0,0),None),('Torso',(0,.5,0),'Root'),('Chest',(0,.64,.28),'Torso'),('Head',head,'Chest'),('Jaw',(0,head[1]-.12,head[2]+.22),'Head'),('Tail',tail,'Torso')]
    for k in range(4 if not bird else 2):
        side = 'L' if k%2==0 else 'R'
        kind = 'Front' if k<2 else 'Hind'
        upper = kind+'.'+side
        lower = 'Shin'+kind+'.'+side
        p = Vector(hip[k]); foot = Vector(feet[k]); knee = p.lerp(foot,.54)
        knee.z += -.08 if k<2 else .12
        nodes += [(upper,p,'Chest' if k<2 else 'Torso'),(lower,knee,upper),('Foot'+kind+'.'+side,foot,lower)]
        r = .06 if deer or bird else .095
        if rabbit and k>=2:
            r = .18
        if not bird:
            volumes += [(upper,tuple(p.lerp(knee,.5)),(r,(p.y-knee.y)*.7+r*.5,r)),(lower,tuple(knee.lerp(foot,.5)),(r*.68,(knee.y-foot.y)*.65+r*.5,r*.68))]
            if not deer:volumes.append((lower,feet[k],(r*1.15,.055,.18 if rabbit else .14)))
    for k,p in enumerate(ears):
        nodes.append(('Ear.'+('L' if k==0 else 'R'),p,'Head'))
    for k,p in enumerate(eyes):
        nodes.append(('Eye.'+('L' if k==0 else 'R'),p,'Head'))
    if bird:
        nodes += [('Wing.L',(-.19,.58,.03),'Chest'),('Wing.R',(.19,.58,.03),'Chest')]
    arm = bpy.data.armatures.new(species.title()+' Skeleton')
    rig = bpy.data.objects.new(species.title(),arm)
    scene.collection.objects.link(rig)
    active(rig)
    bpy.ops.object.mode_set(mode='EDIT')
    for name,p,parent in nodes:
        bone_add(arm,name,p,parent)
    bpy.ops.object.mode_set(mode='OBJECT')
    rig.show_in_front = True
    masses = [ellipsoid(b,p,r) for b,p,r in volumes]
    skin = join(masses,'Coat')
    active(skin)
    remesh = skin.modifiers.new('Continuous sculpt surface','REMESH')
    remesh.mode = 'VOXEL'
    remesh.voxel_size = .023 if not bird else .018
    remesh.use_smooth_shade = True
    bpy.ops.object.modifier_apply(modifier=remesh.name)
    sm = skin.modifiers.new('Sculpt polish','SMOOTH')
    sm.factor = 1.1
    sm.iterations = 3
    bpy.ops.object.modifier_apply(modifier=sm.name)
    dec = skin.modifiers.new('Game topology','DECIMATE')
    dec.ratio = .52
    bpy.ops.object.modifier_apply(modifier=dec.name)
    groups = {name:skin.vertex_groups.new(name=name) for name,_,_ in nodes}
    for v in skin.data.vertices:
        p = Vector((v.co.x,v.co.z,-v.co.y))
        head_weight=smooth(head[2]-.12,head[2]+.20,p.z)*smooth(head[1]-.40,head[1]-.12,p.y)
        chest_weight=smooth(-.05,.42,p.z)*(1-head_weight)
        scores={'Torso':(1-head_weight-chest_weight),'Chest':chest_weight,'Head':head_weight}
        k=min(range(4 if not bird else 2),key=lambda i:(p.x-hip[i][0])**2+(p.z-hip[i][2])**2)
        h=Vector(hip[k]);foot=Vector(feet[k]);knee=h.lerp(foot,.54);knee.z+=-.08 if k<2 else .12
        limb=smooth(h.y+.12,h.y-.16,p.y)*smooth(.05,.17 if not deer else .12,abs(p.x))
        along=max(0,min(1,(h.y-p.y)/max(.01,h.y-foot.y)))
        axis=h.lerp(foot,along)
        radius=.075 if deer else .18 if rabbit and k>=2 else .115
        distance=math.sqrt((p.x-axis.x)**2+(p.z-axis.z)**2)
        limb*=1-smooth(radius*.75,radius*1.6,distance)
        lower=smooth(knee.y+.09,knee.y-.08,p.y)
        scores={n:w*(1-limb) for n,w in scores.items()}
        kind='Front' if k<2 else 'Hind';side='L' if k%2==0 else 'R'
        scores[kind+'.'+side]=limb*(1-lower)
        paw=smooth(foot.y+.09,foot.y+.035,p.y)*smooth(foot.z-.10,foot.z+.04,p.z)
        scores['Shin'+kind+'.'+side]=limb*lower*(1-paw)
        scores['Foot'+kind+'.'+side]=limb*lower*paw
        best=sorted(scores.items(),key=lambda x:-x[1])[:4]
        total = sum(w for _,w in best)
        for name,w in best:
            groups[name].add([v.index],w/total,'REPLACE')
    dark,mid,light = map(rgb,coat)
    def fur(p,n):
        ventral = smooth(.05,-.55,n.y)*.56
        muzzle = smooth(head[2]+.22,head[2]+.50,p.z)*smooth(head[1]+.15,head[1]-.13,p.y)
        c = mix(mid,light,max(ventral,muzzle*.85))
        c = mix(c,dark,smooth(.1,.85,n.y)*.38)
        fleck = .12*math.sin(p.x*37+p.y*27+math.sin(p.z*12))*math.sin(p.z*16-p.y*17)
        if wolf:c=mix(c,dark,smooth(.75,1.35,p.y)*smooth(.75,-.40,p.z)*.50)
        if deer:c=mix(c,light,smooth(.18,.28,abs(p.x))*smooth(.45,1.0,p.y)*.14)
        return tuple(max(0,min(1,x*(1+fleck))) for x in c)
    paint(skin,fur)
    details = [skin,fur_layers(skin,species,fur)]
    for k,p in enumerate(eyes):
        s = -1 if k==0 else 1
        bone = 'Eye.'+('L' if k==0 else 'R')
        eye,glint=inset_eye(p,s,bone,.030 if wolf or deer else .034 if rabbit else .026)
        details.append(eye);details.append(ellipsoid('Eye catchlight',glint,(.0035,)*3,bone,'D6BA88',8))
    for k,p in enumerate(ears):
        bone = 'Ear.'+('L' if k==0 else 'R')
        rr = (.105,.15,.07) if wolf else (.18,.07,.075) if deer else (.075,.32,.06)
        if wolf:
            details.append(tube('Pointed ear',[(p[0],p[1]-.10,p[2]),(p[0]*1.1,p[1]+.04,p[2]-.015),(p[0]*1.2,p[1]+.18,p[2]-.025)],[.115,.078,.008],bone,coat[0],6))
            details.append(ellipsoid('Inner ear',(p[0],p[1]+.015,p[2]+.065),(.055,.10,.018),bone,'9A8981',12))
        else:
            details.append(ellipsoid('Ear',p,rr,bone,coat[1]))
            details.append(ellipsoid('Inner ear',(p[0],p[1],p[2]+.048),(rr[0]*.65,rr[1]*.73,.024),bone,'B58979'))
    nose = (0,1.64,1.445) if wolf else (0,1.60,1.12) if deer else (0,.57,.69)
    if not bird:
        details.append(ellipsoid('Nose',nose,(.07,.047,.05),'Head','302A24' if not rabbit else 'A77570'))
        hinge=(0,head[1]-.12,head[2]+.22)
        jaw_end=nose[2]-.10
        jaw_center=(0,(hinge[1]+nose[1]-.095)/2,(hinge[2]+jaw_end)/2)
        jaw_length=(jaw_end-hinge[2])/2+.02
        details.append(ellipsoid('Lower jaw',jaw_center,(.09,.032,jaw_length),'Jaw',coat[1]))
    if wolf:
        brush=ellipsoid('Brush tail',(0,1.01,-1.16),(.17,.18,.48),'Tail',coat[0])
        details += [brush,combed_coat(brush,'wolf',fur,2600)]
        for k,p in enumerate(feet):
            bone='Foot'+('Front' if k<2 else 'Hind')+'.'+('L' if k%2==0 else 'R')
            for digit in range(4):
                x=p[0]+(digit-1.5)*.045
                details.append(ellipsoid('Paw digit',(x,.055,p[2]+.065),(.035,.040,.068),bone,coat[1],12))
                details.append(tube('Paw claw',[(x,.044,p[2]+.12),(x,.025,p[2]+.155)],[.011,.001],bone,'655B4D',5))
    elif deer:
        details.append(ellipsoid('Tail',(0,1.04,-.86),(.095,.10,.24),'Tail','E5DAC1'))
        for s in [-1,1]:
            points=[(s*.12,1.84,.70),(s*.18,2.04,.66),(s*.29,2.20,.60),(s*.37,2.35,.58)]
            details.append(tube('Antler beam',points,[.042,.034,.025,.004],'Head','B9A17F'))
            details.append(tube('Antler brow',[points[1],(s*.20,2.14,.85),(s*.22,2.22,.91)],[.024,.016,.003],'Head','B9A17F'))
            details.append(tube('Antler tine',[points[2],(s*.22,2.33,.63),(s*.20,2.41,.65)],[.022,.013,.003],'Head','B9A17F'))
        for k,p in enumerate(feet):
            bone='Foot'+('Front' if k<2 else 'Hind')+'.'+('L' if k%2==0 else 'R')
            for s in [-1,1]:details.append(hoof((p[0]+s*.034,.073,p[2]+.02),bone))
    elif rabbit:
        brush=ellipsoid('Cotton tail',(0,.36,-.57),(.145,.14,.14),'Tail','EDE7D9')
        details += [brush,combed_coat(brush,'rabbit',lambda p,n:rgb('EDE7D9'),1800)]
    else:
        details.append(tube('Beak',[(0,.77,.43),(0,.77,.55),(0,.77,.68)],[.06,.045,.002],'Head','76613D',8))
        for k in range(2):
            side='L' if k==0 else 'R';p=feet[k]
            knee=Vector(hip[k]).lerp(Vector(p),.54);knee.z-=.08
            details.append(tube('Upper bird leg',[hip[k],knee],[.018,.014],'Front.'+side,'786349',7))
            details.append(tube('Scaly leg',[knee,p],[.014,.010],'ShinFront.'+side,'786349',7))
            for toe in [-1,0,1]:
                details.append(tube('Bird toe',[p,(p[0]+toe*.045,.025,p[2]+.10-abs(toe)*.025),(p[0]+toe*.055,.015,p[2]+.14-abs(toe)*.03)],[.010,.007,.001],'FootFront.'+side,'786349',6))
        details.append(ellipsoid('Tail feathers',(0,.40,-.43),(.15,.055,.30),'Tail',coat[0]))
        for s in [-1,1]:
            for j in range(6):
                details.append(ellipsoid('Flight feather',(s*(.24+j*.035),.49-j*.013,-.13-j*.035),(.075,.045,.32-j*.018),'Wing.'+('L' if s<0 else 'R'),coat[0] if j%2 else coat[1],12))
    model = join(details,species.title()+'_Mesh')
    active(model)
    simplify = model.modifiers.new('Retopology budget','DECIMATE')
    simplify.ratio = .86
    bpy.ops.object.modifier_apply(modifier=simplify.name)
    model.data.validate(clean_customdata=False)
    model.data.materials.clear()
    model.data.materials.append(material('Painted coat'))
    for p in model.data.polygons:
        p.material_index=0
    painted_atlas(model,SOURCE/(species+'_brushwork.png'))
    arm_mod = model.modifiers.new('Skeleton','ARMATURE')
    arm_mod.object = rig
    model.parent = rig
    model.asset_mark()
    model.asset_data.description = 'Painterly woodland animal with layered fur, brushwork texture, weighted skeleton and action clips.'
    lod = model.copy()
    lod.data = model.data.copy()
    scene.collection.objects.link(lod)
    lod.name = species.title()+'_LOD'
    active(lod)
    d = lod.modifiers.new('Distant mesh','DECIMATE')
    d.ratio = .08 if not bird else .16
    bpy.ops.object.modifier_move_up(modifier=d.name)
    bpy.ops.object.modifier_apply(modifier=d.name)
    lod.data.validate(clean_customdata=False)
    make_actions(rig,species,hip,feet)
    rig.animation_data.action = None
    for pb in rig.pose.bones:
        pb.matrix_basis.identity()
    scene.frame_set(1)
    active(rig)
    model.select_set(True)
    lod.select_set(True)
    bpy.ops.export_scene.gltf(filepath=str(OUT/(species+'.glb')),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_force_sampling=True,export_anim_single_armature=True,export_apply=False,export_yup=True,export_extras=True,export_vertex_color='NAME',export_vertex_color_name='Color',export_all_vertex_colors=False)
    lod.hide_set(True)
    lod.hide_render = True
    setup_studio(scene,rig,model,species)
    bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE/(species+'.blend')))
    scene.render.filepath=str(SOURCE/(species+'.png'))
    bpy.ops.render.render(write_still=True)
    return {'name':species,'vertices':len(model.data.vertices),'triangles':sum(len(p.vertices)-2 for p in model.data.polygons),'lod_triangles':sum(len(p.vertices)-2 for p in lod.data.polygons),'bones':len(arm.bones),'clips':[a.name for a in bpy.data.actions]}

def make_actions(rig,species,hips,feet,knees=None,anatomical=False):
    beaver = species=='beaver'
    bird = species=='bird'
    names = ['Idle','Walk','Run','Rest','Forage','Caught','Dead']
    names += ['Swim','Push','Gnaw','Buck','Carry','Climb','Work','Dig','Handle','Mend','Watch','Court','Groom','Slap'] if beaver else ['Howl','Attack'] if species=='wolf' else ['Fly'] if bird else []
    scene = bpy.context.scene
    scene.render.fps=30
    rig.animation_data_create()
    def place_foot(k,shift):
        h=Vector(hips[k]);f=Vector(feet[k]);knee=Vector(knees[k]) if knees else h.lerp(f,.54)+Vector((0,0,-.08 if k<2 else .12))
        a=(knee-h).length;b=(f-knee).length;target=f+Vector(shift)-h
        dist=min(target.length,(a+b)*.985);angle=math.atan2(target.z,-target.y);bend=1 if k<2 else -1
        hip_angle=angle-bend*math.acos(max(-1,min(1,(a*a+dist*dist-b*b)/(2*a*dist))))
        knee_angle=bend*(math.pi-math.acos(max(-1,min(1,(a*a+b*b-dist*dist)/(2*a*b)))))
        rest_upper=math.atan2(knee.z-h.z,h.y-knee.y);rest_lower=math.atan2(f.z-knee.z,knee.y-f.y)
        limb=('Front' if k<2 else 'Hind')+('.L' if k%2==0 else '.R')
        upper=rig.pose.bones[limb];lower=rig.pose.bones['Shin'+limb]
        upper.rotation_euler=(-(hip_angle-rest_upper),0,0);lower.rotation_euler=(-(knee_angle-rest_lower+rest_upper),0,0)
        rig.pose.bones['Foot'+limb].rotation_euler=(-upper.rotation_euler.x-lower.rotation_euler.x-rig.pose.bones['Torso'].rotation_euler.x,0,0)
    for name in names:
        duration = {'Idle':4,'Rest':3,'Walk':1,'Run':.7,'Swim':1.2,'Fly':.6,'Gnaw':1.5,'Slap':.7,'Dead':1}.get(name,2)
        count = round(duration*30)
        action = bpy.data.actions.new(name)
        action.use_fake_user=True
        rig.animation_data.action=action
        for frame in range(1,count+2):
            u=(frame-1)/count
            ph=u*TAU
            for b in rig.pose.bones:
                b.rotation_mode='XYZ'
                b.location=(0,0,0)
                b.rotation_euler=(0,0,0)
                b.scale=(1,1,1)
            def rot(b,x=0,y=0,z=0):
                if b in rig.pose.bones:
                    rig.pose.bones[b].rotation_euler=(x,y,z)
            root=rig.pose.bones['Root']
            torso=rig.pose.bones['Torso']
            head=rig.pose.bones['Head']
            breathe=math.sin(ph)*.012
            torso.scale=(1+breathe*.4,1+breathe,1+breathe*.3)
            rot('Head',.035*math.sin(ph),.07*math.sin(ph))
            rot('Tail',.025,0,.035*math.sin(ph))
            blink = 1-.94*math.exp(-((u-.72)/.025)**2)
            for side in ['L','R']:
                if 'Eye.'+side in rig.pose.bones:
                    rig.pose.bones['Eye.'+side].scale.y=blink
            travel=name in ['Walk','Run','Carry','Climb']
            if travel:
                run=name=='Run'
                torso.location.y=(.025 if not run else .07)*(1-math.cos(ph*2))
                rot('Torso',.04*math.sin(ph*2),0,.04*math.sin(ph))
                for k in range(4 if not bird else 2):
                    offset=[0,math.pi,math.pi,0][k] if not run else [0,.35,math.pi,math.pi+.35][k]
                    phase=(u+offset/TAU)%1
                    duty=.52 if run else .70 if anatomical and k>=2 else .64
                    reach=(.24 if run else .14) if beaver or species=='rabbit' else (.45 if run else .25)
                    if phase<duty:
                        dz=reach*(1-2*phase/duty);lift=0
                    else:
                        swing=(phase-duty)/(1-duty)
                        dz=-reach*math.cos(math.pi*swing);lift=math.sin(math.pi*swing)*(.15 if run else .105 if anatomical and k>=2 else .08)
                    place_foot(k,(0,lift-torso.location.y-.015,dz))
                rot('Head',-.05,0,-.025*math.sin(ph))
                rot('Tail',.09+math.sin(ph)*.05)
                if name=='Carry':
                    for side in ['L','R']:
                        rot('Front.'+side,-1.0,0,.12 if side=='L' else -.12)
                        rot('ShinFront.'+side,.75)
                        rot('FootFront.'+side,0)
                if name=='Climb':
                    rot('Torso',-.40)
                if species=='rabbit':
                    bound=max(0,math.sin(ph))
                    torso.location.y=.13*bound
                    rot('Torso',.12*math.sin(ph))
                    for side in ['L','R']:
                        rot('Hind.'+side,.65*math.sin(ph))
                        rot('ShinHind.'+side,-.95*bound)
                        rot('Front.'+side,-.48*math.sin(ph+.8))
                        rot('ShinFront.'+side,.50*max(0,math.sin(ph+.8)))
            if name in ['Swim','Push']:
                root.location.y=-.54
                rot('Torso',.10)
                rot('Head',-.18)
                for k in range(4):
                    side='L' if k%2==0 else 'R'
                    kind='Front' if k<2 else 'Hind'
                    s=math.sin(ph+k*math.pi)
                    rot(kind+'.'+side,-.20+s*.40,0,(.3 if side=='L' else -.3))
                    rot('Shin'+kind+'.'+side,.3+s*.25)
                rot('Tail',-.12+math.sin(ph)*.07,math.sin(ph)*.12)
            if name in ['Gnaw','Buck','Work','Dig','Forage','Mend','Handle','Groom','Attack']:
                reach=math.sin(ph)
                crouch=.12 if name in ['Buck','Dig','Forage'] else 0
                root.location.y=-crouch
                rot('Torso',.16 if crouch else -.12)
                rot('Head',.32 if crouch else -.08,math.sin(ph)*.08)
                for side in ['L','R']:
                    sign=1 if side=='L' else -1
                    rot('Front.'+side,-.75+.30*math.sin(ph+sign*.4),0,sign*.16)
                    rot('ShinFront.'+side,.55-.35*reach)
                if name in ['Gnaw','Buck','Attack']:
                    rot('Jaw',.09+.12*(.5+.5*math.sin(ph*5)))
                    head.location.z=.015*math.sin(ph*5)
                if name=='Dig':
                    rot('Torso',.20+.10*reach)
                    rot('Head',.30-.1*reach)
                if name=='Groom':
                    rot('Front.L',-1.5+.2*reach,0,.4)
                    rot('Head',.12,-.25)
                if name=='Forage' and species=='deer':
                    rot('Chest',.88+.05*reach)
                    rot('Head',.48+.06*math.sin(ph*3))
                    for side in ['L','R']:
                        rot('Front.'+side,-.88)
                        rot('ShinFront.'+side,0)
                if name=='Forage' and species in ['rabbit','bird']:
                    rot('Head',.55+.18*math.sin(ph*2))
                    rot('Torso',.18+.06*reach)
            if name in ['Rest','Dead','Caught']:
                root.location.y=-.22 if name=='Rest' else -.30
                rot('Torso',.08,0,0 if name=='Rest' else 1.35)
                rot('Head',.35 if name=='Rest' else .1)
                for side in ['L','R']:
                    if 'Eye.'+side in rig.pose.bones:
                        rig.pose.bones['Eye.'+side].scale.y=.06
                    rot('Front.'+side,-.65)
                    rot('ShinFront.'+side,1.1)
                    rot('Hind.'+side,.65)
                    rot('ShinHind.'+side,-1.1)
            if name in ['Watch','Court','Howl']:
                rot('Torso',-.18 if name!='Howl' else -.10)
                rot('Head',-.38 if name=='Howl' else -.20,.23*math.sin(ph))
                if name=='Howl':
                    rot('Jaw',.35+.08*math.sin(ph))
            if name=='Slap':
                lift=smooth(0,.28,u)*(1-smooth(.35,.46,u))
                hit=smooth(.35,.46,u)*(1-smooth(.65,1,u))
                rot('Tail',1.30*lift-.40*hit)
                torso.location.y=.08*lift-.04*hit
            if name=='Fly':
                root.location.y=0
                rot('Torso',.23)
                rot('Wing.L',.1,0,-.9*math.cos(ph))
                rot('Wing.R',.1,0,.9*math.cos(ph))
                rig.pose.bones['Wing.L'].scale.x=1.8
                rig.pose.bones['Wing.R'].scale.x=1.8
                rot('Front.L',.75)
                rot('Front.R',.75)
            if anatomical:
                grips=['Gnaw','Handle','Mend','Work','Carry','Groom']
                if name in ['Swim','Push']:
                    root.location.y=-.48;torso.scale.y=.80;head.location.y=.05
                    rot('Head',-.12)
                    for side,offset,sign in [('L',0,1),('R',math.pi,-1)]:
                        kick=math.sin(ph+offset);recovery=max(0,math.cos(ph+offset))
                        rot('Hind.'+side,.12+.58*kick,0,sign*(.12+.10*(1-recovery)))
                        rot('ShinHind.'+side,-.48-.34*kick)
                        rot('FootHind.'+side,.26-.24*kick+.55*recovery,sign*.18*recovery)
                        rot('Front.'+side,-.95 if name=='Swim' else -1.35,0,sign*.08)
                        rot('ShinFront.'+side,1.80 if name=='Swim' else 1.10)
                        rot('FootFront.'+side,-.85 if name=='Swim' else .25)
                if name in ['Gnaw','Handle','Mend','Work','Groom','Forage','Dig','Buck']:
                    root.location.y=-.04;rot('Torso');rot('Tail',.08)
                    for k in [2,3]:place_foot(k,(0,.04,0))
                    for k,side in enumerate(['L','R']):
                        stroke=ph+k*math.pi
                        if name in ['Dig','Buck']:
                            place_foot(k,(0,.055+.12*max(0,math.sin(stroke)),.12*math.cos(stroke)))
                        elif name!='Groom':
                            place_foot(k,(0,.29+.025*math.sin(stroke),.04))
                            rig.pose.bones['FootFront.'+side].rotation_euler.z=.28 if k==0 else -.28
                if name=='Rest':
                    root.location.y=-.14;rot('Torso');rot('Head',.12);rot('Tail',.13)
                    for k in range(4):place_foot(k,(0,.14,0))
                if name in ['Forage','Dig','Buck']:rig.pose.bones['Head'].rotation_euler.x-=.18
                for side,offset in [('L',0),('R',math.pi)]:
                    curl=.65+.10*math.sin(ph+offset) if name in grips else .38 if name in ['Swim','Push'] else .45*max(0,math.sin(ph+offset)) if name in ['Forage','Dig','Buck'] else 0
                    for i in range(5):rot('FingerFront'+str(i)+'.'+side,curl*(.55 if i==0 else 1-.08*abs(i-2)))
            for b in rig.pose.bones:
                b.keyframe_insert('location',frame=frame,group=b.name)
                b.keyframe_insert('rotation_euler',frame=frame,group=b.name)
                b.keyframe_insert('scale',frame=frame,group=b.name)
        scene.frame_end=count+1

def setup_studio(scene,rig,model,name):
    scene.render.engine='CYCLES'
    scene.cycles.samples=24
    scene.display.shading.color_type='VERTEX'
    scene.display.shading.light='STUDIO'
    scene.display.shading.show_shadows=True
    scene.display.shading.show_cavity=True
    scene.display.shading.cavity_type='BOTH'
    scene.world=bpy.data.worlds.new('Studio')
    scene.world.color=(.13,.15,.17)
    for position,power,size in [((3,-4,6),650,5),((-4,-1,3),450,4),((1,4,4),750,3)]:
        light=bpy.data.lights.new('Softbox','AREA');light.energy=power;light.shape='DISK';light.size=size
        obj=bpy.data.objects.new('Softbox',light);scene.collection.objects.link(obj);obj.location=position
        obj.rotation_euler=(Vector((0,0,.8))-obj.location).to_track_quat('-Z','Y').to_euler()
    scene.view_settings.view_transform='Standard'
    data=bpy.data.cameras.new('Preview')
    camera=bpy.data.objects.new('Preview',data)
    scene.collection.objects.link(camera)
    camera.location=(3,-5,2.6)
    camera.rotation_euler=(Vector((0,0,.8))-camera.location).to_track_quat('-Z','Y').to_euler()
    data.type='ORTHO'
    data.ortho_scale=3.6
    scene.camera=camera
    scene.render.resolution_x=900
    scene.render.resolution_y=800
    scene.render.resolution_percentage=100
    rig.animation_data.action=bpy.data.actions['Idle']
    scene.frame_end=121
    scene.frame_set(1)
    active(model)
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type=='VIEW_3D':
                space=area.spaces.active
                space.shading.color_type='VERTEX'
                space.region_3d.view_location=(0,0,.8)
                space.region_3d.view_distance=4.3
                space.region_3d.view_rotation=camera.rotation_euler.to_quaternion()

if __name__ == '__main__':
    args=sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else []
    species=args or ['beaver','wolf','deer','rabbit','bird']
    report_path=SOURCE/'animal_report.json'
    previous=json.loads(report_path.read_text()) if report_path.exists() else []
    report=[r for r in previous if r['name'] not in species]+[make_animal(s) for s in species]
    (SOURCE/'animal_report.json').write_text(json.dumps(report,indent=2))
    print(json.dumps(report))
