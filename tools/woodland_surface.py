import bpy
import math
import random
import bisect
import numpy as np
from mathutils import Vector

def bird_plumage(skin,shade):
    rng=random.Random(875)
    verts=[];faces=[];colors=[];weights=[];normals=[]
    candidates=list(skin.data.vertices)
    rng.shuffle(candidates)
    count=1400
    for v in candidates:
        p=Vector((v.co.x,v.co.z,-v.co.y));n=Vector((v.normal.x,v.normal.z,-v.normal.y))
        if p.y<.20 or p.y>.72 or n.y<-.55:
            continue
        flow=Vector((p.x*.18,-.28,-1.0))
        tangent=flow-n*flow.dot(n)
        if tangent.length<.01:continue
        tangent.normalize();side=n.cross(tangent).normalized()
        length=rng.uniform(.065,.14)*.25
        width=length*rng.uniform(.22,.30);lift=length*.07
        base=len(verts)
        local=[(-.30,-1,0),(-.45,0,.08),(-.30,1,0),(.40,.65,.68),(1.0,0,.10),(.40,-.65,.68),(.15,0,1)]
        col=shade(p,n);gain=rng.uniform(.94,1.13)
        groups=[(g.group,g.weight) for g in v.groups if g.weight>.001]
        for along,across,height in local:
            q=p+tangent*(along*length)+side*(across*width)+n*(height*lift-.001)
            verts.append((q.x,-q.z,q.y));weights.append(groups);normals.append((n.x,-n.z,n.y))
            value=gain*(.91 if across<-.2 else 1.06 if height>.5 else .98)
            colors.append((*[min(1,c*value) for c in col],1))
        for k in range(6):faces.append((base+6,base+(k+1)%6,base+k))
        if len(verts)//7>=count:break
    mesh=bpy.data.meshes.new('Layered painted fur');mesh.from_pydata(verts,[],faces);mesh.update()
    for face in mesh.polygons:face.use_smooth=True
    mesh.normals_split_custom_set_from_vertices(normals)
    obj=bpy.data.objects.new('Layered painted fur',mesh);bpy.context.scene.collection.objects.link(obj)
    for g in skin.vertex_groups:obj.vertex_groups.new(name=g.name)
    for i,items in enumerate(weights):
        for group,w in items:obj.vertex_groups[group].add([i],w,'REPLACE')
    attr=mesh.color_attributes.new(name='Color',type='FLOAT_COLOR',domain='POINT')
    attr.data.foreach_set('color',[c for color in colors for c in color]);mesh.color_attributes.active_color=attr
    return obj

