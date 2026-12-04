import sys,json,hashlib
from pathlib import Path
sys.path.insert(0,str(Path(__file__).parent))
from models import *
from motion import animate

def render(rig,model,key,clips):
    scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=12;scene.view_settings.view_transform='AgX';scene.view_settings.exposure=-.65
    scene.render.resolution_x=760;scene.render.resolution_y=620;scene.render.resolution_percentage=100
    lo=Vector((min(v.co.x for v in model.data.vertices),min(v.co.y for v in model.data.vertices),min(v.co.z for v in model.data.vertices)))
    hi=Vector((max(v.co.x for v in model.data.vertices),max(v.co.y for v in model.data.vertices),max(v.co.z for v in model.data.vertices)))
    target=(lo+hi)*.5;span=max(hi.x-lo.x,hi.y-lo.y,hi.z-lo.z)*1.35
    bpy.ops.mesh.primitive_plane_add(size=200,location=(0,0,-.008));ground=bpy.context.object;ground.name='Review ground';m=bpy.data.materials.new('Review ground');m.diffuse_color=(.18,.22,.20,1);ground.data.materials.append(m)
    bpy.ops.object.camera_add();cam=bpy.context.object;cam.data.type='ORTHO';cam.data.ortho_scale=span;scene.camera=cam
    for pos,energy in [((3,-4,6),1100),((-4,-1,3),550),((1,4,4),700)]:
        bpy.ops.object.light_add(type='AREA',location=pos);o=bpy.context.object;o.data.energy=energy;o.data.shape='DISK';o.data.size=5;o.rotation_euler=(target-o.location).to_track_quat('-Z','Y').to_euler()
    scene.world=bpy.data.worlds.new('Review world');scene.world.color=(.18,.18,.18)
    poses=[('three-quarter','Idle',0,(3,-5,2)),('side','Idle',0,(5,0,1)),('front','Idle',0,(0,-5,1)),('walk','Walk',.25,(3,-5,2)),('rest','Rest',.25,(3,-5,2)),('forage','Forage',.25,(3,-5,2)),('dead','Dead',1,(3,-5,1))]
    if SPECIES[key][2]=='bird':poses += [('flight','Fly',.25,(2,-5,2)),('flight-up','Fly',.75,(2,-5,2))]
    if SPECIES[key][2]=='beaver':poses += [(name.lower(),name,.25,(3,-5,2)) for name in ['Swim','Carry','Gnaw','Dig','Watch','Slap']]
    for label,name,phase,offset in poses:
        rig.animation_data.action=bpy.data.actions[name]
        duration=next(c['duration'] for c in clips if c['name']==name);scene.frame_set(round(phase*duration*30));bpy.context.view_layer.update();evaluated=model.evaluated_get(bpy.context.evaluated_depsgraph_get());bounds=[evaluated.matrix_world@Vector(v) for v in evaluated.bound_box];target=Vector(tuple((min(p[i] for p in bounds)+max(p[i] for p in bounds))*.5 for i in range(3)));cam.location=target+Vector(offset);cam.rotation_euler=(target-cam.location).to_track_quat('-Z','Y').to_euler();ground.location.z=-.48 if name=='Swim' and SPECIES[key][2]=='beaver' else -.008
        scene.render.filepath=str(REVIEW/f'{key}-{label}.png');bpy.ops.render.render(write_still=True)
    rig.animation_data.action=bpy.data.actions['Idle'];scene.frame_set(0);ground.location.z=-.008
    target=(lo+hi)*.5;cam.location=target+Vector((3,-5,2));cam.rotation_euler=(target-cam.location).to_track_quat('-Z','Y').to_euler()
    bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE/f'{key}.blend'))
    (SOURCE/f'{key}.blend1').unlink(missing_ok=True)

if __name__=='__main__':
    keys=sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else list(SPECIES)
    for key in keys:
        common,scientific,family=SPECIES[key];print('BUILD',key,flush=True)
        built=bird(key) if family=='bird' else mammal(key,family)
        if len(built)==3:rig,model,lod=built
        else:rig,model=built;lod=None
        rig.name=common+' skeleton';model.name=key+'_Mesh'
        active(model)
        bpy.ops.object.vertex_group_limit_total(limit=4);bpy.ops.object.vertex_group_normalize_all(lock_active=False)
        if not model.data.uv_layers:
            bpy.ops.object.mode_set(mode='EDIT');bpy.ops.mesh.select_all(action='SELECT');bpy.ops.uv.smart_project(angle_limit=1.1,island_margin=.003);bpy.ops.object.mode_set(mode='OBJECT')
        clips=animate(rig,model,key,family)
        if lod is None:
            lod=model.copy();lod.data=model.data.copy();bpy.context.scene.collection.objects.link(lod);lod.name=key+'_LOD';active(lod)
            dec=lod.modifiers.new('Distant silhouette','DECIMATE');dec.ratio=.18
            while list(lod.modifiers).index(dec)>0:bpy.ops.object.modifier_move_up(modifier=dec.name)
            bpy.ops.object.modifier_apply(modifier=dec.name);bpy.ops.object.vertex_group_limit_total(limit=4);bpy.ops.object.vertex_group_normalize_all(lock_active=False);lod.data.validate(clean_customdata=False)
        else:
            lod.name=key+'_LOD'
        export_asset(key,rig,model,lod,clips)
        report={'id':key,'name':common,'scientific_name':scientific,'family':family,'bones':len(rig.data.bones),'vertices':len(model.data.vertices),'triangles':sum(len(p.vertices)-2 for p in model.data.polygons),'lod_triangles':sum(len(p.vertices)-2 for p in lod.data.polygons),'clips':clips,'input_sha256':hashlib.sha256((ROOT/'art/species/inputs'/f'{family}.blend').read_bytes()).hexdigest() if family not in ('bird','beaver') else None,'review_status':'pending_visual_review'}
        (SOURCE/f'{key}.json').write_text(json.dumps(report,indent=2))
        render(rig,model,key,clips)
        print('FINISHED',key,flush=True)
