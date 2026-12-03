import bpy
import bmesh
import math
from mathutils import Vector

PROFILE=[
    (-1.16,.035,.42,.32),(-1.08,.22,.63,.21),(-.96,.36,.83,.18),
    (-.78,.48,1.00,.17),(-.57,.54,1.10,.17),(-.35,.53,1.14,.18),
    (-.13,.49,1.14,.23),(.06,.46,1.10,.30),(.23,.445,1.06,.36),
    (.40,.43,1.065,.39),(.55,.425,1.09,.44),(.67,.41,1.10,.49),
    (.78,.385,1.055,.50),(.88,.36,.985,.51),(.98,.32,.91,.53),
    (1.045,.265,.87,.55),(1.085,.225,.845,.57),(1.105,.175,.825,.60),
    (1.112,.085,.805,.635),(1.115,.010,.765,.685)
]
PROFILE=[((.63+(z-.63)*.82) if z>.63 else z,w,t,b) for z,w,t,b in PROFILE]
FRONT_DIGITS=[(-.045,.464,-.095,.54),(-.035,.50,-.057,.64),(-.009,.515,-.016,.676),(.018,.508,.030,.656),(.042,.493,.068,.608)]

def xyz(p):return (p[0],-p[2],p[1])

def smooth(a,b,x):
    t=max(0,min(1,(x-a)/(b-a)));return t*t*(3-2*t)

def interpolate(values,t):
    i=min(len(values)-2,int(t));u=t-i
    a=values[max(0,i-1)];b=values[i];c=values[i+1];d=values[min(len(values)-1,i+2)]
    return tuple(.5*((2*b[k])+(-a[k]+c[k])*u+(2*a[k]-5*b[k]+4*c[k]-d[k])*u*u+(-a[k]+3*b[k]-3*c[k]+d[k])*u*u*u) for k in range(len(b)))

def finish(name,verts,faces):
    mesh=bpy.data.meshes.new(name);mesh.from_pydata([xyz(v) for v in verts],[],faces);mesh.update()
    bm=bmesh.new();bm.from_mesh(mesh);bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces));bm.to_mesh(mesh);bm.free()
    obj=bpy.data.objects.new(name,mesh);bpy.context.scene.collection.objects.link(obj)
    for face in mesh.polygons:face.use_smooth=True
    return obj