def combed_coat(skin,species,shade,count=None,eye=None):
    rng=random.Random(1884);skin.data.calc_loop_triangles()
    triangles=list(skin.data.loop_triangles);areas=[];total=0
    for tri in triangles:total+=tri.area;areas.append(total)
    verts=[];faces=[];colors=[];weights=[];normals=[]
    count=count or {'beaver':24000,'wolf':18000,'deer':10000,'rabbit':14000}[species]
    for sample in range(count):
        tri=triangles[bisect.bisect_left(areas,rng.random()*total)]
        a=math.sqrt(rng.random());b=rng.random();bary=(1-a,a*(1-b),a*b)
        vs=[skin.data.vertices[i] for i in tri.vertices]
        co=sum((v.co*w for v,w in zip(vs,bary)),Vector());normal=sum((v.normal*w for v,w in zip(vs,bary)),Vector()).normalized()
        p=Vector((co.x,co.z,-co.y));n=Vector((normal.x,normal.z,-normal.y))
        if p.y<.10 or n.y<-.65:continue
        if eye and abs(p.x)>eye[0]*.65 and ((p.y-eye[1])/.060)**2+((p.z-eye[2])/.065)**2<1.3:continue
        face={'beaver':.92,'wolf':1.02,'deer':.84,'rabbit':.36}[species]
        muzzle=max(0,min(1,(p.z-face)/.35))
        flow=Vector((p.x*.28,-.24,-1.0))
        if p.z>face-.42:flow=Vector((p.x*.80,-.50,-.55))
        flow-=n*flow.dot(n)
        if flow.length<.01:continue
        flow.normalize();side=n.cross(flow).normalized()
        length=rng.uniform(.035,.105)*(1-muzzle*.80)*{'beaver':1,'wolf':1.1,'deer':.34,'rabbit':.65}[species]
        length*=min(1,max(.20,(p.y-.08)/.28))
        if p.y<(.70 if species in ['wolf','deer'] else .25):length*=.35
        width=rng.uniform(.0012,.0045)*(1-muzzle*.6)
        lift=length*rng.uniform(.13,.28)
        if species=='wolf':length*=.65;width*=2.5;lift*=.35
        col=shade(p,n);gain=rng.uniform(.88,1.15)
        scores={}
        for v,w in zip(vs,bary):
            for g in v.groups:scores[g.group]=scores.get(g.group,0)+g.weight*w
        groups=sorted(scores.items(),key=lambda g:-g[1])[:4];weight=sum(w for _,w in groups)
        groups=[(g,w/weight) for g,w in groups]
        base=len(verts)
        for j in range(4):
            t=j/3
            center=p+flow*(length*t)+n*(lift*math.sin(t*math.pi*.75)-.002)
            half=width*(1-t)**.7
            for sign in [-1,1]:
                q=center+side*(half*sign)
                verts.append((q.x,-q.z,q.y));weights.append(groups);normals.append((n.x,-n.z,n.y))
                colors.append((*[min(1,c*gain*(.95+.12*t)) for c in col],1))
        for j in range(3):
            i=base+j*2;faces.extend([(i,i+2,i+1),(i+1,i+2,i+3)])
    mesh=bpy.data.meshes.new('Combed guard hairs');mesh.from_pydata(verts,[],faces);mesh.update()
    for face in mesh.polygons:face.use_smooth=True
    mesh.normals_split_custom_set_from_vertices(normals)
    obj=bpy.data.objects.new('Combed guard hairs',mesh);bpy.context.scene.collection.objects.link(obj)
    for g in skin.vertex_groups:obj.vertex_groups.new(name=g.name)
    for i,items in enumerate(weights):
        for g,w in items:obj.vertex_groups[g].add([i],w,'REPLACE')
    attr=mesh.color_attributes.new(name='Color',type='FLOAT_COLOR',domain='POINT');attr.data.foreach_set('color',[c for color in colors for c in color]);mesh.color_attributes.active_color=attr
    return obj

def painted_atlas(obj,path,size=1024,woodland=False,soft=False):
    bpy.ops.object.select_all(action='DESELECT');obj.select_set(True);bpy.context.view_layer.objects.active=obj
    bpy.ops.object.mode_set(mode='EDIT');bpy.ops.mesh.select_all(action='SELECT')
    bpy.ops.uv.smart_project(angle_limit=1.05,island_margin=.0008)
    bpy.ops.object.mode_set(mode='OBJECT')
    mesh=obj.data;mesh.calc_loop_triangles();uv=mesh.uv_layers.active.data
    pixels=np.ones((size,size,4),dtype=np.float32)
    for tri in mesh.loop_triangles:
        u=np.array([uv[i].uv[:] for i in tri.loops],dtype=np.float32)*(size-1)
        lo=np.maximum(0,np.floor(u.min(axis=0)).astype(int));hi=np.minimum(size-1,np.ceil(u.max(axis=0)).astype(int))
        if np.any(hi<lo):continue
        yy,xx=np.mgrid[lo[1]:hi[1]+1,lo[0]:hi[0]+1]
        den=(u[1,1]-u[2,1])*(u[0,0]-u[2,0])+(u[2,0]-u[1,0])*(u[0,1]-u[2,1])
        if abs(den)<.001:continue
        a=((u[1,1]-u[2,1])*(xx-u[2,0])+(u[2,0]-u[1,0])*(yy-u[2,1]))/den
        b=((u[2,1]-u[0,1])*(xx-u[2,0])+(u[0,0]-u[2,0])*(yy-u[2,1]))/den
        c=1-a-b;mask=(a>=-.025)&(b>=-.025)&(c>=-.025)
        p=np.array([mesh.vertices[i].co[:] for i in tri.vertices])
        x=a*p[0,0]+b*p[1,0]+c*p[2,0];y=a*p[0,1]+b*p[1,1]+c*p[2,1];z=a*p[0,2]+b*p[1,2]+c*p[2,2]
        broad=np.sin(x*39+z*34+np.sin(y*13)*1.7)
        fine=np.sin(x*145+z*117+np.sin(y*19)*2.4)
        strokes=np.maximum(0,broad*.70+fine*.30)**3
        grain=np.sin(x*320+y*245)*np.sin(z*271-y*107)
        value=.96-strokes*.10+grain*.016 if soft else .91-strokes*.24+grain*.025
        if woodland:
            across=np.arctan2(z-.48,x)*.46
            wave=np.sin(across*230+np.sin(y*38+across*17)*2.4)
            broken=np.maximum(0,np.sin(y*109+np.sin(across*65)*2))**2
            strength=np.where(y<-.65,.025,.07)
            value=.91-np.maximum(0,wave)**2*broken*strength+grain*.022
            cells=np.abs(np.sin(x*70+y*48+np.sin(y*19)*.18)*np.sin(x*70-y*48))
            value=np.where(y>1.10,.68+.24*np.minimum(1,cells*5)+grain*.025,value)
        patch=pixels[lo[1]:hi[1]+1,lo[0]:hi[0]+1]
        for channel in range(3):patch[:,:,channel][mask]=value[mask]
    image=bpy.data.images.new(obj.name+' brushwork',width=size,height=size,alpha=False)
    image.pixels.foreach_set(pixels.ravel());image.filepath_raw=str(path);image.file_format='PNG';image.save();image.pack()
    for mat in obj.data.materials:
        nodes=mat.node_tree.nodes;links=mat.node_tree.links
        texture=nodes.new('ShaderNodeTexImage');texture.image=image
        color=next(n for n in nodes if n.type=='VERTEX_COLOR')
        multiply=nodes.new('ShaderNodeMixRGB');multiply.blend_type='MULTIPLY';multiply.inputs[0].default_value=1
        links.new(color.outputs['Color'],multiply.inputs[1]);links.new(texture.outputs['Color'],multiply.inputs[2])
        links.new(multiply.outputs[0],nodes.get('Principled BSDF').inputs['Base Color'])
    return image

