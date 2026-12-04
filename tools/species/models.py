import bpy,math,sys,json
from pathlib import Path
from mathutils import Vector,Matrix,Quaternion
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'tools'))
from build_art import active,ellipsoid,tube,join,material,paint,rgb,mix,smooth,bone_add,xyz
from beaver_anatomy import finish
from catalog import SPECIES
OUT=ROOT/'crates/game/assets/models/species'
SOURCE=ROOT/'art/species/source'
REVIEW=ROOT/'art/species/review'

def game(p):return Vector((p.x,p.z,-p.y))

def morph(key,p):
    x,y,z=p
    if key=='eurasian_beaver':
        h=smooth(.30,.85,z);x*=1-.07*h;z+=.08*h;y*=1-.035*h
        if z<-1.1:x*=.86;z=-1.1+(z+1.1)*1.08
    elif key in ['roe_deer','red_deer','moose']:
        h=smooth(1.45,1.85,y)
        if key=='roe_deer':x*=.84;y*=.78;z*=.82;z-=.07*h*smooth(.7,1.25,z/.82)
        if key=='red_deer':x*=1.17;y*=1.08;z*=1.15;x*=1+.17*smooth(.1,.6,z)*(1-h)
        if key=='moose':
            hump=math.exp(-((z-.15)/.38)**2)*smooth(1.1,1.4,y)
            muzzle=h*smooth(.90,1.22,z);x*=1.38+.30*h+.95*muzzle;y=y*1.38+.22*hump-.25*muzzle;z=z*1.24+.30*muzzle
    elif key in ['snowshoe_hare','mountain_hare','european_brown_hare']:
        ear=smooth(.90,1.1,y);paw=1-smooth(.09,.20,y);head=smooth(.2,.5,z)
        if key=='snowshoe_hare':x*=1+.16*paw;y=.81+(y-.81)*.90 if y>.81 else y;z*=1.13
        if key=='mountain_hare':x*=1.08;y=.81+(y-.81)*.72 if y>.81 else y;z*=1.09
        if key=='european_brown_hare':x*=.91;y*=1.12+.14*ear;z*=1.28;y+=.045*head*(1-ear)
    elif key in ['gray_wolf','eastern_coyote','eurasian_lynx']:
        head=smooth(.60,1.0,z);ear=smooth(1.91,2.12,y);paw=1-smooth(.12,.27,y)
        if key=='gray_wolf':x*=1+.09*math.exp(-((z-.45)/.5)**2)*smooth(1.2,1.6,y)
        if key=='eastern_coyote':x*=.78-.10*head+.1*ear;y*=.89+.08*ear;z*=.94;z+=.08*head
        if key=='eurasian_lynx':
            x*=.95+.23*head+.30*paw;y*=.86+.05*smooth(.0,-.8,z)
            if z>.65:z=.65+(z-.65)*.34
            elif z<-.98:z=-.98+(z+.98)*.23
            else:z*=.95
    return Vector((x,y,z))

