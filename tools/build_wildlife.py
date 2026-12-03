import bpy
import math
import sys
from pathlib import Path
from mathutils import Vector

sys.path.insert(0,str(Path(__file__).parent))
import wildlife_anatomy as anatomy
from build_art import OUT,SOURCE,active,paint,material,rgb,mix,smooth,ellipsoid,tube,join,setup_studio
from woodland_surface import combed_coat,bird_plumage,painted_atlas


def surface_eye(skin,point,bone,size):
    p,n=anatomy.surface_point(skin,point)
    up=(Vector((0,1,0))-n*n.y).normalized();across=up.cross(n).normalized()
    verts=[];faces=[];colors=[];count=24
    for radius,depth,colour in [(0,.012,'120D09'),(.60,.010,'3E2716'),(.88,.006,'17120E'),(1.10,.001,'644F38')]:
        for k in range(count):
            a=k*math.tau/count;q=p+n*depth+across*(math.cos(a)*size*radius)+up*(math.sin(a)*size*.78*radius)
            verts.append(tuple(q));colors.append((*rgb(colour),1))
    for ring in range(3):
        for k in range(count):faces.append((ring*count+k,ring*count+(k+1)%count,(ring+1)*count+(k+1)%count,(ring+1)*count+k))
    obj=anatomy.weighted(anatomy.finish('Inset eye',verts,faces),bone)
    a=obj.data.color_attributes.new(name='Color',type='FLOAT_COLOR',domain='POINT');a.data.foreach_set('color',[v for c in colors for v in c]);obj.data.color_attributes.active_color=a
    glint=ellipsoid('Eye catchlight',p+n*.014+up*size*.25-across*size*.22,(size*.10,)*3,bone,'F1DDB4',12)
    return obj,glint


def feather(name,base,tip,width,bone,colour):
    base=Vector(base);tip=Vector(tip);axis=tip-base
    normal=Vector((1 if base.x>0 else -1,.10,0)).normalized() if name!='Tail feather' else Vector((0,1,0))
    across=axis.cross(normal).normalized();verts=[];faces=[]
    for k in range(9):
        t=k/8;w=width*math.sin(math.pi*t)**.7
        for side in [-1,0,1]:verts.append(tuple(base+axis*t+across*(w*side)+normal*(.009*(1-abs(side))*math.sin(math.pi*t))))
    for k in range(8):
        for j in range(2):a=k*3+j;faces.append((a,a+1,a+4,a+3))
    obj=anatomy.weighted(anatomy.finish(name,verts,faces),bone)
    paint(obj,lambda p,n:mix(rgb(colour),rgb('B6B094'),.12*(.5+.5*math.sin(p.z*70))))
    return obj


