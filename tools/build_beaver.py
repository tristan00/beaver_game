import bpy
import math
import random
import bisect
import json
import sys
from pathlib import Path
from mathutils import Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0,str(Path(__file__).parent))
import beaver_anatomy as anatomy
from build_art import OUT,SOURCE,active,paint,material,rgb,mix,smooth,ellipsoid,tube,join,setup_studio
from woodland_surface import painted_atlas

def weighted(obj,bone):
    obj.vertex_groups.new(name=bone).add(list(range(len(obj.data.vertices))),1,'REPLACE');return obj

def coat(p,n):
    dark=rgb('43291D');mid=rgb('985427');light=rgb('C39861')
    back=smooth(.38,.95,p.y)*(1-smooth(.38,.85,p.z))
    color=mix(mid,dark,back*.42)
    muzzle=smooth(.66,1.04,p.z)*(1-smooth(.76,.92,p.y))
    color=mix(color,light,muzzle*.72)
    shadow=smooth(.16,-.65,n.y)*.36
    color=mix(color,dark,shadow)
    brush=math.sin(p.x*16+p.y*21+math.sin(p.z*13))*math.sin(p.z*17+p.x*8)
    color=tuple(max(0,c*(1+brush*.08)) for c in color)
    skin=smooth(.155,.065,p.y)
    return mix(color,rgb('5E4935'),skin*.90)

def groom(body):
    rng=random.Random(4679);body.data.calc_loop_triangles()
    triangles=list(body.data.loop_triangles);areas=[];total=0
    for tri in triangles:total+=tri.area;areas.append(total)
    verts=[];faces=[];colors=[];weights=[];normals=[]
    for _ in range(11000):
        tri=triangles[bisect.bisect_left(areas,rng.random()*total)]
        a=math.sqrt(rng.random());b=rng.random();bary=(1-a,a*(1-b),a*b)
        vertices=[body.data.vertices[i] for i in tri.vertices]
        center=sum((v.co*w for v,w in zip(vertices,bary)),Vector())
        normal=sum((v.normal*w for v,w in zip(vertices,bary)),Vector()).normalized()
        p=Vector((center.x,center.z,-center.y));n=Vector((normal.x,normal.z,-normal.y))
        if p.y<.17 or p.z>1.005 or (n.y<-.55 and p.z<.20):continue
        if p.z>.72 and abs(p.x)>.25 and ((p.z-.84)/.078)**2+((p.y-.855)/.055)**2<1.3:continue
        direction=Vector((p.x*.3,-.27,-1)) if p.z<.35 or p.y>.94 else Vector((p.x*.65,-.8,-.48))
        direction-=n*direction.dot(n)
        if direction.length<.01:continue
        direction.normalize();across=n.cross(direction).normalized()
        facial=smooth(.70,1.01,p.z)
        length=rng.uniform(.06,.15)*(1-.74*facial)
        width=rng.uniform(.002,.006)*(1-.7*facial);lift=rng.uniform(.006,.016)*(1-.6*facial)
        scores={}
        for v,w in zip(vertices,bary):
            for g in v.groups:scores[g.group]=scores.get(g.group,0)+g.weight*w
        influence=sorted(scores.items(),key=lambda x:-x[1])[:4];mass=sum(w for _,w in influence)
        influence=[(g,w/mass) for g,w in influence]
        color=coat(p,n);shade=rng.uniform(.88,1.15);base=len(verts)
        for j in range(3):
            t=j/2;half=width*(math.sin(math.pi*(t*.85+.1)) if j<2 else .015)
            for side in [-1,1]:
                q=p+direction*(length*t)+n*(lift*math.sin(t*math.pi*.72)-.003)+across*(side*half)
                verts.append(anatomy.xyz(q));normals.append(tuple(normal));weights.append(influence)
                gain=shade*(.89+.16*t+.05*side)
                colors.append((*[min(1,c*gain) for c in color],1))
        for j in range(2):
            k=base+j*2;faces.extend([(k,k+2,k+1),(k+1,k+2,k+3)])
    mesh=bpy.data.meshes.new('Painted directional locks');mesh.from_pydata(verts,[],faces);mesh.update()
    for face in mesh.polygons:face.use_smooth=True
    mesh.normals_split_custom_set_from_vertices(normals)
    obj=bpy.data.objects.new('Painted directional locks',mesh);bpy.context.scene.collection.objects.link(obj)
    for group in body.vertex_groups:obj.vertex_groups.new(name=group.name)
    for i,items in enumerate(weights):
        for group,w in items:obj.vertex_groups[group].add([i],w,'REPLACE')
    attribute=mesh.color_attributes.new(name='Color',type='FLOAT_COLOR',domain='POINT')
    attribute.data.foreach_set('color',[c for color in colors for c in color]);mesh.color_attributes.active_color=attribute
    return obj