def mammal(key,family):
    if family=='beaver':
        from build_beaver import build_species
        return build_species(key,SOURCE)
    bpy.ops.wm.open_mainfile(filepath=str(ROOT/'art/species/inputs'/f'{family}.blend'))
    rig=next(o for o in bpy.context.scene.objects if o.type=='ARMATURE')
    meshes=[o for o in bpy.context.scene.objects if o.type=='MESH' and not o.name.endswith('_LOD') and any(m.type=='ARMATURE' for m in o.modifiers)]
    for o in list(bpy.context.scene.objects):
        if o!=rig and o not in meshes:bpy.data.objects.remove(o,do_unlink=True)
    rig.animation_data_clear()
    for a in list(bpy.data.actions):bpy.data.actions.remove(a)
    for b in rig.pose.bones:b.matrix_basis.identity()
    bpy.context.view_layer.update()
    for obj in meshes:
        obj.hide_set(False);obj.hide_render=False
        for v in obj.data.vertices:
            original=game(v.co);q=morph(key,original)
            if key=='eurasian_lynx':
                if any(obj.vertex_groups[g.group].name=='Tail' and g.weight>.5 for g in v.groups):q=Vector((original.x,1.066+(original.y-1.24)*.28,-.93+(original.z+.98)*.40))
                if original.z>1.20 and 1.58<original.y<1.78:q.x*=.60
            v.co=xyz(q)
    active(rig);bpy.ops.object.mode_set(mode='EDIT')
    for bone in rig.data.edit_bones:
        bone.head=xyz(morph(key,game(bone.head)));bone.tail=bone.head+Vector((0,0,.18))
    bpy.ops.object.mode_set(mode='OBJECT')
    model=meshes[0]
    if family=='deer':
        import bmesh
        bm=bmesh.new();bm.from_mesh(model.data)
        cutoff=morph(key,(0,2.27,0)).y
        kill=[];seen=set()
        for vertex in bm.verts:
            if vertex in seen:continue
            group=set([vertex]);todo=[vertex];seen.add(vertex)
            while todo:
                for edge in todo.pop().link_edges:
                    other=edge.other_vert(next(v for v in edge.verts if v in group))
                    if other not in seen:seen.add(other);group.add(other);todo.append(other)
            if max(v.co.z for v in group)>cutoff and len(group)<3000:kill.extend(group)
        bmesh.ops.delete(bm,geom=kill,context='VERTS');bm.to_mesh(model.data);bm.free()
    if family!='beaver':
        colors=model.data.color_attributes.get('Color');coatfaces={v for f in model.data.polygons if f.material_index==0 for v in f.vertices}
        palettes={'roe_deer':('A76C36','DCCAA4'),'red_deer':('815037','D1B38B'),'moose':('493C30','B8A38A'),'snowshoe_hare':('8B7654','D8CDB9'),'mountain_hare':('716C61','D7D1C4'),'european_brown_hare':('92764A','D0BE9A'),'eastern_coyote':('967E59','D3C6AA'),'eurasian_lynx':('A48B67','D6C8AD')}
        if key in palettes and colors:
            dark,light=map(rgb,palettes[key])
            for v in model.data.vertices:
                if v.index not in coatfaces:continue
                p=game(v.co);n=game(v.normal);c=mix(dark,light,smooth(.1,-.8,n.y)*.65)
                if key=='eurasian_lynx':
                    spots=max(0,math.sin(p.x*18+p.z*8)*math.sin(p.y*20-p.z*5))**6;c=mix(c,rgb('44392D'),spots*.80)
                if family=='rabbit':
                    tip=morph(key,(0,1.36,.17)).y;c=mix(c,rgb('302D28'),smooth(tip-.13,tip-.025,p.y)*.90)
                    if p.z<morph(key,(0,0,-.72)).z:c=mix(c,rgb('DED7C7'),.70)
                colors.data[v.index].color=(*c,1)
    extra=[]
    if family=='deer':
        for side in [-1,1]:
            base=morph(key,(side*.10,2.02,.70))
            if key=='moose':
                rows=[tuple(base),tuple(base+Vector((side*.25,.12,0))),tuple(base+Vector((side*.55,.16,-.10))),tuple(base+Vector((side*.88,.28,-.24)))]
                extra.append(tube('Antler beam',rows,[.065,.06,.05,.003],'Head','BBA584',10))
                vs=[tuple(base+Vector((side*x,y,z))) for x,y,z in [( .23,.10,.10),(.42,.48,.09),(.72,.59,-.02),(.96,.41,-.24),(.65,.14,-.24)]]
                palm=finish('Palmated antler',vs,[(0,1,2,3,4)]);palm.vertex_groups.new(name='Head').add(list(range(5)),1,'REPLACE');paint(palm,lambda p,n:rgb('C9B18A'));extra.append(palm)
                for j in range(6):
                    x=.30+j*.11;p=base+Vector((side*x,.32+.15*math.sin(j*.55),.07-j*.045));extra.append(tube('Antler finger',[p,p+Vector((side*.06,.20+.10*math.sin(j),.04))],[.035,.001],'Head','C9B18A',8))
            else:
                scale=.65 if key=='roe_deer' else 1.2 if key=='red_deer' else 1
                pts=[base+Vector((side*x,y,z))*scale for x,y,z in [(0,0,0),(.12,.18,-.05),(.25,.40,-.17),(.30,.58,-.25)]]
                extra.append(tube('Antler beam',pts,[.027,.026,.017,.001],'Head','C6AF86',10))
                for j in range(2 if key=='roe_deer' else 5 if key=='red_deer' else 3):
                    u=(j+1)/(3 if key=='roe_deer' else 6 if key=='red_deer' else 4);p=pts[0].lerp(pts[2],u);extra.append(tube('Antler tine',[p,p+Vector((side*.025,.19*scale,.16*scale))],[.019,.001],'Head','D0BB97',8))
        if key=='moose':extra.append(ellipsoid('Throat bell',morph(key,(0,1.52,1.0)),(.08,.20,.07),'Neck','40372C',18))
    if key=='eurasian_lynx':
        for side in [-1,1]:
            p=Vector((side*.198,1.758,.657))
            for j in range(4):extra.append(tube('Ear tuft',[p+Vector((j*.003,0,0)),p+Vector((side*.01,.075+j*.006,-.01))],[.0025,.0003],'Ear.'+('L' if side<0 else 'R'),'292822',5))
    if extra:
        for o in extra:o.data.materials.append(material('Species horn and detail'))
        model=join([model]+extra,'Species_Mesh')
    return rig,model

