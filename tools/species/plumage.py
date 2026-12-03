import bpy,random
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
