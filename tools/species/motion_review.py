import bpy,sys,json,subprocess
from pathlib import Path
from mathutils import Vector
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(Path(__file__).parent))
from catalog import SPECIES
keys=sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else list(SPECIES)
ffmpeg=subprocess.check_output(['python','-c','import imageio_ffmpeg;print(imageio_ffmpeg.get_ffmpeg_exe())'],text=True).strip()
for key in keys:
    path=ROOT/'art/species/source'/f'{key}.blend'
    if not path.exists():continue
    bpy.ops.wm.open_mainfile(filepath=str(path));scene=bpy.context.scene;rig=next(o for o in scene.objects if o.type=='ARMATURE');model=next(o for o in scene.objects if o.name==key+'_Mesh');meta=json.loads(path.with_suffix('.json').read_text())
    scene.cycles.samples=6;scene.render.resolution_x=480;scene.render.resolution_y=400;scene.render.resolution_percentage=100
    clips=['Walk','Fly'] if SPECIES[key][2]=='bird' else ['Walk','Swim','Dig','Carry','Gnaw'] if SPECIES[key][2]=='beaver' else ['Walk']
    for clip in clips:
        rig.animation_data.action=bpy.data.actions[clip];duration=next(c['duration'] for c in meta['clips'] if c['name']==clip);scene.frame_set(0)
        bpy.context.view_layer.update();evaluated=model.evaluated_get(bpy.context.evaluated_depsgraph_get());bounds=[Vector(v) for v in evaluated.bound_box];target=Vector(tuple((min(p[i] for p in bounds)+max(p[i] for p in bounds))*.5 for i in range(3)))
        scene.camera.location=target+Vector((3,-5,2));scene.camera.rotation_euler=(target-scene.camera.location).to_track_quat('-Z','Y').to_euler()
        scene.objects['Review ground'].location.z=-.48 if clip=='Swim' else -.008
        folder=ROOT/'art/species/review'/f'{key}-{clip.lower()}-frames';folder.mkdir(exist_ok=True)
        for i in range(24):
            frame=i*duration*30/24;scene.frame_set(int(frame),subframe=frame-int(frame));scene.render.filepath=str(folder/f'{i:03}.png');bpy.ops.render.render(write_still=True)
        out=folder.parent/f'{key}-{clip.lower()}.mp4'
        subprocess.run([ffmpeg,'-y','-loglevel','error','-framerate',str(24/duration),'-i',str(folder/'%03d.png'),'-vf','format=yuv420p','-c:v','libx264','-crf','20',str(out)],check=True)
        print('MOTION',key,clip,flush=True)
