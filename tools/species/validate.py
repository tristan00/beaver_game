import json,struct,sys,time
from pathlib import Path
import numpy as np
ROOT=Path(__file__).resolve().parents[2]
def read(path):
    raw=path.read_bytes();n=struct.unpack_from('<I',raw,12)[0];d=json.loads(raw[20:20+n]);blob=raw[28+n:]
    def acc(i):
        a=d['accessors'][i];v=d['bufferViews'][a['bufferView']];dt=np.dtype({5126:'<f4',5125:'<u4',5123:'<u2',5121:'u1'}[a['componentType']]);width={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4,'MAT4':16}[a['type']]
        out=np.ndarray((a['count'],width),dtype=dt,buffer=blob,offset=v.get('byteOffset',0)+a.get('byteOffset',0),strides=(v.get('byteStride',width*dt.itemsize),dt.itemsize)).copy()
        return out/np.iinfo(dt).max if a.get('normalized') else out
    return d,acc

def matrix(t,q,s):
    x,y,z,w=q;m=np.eye(4);m[:3,:3]=np.array([[1-2*(y*y+z*z),2*(x*y-z*w),2*(x*z+y*w)],[2*(x*y+z*w),1-2*(x*x+z*z),2*(y*z-x*w)],[2*(x*z-y*w),2*(y*z+x*w),1-2*(x*x+y*y)]])*s;m[:3,3]=t;return m

def audit(key):
    start=time.monotonic();d,a=read(ROOT/'crates/game/assets/models/species'/f'{key}.glb');meta=json.loads((ROOT/'art/species/source'/f'{key}.json').read_text());nodes=d['nodes'];parents={c:i for i,n in enumerate(nodes) for c in n.get('children',[])};rest=[(np.array(n.get('translation',[0,0,0]),float),np.array(n.get('rotation',[0,0,0,1]),float),np.array(n.get('scale',[1,1,1]),float)) for n in nodes];prims=[];errors=[]
    for n in nodes:
        if 'mesh' not in n:continue
        for p in d['meshes'][n['mesh']]['primitives']:
            at=p['attributes'];pos=a(at['POSITION']);assert np.isfinite(pos).all();assert a(p['indices']).max()<len(pos);assert 'COLOR_0' in at and 'TEXCOORD_0' in at
            w=a(at['WEIGHTS_0']);j=a(at['JOINTS_0']);skin=d['skins'][n['skin']];assert np.abs(w.sum(axis=1)-1).max()<.002;assert j.max()<len(skin['joints'])
            if not n.get('name','').endswith('_LOD'):prims.append((np.column_stack((pos,np.ones(len(pos)))),w,j,np.array(skin['joints']),a(skin['inverseBindMatrices']).reshape(-1,4,4).transpose(0,2,1)))
    result=[]
    for anim in d['animations']:
        info=next(c for c in meta['clips'] if c['name']==anim['name']);channels=[]
        for c in anim['channels']:
            sam=anim['samplers'][c['sampler']];ts=a(sam['input'])[:,0];vs=a(sam['output']);assert np.isfinite(vs).all() and (np.diff(ts)>0).all();assert abs(ts[0])<.00001
            channels.append((c['target']['node'],c['target']['path'],ts,vs))
            if info['loop'] and np.max(np.abs(vs[0]-vs[-1]))>.001:errors.append(anim['name']+' loop seam '+c['target']['path'])
        duration=max(c[2][-1] for c in channels);assert abs(duration-info['duration'])<.001
        lows=[]
        for fraction in [0,.25,.5,.75,1]:
            t=duration*fraction;pose=[[v.copy() for v in r] for r in rest]
            for node,prop,ts,vs in channels:
                hi=min(np.searchsorted(ts,t,side='right'),len(ts)-1);lo=max(0,hi-1);k=0 if hi==lo else np.clip((t-ts[lo])/(ts[hi]-ts[lo]),0,1);v0=vs[lo];v1=vs[hi]
                if prop=='rotation' and v0@v1<0:v1=-v1
                val=v0*(1-k)+v1*k
                if prop=='rotation':val/=np.linalg.norm(val)
                pose[node][{'translation':0,'rotation':1,'scale':2}[prop]]=val
            cache={}
            def resolve(i):
                if i not in cache:cache[i]=(resolve(parents[i]) if i in parents else np.eye(4))@matrix(*pose[i])
                return cache[i]
            world=np.array([resolve(i) for i in range(len(nodes))]);low=1e9
            for pos,w,j,js,ib in prims:
                mats=world[js]@ib;ys=sum(np.einsum('ni,ni->n',mats[j[:,k],1,:],pos)*w[:,k] for k in range(4));low=min(low,float(ys.min()))
            lows.append(low)
        if anim['name'] not in ['Swim','Push','Fly','Takeoff','Land','Dive','Slap'] and min(lows)<-.045:errors.append(anim['name']+' ground penetration '+str(round(min(lows),4)))
        if anim['name']=='Dead' and max(lows)>.045:errors.append('Dead floats '+str(round(max(lows),4)))
        result.append({'clip':anim['name'],'min_y':round(min(lows),4),'max_min_y':round(max(lows),4)})
    report={'species':key,'seconds':round(time.monotonic()-start,3),'errors':sorted(set(errors)),'clips':result};(ROOT/'art/species/review'/f'{key}-validation.json').write_text(json.dumps(report,indent=2));print(json.dumps({k:v for k,v in report.items() if k!='clips'}));return not errors
if __name__=='__main__':sys.exit(0 if audit(sys.argv[1]) else 1)