def eye(body,side):
    tree=BVHTree.FromPolygons([v.co for v in body.data.vertices],[list(f.vertices) for f in body.data.polygons])
    hit,normal,_,_=tree.ray_cast(Vector(anatomy.xyz((side,.855,.84))),Vector((-side,0,0)))
    p=Vector((hit.x,hit.z,-hit.y));n=Vector((normal.x,normal.z,-normal.y)).normalized()
    up=(Vector((0,1,0))-n*n.y).normalized();across=up.cross(n).normalized()
    verts=[];faces=[];colors=[];count=24
    for scale,depth in [(0,.014),(.64,.011),(1,0),(1.18,-.002)]:
        for i in range(count):
            a=i*math.tau/count;q=p+n*depth+across*(math.cos(a)*.039*scale)+up*(math.sin(a)*.031*scale)
            verts.append(tuple(q));colors.append((*rgb('100C08' if scale==0 else '362011' if scale<1 else '694729'),1))
    for j in range(3):
        for i in range(count):faces.append((j*count+i,j*count+(i+1)%count,(j+1)*count+(i+1)%count,(j+1)*count+i))
    obj=anatomy.finish('Set-in eye '+str(side),verts,faces);weighted(obj,'Eye.'+('L' if side<0 else 'R'))
    attribute=obj.data.color_attributes.new(name='Color',type='FLOAT_COLOR',domain='POINT')
    attribute.data.foreach_set('color',[c for color in colors for c in color]);obj.data.color_attributes.active_color=attribute
    return obj

def digit(points,radii,bone,front,split=False,finger=None):
    tip=Vector(points[-1]);pieces=[tube('Grasping finger' if front else 'Hind toe',points,radii,bone,'644332',10)]
    if finger:
        toe=pieces[0];group=toe.vertex_groups.new(name=finger);root=Vector(points[0]);axis=(tip-root).normalized()
        for v in toe.data.vertices:
            p=Vector((v.co.x,v.co.z,-v.co.y));weight=smooth(0,.045,(p-root).dot(axis))
            toe.vertex_groups[bone].add([v.index],1-weight,'REPLACE');group.add([v.index],weight,'REPLACE')
    direction=(tip-Vector(points[-2])).normalized();direction.y=0;direction.normalize()
    length=.026 if front else .025
    for offset in ([-.006,.006] if split else [0]):
        start=tip+Vector((offset,0,0));end=start+direction*length;end.y=.012
        middle=start.lerp(end,.60);middle.y+=.008
        radius=.007 if front or split else .013
        pieces.append(tube('Split grooming claw' if split else 'Front claw' if front else 'Hind nail',[start,middle,end],[radius,radius*.75,.0008 if front else radius*.35],finger or bone,'8C7255',8))
    return pieces

def front_paw(side):
    bone='FootFront.'+('L' if side<0 else 'R');pieces=[]
    for i,(rootx,rootz,tipx,tipz) in enumerate(anatomy.FRONT_DIGITS):
        root=Vector((side*(.36+rootx),.047,rootz));tip=Vector((side*(.36+tipx),.025,tipz))
        knuckle=root.lerp(tip,.43);knuckle.y=.063
        joint=root.lerp(tip,.76);joint.y=.046
        radius=.014 if i==0 else .017
        pieces.extend(digit([root,knuckle,joint,tip],[radius,radius*.88,radius*.91,.008],bone,True,finger='FingerFront'+str(i)+('.L' if side<0 else '.R')))
    return pieces

