import bpy
import bmesh
import math
from mathutils import Vector
from beaver_anatomy import finish,interpolate

DATA={
    'wolf':{
        'front':[(.21,1.19,.29,.105,.105),(.22,.78,.24,.073,.073),(.22,.46,.285,.06,.06),(.22,.18,.33,.055,.055),(.22,.083,.445,.108,.071),(.22,.064,.537,.034,.051)],
        'hind':[(.24,1.19,-.74,.125,.125),(.25,.73,-.43,.091,.091),(.24,.50,-.67,.063,.063),(.24,.31,-.83,.052,.052),(.24,.10,-.73,.057,.057),(.24,.083,-.69,.108,.071),(.24,.064,-.598,.034,.051)],
        'head':(0,1.74,.82),'eyes':(.20,1.835,1.065),'nose':(0,1.665,1.515),'ears':(.18,1.96,.78),'ear_tip':(.23,2.22,.74),'ear_width':.11,
        'tail':[(0,1.24,-.98,.09,.10),(0,1.16,-1.13,.13,.13),(0,.98,-1.32,.16,.15),(0,.77,-1.46,.15,.14),(0,.57,-1.55,.12,.11),(0,.43,-1.60,.065,.075),(0,.37,-1.61,.006,.009)],'coat':('2D302C','686757','C4B899'),
    },
    'deer':{
        'profile':[(-.96,.015,1.24,.96),(-.85,.22,1.40,.81),(-.65,.30,1.45,.75),(-.38,.31,1.44,.70),(-.08,.29,1.43,.69),(.20,.27,1.49,.66),(.39,.24,1.63,.78),(.50,.20,1.81,1.03),(.62,.17,2.02,1.37),(.76,.18,2.10,1.65),(.89,.17,2.07,1.73),(1.02,.13,1.96,1.71),(1.18,.105,1.85,1.69),(1.27,.08,1.81,1.69),(1.29,.01,1.77,1.72)],
        'holes':[(.08,.43),(-.89,-.48)],
        'front':[(.18,.87,.30,.085,.11),(.18,.79,.22,.058,.065),(.18,.46,.32,.036,.044),(.18,.13,.38,.032,.036),(.18,.075,.43,.050,.045),(.18,.045,.50,.046,.025),(.18,.04,.52,.008,.008)],
        'hind':[(.21,.89,-.64,.12,.14),(.21,.72,-.41,.08,.09),(.20,.53,-.62,.046,.060),(.20,.32,-.76,.038,.048),(.20,.13,-.69,.029,.032),(.20,.065,-.61,.050,.04),(.20,.04,-.54,.008,.008)],
        'head':(0,1.86,.69),'eyes':(.162,1.953,.91),'nose':(0,1.754,1.27),'ears':(.14,1.99,.65),'ear_tip':(.48,2.25,.53),'ear_width':.115,
        'tail':[(0,1.21,-.85,.08,.07),(0,1.09,-1.02,.11,.07),(0,.91,-1.10,.065,.045),(0,.87,-1.10,.01,.01)],'coat':('583E2D','95633F','D3BC93'),
    },
    'rabbit':{
        'profile':[(-.67,.015,.43,.21),(-.58,.22,.65,.14),(-.40,.33,.79,.13),(-.20,.34,.78,.14),(.02,.28,.70,.21),(.19,.25,.72,.27),(.30,.255,.87,.40),(.42,.24,.92,.47),(.53,.21,.83,.47),(.63,.165,.71,.48),(.69,.10,.65,.50),(.71,.01,.59,.54)],
        'holes':[(.02,.26),(-.59,-.19)],
        'front':[(.16,.36,.20,.080,.10),(.16,.23,.20,.055,.06),(.16,.12,.28,.04,.045),(.16,.065,.34,.047,.04),(.16,.043,.41,.058,.025),(.16,.036,.46,.01,.008)],
        'hind':[(.27,.33,-.36,.14,.17),(.28,.24,-.10,.12,.12),(.28,.15,-.31,.10,.085),(.28,.08,-.42,.08,.055),(.28,.053,-.25,.09,.04),(.28,.042,-.06,.095,.035),(.28,.035,.025,.012,.009)],
        'head':(0,.68,.31),'eyes':(.22,.759,.49),'nose':(0,.588,.706),'ears':(.115,.81,.31),'ear_tip':(.24,1.36,.17),'ear_width':.087,
        'tail':[(0,.36,-.59,.07,.06),(0,.38,-.65,.115,.105),(0,.40,-.71,.125,.12),(0,.41,-.77,.085,.08),(0,.42,-.81,.01,.01)],'coat':('594A36','8D7654','D8C7A8'),
    },
    'bird':{
        'profile':[(-.41,.01,.45,.34),(-.30,.13,.57,.28),(-.13,.22,.66,.25),(.02,.235,.70,.27),(.15,.215,.72,.33),(.23,.16,.82,.48),(.31,.145,.855,.59),(.40,.12,.82,.61),(.46,.01,.74,.65)],
        'holes':[],
        'front':[(.10,.34,-.03,.025,.03),(.10,.24,-.08,.018,.018),(.10,.15,.015,.014,.015),(.10,.055,.045,.012,.012)],
        'head':(0,.73,.25),'eyes':(.13,.757,.375),'nose':(0,.70,.46),'ears':None,
        'tail':[(0,.46,-.26,.11,.035),(0,.39,-.49,.13,.026),(0,.32,-.78,.12,.012),(0,.31,-.82,.08,.008)],'coat':('3C4542','798079','C39059'),
    },
}