def body():
    sections=[interpolate(PROFILE,i/3) for i in range((len(PROFILE)-1)*3+1)]
    around=48;verts=[];faces=[];weights=[]
    for z,width,top,bottom in sections:
        for j in range(around):
            a=math.tau*j/around;c=math.cos(a);s=math.sin(a)
            power=.88 if z>.65 else .96
            x=width*math.copysign(abs(c)**power,c)
            middle=bottom+(top-bottom)*.49
            y=middle+(top-middle if s>=0 else middle-bottom)*s
            orbit=math.exp(-((z-.84)/.065)**2-((y-.855)/.055)**2)
            if z>.65 and abs(x)>.18:x-=math.copysign(.035*orbit,x)
            brow=math.exp(-((z-.81)/.085)**2-((y-.92)/.033)**2)
            if abs(x)>.18:x+=math.copysign(.022*brow,x)
            cheek=math.exp(-((z-.84)/.12)**2-((y-.65)/.11)**2)
            x+=math.copysign(.038*cheek*abs(c)**3,x)
            muzzle=math.exp(-((abs(x)-.145)/.095)**2-((y-.68)/.105)**2)*smooth(.86,1.02,z)
            verts.append((x,y,z+.075*muzzle))
            head=smooth(.43,.75,z);chest=smooth(-.15,.35,z)*(1-head)
            weights.append({'Head':head,'Chest':chest,'Torso':1-head-chest})
    holes=[]
    for side in [-1,1]:
        angles=(26,34) if side<0 else (38,46)
        for front,zrange in [(True,(.02,.42)),(False,(-.89,-.42))]:
            r0=min(range(len(sections)),key=lambda i:abs(sections[i][0]-zrange[0]));r1=min(range(len(sections)),key=lambda i:abs(sections[i][0]-zrange[1]))
            holes.append((r0,r1,*angles,side,front))
    for i in range(len(sections)-1):
        for j in range(around):
            if any(r0<=i<r1 and a0<=j<a1 for r0,r1,a0,a1,_,_ in holes):continue
            faces.append((i*around+j,i*around+(j+1)%around,(i+1)*around+(j+1)%around,(i+1)*around+j))
    faces.extend([tuple(reversed(range(around))),tuple((len(sections)-1)*around+j for j in range(around))])
    for r0,r1,a0,a1,side,front in holes:
        upper=('Front' if front else 'Hind')+('.L' if side<0 else '.R')
        lower='Shin'+upper;foot='Foot'+upper
        boundary=[i*around+a0 for i in range(r0,r1+1)]
        boundary += [r1*around+j for j in range(a0+1,a1+1)]
        boundary += [i*around+a1 for i in range(r1-1,r0-1,-1)]
        boundary += [r0*around+j for j in range(a1-1,a0,-1)]
        path=[(.33,.43,.24,.145,.16),(.35,.28,.23,.115,.12),(.36,.14,.34,.073,.077),(.36,.075,.405,.050,.041),(.36,.048,.46,.056,.030),(.36,.042,.495,.060,.027),(.36,.038,.515,.044,.022),(.36,.035,.525,.010,.009)] if front else [(.42,.33,-.65,.14,.16),(.46,.20,-.46,.12,.115),(.50,.10,-.62,.075,.07),(.52,.060,-.61,.065,.04),(.55,.044,-.47,.12,.037),(.58,.038,-.34,.14,.032),(.60,.034,-.28,.13,.025),(.61,.032,-.26,.065,.015),(.61,.032,-.25,.012,.010)]
        centers=[Vector((side*x,y,z)) for x,y,z,_,_ in path]
        count=len(boundary);previous=boundary
        initial_axis=(centers[1]-centers[0]).normalized()
        across=(Vector((1,0,0))-initial_axis*initial_axis.x).normalized();other=initial_axis.cross(across).normalized()
        def ring(k,shift,reverse):
            tangent=(centers[min(k+1,len(path)-1)]-centers[max(0,k-1)]).normalized()
            across=(Vector((1,0,0))-tangent*tangent.x).normalized();other=tangent.cross(across).normalized()
            return [centers[k]+across*(path[k][3]*math.cos(math.tau*(shift+(-j if reverse else j))/count))+other*(path[k][4]*math.sin(math.tau*(shift+(-j if reverse else j))/count)) for j in range(count)]
        shift,reverse=min(((i,r) for i in range(count) for r in [False,True]),key=lambda q:sum((Vector(verts[v])-p).length_squared for v,p in zip(boundary,ring(0,*q))))
        bridge=[Vector(verts[v]).lerp(p,.45) for v,p in zip(boundary,ring(0,shift,reverse))]
        current=list(range(len(verts),len(verts)+count));verts.extend(tuple(p) for p in bridge)
        weights.extend([{**{name:w*.75 for name,w in weights[v].items()},upper:.25} for v in boundary])
        for j in range(count):faces.append((previous[j],previous[(j+1)%count],current[(j+1)%count],current[j]))
        previous=current
        for k in range(len(path)):
            points=ring(k,shift,reverse);current=list(range(len(verts),len(verts)+count));verts.extend(tuple(p) for p in points)
            influence={upper:1.0} if k==0 else {upper:.35,lower:.65} if k==1 else {lower:.8,foot:.2} if k==2 else {foot:1.0}
            weights.extend([influence]*count)
            for j in range(count):faces.append((previous[j],previous[(j+1)%count],current[(j+1)%count],current[j]))
            previous=current
        faces.append(tuple(reversed(previous)))
    obj=finish('Beaver anatomical surface',verts,faces)
    groups={name:obj.vertex_groups.new(name=name) for name in dict.fromkeys(n for w in weights for n in w)}
    for i,weight in enumerate(weights):
        for name,value in weight.items():
            if value>.0001:groups[name].add([i],value,'REPLACE')
    bm=bmesh.new();bm.from_mesh(obj.data)
    unused=[v for v in bm.verts if not v.link_faces]
    bmesh.ops.delete(bm,geom=unused,context='VERTS');bm.to_mesh(obj.data);bm.free()
    return obj

def tail():
    rows=[(-1.02,.34,.19,.075),(-1.16,.27,.19,.064),(-1.32,.18,.23,.047),(-1.50,.12,.32,.034),(-1.70,.075,.37,.027),(-1.89,.045,.34,.022),(-2.06,.030,.25,.017),(-2.16,.025,.12,.012),(-2.19,.025,.015,.008)]
    verts=[];faces=[];count=24
    for z,y,width,height in rows:
        for i in range(count):
            a=math.tau*i/count;verts.append((math.cos(a)*width,y+math.sin(a)*height,z))
    for r in range(len(rows)-1):
        for i in range(count):faces.append((r*count+i,r*count+(i+1)%count,(r+1)*count+(i+1)%count,(r+1)*count+i))
    faces.extend([tuple(reversed(range(count))),tuple((len(rows)-1)*count+i for i in range(count))])
    return finish('Tail primary shape',verts,faces)