def hind_paw(side):
    bone='FootHind.'+('L' if side<0 else 'R');pieces=[];rays=[]
    layout=[(.51,-.40,.39,-.13),(.545,-.36,.48,-.045),(.585,-.34,.61,.015),(.625,-.35,.755,-.015),(.66,-.38,.85,-.105)]
    for i,(rootx,rootz,tipx,tipz) in enumerate(layout):
        root=Vector((side*rootx,.050,rootz));tip=Vector((side*tipx,.025,tipz));rays.append((root,tip))
        knuckle=root.lerp(tip,.53);knuckle.y=.046
        joint=root.lerp(tip,.81);joint.y=.034
        pieces.extend(digit([root,knuckle,joint,tip],[.025,.023,.019,.012],bone,False,i==1))
    verts=[];faces=[];columns=9;rows=8;layer=columns*rows
    for left,right in zip(rays,rays[1:]):
        base=len(verts)
        for underside in [False,True]:
            for r in range(rows):
                for c in range(columns):
                    u=c/(columns-1);t=r/(rows-1)*(.91-.17*math.sin(math.pi*u))
                    p=left[0].lerp(left[1],t).lerp(right[0].lerp(right[1],t),u)
                    p.y+=(-.009 if underside else .002)-.005*math.sin(math.pi*u)*math.sin(math.pi*t)
                    verts.append(tuple(p))
            start=base+(layer if underside else 0)
            for r in range(rows-1):
                for c in range(columns-1):
                    k=start+r*columns+c;face=(k,k+1,k+1+columns,k+columns)
                    faces.append(tuple(reversed(face)) if underside else face)
        boundary=list(range(columns))+[r*columns+columns-1 for r in range(1,rows)]+list(range(layer-2,layer-columns-1,-1))+[r*columns for r in range(rows-2,0,-1)]
        for a,b in zip(boundary,boundary[1:]+boundary[:1]):faces.append((base+a,base+b,base+b+layer,base+a+layer))
    web=anatomy.finish('Hind interdigital webbing',verts,faces);weighted(web,bone)
    paint(web,lambda p,n:mix(rgb('4A3229'),rgb('78533C'),.35+.30*max(0,n.y)))
    pieces.append(web)
    return pieces