d=DATA['rabbit']
d['profile']=[((.40+(z-.40)*.72) if z>.40 else z,w,t,b) for z,w,t,b in d['profile']]
d['eyes']=(.22,.759,.465);d['nose']=(0,.588,.620)

from wolf_anatomy import proportion
for key in ['head','eyes','nose','ears','ear_tip']:DATA['wolf'][key]=proportion(DATA['wolf'][key])
for key in ['front','hind','tail']:DATA['wolf'][key]=[(*proportion(row[:3]),*row[3:]) for row in DATA['wolf'][key]]

def surface_point(skin,point,tree=None):
    from mathutils.bvhtree import BVHTree
    x,y,z=point;side=-1 if x<0 else 1
    if tree is None:tree=BVHTree.FromPolygons([v.co for v in skin.data.vertices],[list(p.vertices) for p in skin.data.polygons])
    hit,normal,_,_=tree.ray_cast(Vector((side*2,-z,y)),Vector((-side,0,0)))
    if hit is None:return Vector(point),Vector((side,0,0))
    return Vector((hit.x,hit.z,-hit.y)),Vector((normal.x,normal.z,-normal.y))

def weighted(obj,bone):
    obj.vertex_groups.new(name=bone).add(list(range(len(obj.data.vertices))),1,'REPLACE')
    return obj

def tube_shape(name,rows,bone,across_hint=(1,0,0)):
    verts=[];faces=[];count=20
    centers=[Vector(r[:3]) for r in rows]
    for k,(_,_,_,width,depth) in enumerate(rows):
        axis=(centers[min(k+1,len(rows)-1)]-centers[max(0,k-1)]).normalized()
        hint=Vector(across_hint);across=(hint-axis*axis.dot(hint)).normalized();up=axis.cross(across)
        for j in range(count):
            a=math.tau*j/count;verts.append(tuple(centers[k]+across*(width*math.cos(a))+up*(depth*math.sin(a))))
    for k in range(len(rows)-1):
        for j in range(count):faces.append((k*count+j,k*count+(j+1)%count,(k+1)*count+(j+1)%count,(k+1)*count+j))
    faces.extend([tuple(reversed(range(count))),tuple((len(rows)-1)*count+j for j in range(count))])
    return weighted(finish(name,verts,faces),bone)

def ear(species,side,inner=False):
    d=DATA[species];base=Vector(d['ears']);tip=Vector(d['ear_tip']);base.x*=side;tip.x*=side
    axis=tip-base;normal=Vector((side*(.45 if species=='wolf' else .65),.06,.88 if species=='wolf' else .76)).normalized();across=axis.cross(normal).normalized();verts=[];faces=[];n=16
    for i in range(n+1):
        t=i/n;width=d['ear_width']*((.72+.28*math.sin(math.pi*t))*(1-t)**.70 if species=='wolf' else math.sin(math.pi*t)**.75)
        if inner:width*=.63
        mid=base+axis*(.13+.75*t if inner else t)+normal*(.025*math.sin(math.pi*t))
        for across_t in [-1,0,1]:
            p=mid+across*(width*across_t)+normal*((-.024 if across_t==0 else .01)*math.sin(math.pi*t)+(.012 if inner else 0))
            verts.append(tuple(p))
    for i in range(n):
        for j in range(2):a=i*3+j;faces.append((a,a+1,a+4,a+3))
    obj=weighted(finish(('Inner ear' if inner else 'Ear')+str(side),verts,faces),'Ear.'+('L' if side<0 else 'R'))
    solid=obj.modifiers.new('Ear thickness','SOLIDIFY');solid.thickness=.009 if inner else .022
    return obj

