import bpy,math,json,numpy as np
from mathutils import Vector,Matrix,Quaternion
from models import game,xyz

def animate(rig,model,key,family):
    bones=rig.pose.bones;rest={b.name:b.matrix_local.copy() for b in rig.data.bones};parents={b.name:b.parent.name if b.parent else None for b in rig.data.bones}
    local={n:rest[p].inverted()@m if (p:=parents[n]) else m for n,m in rest.items()}
    def world(n):
        p=parents[n];return (world(p) if p else Matrix.Identity(4))@local[n]@bones[n].matrix_basis
    def set_world(n,m):
        p=parents[n];bones[n].matrix_basis=((world(p) if p else Matrix.Identity(4))@local[n]).inverted()@m
    def rot(n,x=0,y=0,z=0):
        if n in bones:bones[n].rotation_euler=(x,y,z)
    limbs=['Front.L','Front.R']+([] if family=='bird' else ['Hind.L','Hind.R'])
    feet={n:rest['Foot'+n].translation.copy() for n in limbs}
    def foot(n,target):
        upper=n;lower='Shin'+n;end='Foot'+n;hip=world(upper).translation
        h0=rest[upper].translation;k0=rest[lower].translation;f0=rest[end].translation
        a=(k0-h0).length;b=(f0-k0).length;delta=target-hip;dist=max(.001,min(delta.length,(a+b)*.998));direction=delta.normalized()
        rest_direction=(f0-h0).normalized();pole=(k0-h0)-rest_direction*(k0-h0).dot(rest_direction);pole=(pole-direction*pole.dot(direction)).normalized()
        along=(a*a-b*b+dist*dist)/(2*dist);height=math.sqrt(max(0,a*a-along*along));knee=hip+direction*along+pole*height;endpos=hip+direction*dist
        q=(k0-h0).rotation_difference(knee-hip);set_world(upper,Matrix.LocRotScale(hip,q@rest[upper].to_quaternion(),Vector((1,1,1))))
        q=(f0-k0).rotation_difference(endpos-knee);set_world(lower,Matrix.LocRotScale(knee,q@rest[lower].to_quaternion(),Vector((1,1,1))))
        set_world(end,Matrix.LocRotScale(endpos,rest[end].to_quaternion(),Vector((1,1,1))))
    clips={'Idle':4,'Walk':1.2,'Run':.7,'Rest':3,'Forage':2.4,'Look':3,'Caught':.7,'Dead':1}
    if family=='wolf':clips.update({'Attack':1.1,'Groom':3})
    if key in ['gray_wolf','eastern_coyote']:clips['Howl']=3
    if family=='bird':clips.update({'Fly':.65,'Takeoff':.8,'Land':1,'Preen':3})
    if key=='belted_kingfisher':clips.update({'Perch':3,'Dive':1.1})
    if key=='white_throated_dipper':clips.update({'Bob':1.2,'Dive':1,'Swim':1})
    if key in ['grey_wagtail','common_sandpiper']:clips['TailBob']=1
    if family=='beaver':clips.update({'Swim':1.2,'Push':1.6,'Gnaw':1.5,'Buck':2,'Carry':1.3,'CarryMouth':1.3,'Climb':1.7,'Work':2,'Dig':2,'Handle':2,'SetDown':.8,'Mend':2,'Watch':3,'Court':3,'Groom':3,'Slap':.7})
    rig.animation_data_create();scene=bpy.context.scene;scene.render.fps=30;scene.frame_start=0
    names=[g.name for g in model.vertex_groups];samples=list(model.data.vertices)
    pos=np.array([(*v.co,1) for v in samples]);weights=np.zeros((len(samples),len(names)))
    for i,v in enumerate(samples):
        for g in v.groups:weights[i,g.group]=g.weight
    probe=[]
    for j,n in enumerate(names):
        if n not in rest:continue
        ids=np.flatnonzero(weights[:,j]>.0001)
        if len(ids):probe.append((n,ids,weights[ids,j],np.asarray(rest[n].inverted())))
    def floor():
        ys=np.zeros(len(pos))
        for n,ids,w,inv in probe:ys[ids]+=(pos[ids]@(np.asarray(world(n))@inv).T)[:,2]*w
        return float(ys.min())
    size=max(v.co.z for v in model.data.vertices);reach=(.14 if family=='beaver' else .14 if family=='rabbit' else .055 if family=='bird' else .25)*min(1.7,max(.5,size))
    metadata=[]
    for name,duration in clips.items():
        action=bpy.data.actions.new(name);action.use_fake_user=True;rig.animation_data.action=action;count=round(duration*30);duration=count/30;ground=[]
        for frame in range(count+1):
            u=frame/count;p=math.tau*u
            for b in bones:b.rotation_mode='XYZ';b.matrix_basis.identity()
            rot('Head',.025*math.sin(p),.06*math.sin(p));rot('Tail',.025,0,.02*math.sin(p))
            for side in ['L','R']:
                if 'Eye.'+side in bones:bones['Eye.'+side].scale.y=1-.92*math.exp(-((u-.70)/.035)**2)
                rot('Ear.'+side,.03*math.sin(p+(0 if side=='L' else 1)))
            walking=name in ['Walk','Run','Carry','CarryMouth','Climb'];run=name=='Run';duty=.54 if run or family=='rabbit' else .68
            if walking:
                bounce=(.025 if not run else .06)*size*(1-math.cos(2*p));bones['Torso'].location.y=bounce;rot('Torso',.018*math.sin(2*p),0,.018*math.sin(p))
                for k,n in enumerate(limbs):
                    phase=(u+([0,.5,.5,0][k] if family!='rabbit' else (.42 if k<2 else 0)))%1
                    r=reach*(1.6 if run else 1)
                    if phase<duty:dz=r*(1-2*phase/duty);lift=0
                    else:
                        t=(phase-duty)/(1-duty);dz=-r*math.cos(math.pi*t);lift=math.sin(math.pi*t)*size*(.12 if run else .07)
                    target=feet[n]+xyz((0,lift,dz));foot(n,target)
                if name=='Climb':rot('Head',-.15)
            elif name not in ['Caught','Dead']:
                for n in limbs:foot(n,feet[n])
            if name=='Rest':
                bones['Torso'].location.y=-size*(.12 if family in ['beaver','rabbit','bird'] else .20);rot('Head',.14)
                for n in limbs:foot(n,feet[n]+xyz((0,0,.05 if n.startswith('Front') else 0)))
                for side in ['L','R']:
                    if 'Eye.'+side in bones:bones['Eye.'+side].scale.y=.08
            if name in ['Caught','Dead']:
                t=1 if name=='Dead' else u*u*(3-2*u);rot('Root',0,0,t*1.40);rot('Head',.17)
                for n in limbs:rot(n,-.5 if n.startswith('Front') else .65);rot('Shin'+n,.9 if n.startswith('Front') else -.9)
                for side in ['L','R']:
                    if 'Eye.'+side in bones:bones['Eye.'+side].scale.y=.06
            if name in ['Look','Watch','Court','Howl']:
                rot('Head',-.22 if name!='Howl' else -.45,.25*math.sin(p));rot('Neck',-.1 if name=='Howl' else 0)
                if name=='Howl':rot('Jaw',.22+.04*math.sin(p*3))
            if name=='Forage' and family!='beaver':
                rot('Head',(.35 if family!='bird' else .30)*(.7+.3*math.sin(p*2)));rot('Neck',.65 if family=='deer' else .25)
                if family=='bird' and key!='belted_kingfisher':
                    peck=.5-.5*math.cos(p*2);rot('Torso',.40*peck);rot('Head',.90*peck);bones['Torso'].location.y=-.04*peck
                    for n in limbs:foot(n,feet[n])
            if family=='beaver':
                if name in ['Swim','Push']:
                    bones['Root'].location.y=-.40;rot('Head',-.12)
                    for side,sign in [('L',1),('R',-1)]:
                        phase=p+(0 if sign==1 else math.pi);kick=math.sin(phase);rot('Hind.'+side,.12+.58*kick,0,sign*.15);rot('ShinHind.'+side,-.48-.34*kick);rot('FootHind.'+side,.26-.24*kick+.55*max(0,math.cos(phase)))
                        rot('Front.'+side,-.95 if name=='Swim' else -1.30);rot('ShinFront.'+side,1.80 if name=='Swim' else 1.10);rot('FootFront.'+side,-.85 if name=='Swim' else .25)
                    rot('Tail',-.10+.04*math.sin(p),.06*math.sin(p))
                if name in ['Carry','Gnaw','Buck','Dig','Work','Mend','Handle','SetDown','Groom','Forage']:
                    for k,n in enumerate(limbs[:2]):
                        sign=-1 if k==0 else 1;phase=(u+k*.5)%1;wave=math.sin(phase*math.tau);lift=.25;forward=.04
                        if name=='Dig':lift=.035+.22*max(0,wave);forward=.16*math.cos(phase*math.tau)
                        if name=='Buck':lift=.06;forward=.10
                        if name in ['Work','Mend']:press=.5-.5*math.cos(p);lift=.28-.16*press;forward=.03+.18*press
                        if name in ['Handle','SetDown']:lower=u*u*(3-2*u) if name=='SetDown' else .5-.5*math.cos(p);lift=.27-.23*lower;forward=.04+.14*lower
                        if name=='Forage':taste=.5-.5*math.cos(p);lift=.04+.23*taste;forward=.13*(1-taste)
                        if name=='Groom':lift=.48;forward=.22
                        foot(n,feet[n]+xyz((-sign*.075,lift,forward)))
                        if name in ['Carry','Gnaw','Handle','Groom']:rot('Foot'+n,-.45,0,-sign*.40)
                        for digit in range(5):rot(f'FingerFront{digit}.'+('L' if k==0 else 'R'),(.65 if name!='Dig' else .50*max(0,wave))*(.6 if digit==0 else 1))
                    if name in ['Gnaw','Buck']:rot('Jaw',.08+.09*(.5+.5*math.sin(p*5)));rot('Head',.04+.025*math.sin(p*5))
                if name=='CarryMouth':rot('Jaw',.14)
                if name=='Slap':
                    lift=math.sin(math.pi*min(1,u/.45)) if u<.45 else 0;rot('Tail',1.10*lift-.18*math.sin(math.pi*max(0,(u-.45)/.55)))
            if family=='wolf' and name=='Groom':
                rot('Neck',.35);rot('Head',.65,-.22);foot('Front.L',feet['Front.L']+xyz((0,.18,.12)));rot('Jaw',.035*(.5+.5*math.sin(p*5)))
            if family=='beaver' and name=='Forage':rot('Jaw',.035+.035*math.sin(p*4))
            if family=='beaver' and name=='Mend':rot('FootFront.R',.10*math.sin(p*4))
            if family=='beaver' and name=='Court':rot('Head',.07*math.sin(p*2),.18*math.sin(p));rot('Tail',.03,.09*math.sin(p))
            if family=='wolf' and name=='Attack':rot('Neck',.18);rot('Head',.15+.08*math.sin(p));rot('Jaw',.20+.15*math.sin(p)**2)
            if family=='bird':
                flying=name in ['Fly','Takeoff','Land','Dive','Swim'];spread=1 if name=='Fly' else u if name=='Takeoff' else 1-u if name=='Land' else math.sin(math.pi*u) if name=='Dive' else .45 if name=='Swim' else 0
                for side,sign in [('L',-1),('R',1)]:
                    rot('Wing.'+side,.04,sign*(1-spread)*1.45,sign*(-.75*(1-spread)+.65*math.cos(p)*spread))
                    rot('WingFore.'+side,0,-sign*(1-spread)*2.60,sign*.22*math.sin(p+.5)*spread)
                    rot('WingHand.'+side,0,sign*(1-spread)*2.65,sign*.18*math.sin(p+.8)*spread)
                    if flying:
                        tuck=u if name=='Takeoff' else 1-u if name=='Land' else 1;rot('Front.'+side,.8*tuck);rot('ShinFront.'+side,-1.6*tuck);rot('FootFront.'+side,.4*tuck)
                def basis(axis,normal):
                    x=axis.normalized();y=(normal-x*normal.dot(x)).normalized();return Matrix((x,y,x.cross(y))).transposed()
                for f in json.loads(rig.get('feathers','[]')):
                    n=f['bone'];owner=f['owner'];flight=world(owner)@rest[owner].inverted()@rest[n]
                    axis=xyz(Vector(f['tip'])-Vector(f['base']))
                    q=(basis(xyz((0,-.22,-1)),Vector((f['side'],0,0)))@basis(axis,Vector((0,0,1))).transposed()).to_quaternion()@rest[n].to_quaternion()
                    loc=xyz(f['fold']).lerp(flight.translation,spread);q=q.slerp(flight.to_quaternion(),spread)
                    set_world(n,Matrix.LocRotScale(loc,q,Vector((1,1,1))))
                if name=='Fly':bones['Root'].location.y=.35
                if name=='Takeoff':bones['Root'].location.y=.35*u
                if name=='Land':bones['Root'].location.y=.35*(1-u)
                if name=='Dive':rot('Root',.9*math.sin(math.pi*u));bones['Root'].location.y=.30*(1-math.sin(math.pi*u))
                if name in ['Bob','TailBob']:rot('Tail',.20*math.sin(p));bones['Torso'].location.y=.025*math.sin(p)
                if name=='Preen':rot('Head',.2,.6*math.sin(p));rot('Wing.L',0,-.65,-.2)
            if name not in ['Swim','Push','Fly','Takeoff','Land','Dive','Slap']:
                low=floor();adjust=-low+.006 if name in ['Caught','Dead'] else max(0,-low+.003);bones['Root'].location.y+=adjust;ground.append(adjust)
            for b in bones:
                b.keyframe_insert('location',frame=frame,group=b.name);b.keyframe_insert('rotation_euler',frame=frame,group=b.name);b.keyframe_insert('scale',frame=frame,group=b.name)
        metadata.append({'name':name,'duration':duration,'loop':name not in ['Caught','Dead','Takeoff','Land','Dive','SetDown','Slap'],'distance_per_cycle':2*reach*(1.6 if run else 1)/duty if walking else 0,'max_ground_correction':max(ground,default=0)})
    rig.animation_data.action=None
    for b in bones:b.matrix_basis.identity()
    return metadata