def ear(side):
    center=Vector((side*.30,1.035,.60));normal=Vector((side*.78,.12,.62)).normalized()
    up=(Vector((0,1,0))-normal*normal.y).normalized();across=up.cross(normal)
    verts=[];faces=[];n=16
    for r,lift in [(0.1,-.015),(.6,-.006),(1.0,.015),(.94,.035),(.5,.028),(.1,.017)]:
        for i in range(n):
            a=math.tau*i/n
            p=center+across*(math.cos(a)*.075*r)+up*(math.sin(a)*.082*r)+normal*lift
            verts.append(tuple(p))
    for k in range(5):
        for i in range(n):faces.append((k*n+i,k*n+(i+1)%n,(k+1)*n+(i+1)%n,(k+1)*n+i))
    faces.extend([tuple(reversed(range(n))),tuple(5*n+i for i in range(n))])
    return finish('Ear silhouette '+str(side),verts,faces)

def landmark(name,center,scale):
    bpy.ops.mesh.primitive_uv_sphere_add(segments=16,ring_count=8,location=xyz(center))
    obj=bpy.context.object;obj.name=name;obj.scale=(scale[0],scale[2],scale[1])
    bpy.ops.object.transform_apply(location=True,rotation=True,scale=True)
    for face in obj.data.polygons:face.use_smooth=True
    return obj

def create():
    objects=[body(),tail(),ear(-1),ear(1)]
    objects += [landmark('Eye placement '+str(s),(s*.307,.855,.84),(.031,.028,.027)) for s in [-1,1]]
    objects.append(landmark('Nose plane',(0,.785,1.029),(.103,.064,.038)))
    return objects

def rig(objects,study=True):
    from build_art import active,bone_add,make_actions
    hips=[(-.33,.48,.20),(.33,.48,.20),(-.43,.42,-.65),(.43,.42,-.65)]
    knees=[(-.35,.28,.23),(.35,.28,.23),(-.46,.20,-.46),(.46,.20,-.46)]
    feet=[(-.36,.075,.405),(.36,.075,.405),(-.52,.06,-.61),(.52,.06,-.61)]
    nodes=[('Root',(0,0,0),None),('Torso',(0,.5,-.15),'Root'),('Chest',(0,.65,.20),'Torso'),('Head',(0,.76,.63),'Chest'),('Jaw',(0,.56,.9),'Head'),('Tail',(0,.32,-1.05),'Torso')]
    for k in range(4):
        name=('Front' if k<2 else 'Hind')+('.L' if k%2==0 else '.R')
        nodes += [(name,hips[k],'Chest' if k<2 else 'Torso'),('Shin'+name,knees[k],name),('Foot'+name,feet[k],'Shin'+name)]
    if not study:
        for side in [-1,1]:
            suffix='.L' if side<0 else '.R'
            for i,(x,z,_,_) in enumerate(FRONT_DIGITS):nodes.append(('FingerFront'+str(i)+suffix,(side*(.36+x),.047,z),'FootFront'+suffix))
    for side in [-1,1]:nodes += [('Ear.'+('L' if side<0 else 'R'),(side*.30,1.035,.60),'Head'),('Eye.'+('L' if side<0 else 'R'),(side*.307,.855,.84),'Head')]
    data=bpy.data.armatures.new('Beaver anatomical skeleton');arm=bpy.data.objects.new('Beaver anatomical rig',data);bpy.context.scene.collection.objects.link(arm)
    active(arm);bpy.ops.object.mode_set(mode='EDIT')
    for name,p,parent in nodes:bone_add(data,name,p,parent)
    bpy.ops.object.mode_set(mode='OBJECT')
    for obj in objects:
        if obj is not objects[0] and not obj.vertex_groups:
            bone='Tail' if obj.name.startswith('Tail') else ('Ear.' if obj.name.startswith('Ear') else 'Eye.')+('L' if obj.name.endswith('-1') else 'R') if obj.name.startswith(('Ear','Eye')) else 'Head'
            obj.vertex_groups.new(name=bone).add(list(range(len(obj.data.vertices))),1,'REPLACE')
        modifier=obj.modifiers.new('Anatomical deformation','ARMATURE');modifier.object=arm;obj.parent=arm
    make_actions(arm,'beaver',hips,feet,knees,anatomical=not study)
    arm.animation_data.action=None
    if study:
        for action in list(bpy.data.actions):
            if action.name not in ['Idle','Walk','Run']:bpy.data.actions.remove(action)
    for bone in arm.pose.bones:bone.matrix_basis.identity()
    bpy.context.scene.frame_set(1)
    return arm