def body(species):
    if species=='wolf':
        from wolf_anatomy import body as wolf_body
        return wolf_body()
    d=DATA[species];profile=d['profile'];sections=[interpolate(profile,i/3) for i in range((len(profile)-1)*3+1)]
    around=48;verts=[];faces=[];weights=[]
    for z,w,top,bottom in sections:
        w=max(.004,w);middle=(top+bottom)*.5
        for j in range(around):
            a=math.tau*j/around;x=w*math.cos(a);y=middle+(top-bottom)*.5*math.sin(a)
            ex,ey,ez=d['eyes'];socket=math.exp(-((z-ez)/.07)**2-((y-ey)/.055)**2)
            x-=math.copysign(.018*socket*abs(math.cos(a))**4,x)
            cheek=math.exp(-((z-.49)/.10)**2-((y-.59)/.10)**2) if species=='rabbit' else 0
            x+=math.copysign(.024*cheek*abs(math.cos(a))**3,x)
            verts.append((x,y,z))
            head=max(0,min(1,(z-d['head'][2]+.15)/.33));head*=max(0,min(1,(y-d['head'][1]+.35)/.26))
            chest=max(0,min(1,(z+.12)/.43))*(1-head)
            neck=max(0,min(1,(y-d['head'][1]+.40)/.28))*(1-head)*max(0,min(1,(z-.20)/.30))
            weights.append({'Head':head,'Neck':neck,'Chest':chest*(1-neck/max(1-head,.001)),'Torso':max(0,1-head-chest)*(1-neck/max(1-head,.001))})
    holes=[]
    for side in [-1,1]:
        for index,zrange in enumerate(d['holes']):
            r0=min(range(len(sections)),key=lambda i:abs(sections[i][0]-zrange[0]));r1=min(range(len(sections)),key=lambda i:abs(sections[i][0]-zrange[1]))
            a0,a1=(26,34) if side<0 else (38,46);holes.append((r0,r1,a0,a1,side,index==0))
    for i in range(len(sections)-1):
        for j in range(around):
            if not any(r0<=i<r1 and a0<=j<a1 for r0,r1,a0,a1,_,_ in holes):faces.append((i*around+j,i*around+(j+1)%around,(i+1)*around+(j+1)%around,(i+1)*around+j))
    faces.extend([tuple(reversed(range(around))),tuple((len(sections)-1)*around+j for j in range(around))])
    for r0,r1,a0,a1,side,front in holes:
        upper=('Front' if front else 'Hind')+('.L' if side<0 else '.R');lower='Shin'+upper;foot='Foot'+upper
        boundary=[i*around+a0 for i in range(r0,r1+1)]+[r1*around+j for j in range(a0+1,a1+1)]+[i*around+a1 for i in range(r1-1,r0-1,-1)]+[r0*around+j for j in range(a1-1,a0,-1)]
        path=d['front' if front else 'hind'];centers=[Vector((side*x,y,z)) for x,y,z,_,_ in path];count=len(boundary)
        def ring(k,shift,reverse):
            tangent=(centers[min(k+1,len(path)-1)]-centers[max(k-1,0)]).normalized();across=(Vector((1,0,0))-tangent*tangent.x).normalized();other=tangent.cross(across)
            return [centers[k]+across*(path[k][3]*math.cos(math.tau*(shift+(-j if reverse else j))/count))+other*(path[k][4]*math.sin(math.tau*(shift+(-j if reverse else j))/count)) for j in range(count)]
        shift,reverse=min(((i,r) for i in range(count) for r in [False,True]),key=lambda q:sum((Vector(verts[v])-p).length_squared for v,p in zip(boundary,ring(0,*q))))
        rings=[[Vector(verts[v]).lerp(p,.5) for v,p in zip(boundary,ring(0,shift,reverse))]]+[ring(k,shift,reverse) for k in range(len(path))]
        previous=boundary
        for k,points in enumerate(rings):
            current=list(range(len(verts),len(verts)+count));verts.extend(tuple(p) for p in points)
            influence={upper:.6,'Chest' if front else 'Torso':.4} if k==0 else {upper:1} if k==1 else {upper:.4,lower:.6} if k==2 else {lower:.8,foot:.2} if k==3 else {foot:1}
            weights.extend([influence]*count)
            for j in range(count):faces.append((previous[j],previous[(j+1)%count],current[(j+1)%count],current[j]))
            previous=current
        faces.append(tuple(reversed(previous)))
    obj=finish(species.title()+' anatomical surface',verts,faces)
    groups={n:obj.vertex_groups.new(name=n) for n in dict.fromkeys(n for w in weights for n in w)}
    for i,weight in enumerate(weights):
        for n,w in weight.items():
            if w>.0001:groups[n].add([i],w,'REPLACE')
    bm=bmesh.new();bm.from_mesh(obj.data);bmesh.ops.delete(bm,geom=[v for v in bm.verts if not v.link_faces],context='VERTS');bm.to_mesh(obj.data);bm.free()
    return obj

