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
    def close_eyes(amount):
        for side,sign in [('L',1),('R',-1)]:
            if 'Eyelid.'+side in bones:
                bones['Eyelid.'+side].rotation_euler=(0.30*amount,0,sign*1.28*amount)
            elif 'Eye.'+side in bones:
                bones['Eye.'+side].scale.y=1-0.92*amount
    def tail_wave(base_x,mid_x,tip_x,base_z=0,mid_z=0,tip_z=0,base_y=0,mid_y=0,tip_y=0):
        rot('Tail',base_x,base_y,base_z)
        rot('TailMid',mid_x,mid_y,mid_z)
        rot('TailTip',tip_x,tip_y,tip_z)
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
    size=max(v.co.z for v in model.data.vertices);reach=(.155 if family=='beaver' else .14 if family=='rabbit' else .055 if family=='bird' else .25)*min(1.7,max(.5,size))
    metadata=[]
    for name,duration in clips.items():
        action=bpy.data.actions.new(name);action.use_fake_user=True;rig.animation_data.action=action;count=round(duration*30);duration=count/30;ground=[]
        for frame in range(count+1):
            u=frame/count;p=math.tau*u
            for b in bones:b.rotation_mode='XYZ';b.matrix_basis.identity()
            if name!='Dead':
                rot('Chest',.014*math.sin(p),0,.008*math.sin(p))
                rot('Head',.022*math.sin(p),.055*math.sin(p))
                tail_wave(.02,.015,-.01,base_z=.018*math.sin(p),mid_z=.022*math.sin(p-.7),tip_z=.028*math.sin(p-1.4))
                close_eyes(math.exp(-((u-.70)/.032)**2))
                for side in ['L','R']:
                    rot('Ear.'+side,.03*math.sin(p+(0 if side=='L' else 1)))
            walking=name in ['Walk','Run','Carry','CarryMouth','Climb'];run=name=='Run';duty=.52 if run or family=='rabbit' else .68
            if walking:
                bounce=(.028 if not run else .065)*size*(1-math.cos(2*p))
                sway=(.024 if family=='beaver' else .018)*math.sin(p)
                if family=='beaver' and name=='Carry':
                    bones['Torso'].location.y=.045+.018*(1-math.cos(2*p))
                    rot('Torso',-.26+.03*math.sin(2*p),0,.045*math.sin(p))
                    rot('Chest',-.20+.025*math.sin(2*p),-.04*math.sin(p),-.03*math.sin(p))
                    rot('Head',.32-.02*math.sin(2*p),-.03*math.sin(p))
                    tail_wave(.26,.12,.04,base_z=-.04*math.sin(p),mid_z=-.05*math.sin(p-.6))
                elif family=='beaver' and name=='Climb':
                    bones['Torso'].location.y=.03+.02*(1-math.cos(2*p))
                    rot('Torso',-.22+.03*math.sin(2*p),0,.028*math.sin(p))
                    rot('Chest',-.14+.03*math.sin(2*p),.04*math.sin(p),-.02*math.sin(p))
                    rot('Head',.12,.03*math.sin(p))
                    tail_wave(.24,.10,.04)
                else:
                    bones['Torso'].location.y=bounce
                    flex=.09*math.sin(p) if run else .022*math.sin(2*p)
                    rot('Torso',flex,0,sway)
                    rot('Chest',-.08*math.sin(p) if run else -.015*math.sin(2*p),(-.055 if not run else -.03)*math.sin(p),-sway*.7)
                    rot('Head',-.04 if not run else -.08,-.03*math.sin(p),0)
                    tail_wave(.05+.04*math.sin(2*p),.03+.03*math.sin(2*p-.7),.02*math.sin(2*p-1.4),base_z=-.05*math.sin(p),mid_z=-.07*math.sin(p-.6),tip_z=-.09*math.sin(p-1.2))
                for k,n in enumerate(limbs):
                    if family=='beaver' and name=='Carry' and k<2:continue
                    phase=(u+([0,.5,.5,0][k] if family!='rabbit' and not (run and family=='beaver') else ([0,.18,.52,.70][k] if family=='beaver' else (.42 if k<2 else 0))))%1
                    r=reach*(1.6 if run else .82 if name=='Carry' else 1)
                    if phase<duty:dz=r*(1-2*phase/duty);lift=0
                    else:
                        t=(phase-duty)/(1-duty);dz=-r*math.cos(math.pi*t);lift=math.sin(math.pi*t)*size*(.13 if run else .075)
                    target=feet[n]+xyz((0,lift,dz));foot(n,target)
            elif name not in ['Caught','Dead','Swim','Push']:
                for n in limbs:foot(n,feet[n])
            if name=='Rest':
                bones['Torso'].location.y=-size*(.11 if family in ['beaver','rabbit','bird'] else .20)
                rot('Chest',.04+.018*math.sin(p),0,0)
                rot('Head',.18+.015*math.sin(p),.03*math.sin(p))
                tail_wave(.10,.04,-.02,base_z=.03)
                for n in limbs:foot(n,feet[n]+xyz((0,0,.04 if n.startswith('Front') else 0)))
                close_eyes(0.95)
            if name=='Caught':
                t=u*u*(3-2*u)
                rot('Root',0,0,t*1.35+.08*math.sin(p*4))
                rot('Chest',.06*math.sin(p*4),.12*math.sin(p*3),0)
                rot('Head',.12+.10*math.sin(p*4),-.18*math.sin(p*3))
                rot('Jaw',.26+.08*math.sin(p*5))
                tail_wave(.18*math.sin(p*4),.22*math.sin(p*4-.5),.26*math.sin(p*4-1.0))
                for k,n in enumerate(limbs):
                    kick=.38*math.sin(p*4+k*1.6)
                    rot(n,(-.75 if n.startswith('Front') else .45)+kick,0,(.25 if n.endswith('.L') else -.25))
                    rot('Shin'+n,(1.25 if n.startswith('Front') else -1.15)-kick*.5)
                for side in ['L','R']:rot('Ear.'+side,-.22)
                close_eyes(0.35)
            if name=='Dead':
                rot('Root',0,0,1.50)
                rot('Chest',.06,0,-.08)
                rot('Head',.18,-.10,-.10)
                tail_wave(.06,.04,.02,base_z=-.14,mid_z=-.10,tip_z=-.06)
                for n in limbs:
                    s=1 if n.endswith('.L') else -1
                    if n.startswith('Front'):
                        rot(n,-.45,0,s*.42);rot('Shin'+n,1.35);rot('Foot'+n,-.40)
                    else:
                        rot(n,-.55,0,s*.55);rot('Shin'+n,.55);rot('Foot'+n,.55)
                for side in ['L','R']:rot('Ear.'+side,-.18)
                close_eyes(1.0)
            if name in ['Look','Watch','Court','Howl']:
                if family=='beaver' and name=='Watch':
                    bones['Torso'].location.y=.05
                    rot('Torso',-.30,0,0);rot('Chest',-.20+.015*math.sin(p),.06*math.sin(p),0)
                    rot('Head',.32,.28*math.sin(p),0)
                    tail_wave(.28,.12,.04)
                    for n in limbs[2:]:foot(n,feet[n]+xyz((0,0,-.02)))
                    for k,n in enumerate(limbs[:2]):
                        sign=-1 if k==0 else 1
                        foot(n,rest[n].translation+xyz((-sign*.05,-.12,.14)))
                        rot('Foot'+n,-.55,0,-sign*.35)
                    for side in ['L','R']:rot('Ear.'+side,.14+.04*math.sin(p*2))
                elif family=='beaver' and name=='Court':
                    rot('Torso',.04,0,.02*math.sin(p))
                    rot('Chest',.08+.04*math.sin(p*2),.12*math.sin(p),0)
                    rot('Head',-.06+.09*math.sin(p*2),.22*math.sin(p),.06*math.sin(p))
                    tail_wave(.08,.06,.04,base_z=.10*math.sin(p*2),mid_z=.14*math.sin(p*2-.5),tip_z=.18*math.sin(p*2-1.0))
                    for side in ['L','R']:rot('Ear.'+side,.12+.05*math.sin(p*2))
                else:
                    rot('Head',-.22 if name!='Howl' else -.45,.25*math.sin(p));rot('Neck',-.1 if name=='Howl' else 0)
                    if name=='Howl':rot('Jaw',.22+.04*math.sin(p*3))
            if name=='Forage' and family!='beaver':
                rot('Head',(.35 if family!='bird' else .30)*(.7+.3*math.sin(p*2)));rot('Neck',.65 if family=='deer' else .25)
                if family=='bird' and key!='belted_kingfisher':
                    peck=.5-.5*math.cos(p*2);rot('Torso',.40*peck);rot('Head',.90*peck);bones['Torso'].location.y=-.04*peck
                    for n in limbs:foot(n,feet[n])
            if family=='beaver':
                if name in ['Swim','Push']:
                    bones['Root'].location.y=-.36+.018*math.sin(p)
                    rot('Torso',.06+.025*math.sin(p),0,.03*math.sin(p))
                    rot('Chest',-.04,.04*math.sin(p),-.02*math.sin(p))
                    rot('Head',-.14-.02*math.sin(p),-.03*math.sin(p))
                    for side,sign in [('L',1),('R',-1)]:
                        phase=p+(0 if sign==1 else math.pi);kick=math.sin(phase);rec=max(0,math.cos(phase))
                        rot('Hind.'+side,.18+.56*kick,0,sign*(.16+.08*(1-rec)))
                        rot('ShinHind.'+side,-.52-.32*kick)
                        rot('FootHind.'+side,.30-.22*kick+.55*rec,sign*.16*rec)
                        if name=='Swim':
                            rot('Front.'+side,.55,0,-sign*.32)
                            rot('ShinFront.'+side,-1.75)
                            rot('FootFront.'+side,.45,0,sign*.28)
                        else:
                            push_s=.06*math.sin(p+(0 if sign==1 else math.pi))
                            rot('Front.'+side,-1.35+push_s,0,sign*.10)
                            rot('ShinFront.'+side,.85-push_s*.6)
                            rot('FootFront.'+side,.35)
                        for digit in range(5):rot(f'FingerFront{digit}.'+side,.45 if name=='Swim' else .18)
                        rot('Ear.'+side,-.16)
                    tail_wave(-.08+.04*math.sin(p),-.05+.06*math.sin(p-.6),-.03+.08*math.sin(p-1.2),base_z=.09*math.sin(p),mid_z=.14*math.sin(p-.7),tip_z=.20*math.sin(p-1.4))
                if name in ['Carry','Gnaw','Buck','Dig','Work','Mend','Handle','SetDown','Groom','Forage']:
                    if name=='Gnaw':
                        bite=math.sin(p*4);side_s=math.sin(p)
                        bones['Torso'].location.y=.025
                        rot('Torso',-.16,0,.02*side_s)
                        rot('Chest',-.16+.03*bite,.08*side_s,0)
                        rot('Head',.18+.06*bite,.16*side_s,.14*side_s)
                        rot('Jaw',.16+.18*(.5+.5*bite))
                        tail_wave(.18,.08,.03)
                        for n in limbs[2:]:foot(n,feet[n])
                    elif name=='Buck':
                        bite=math.sin(p*4);side_s=math.sin(p)
                        rot('Torso',.10,0,.02*side_s)
                        rot('Chest',.16+.035*bite,.07*side_s,0)
                        rot('Head',.14+.06*bite,.12*side_s,.10*side_s)
                        rot('Jaw',.14+.16*(.5+.5*bite))
                        for n in limbs[2:]:foot(n,feet[n])
                    elif name=='Dig':
                        scoop=.5-.5*math.cos(p*2)
                        rot('Torso',.10+.04*scoop,0,.03*math.sin(p*2))
                        rot('Chest',.18+.05*scoop,.06*math.sin(p*2),0)
                        rot('Head',.24-.06*scoop,.04*math.sin(p*2),0)
                        tail_wave(.04,.02,0)
                        for n in limbs[2:]:foot(n,feet[n])
                    elif name=='Forage':
                        taste=.5-.5*math.cos(p)
                        rot('Torso',.06*(1-taste)-.10*taste,0,.02*math.sin(p))
                        rot('Chest',.16*(1-taste)-.10*taste,.04*math.sin(p),0)
                        rot('Head',.22*(1-taste)+.06*taste,.05*math.sin(p),0)
                        rot('Jaw',.04+.16*taste*(.5+.5*math.sin(p*7)))
                        for n in limbs[2:]:foot(n,feet[n])
                    elif name in ['Work','Mend']:
                        press=.5-.5*math.cos(p)
                        rot('Torso',-.08+.14*press,0,.02*math.sin(p*2))
                        rot('Chest',-.06+.16*press,.05*math.sin(p*2),0)
                        rot('Head',.06+.14*press,.04*math.sin(p),0)
                        for n in limbs[2:]:foot(n,feet[n])
                    elif name in ['Handle','SetDown']:
                        lower=u*u*(3-2*u) if name=='SetDown' else .5-.5*math.cos(p)
                        rot('Torso',-.14+.22*lower,0,0)
                        rot('Chest',-.10+.22*lower,0,0)
                        rot('Head',.08+.18*lower,0,0)
                        for n in limbs[2:]:foot(n,feet[n])
                    elif name=='Groom':
                        wash=math.sin(p*3)
                        bones['Torso'].location.y=.03
                        rot('Torso',-.18,0,.03*math.sin(p))
                        rot('Chest',-.14,.06*math.sin(p),0)
                        rot('Head',.24+.06*wash,.14*math.sin(p),.10*math.sin(p))
                        tail_wave(.20,.10,.04)
                        for n in limbs[2:]:foot(n,feet[n])
                    for k,n in enumerate(limbs[:2]):
                        sign=-1 if k==0 else 1;phase=(u+k*.5)%1;wave=math.sin(phase*math.tau)
                        if name=='Carry':
                            lift=.24+.012*math.sin(p*2);forward=.12;inward=.065
                        elif name=='Gnaw':
                            lift=.28+.035*math.sin(p*2+k*math.pi);forward=.15+.025*math.cos(p*2+k*math.pi);inward=.055
                        elif name=='Buck':
                            lift=.08+.025*math.sin(p*2+k*math.pi);forward=.13+.02*math.cos(p*2+k*math.pi);inward=.045
                        elif name=='Dig':
                            lift=.025+.20*max(0,wave);forward=.16*math.cos(phase*math.tau);inward=.04
                        elif name in ['Work','Mend']:
                            press=.5-.5*math.cos(p);tap=.025*max(0,math.sin(p*4+k*.7))*press
                            lift=.25-.15*press-tap;forward=.06+.16*press;inward=.06
                        elif name in ['Handle','SetDown']:
                            lower=u*u*(3-2*u) if name=='SetDown' else .5-.5*math.cos(p)
                            lift=.26-.22*lower;forward=.06+.14*lower;inward=.065*(1-lower*.5)
                        elif name=='Forage':
                            taste=.5-.5*math.cos(p)
                            lift=.04+.26*taste;forward=.15*(1-taste)+.06*taste;inward=.07*taste
                        elif name=='Groom':
                            lift=.34+.065*math.sin(p*3+k*math.pi);forward=.16+.03*math.cos(p*3+k*math.pi);inward=.085
                        foot(n,feet[n]+xyz((-sign*inward,lift,forward)))
                        if name in ['Carry','Gnaw','Handle','Groom','Forage']:
                            rot('Foot'+n,-.42,0,-sign*.36)
                        if name=='Mend':
                            rot('Foot'+n,-.20,0,-sign*(.20+.16*math.sin(p*4+k)))
                        curl=(.68*(1-u) if name=='SetDown' else .65+.10*math.sin(p*2+k) if name in ['Carry','Gnaw','Work','Mend','Handle','Groom'] else .55*max(0,wave) if name=='Dig' else .55*(.5-.5*math.cos(p)))
                        for digit in range(5):rot(f'FingerFront{digit}.'+('L' if k==0 else 'R'),curl*(.6 if digit==0 else 1))
                if name=='CarryMouth':
                    rot('Chest',-.04,.03*math.sin(p),0)
                    rot('Head',-.08,-.02*math.sin(p),0)
                    rot('Jaw',.18)
                if name=='Slap':
                    up_s=math.sin(math.pi*min(1,u/.42)) if u<.42 else 0
                    hit_s=math.sin(math.pi*max(0,(u-.42)/.58)) if u>=.42 else 0
                    bones['Torso'].location.y=.05*up_s-.035*hit_s
                    rot('Torso',.08*up_s-.10*hit_s,0,0)
                    rot('Chest',-.06*up_s+.08*hit_s,0,0)
                    rot('Head',-.12*up_s+.05*hit_s,0,0)
                    tail_wave(1.05*up_s-.32*hit_s,.42*up_s-.28*hit_s,.28*up_s-.22*hit_s)
                    for side in ['L','R']:rot('Ear.'+side,-.15*hit_s)
            if family=='wolf' and name=='Groom':
                rot('Neck',.35);rot('Head',.65,-.22);foot('Front.L',feet['Front.L']+xyz((0,.18,.12)));rot('Jaw',.035*(.5+.5*math.sin(p*5)))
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
        metadata.append({'name':name,'duration':duration,'loop':name not in ['Caught','Dead','Takeoff','Land','Dive','SetDown','Slap'],'distance_per_cycle':2*reach*(1.6 if run else .82 if name=='Carry' else 1)/duty if walking else 0,'max_ground_correction':max(ground,default=0)})
    rig.animation_data.action=None
    for b in bones:b.matrix_basis.identity()
    return metadata