def build(species):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene=bpy.context.scene;scene.name=species.title()+' painterly woodland'
    d=anatomy.DATA[species];objects=anatomy.create(species);skin=objects[0]
    dark,mid,light=map(rgb,d['coat'])
    def coat(p,n):
        ventral=smooth(.20,-.65,n.y)*.65
        muzzle=smooth(d['head'][2]+.10,d['nose'][2],p.z)*(1-smooth(d['nose'][1],d['nose'][1]+.16,p.y))
        colour=mix(mid,light,max(ventral,muzzle*.75))
        saddle=smooth(.18,.88,n.y)*(1-smooth(.35,d['head'][2]+.12,p.z))
        colour=mix(colour,dark,saddle*(.72 if species=='wolf' else .44 if species=='rabbit' else .36))
        if species=='deer':
            throat=smooth(.32,.48,p.z)*(1-smooth(1.12,1.78,p.y))*smooth(.07,-.04,n.z)
            colour=mix(colour,light,throat*.45)
        if species=='rabbit':
            nape=math.exp(-((p.z-.18)/.20)**2-((p.y-.63)/.20)**2)
            colour=mix(colour,rgb('A5683C'),nape*.35)
        if species=='bird':
            breast=smooth(-.18,.14,p.z)*(1-smooth(.60,.68,p.y))
            colour=mix(rgb('62665E'),rgb('B36238'),breast)
            colour=mix(colour,rgb('E0D5B7'),smooth(.31,.23,p.y)*.85)
            colour=mix(colour,rgb('30342F'),smooth(.60,.73,p.y)*smooth(.15,.27,p.z))
            throat=smooth(.31,.42,p.z)*smooth(.58,.64,p.y)*(1-smooth(.69,.735,p.y))
            streaks=.45+.55*max(0,math.sin(p.x*185+p.y*8))**4
            colour=mix(colour,rgb('D1CBB6'),throat*streaks)
        grain=math.sin(p.x*24+p.y*17+math.sin(p.z*13))*math.sin(p.z*26+p.y*11)
        return tuple(max(0,c*(1+grain*.055)) for c in colour)
    coatmat=material('Painted woodland coat');hide=material('Nose paws and horn');eyes=material('Inset polished eyes')
    hide.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value=.58
    eyes.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value=.24
    for obj in objects:
        active(obj)
        for modifier in list(obj.modifiers):bpy.ops.object.modifier_apply(modifier=modifier.name)
        if (obj==skin and species!='wolf') or obj.name.startswith(('Tail primary','Ear','Folded wing')):
            sub=obj.modifiers.new('Anatomy surface polish','SUBSURF');sub.levels=1;bpy.ops.object.modifier_apply(modifier=sub.name)
        paint(obj,coat)
        obj.data.materials.append(coatmat)
        if obj.name.startswith('Cloven hoof'):
            paint(obj,lambda p,n:mix(rgb('302C26'),rgb('74634B'),smooth(.0,.14,p.y)));obj.data.materials.clear();obj.data.materials.append(hide)
        elif obj.name.startswith('Antler'):
            paint(obj,lambda p,n:mix(rgb('8B7659'),rgb('D5C3A0'),smooth(2.02,2.6,p.y)) );obj.data.materials.clear();obj.data.materials.append(hide)
        elif obj.name.startswith(('Beak','Toe','Rear toe','Leg','Tarsus')):
            paint(obj,lambda p,n:rgb('C4A342') if p.y>.5 else rgb('68563F'));obj.data.materials.clear();obj.data.materials.append(hide)
        elif obj.name.startswith('Folded wing'):
            paint(obj,lambda p,n:mix(rgb('555D57'),rgb('7D8071'),.18+.08*math.sin(p.z*90+p.y*60)))
    if species!='bird':
        fur=combed_coat(skin,species,coat,{'wolf':5500,'deer':6000,'rabbit':8000}[species],eye=d['eyes']);fur.data.materials.append(coatmat);objects.append(fur)
        tail=next(o for o in objects if o.name=='Tail primary')
        tail_shade=(lambda p,n:rgb('DED5BC')) if species=='rabbit' else coat
        paint(tail,tail_shade)
        fuzz=combed_coat(tail,species,tail_shade,1400 if species=='wolf' else 700);fuzz.data.materials.append(coatmat);objects.append(fuzz)
        for side in [-1,1]:
            inner=anatomy.ear(species,side,True);active(inner)
            for modifier in list(inner.modifiers):bpy.ops.object.modifier_apply(modifier=modifier.name)
            paint(inner,lambda p,n:rgb('A58B75') if species!='rabbit' else rgb('B28C7A'));inner.data.materials.append(coatmat);objects.append(inner)
    else:
        plumage=bird_plumage(skin,coat);plumage.data.materials.append(coatmat);objects.append(plumage)
        for side in [-1,1]:
            bone='Wing.'+('L' if side<0 else 'R')
            for k in range(7):
                f=feather('Primary feather',(side*.235,.53-k*.019,-.07-k*.012),(side*(.12+k*.014),.33-k*.008,-.56+k*.025),.017,bone,'555D57')
                f.data.materials.append(coatmat);objects.append(f)
        for k in range(5):
            x=(k-2)*.046
            f=feather('Tail feather',(x*.6,.475,-.29),(x,.335,-.81+abs(k-2)*.018),.033,'Tail','46514D');f.data.materials.append(coatmat);objects.append(f)
    for side in [-1,1]:
        x,y,z=d['eyes'];eye,glint=surface_eye(skin,(side*x,y,z),'Eye.'+('L' if side<0 else 'R'),.042 if species=='rabbit' else .032 if species=='bird' else .037)
        eye.data.materials.append(eyes);glint.data.materials.append(eyes);objects += [eye,glint]
        if species=='bird':
            for start in [.25,3.45]:
                points=[]
                for k in range(9):
                    angle=start+k*.22;p,n=anatomy.surface_point(skin,(side*x,y+.028*math.sin(angle),z+.038*math.cos(angle)))
                    points.append(tuple(p+n*.004))
                arc=tube('Pale eye arc',points,[.0025]*len(points),'Head','DDD7C0',6);arc.data.materials.append(coatmat);objects.append(arc)
    if species!='bird':
        nose=ellipsoid('Soft nose plane',d['nose'],(.085,.057,.05) if species=='wolf' else (.068,.048,.04) if species=='deer' else (.034,.024,.022),'Head','2A241E' if species!='rabbit' else '94645B',24);nose.data.materials.append(hide);objects.append(nose)
        x,y,z=d['nose']
        for side in [-1,1]:
            points=[(0,y-.035,z+.004),(side*.055,y-.055,z-.05),(side*(.11 if species!='rabbit' else .075),y-.04,z-(.24 if species=='wolf' else .14))]
            mouth=tube('Lip seam',points,[.004,.003,.0015],'Jaw' if species=='wolf' else 'Head','3E3023',6);mouth.data.materials.append(hide);objects.append(mouth)
            if species in ['wolf','rabbit']:
                for k in range(4):
                    a=(side*.09,y-.005+k*.014,z-.065);b=(side*(.24+k*.018),y+.015+k*.025,z-.10-k*.025)
                    whisker=tube('Whisker',[a,b],[.0018,.0004],'Head','BEB09A',5);whisker.data.materials.append(hide);objects.append(whisker)
        if species in ['wolf','rabbit']:
            for front in [True,False]:
                path=d['front' if front else 'hind'];x,y,z=path[-2][:3]
                for side in [-1,1]:
                    bone=('FootFront' if front else 'FootHind')+('.L' if side<0 else '.R')
                    for digit in range(4):
                        px=side*x+(digit-1.5)*(.037 if species=='wolf' else .027)
                        if species=='wolf':
                            toe=ellipsoid('Rounded paw digit',(px,.067,z+.012),(.032,.045,.043),bone,d['coat'][1],12);toe.data.materials.append(coatmat);objects.append(toe)
                        claw=tube('Toe claw',[(px,.038,z+.062),(px,.012,z+.089)],[.007 if species=='wolf' else .004,.001],bone,'6E604B',6);claw.data.materials.append(hide);objects.append(claw)
    model=join(objects,species.title()+'_Mesh');active(model)
    bpy.ops.object.vertex_group_limit_total(limit=4);bpy.ops.object.vertex_group_normalize_all(lock_active=False)
    model.data.validate(clean_customdata=False)
    painted_atlas(model,SOURCE/(species+'_brushwork.png'),1024,soft=True)
    rig=anatomy.rig(species,[model]);active(model)
    lod=model.copy();lod.data=model.data.copy();scene.collection.objects.link(lod);lod.name=species.title()+'_LOD';active(lod)
    dec=lod.modifiers.new('Distant silhouette','DECIMATE');dec.ratio=.12 if species!='bird' else .24;bpy.ops.object.modifier_move_up(modifier=dec.name);bpy.ops.object.modifier_apply(modifier=dec.name)
    lod.data.validate(clean_customdata=False)
    bpy.ops.object.vertex_group_limit_total(limit=4);bpy.ops.object.vertex_group_normalize_all(lock_active=False)
    model.asset_mark();model.asset_data.description='Connected anatomical woodland animal, reviewed in clay before surface detail, with painted coat, inset eyes and species-specific limbs.'
    active(rig);model.select_set(True);lod.select_set(True)
    bpy.ops.export_scene.gltf(filepath=str(OUT/(species+'.glb')),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_force_sampling=True,export_anim_single_armature=True,export_apply=False,export_yup=True,export_vertex_color='NAME',export_vertex_color_name='Color',export_all_vertex_colors=False)
    lod.hide_set(True);lod.hide_render=True
    setup_studio(scene,rig,model,species);scene.view_settings.view_transform='AgX';scene.cycles.samples=24
    target=Vector((0,.05,1.25 if species=='deer' else 1.05 if species=='wolf' else .58 if species=='rabbit' else .46));scene.camera.location=(4,-6,3);scene.camera.rotation_euler=(target-scene.camera.location).to_track_quat('-Z','Y').to_euler();scene.camera.data.ortho_scale=3.9 if species=='deer' else 3.6 if species=='wolf' else 2.2 if species=='rabbit' else 1.65
    bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE/(species+'.blend')))
    scene.render.filepath=str(SOURCE/(species+'.png'));bpy.ops.render.render(write_still=True)
    return {'name':species,'vertices':len(model.data.vertices),'triangles':sum(len(p.vertices)-2 for p in model.data.polygons),'lod_triangles':sum(len(p.vertices)-2 for p in lod.data.polygons),'bones':len(rig.data.bones),'clips':[a.name for a in bpy.data.actions]}