def wing(side):
    rows=[(side*.17,.59,.13,.018,.012),(side*.22,.52,.02,.095,.018),(side*.22,.44,-.17,.095,.018),(side*.17,.37,-.37,.055,.012),(side*.12,.33,-.49,.008,.006)]
    return tube_shape('Folded wing '+str(side),rows,'Wing.'+('L' if side<0 else 'R'),(0,1,0))


def create(species):
    from build_art import tube,ellipsoid
    d=DATA[species];skin=body(species);objects=[skin,tube_shape('Tail primary',d['tail'],'Tail')]
    if species=='bird':
        objects += [wing(-1),wing(1),tube_shape('Beak',[(0,.707,.425,.042,.027),(0,.707,.51,.030,.019),(0,.702,.64,.001,.001)],'Head')]
        for side in [-1,1]:
            p=[(side*x,y,z) for x,y,z,_,_ in d['front']];suffix='.L' if side<0 else '.R'
            objects += [tube('Leg',p[:2],[.021,.016],'Front'+suffix,'62563F',10),tube('Tarsus',p[1:],[.016,.012,.011],'ShinFront'+suffix,'62563F',10)]
            for toe in [-1,0,1]:objects.append(tube('Toe',[p[-1],(side*.10+toe*.04,.027,.12),(side*.10+toe*.05,.019,.19-abs(toe)*.03)],[.011,.008,.002],'FootFront'+suffix,'62563F',8))
            objects.append(tube('Rear toe',[p[-1],(side*.10,.026,-.045),(side*.10,.018,-.08)],[.01,.006,.002],'FootFront'+suffix,'62563F',8))
    else:
        objects += [ear(species,-1),ear(species,1)]
        if species=='deer':
            for front in [True,False]:
                path=d['front' if front else 'hind'];z=path[-2][2]
                for side in [-1,1]:
                    bone=('FootFront' if front else 'FootHind')+('.L' if side<0 else '.R')
                    for half in [-1,1]:
                        x=side*path[-2][0]+half*.025
                        hoof=tube_shape('Cloven hoof',[(x,.069,z-.075,.025,.048),(x,.069,z+.005,.028,.052),(x,.056,z+.043,.022,.036)],bone)
                        for v in hoof.data.vertices:v.co.z=max(.002,v.co.z-.01)
                        objects.append(hoof)
            for side in [-1,1]:
                points=[(side*.10,2.03,.70),(side*.19,2.23,.64),(side*.31,2.41,.53),(side*.43,2.53,.38),(side*.47,2.56,.25)]
                objects.append(tube('Antler beam',points,[.038,.035,.028,.018,.003],'Head','B8A17D',12))
                for k,end in [(1,(side*.19,2.40,.82)),(2,(side*.29,2.66,.59)),(3,(side*.40,2.72,.41))]:objects.append(tube('Antler tine',[points[k],end],[.022,.002],'Head','B8A17D',10))
    return objects

