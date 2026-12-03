import bpy
import math
import json
import subprocess
import tempfile
from pathlib import Path
import numpy as np
from mathutils import Vector
from mathutils.kdtree import KDTree
from build_art import active,ellipsoid,join,xyz
from beaver_anatomy import finish,smooth


def proportion(point):
    x,y,z=point
    return (x,y,.50+(z-.50)*.80 if z>.50 else z*1.18 if z<0 else z)


def landmarks(skin):
    from wildlife_anatomy import surface_point,weighted
    from mathutils.bvhtree import BVHTree
    tree=BVHTree.FromPolygons([v.co for v in skin.data.vertices],[list(p.vertices) for p in skin.data.polygons])
    objects=[]
    for side in [-1,1]:
        center,normal=surface_point(skin,proportion((side*.20,1.835,1.065)),tree)
        up=(Vector((0,1,0))-normal*normal.y).normalized();across=up.cross(normal).normalized()
        vertices=[tuple(center+normal*.010)];faces=[]
        for k in range(32):
            angle=k*math.tau/32
            point=center+across*(math.cos(angle)*.046)+up*(math.sin(angle)*.026)
            point,n=surface_point(skin,point,tree);vertices.append(tuple(point+n*.002))
        for k in range(32):faces.append((0,k+1,(k+1)%32+1))
        objects.append(weighted(finish('Eye placement',vertices,faces),'Eye.'+('L' if side<0 else 'R')))
    outline=[(-.085,.025),(-.055,.050),(.055,.050),(.085,.025),(.080,-.012),(.045,-.035),(0,-.044),(-.045,-.035),(-.080,-.012)]
    vertices=[(x*scale,1.695+y*scale,z) for z,scale in [(1.48,.85),(1.535,1),(1.565,.78)] for x,y in outline];faces=[];count=len(outline)
    for ring in range(2):
        for k in range(count):faces.append((ring*count+k,ring*count+(k+1)%count,(ring+1)*count+(k+1)%count,(ring+1)*count+k))
    faces += [tuple(reversed(range(count))),tuple(2*count+k for k in range(count))]
    nose=weighted(finish('Nose plane',[proportion(p) for p in vertices],faces),'Head');active(nose)
    sub=nose.modifiers.new('Nose planes','SUBSURF');sub.levels=1;bpy.ops.object.modifier_apply(modifier=sub.name);objects.append(nose)
    return objects