def beaver_atlas(skin_obj,fur_obj,color_path,normal_path,size=1024,tail_cut=0.96):
    bpy.ops.object.select_all(action='DESELECT');skin_obj.select_set(True);bpy.context.view_layer.objects.active=skin_obj
    bpy.ops.object.mode_set(mode='EDIT');bpy.ops.mesh.select_all(action='SELECT')
    bpy.ops.uv.smart_project(angle_limit=1.05,island_margin=.008)
    bpy.ops.object.mode_set(mode='OBJECT')
    smesh=skin_obj.data;suv=smesh.uv_layers.active.data
    for loop in suv:loop.uv=(loop.uv[0],loop.uv[1]*0.87)
    if fur_obj is not None:
        fmesh=fur_obj.data
        fuv=fmesh.uv_layers.active or fmesh.uv_layers.new(name='UVMap')
        for poly in fmesh.polygons:
            for li in poly.loop_indices:
                v=fmesh.vertices[fmesh.loops[li].vertex_index].co
                u=0.04+0.92*((abs(v.x)*1.9+abs(v.y)*0.7)%1.0)
                w=0.90+0.08*((v.z*2.3)%1.0)
                fuv.data[li].uv=(u,w)
    smesh.calc_loop_triangles()
    pixels=np.ones((size,size,4),dtype=np.float32)
    height=np.zeros((size,size),dtype=np.float32)
    tail_mask=np.zeros((size,size),dtype=bool)
    for tri in smesh.loop_triangles:
        u=np.array([suv[i].uv[:] for i in tri.loops],dtype=np.float32)*(size-1)
        lo=np.maximum(0,np.floor(u.min(axis=0)).astype(int));hi=np.minimum(size-1,np.ceil(u.max(axis=0)).astype(int))
        if np.any(hi<lo):continue
        yy,xx=np.mgrid[lo[1]:hi[1]+1,lo[0]:hi[0]+1]
        den=(u[1,1]-u[2,1])*(u[0,0]-u[2,0])+(u[2,0]-u[1,0])*(u[0,1]-u[2,1])
        if abs(den)<.001:continue
        a=((u[1,1]-u[2,1])*(xx-u[2,0])+(u[2,0]-u[1,0])*(yy-u[2,1]))/den
        b=((u[2,1]-u[0,1])*(xx-u[2,0])+(u[0,0]-u[2,0])*(yy-u[2,1]))/den
        c=1-a-b;mask=(a>=-.03)&(b>=-.03)&(c>=-.03)
        p=np.array([smesh.vertices[i].co[:] for i in tri.vertices])
        x=a*p[0,0]+b*p[1,0]+c*p[2,0];y=a*p[0,1]+b*p[1,1]+c*p[2,1];z=a*p[0,2]+b*p[1,2]+c*p[2,2]
        across=np.arctan2(z-.48,x)*.48
        wave=np.sin(across*220+np.sin(y*36+across*17)*2.2)
        broken=np.maximum(0,np.sin(y*95+np.sin(across*58)*2))**2
        grain=np.sin(x*260+y*215)*np.sin(z*231-y*97)
        strength=np.where(y<-.55,.035,.095)
        value=.92-np.maximum(0,wave)**2*broken*strength+grain*.024
        hval=0.18*(1.0-np.maximum(0,wave)**2*broken)+0.05*grain
        is_tail=y>tail_cut
        su=x*54.0+y*36.0+np.sin(y*16.0)*0.22
        sv=x*54.0-y*36.0
        diamond=np.abs(np.sin(su)*np.sin(sv))
        pillow=np.power(np.clip(diamond*1.35,0.0,1.0),0.55)
        value=np.where(is_tail,0.62+0.34*pillow+grain*0.025,value)
        hval=np.where(is_tail,pillow*1.0+grain*0.06,hval)
        patch=pixels[lo[1]:hi[1]+1,lo[0]:hi[0]+1]
        for ch in range(3):patch[:,:,ch][mask]=value[mask]
        hpatch=height[lo[1]:hi[1]+1,lo[0]:hi[0]+1]
        hpatch[mask]=hval[mask]
        tpatch=tail_mask[lo[1]:hi[1]+1,lo[0]:hi[0]+1]
        tpatch[mask]=is_tail[mask]
    y0=int(size*0.88)
    fy,fx=np.mgrid[y0:size,0:size]
    fwave=np.sin(fx*0.42+np.sin(fy*0.24)*1.8)
    fval=0.92-0.08*np.maximum(0,fwave)**2+0.02*np.sin(fx*1.1)*np.sin(fy*0.8)
    for ch in range(3):pixels[y0:size,:,ch]=fval
    height[y0:size,:]=0.22*(1.0-np.maximum(0,fwave)**2)
    gx=np.zeros_like(height);gy=np.zeros_like(height)
    gx[:,1:-1]=height[:,2:]-height[:,:-2]
    gy[1:-1,:]=height[2:,:]-height[:-2,:]
    scale=np.where(tail_mask,2.2,0.55)
    nx=-gx*scale;ny=-gy*scale;nz=np.ones_like(height)
    inv=1.0/np.sqrt(nx*nx+ny*ny+nz*nz)
    norm_px=np.ones((size,size,4),dtype=np.float32)
    norm_px[:,:,0]=nx*inv*0.5+0.5
    norm_px[:,:,1]=ny*inv*0.5+0.5
    norm_px[:,:,2]=nz*inv*0.5+0.5
    cimg=bpy.data.images.new(skin_obj.name+' brushwork',width=size,height=size,alpha=False)
    cimg.pixels.foreach_set(pixels.ravel());cimg.filepath_raw=str(color_path);cimg.file_format='PNG';cimg.save();cimg.pack()
    nimg=bpy.data.images.new(skin_obj.name+' normal',width=size,height=size,alpha=False)
    nimg.colorspace_settings.name='Non-Color'
    nimg.pixels.foreach_set(norm_px.ravel());nimg.filepath_raw=str(normal_path);nimg.file_format='PNG';nimg.save();nimg.pack()
    for p in (color_path,normal_path):
        try: p.unlink(missing_ok=True)
        except OSError: pass
    for idx,mat in enumerate(skin_obj.data.materials):
        if idx==2:continue
        nodes=mat.node_tree.nodes;links=mat.node_tree.links
        bsdf=nodes.get('Principled BSDF')
        texture=nodes.new('ShaderNodeTexImage');texture.image=cimg
        color=next(n for n in nodes if n.type=='VERTEX_COLOR')
        multiply=nodes.new('ShaderNodeMixRGB');multiply.blend_type='MULTIPLY';multiply.inputs[0].default_value=1
        links.new(color.outputs['Color'],multiply.inputs[1]);links.new(texture.outputs['Color'],multiply.inputs[2])
        links.new(multiply.outputs[0],bsdf.inputs['Base Color'])
        if idx in (0,1):
            ntex=nodes.new('ShaderNodeTexImage');ntex.image=nimg
            nmap=nodes.new('ShaderNodeNormalMap');nmap.inputs['Strength'].default_value=0.85 if idx==1 else 0.45
            links.new(ntex.outputs['Color'],nmap.inputs['Color'])
            links.new(nmap.outputs['Normal'],bsdf.inputs['Normal'])
    return cimg,nimg