BIRDS={
 'american_robin':{'head':1,'bill':.18,'tail':.38,'leg':1,'back':'555952','breast':'AE522E','headcolor':'30332E'},
 'belted_kingfisher':{'head':1.27,'bill':.44,'tail':.32,'leg':.65,'back':'4B6475','breast':'E1E0D3','headcolor':'4B6475'},
 'canada_jay':{'head':1.10,'bill':.13,'tail':.51,'leg':.90,'back':'707674','breast':'C4C7BB','headcolor':'DFE0D3'},
 'white_throated_dipper':{'head':.88,'bill':.13,'tail':.15,'leg':1,'back':'443C34','breast':'FAEEE0','headcolor':'574237'},
 'grey_wagtail':{'head':.84,'bill':.19,'tail':.95,'leg':1.18,'back':'6A7478','breast':'D5CE43','headcolor':'687476'},
 'common_sandpiper':{'head':.84,'bill':.30,'tail':.28,'leg':1.35,'back':'817356','breast':'EEE6CE','headcolor':'817356'},
}

def bird(key):
    bpy.ops.wm.read_factory_settings(use_empty=True);d=BIRDS[key];pieces=[];feathers=[];coat=material('Plumage');coat.use_nodes=True;coat.surface_render_method='DITHERED'
    coat.use_backface_culling=False
    def shade(p,n):
        col=mix(rgb(d['back']),rgb(d['breast']),smooth(.08,.24,p.z)*(1-smooth(.56,.70,p.y)))
        col=mix(col,rgb(d['headcolor']),smooth(.60,.72,p.y))
        if key=='belted_kingfisher':
            col=mix(col,rgb('E3E2D4'),math.exp(-((p.y-.58)/.035)**2)*smooth(.06,.22,p.z))
            col=mix(col,rgb(d['back']),math.exp(-((p.y-.47)/.04)**2)*smooth(.10,.27,p.z))
        if key=='white_throated_dipper':col=mix(col,rgb('EFEBDF'),smooth(.16,.28,p.z)*smooth(.36,.48,p.y)*(1-smooth(.62,.69,p.y)))
        if key=='canada_jay':col=mix(col,rgb('3E4444'),smooth(.67,.76,p.y)*(1-smooth(.22,.33,p.z)))
        if key=='grey_wagtail':col=mix(col,rgb('303432'),smooth(.31,.42,p.z)*smooth(.56,.62,p.y)*(1-smooth(.67,.72,p.y)))
        if key=='common_sandpiper':col=mix(col,rgb('EFE7D2'),smooth(.19,.32,p.z)*(1-smooth(.55,.60,p.y)))
        return col
    profile=[(-.37,.015,.41,.30),(-.27,.14,.56,.24),(-.09,.21,.65,.22),(.10,.22,.70,.28),(.23,.16,.80,.47),(.33,.14*d['head'],.84,.58),(.43,.09*d['head'],.78,.59),(.46,.005,.72,.63)]
    verts=[];faces=[];weights=[];count=40
    from beaver_anatomy import interpolate
    rows=[interpolate(profile,i/4) for i in range(29)]
    for z,w,top,bottom in rows:
        for j in range(count):
            a=j*math.tau/count;y=(top+bottom)/2+(top-bottom)/2*math.sin(a);verts.append((w*math.cos(a),y,z));weights.append(smooth(.17,.31,z)*smooth(.46,.67,y))
    for i in range(len(rows)-1):
        for j in range(count):faces.append((i*count+j,i*count+(j+1)%count,(i+1)*count+(j+1)%count,(i+1)*count+j))
    faces += [tuple(reversed(range(count))),tuple((len(rows)-1)*count+j for j in range(count))]
    verts=[(x*({'grey_wagtail':.72,'common_sandpiper':.85,'belted_kingfisher':.90}.get(key,1)),y,z) for x,y,z in verts]
    body=finish('Continuous plumage body',verts,faces);g0=body.vertex_groups.new(name='Torso');g1=body.vertex_groups.new(name='Head')
    for i,w in enumerate(weights):g0.add([i],1-w,'REPLACE');g1.add([i],w,'REPLACE')
    paint(body,shade);pieces.append(body)
    def feather(name,a,b,width,bone,col):
        a=Vector(a);b=Vector(b);axis=b-a;across=axis.cross(Vector((0,1,0))).normalized();vs=[];fs=[]
        for j in range(7):
            t=j/6;w=width*(.3+.7*math.sin(math.pi*t))*(1 if j<6 else .04)
            for side in [-1,0,1]:vs.append(tuple(a.lerp(b,t)+across*w*side+Vector((0,.012*math.sin(math.pi*t)*(1-abs(side)),0))))
        for j in range(6):
            for s in range(2):k=j*3+s;fs.append((k,k+1,k+4,k+3))
        o=finish(name,vs,fs)
        if name in ['Primary','Secondary','Wing covert']:
            owner=bone;bone=f'Feather{len(feathers):02}';sign=-1 if a.x<0 else 1;j=sum(f['owner']==owner for f in feathers)
            fold=(sign*(.205+.004*j),.53-.008*j,.08-.012*j)
            feathers.append({'bone':bone,'owner':owner,'base':list(a),'tip':list(b),'fold':fold,'side':sign})
        o.vertex_groups.new(name=bone).add(list(range(len(vs))),1,'REPLACE');paint(o,lambda p,n:rgb(col));pieces.append(o)
    for j in range(7):feather('Tail feather',( (j-3)*.025,.40,-.27),((j-3)*.035,.34,-.27-d['tail']),.035,'Tail',d['back'])
    for side,suffix in [(-1,'.L'),(1,'.R')]:
        vs=[];fs=[];groups=[]
        sections=[(.17,.56,.12,-.02),(.32,.55,.12,-.25),(.50,.54,.10,-.37),(.67,.52,.06,-.46),(.88,.50,-.02,-.50),(1.13,.48,-.18,-.42)]
        for j,(x,y,front,back) in enumerate(sections):
            bone=f'Feather{len(feathers):02}';owner=('Wing' if x<.50 else 'WingFore' if x<.67 else 'WingHand')+suffix
            base=(side*x,y,front);tip=(side*x,y,back);fold=(side*.205,.54-(x-.17)*.10,.10-(x-.17)*.45)
            feathers.append({'bone':bone,'owner':owner,'base':base,'tip':tip,'fold':fold,'side':side})
            for dy,z in [(.009,front),(.009,back),(-.009,back),(-.009,front)]:vs.append((side*x,y+dy,z));groups.append(bone)
        for j in range(len(sections)-1):
            for k in range(4):a=j*4+k;b=j*4+(k+1)%4;fs.append((a,b,b+4,a+4))
        fs += [(3,2,1,0),(20,21,22,23)]
        surface=finish('Continuous wing surface',vs,fs)
        for name in dict.fromkeys(groups):surface.vertex_groups.new(name=name).add([i for i,g in enumerate(groups) if g==name],1,'REPLACE')
        paint(surface,lambda p,n:rgb(d['back']));pieces.append(surface)
    for side,suffix in [(-1,'.L'),(1,'.R')]:
        for j in range(7):feather('Secondary',(side*(.25+j*.055),.56-j*.006,.03),(side*(.30+j*.06),.51-j*.006,-.32),.047,'Wing'+suffix,d['back'])
        for j in range(9):feather('Primary',(side*(.62+j*.025),.52,.01),(side*(.78+j*.048),.48,-.18-j*.025),.047,'WingHand'+suffix,d['back'])
        for j in range(6):feather('Wing covert',(side*(.25+j*.085),.57,.10),(side*(.31+j*.085),.55,-.12),.07,'Wing'+suffix if j<3 else 'WingFore'+suffix,d['back'])
        p=(side*.12,.72,.395)
        pieces += [ellipsoid('Eye',p,(.025,.025,.022),'Eye'+suffix,'151718',16),ellipsoid('Eye glint',(side*.13,.731,.409),(.006,.006,.005),'Eye'+suffix,'E5E2D4',10)]
        if key in ['grey_wagtail','common_sandpiper']:
            pieces.append(tube('Pale supercilium',[(side*.123,.755,.33),(side*.125,.764,.38),(side*.105,.755,.425)],[.007,.008,.003],'Head','E6E2D3',7))
        footy=.055;hipy=.33;z=.01
        pieces.append(tube('Bird shin',[(side*.10,hipy,-.03),(side*.10,.18,-.08)],[.018,.014],'Front'+suffix,'7B7051',8))
        pieces.append(tube('Bird tarsus',[(side*.10,.18,-.08),(side*.10,footy,z)],[.014,.010],'ShinFront'+suffix,'7B7051',8))
        for j in [-1,0,1]:pieces.append(tube('Toe',[(side*.10,footy,z),(side*.10+j*.035,.022,.10),(side*.10+j*.045,.014,.15-abs(j)*.015)],[.010,.007,.001],'FootFront'+suffix,'736548',7))
        pieces.append(tube('Hind toe',[(side*.10,footy,z),(side*.10,.017,-.09)],[.009,.001],'FootFront'+suffix,'736548',7))
    bill='BBA13E' if key=='american_robin' else '313733'
    pieces.append(tube('Bill',[(0,.695,.43),(0,.69,.49),(0,.68,.46+d['bill'])],[.036,.025,.001],'Head',bill,12))
    if key=='belted_kingfisher':
        for j in range(7):feather('Crest',( (j-3)*.025,.80,.27),((j-3)*.035,.91+.03*math.sin(j),.18-j*.008),.023,'Head',d['back'])
    from plumage import bird_plumage
    pieces.append(bird_plumage(body,shade))
    for o in pieces:o.data.materials.append(coat)
    model=join(pieces,'Species_Mesh')
    nodes=[('Root',(0,0,0),None),('Torso',(0,.43,-.08),'Root'),('Chest',(0,.53,.12),'Torso'),('Head',(0,.67,.25),'Chest'),('Tail',(0,.40,-.27),'Torso')]
    for side,suffix in [(-1,'.L'),(1,'.R')]:nodes += [('Front'+suffix,(side*.10,.33,-.03),'Torso'),('ShinFront'+suffix,(side*.10,.18,-.08),'Front'+suffix),('FootFront'+suffix,(side*.10,.055,.01),'ShinFront'+suffix),('Eye'+suffix,(side*.12,.72,.395),'Head'),('Wing'+suffix,(side*.19,.56,.10),'Chest'),('WingFore'+suffix,(side*.50,.54,.03),'Wing'+suffix),('WingHand'+suffix,(side*.67,.52,.01),'WingFore'+suffix)]
    nodes += [(f['bone'],f['base'],'Chest') for f in feathers]
    arm=bpy.data.armatures.new('Skeleton');rig=bpy.data.objects.new('SpeciesRig',arm);bpy.context.scene.collection.objects.link(rig);active(rig);bpy.ops.object.mode_set(mode='EDIT')
    for name,p,parent in nodes:bone_add(arm,name,p,parent)
    bpy.ops.object.mode_set(mode='OBJECT')
    def legshape(p):
        x,y,z=p;return Vector((x,y*d['leg'] if y<.33 else y+.33*(d['leg']-1),z))
    for v in model.data.vertices:v.co=xyz(legshape(game(v.co)))
    active(rig);bpy.ops.object.mode_set(mode='EDIT')
    for b in rig.data.edit_bones:b.head=xyz(legshape(game(b.head)));b.tail=b.head+Vector((0,0,.18))
    bpy.ops.object.mode_set(mode='OBJECT')
    for f in feathers:
        f['base']=list(legshape(f['base']));f['tip']=list(legshape(f['tip']));f['fold']=list(legshape(f['fold']))
    rig['feathers']=json.dumps(feathers)
    mod=model.modifiers.new('Skin','ARMATURE');mod.object=rig;model.parent=rig
    return rig,model

def export_asset(key,rig,model,lod,clips):
    rig['species']=SPECIES[key][1];rig['common_name']=SPECIES[key][0];rig['clip_metadata']=json.dumps(clips)
    active(rig);model.select_set(True);lod.hide_set(False);lod.select_set(True);scene=bpy.context.scene;scene.frame_start=0;scene.frame_end=120
    bpy.ops.export_scene.gltf(filepath=str(OUT/f'{key}.glb'),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_force_sampling=True,export_anim_single_armature=True,export_apply=False,export_yup=True,export_vertex_color='NAME',export_vertex_color_name='Color',export_all_vertex_colors=False,export_extras=True)
    lod.hide_set(True);lod.hide_render=True