def body():
    parts=[];volumes=[]
    def mass(name,center,radii,bone):
        obj=ellipsoid(name,center,radii,bone,seg=32);parts.append(obj)
        volumes.append({'center':list(center),'radii':list(radii),'blend':.012 if name=='Toe mass' else .03 if bone.startswith(('Shin','Foot')) else .065 if bone in ['Head','Jaw'] else .115})
        return obj
    def limb(name,points,radii,bones):
        for k in range(len(points)-1):
            a=Vector(points[k]);b=Vector(points[k+1]);axis=b-a
            radius=(radii[k]+radii[k+1])*.5
            obj=mass(name,(a+b)*.5,(radius,axis.length*.5+radius*.65,radius),bones[k])
            pivot=xyz((a+b)*.5);rotation=xyz(axis).to_track_quat('Z','Y')
            for vertex in obj.data.vertices:vertex.co=pivot+rotation@(vertex.co-pivot)
            volumes[-1]['rotation']=[list(row) for row in Vector((0,1,0)).rotation_difference(axis).to_matrix()]
        for p,r,bone in zip(points,radii,bones):mass(name+' joint',p,(r,r,r),bone)
    mass('Ribcage',(0,1.12,-.12),(.32,.38,.68),'Torso')
    mass('Lumbar back',(0,1.24,-.55),(.275,.235,.48),'Torso')
    mass('Pelvis',(0,1.13,-.78),(.29,.33,.34),'Torso')
    mass('Brisket',(0,1.18,.23),(.235,.36,.33),'Chest')
    mass('Neck base',(0,1.44,.43),(.285,.37,.34),'Neck')
    mass('Upper neck',(0,1.65,.66),(.285,.32,.29),'Neck')
    mass('Cranium',(0,1.80,.88),(.245,.245,.29),'Head')
    mass('Nasal bridge',(0,1.74,1.10),(.17,.145,.23),'Head')
    mass('Upper muzzle',(0,1.69,1.28),(.145,.105,.27),'Head')
    mass('Lower jaw',(0,1.585,1.22),(.115,.060,.23),'Jaw')
    for side in [-1,1]:
        suffix='.L' if side<0 else '.R'
        mass('Masseter',(side*.175,1.65,.94),(.085,.14,.21),'Head')
        mass('Cheek ruff',(side*.205,1.60,.70),(.115,.20,.23),'Neck')
        mass('Brow ridge',(side*.17,1.873,1.032),(.07,.027,.10),'Head')
        mass('Scapula',(side*.205,1.25,.27),(.12,.285,.245),'Chest')
        limb('Foreleg',[(side*.21,1.19,.29),(side*.22,.78,.24),(side*.22,.18,.33),(side*.22,.10,.42)],[.105,.073,.055,.065],['Front'+suffix,'ShinFront'+suffix,'FootFront'+suffix,'FootFront'+suffix])
        mass('Haunch',(side*.225,1.00,-.69),(.18,.31,.265),'Hind'+suffix)
        limb('Hindleg',[(side*.24,1.19,-.74),(side*.25,.73,-.43),(side*.24,.31,-.83),(side*.24,.10,-.73)],[.125,.091,.052,.057],['Hind'+suffix,'ShinHind'+suffix,'FootHind'+suffix,'FootHind'+suffix])
        for front,x,z in [(True,.22,.445),(False,.24,-.69)]:
            bone=('FootFront' if front else 'FootHind')+suffix
            mass('Paw pad',(side*x,.083,z),(.108,.071,.125),bone)
            for digit in range(4):
                dx=(digit-1.5)*.047
                mass('Toe mass',(side*x+dx,.064,z+.092-abs(digit-1.5)*.008),(.034,.051,.058),bone)
    original=join(parts,'Wolf structural volumes')
    points=[v.co.copy() for v in original.data.vertices]
    names=[g.name for g in original.vertex_groups]
    source=[[(names[g.group],g.weight) for g in v.groups] for v in original.data.vertices]
    tree=KDTree(len(points))
    for i,p in enumerate(points):tree.insert(p,i)
    tree.balance()
    with tempfile.TemporaryDirectory(prefix='wolf-volume-') as folder:
        source_path=Path(folder)/'volumes.json';result_path=Path(folder)/'surface.npz'
        source_path.write_text(json.dumps(volumes))
        subprocess.run(['python',str(Path(__file__).with_name('wolf_volume.py')),str(source_path),str(result_path)],check=True)
        with np.load(result_path) as surface:
            obj=finish('Wolf unified surface',surface['vertices'].tolist(),surface['faces'].tolist())
    bpy.data.objects.remove(original,do_unlink=True);original=obj;active(original)
    polish=original.modifiers.new('Anatomical transitions','SMOOTH');polish.factor=.4;polish.iterations=2
    bpy.ops.object.modifier_apply(modifier=polish.name)
    original.vertex_groups.clear();groups={n:original.vertex_groups.new(name=n) for n in names}
    for vertex in original.data.vertices:
        p=Vector((vertex.co.x,vertex.co.z,-vertex.co.y));side=-1 if p.x<0 else 1
        socket=math.exp(-((p.z-1.065)/.076)**2-((p.y-1.835)/.052)**2)
        if abs(p.x)>.12:vertex.co.x-=side*.027*socket
        lip=smooth(1.06,1.16,p.z)*(1-smooth(1.40,1.49,p.z))*math.exp(-((p.y-1.615)/.009)**2)
        if abs(p.x)>.065:vertex.co.x-=side*.010*lip
        if p.y<.065:vertex.co.z=max(.001,p.y-.012*(1-smooth(.015,.065,p.y)))
        weights={}
        for _,index,distance in tree.find_n(vertex.co,10):
            proximity=1/max(.006,distance)**3
            for name,weight in source[index]:weights[name]=weights.get(name,0)+proximity*weight
        if p.y<.18:
            bone=('FootFront' if p.z>-.15 else 'FootHind')+('.L' if p.x<0 else '.R')
            weights={bone:1}
        weights=sorted(weights.items(),key=lambda item:-item[1])[:4];total=sum(w for _,w in weights)
        for name,weight in weights:groups[name].add([vertex.index],weight/total,'REPLACE')
        vertex.co=xyz(proportion((vertex.co.x,vertex.co.z,-vertex.co.y)))
    original.name='Wolf anatomical surface';original.data.update()
    return original
