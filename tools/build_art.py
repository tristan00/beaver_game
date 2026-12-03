import bpy
import math
import json
import sys
from pathlib import Path
from mathutils import Vector
sys.path.insert(0,str(Path(__file__).parent))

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

def make_animal(species):
    if species=='beaver':
        from build_beaver import build
        return build()
    from build_wildlife import build
    return build(species)


def make_actions(rig,species,hips,feet,knees=None,anatomical=False):
    beaver = species=='beaver'
    if not beaver:
        from wildlife_anatomy import refine_pose
    bird = species=='bird'
    names = ['Idle','Walk','Run','Rest','Forage','Caught','Dead']
    names += ['Swim','Push','Gnaw','Buck','Carry','CarryMouth','Climb','Work','Dig','Handle','SetDown','Mend','Watch','Court','Groom','Slap'] if beaver else ['Howl','Attack'] if species=='wolf' else ['Fly'] if bird else []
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
        duration = {'Idle':4,'Rest':3,'Walk':1,'Carry':1.2,'CarryMouth':1.2,'SetDown':.8,'Run':.7,'Swim':1.2,'Fly':.6,'Gnaw':1.5,'Slap':.7,'Dead':1}.get(name,2)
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
            travel=name in ['Walk','Run','Carry','CarryMouth','Climb']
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
                def pulse(start,peak,end):return smooth(start,peak,u)*(1-smooth(peak,end,u))
                if name=='Carry':
                    torso.location.y=.012*(1-math.cos(ph*2));rot('Torso',-.06,0,.018*math.sin(ph))
                    rot('Head',.03,0,-.012*math.sin(ph));rot('Tail',.04)
                    for k,side in enumerate(['L','R']):
                        place_foot(k,(0,.32-torso.location.y,.07))
                        rig.pose.bones['Front.'+side].rotation_euler.y=.42 if k==0 else -.42
                        rig.pose.bones['Front.'+side].rotation_euler.z=-.30 if k==0 else .30
                        rig.pose.bones['FootFront.'+side].rotation_euler.z=.22 if k==0 else -.22
                if name=='CarryMouth':
                    rot('Head',-.06,0,-.015*math.sin(ph));rot('Jaw',.14)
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
                if name in ['Gnaw','Handle','SetDown','Mend','Work','Groom','Forage','Dig','Buck']:
                    root.location.y=-.04;rot('Torso');rot('Tail',.08)
                    for k in [2,3]:place_foot(k,(0,.04,0))
                    for k,side in enumerate(['L','R']):
                        stroke=ph+k*math.pi
                        if name=='Dig':
                            scoop=pulse(.02,.30,.52);lift=pulse(.34,.62,.94)
                            place_foot(k,(0,.035+.25*lift+.025*math.sin(stroke)*scoop,.17*scoop-.05*lift))
                            rig.pose.bones['Front.'+side].rotation_euler.y=(.35 if k==0 else -.35)*lift
                            rot('Head',.22-.16*lift);head.location.z=.025*scoop
                        elif name=='Buck':
                            place_foot(k,(0,.055+.035*math.sin(stroke),.10))
                        elif name=='Forage':
                            reach=pulse(.02,.24,.48);taste=pulse(.36,.66,.94)
                            place_foot(k,(0,.06+.27*taste,.20*reach+.06*taste))
                            rig.pose.bones['Front.'+side].rotation_euler.y=(.42 if k==0 else -.42)*taste
                            rot('Head',.17-.22*taste,.035*math.sin(ph));rot('Jaw',.025+.07*taste*(.5+.5*math.sin(ph*7)))
                        elif name in ['Work','Mend']:
                            press=pulse(.18,.55,.82);tap=max(0,math.sin(ph*4+k*.5))*press
                            place_foot(k,(0,.27-.14*press-.025*tap,.04+.19*press))
                            rig.pose.bones['Front.'+side].rotation_euler.z=(-.22 if k==0 else .22)*(1-.5*press)
                            rig.pose.bones['Front.'+side].rotation_euler.y=(.35 if k==0 else -.35)*(1-.6*press)
                            rot('Head',.06+.13*press)
                            if name=='Mend':rig.pose.bones['FootFront.'+side].rotation_euler.z=.18*math.sin(ph*2+k)
                        elif name in ['Handle','SetDown']:
                            lower=smooth(.08,.70,u) if name=='SetDown' else pulse(.03,.40,.92)
                            place_foot(k,(0,.28-.25*lower,.04+.18*lower))
                            rig.pose.bones['Front.'+side].rotation_euler.z=(-.28 if k==0 else .28)*(1-lower)
                            rig.pose.bones['Front.'+side].rotation_euler.y=(.42 if k==0 else -.42)*(1-lower)
                            rot('Head',.02+.20*lower)
                        elif name!='Groom':
                            place_foot(k,(0,.29+.025*math.sin(stroke),.04))
                            rig.pose.bones['FootFront.'+side].rotation_euler.z=.28 if k==0 else -.28
                if name=='Rest':
                    root.location.y=-.14;rot('Torso');rot('Head',.12);rot('Tail',.13)
                    for k in range(4):place_foot(k,(0,.14,0))
                if name in ['Forage','Dig','Buck']:rig.pose.bones['Head'].rotation_euler.x-=.18
                for side,offset in [('L',0),('R',math.pi)]:
                    curl=.65*(1-smooth(.55,.80,u)) if name=='SetDown' else .65+.10*math.sin(ph+offset) if name in grips else .38 if name in ['Swim','Push'] else .45*max(0,math.sin(ph+offset)) if name in ['Forage','Dig','Buck'] else 0
                    for i in range(5):rot('FingerFront'+str(i)+'.'+side,curl*(.55 if i==0 else 1-.08*abs(i-2)))
            if not beaver:refine_pose(rig,species,name,u,place_foot)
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
