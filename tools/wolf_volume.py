import json
import sys
import numpy as np
from skimage.measure import marching_cubes

volumes=json.loads(open(sys.argv[1]).read())
step=.012
low=np.array([-.65,-.03,-1.25])
high=np.array([.65,2.13,1.72])
shape=np.ceil((high-low)/step).astype(int)+1
field=np.full(shape,10,dtype=np.float32)
for volume in volumes:
    center=np.array(volume['center']);radii=np.array(volume['radii']);rotation=np.array(volume.get('rotation',np.eye(3)));blend=volume['blend']
    reach=np.abs(rotation)@radii+blend+.04
    start=np.maximum(0,np.floor((center-reach-low)/step).astype(int));end=np.minimum(shape,np.ceil((center+reach-low)/step).astype(int)+1)
    axes=[np.arange(a,b,dtype=np.float32)*step+v-c for a,b,v,c in zip(start,end,low,center)]
    grid=np.stack(np.broadcast_arrays(axes[0][:,None,None],axes[1][None,:,None],axes[2][None,None,:]),axis=-1)
    q=grid@rotation
    k0=np.sqrt(np.sum((q/radii)**2,axis=-1));k1=np.sqrt(np.sum((q/radii**2)**2,axis=-1))
    distance=np.where(k1>.00001,k0*(k0-1)/np.maximum(k1,.00001),-radii.min())
    slices=tuple(slice(a,b) for a,b in zip(start,end));previous=field[slices]
    h=np.maximum(blend-np.abs(previous-distance),0)/blend
    field[slices]=np.minimum(previous,distance)-h*h*blend*.25
floor=.009-(np.arange(shape[1])*step+low[1])
field=np.maximum(field,floor[None,:,None])
vertices,faces,_,_=marching_cubes(field,0,spacing=(step,)*3)
np.savez(sys.argv[2],vertices=vertices+low,faces=faces)