def build():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene=bpy.context.scene;scene.name='Woodland beaver'
    coatmat=material('Woodland coat');hidemat=material('Beaver hide');eyemat=material('Beaver eyes');nosemat=material('Beaver nose')
    for mat,rough in [(coatmat,.87),(hidemat,.69),(eyemat,.26),(nosemat,.37)]:mat.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value=rough
    body=anatomy.body();active(body)
    sub=body.modifiers.new('Body surface','SUBSURF');sub.levels=1;bpy.ops.object.modifier_apply(modifier=sub.name)
    paint(body,coat);body.data.materials.append(coatmat)
    locks=groom(body);locks.data.materials.append(coatmat)
    pieces=[body,locks]
    tail=anatomy.tail();weighted(tail,'Tail');active(tail)
    sub=tail.modifiers.new('Tail surface','SUBSURF');sub.levels=2;bpy.ops.object.modifier_apply(modifier=sub.name)
    paint(tail,lambda p,n:mix(rgb('32251F'),rgb('634333'),.20+.30*max(0,n.y)));tail.data.materials.append(hidemat);pieces.append(tail)
    for side in [-1,1]:
        ear=anatomy.ear(side);weighted(ear,'Ear.'+('L' if side<0 else 'R'));active(ear)
        sub=ear.modifiers.new('Ear rim','SUBSURF');sub.levels=1;bpy.ops.object.modifier_apply(modifier=sub.name)
        paint(ear,lambda p,n:mix(rgb('533A29'),rgb('956A40'),max(0,n.y)*.65));ear.data.materials.append(hidemat);pieces.append(ear)
        e=eye(body,side);e.data.materials.append(eyemat);pieces.append(e)
        for i in range(5):
            y=.65+i*.017;z=.99-i*.016
            whisker=tube('Whisker',[(side*.20,y,z),(side*(.34+i*.012),y+.012,z+.065),(side*(.49+i*.012),y+.025+(i-2)*.020,z+.055)],[.0014,.0008,.00020],'Head','D5BB8D',4)
            whisker.data.materials.append(hidemat);pieces.append(whisker)
        for paw in front_paw(side)+hind_paw(side):
            paw.data.materials.append(hidemat);pieces.append(paw)
    nose=ellipsoid('Leathery nose',(0,.785,1.046),(.108,.069,.043),'Head','34251E',24)
    for v in nose.data.vertices:v.co.x*=.68+.32*smooth(.72,.83,v.co.z)
    nose.data.materials.append(nosemat);pieces.append(nose)
    for side in [-1,1]:
        nostril=ellipsoid('Nostril',(side*.056,.795,1.081),(.020,.014,.006),'Head','0E0C09',16);nostril.data.materials.append(nosemat);pieces.append(nostril)
        seam=tube('Upper lip seam',[(0,.728,1.073),(0,.64,1.054),(side*.05,.616,1.05),(side*.15,.626,1.047)],[.003,.004,.004,.0015],'Head','4C3321',7);seam.data.materials.append(hidemat);pieces.append(seam)
        bpy.ops.mesh.primitive_cube_add(size=1,location=anatomy.xyz((side*.025,.588,1.007)))
        tooth=bpy.context.object;tooth.name='Chisel incisor';tooth.scale=(.043,.023,.059)
        bpy.ops.object.transform_apply(location=True,rotation=True,scale=True)
        edge=tooth.modifiers.new('Enamel edges','BEVEL');edge.width=.004;edge.segments=2;bpy.ops.object.modifier_apply(modifier=edge.name)
        weighted(tooth,'Jaw');paint(tooth,lambda p,n:rgb('D69D54'));tooth.data.materials.append(hidemat);pieces.append(tooth)
    model=join(pieces,'Beaver_Mesh');active(model)
    bpy.ops.object.vertex_group_limit_total(limit=4);bpy.ops.object.vertex_group_normalize_all(lock_active=False)
    model.data.validate(clean_customdata=False)
    painted_atlas(model,SOURCE/'beaver_brushwork.png',2048,woodland=True)
    rig=anatomy.rig([model],study=False)
    active(model)
    lod=model.copy();lod.data=model.data.copy();scene.collection.objects.link(lod);lod.name='Beaver_LOD'
    active(lod);dec=lod.modifiers.new('Distant shape','DECIMATE');dec.ratio=.08;bpy.ops.object.modifier_move_up(modifier=dec.name);bpy.ops.object.modifier_apply(modifier=dec.name)
    bpy.ops.object.vertex_group_limit_total(limit=4);bpy.ops.object.vertex_group_normalize_all(lock_active=False)
    model.asset_mark();model.asset_data.description='Connected anatomical beaver with painted directional coat, separate hide and eye materials, and a weighted animation rig.'
    active(rig);model.select_set(True);lod.select_set(True)
    bpy.ops.export_scene.gltf(filepath=str(OUT/'beaver.glb'),export_format='GLB',use_selection=True,export_animations=True,export_animation_mode='ACTIONS',export_force_sampling=True,export_anim_single_armature=True,export_apply=False,export_yup=True,export_vertex_color='NAME',export_vertex_color_name='Color',export_all_vertex_colors=False)
    lod.hide_set(True);lod.hide_render=True
    setup_studio(scene,rig,model,'beaver');scene.view_settings.view_transform='AgX'
    bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE/'beaver.blend'))
    scene.render.filepath=str(SOURCE/'beaver.png');bpy.ops.render.render(write_still=True)
    report={'name':'beaver','vertices':len(model.data.vertices),'triangles':sum(len(p.vertices)-2 for p in model.data.polygons),'lod_triangles':sum(len(p.vertices)-2 for p in lod.data.polygons),'bones':len(rig.data.bones),'clips':[a.name for a in bpy.data.actions]}
    return report

if __name__=='__main__':
    result=build();path=SOURCE/'animal_report.json';report=json.loads(path.read_text()) if path.exists() else []
    path.write_text(json.dumps([r for r in report if r['name']!='beaver']+[result],indent=2));print(json.dumps(result))