def rig(species,objects):
    from build_art import active,bone_add,make_actions
    d=DATA[species];neck=(0,1.20,.30) if species=='deer' else (0,1.38,.40) if species=='wolf' else (0,d['head'][1]-.15,d['head'][2]-.20)
    nodes=[('Root',(0,0,0),None),('Torso',(0,.48 if species in ['rabbit','bird'] else 1.12,-.20),'Root'),('Chest',(0,.50 if species in ['rabbit','bird'] else 1.35,.24),'Torso'),('Neck',neck,'Chest'),('Head',d['head'],'Neck'),('Jaw',(0,d['nose'][1],d['head'][2]+.1),'Head'),('Tail',d['tail'][0][:3],'Torso')]
    hips=[];knees=[];feet=[]
    for k in range(2 if species=='bird' else 4):
        side=-1 if k%2==0 else 1;name=('Front' if k<2 else 'Hind')+('.L' if side<0 else '.R');path=d['front' if k<2 else 'hind']
        point=lambda i:(side*path[i][0],path[i][1],path[i][2]);h,kn,ft=point(0),point(1),point(3)
        if species=='deer':h=(h[0],1.28,h[2])
        hips.append(h);knees.append(kn);feet.append(ft);nodes += [(name,h,'Chest' if k<2 else 'Torso'),('Shin'+name,kn,name),('Foot'+name,ft,'Shin'+name)]
    for side in [-1,1]:
        suffix='.L' if side<0 else '.R';x,y,z=d['eyes'];nodes.append(('Eye'+suffix,(side*x,y,z),'Head'))
        if d['ears']:
            x,y,z=d['ears'];nodes.append(('Ear'+suffix,(side*x,y,z),'Head'))
        if species=='bird':nodes.append(('Wing'+suffix,(side*.18,.56,.15),'Chest'))
    data=bpy.data.armatures.new(species.title()+' skeleton');arm=bpy.data.objects.new(species.title(),data);bpy.context.scene.collection.objects.link(arm);active(arm);bpy.ops.object.mode_set(mode='EDIT')
    for n,p,parent in nodes:bone_add(data,n,p,parent)
    bpy.ops.object.mode_set(mode='OBJECT')
    for obj in objects:
        mod=obj.modifiers.new('Anatomical deformation','ARMATURE');mod.object=arm;obj.parent=arm
    make_actions(arm,species,hips,feet,knees)
    arm.animation_data.action=None
    for bone in arm.pose.bones:bone.matrix_basis.identity()
    bpy.context.scene.frame_set(1)
    return arm


def refine_pose(rig,species,name,u,place_foot):
    ph=u*math.tau
    def rot(b,x=0,y=0,z=0):rig.pose.bones[b].rotation_euler=(x,y,z)
    torso=rig.pose.bones['Torso'];root=rig.pose.bones['Root'];head=rig.pose.bones['Head']
    if name in ['Walk','Run'] and species in ['rabbit','bird']:
        rabbit=species=='rabbit';run=name=='Run';lift=.12 if run else .055
        torso.location.y=(.045 if rabbit else .008)*(1-math.cos(ph*2));rot('Torso',.025*math.sin(ph));rot('Head',-.025*math.sin(ph))
        for k in range(4 if rabbit else 2):
            phase=(u+(.40 if k<2 else 0))%1 if rabbit else (u+k*.5)%1
            duty=.54 if rabbit else .65;reach=(.18 if run else .085) if rabbit else .055
            if phase<duty:dz=reach*(1-2*phase/duty);up=0
            else:
                swing=(phase-duty)/(1-duty);dz=-reach*math.cos(math.pi*swing);up=lift*math.sin(math.pi*swing)
            place_foot(k,(0,up-torso.location.y,dz))
        if not rabbit:head.location.z=.016*math.cos(ph)
    if name=='Forage':
        drop=.12 if species=='deer' else 0
        root.location.y=-drop;rot('Torso');rot('Chest')
        for k in range(2 if species=='bird' else 4):place_foot(k,(0,drop,0))
        if species=='deer':rot('Neck',1.05+.025*math.sin(ph));rot('Head',.35+.045*math.sin(ph*3))
        elif species=='wolf':rot('Neck',1.12);rot('Head',.22+.07*math.sin(ph*3));rot('Jaw',.03+.04*(.5+.5*math.sin(ph*4)))
        elif species=='rabbit':rot('Neck',.28);rot('Head',.36+.10*math.sin(ph*4))
        else:
            peck=max(0,math.sin(ph*2));rot('Neck',.32*peck);rot('Head',.55*peck)
    if name=='Fly':
        root.location.y=0;rot('Torso',.10);rot('Head',-.05)
        for side,sign in [('L',1),('R',-1)]:
            rot('Wing.'+side,.08,sign*1.05,-sign*.85*math.cos(ph));rig.pose.bones['Wing.'+side].scale=(1,1,1)
            rot('Front.'+side,.80);rot('ShinFront.'+side,-1.80);rot('FootFront.'+side,.20)
    if name=='Howl':rot('Neck',-.18);rot('Head',-.46)
    if name=='Rest':
        drop=.60 if species in ['wolf','deer'] else .04
        root.location.y=-drop;rot('Torso');rot('Chest');rot('Head',.16);torso.scale=(1,1,1)
        for k in range(2 if species=='bird' else 4):place_foot(k,(0,drop,.13 if k<2 and species in ['wolf','deer'] else 0))
        if species=='wolf':rot('Tail',.55)
    if species!='bird':
        for side,sign in [('L',1),('R',-1)]:
            rot('Ear.'+side,.025*math.sin(ph+sign),0,sign*.025*math.sin(ph))
