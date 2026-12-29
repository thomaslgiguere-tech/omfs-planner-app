# Open mesh: close a copy (one hole), then Manifold; compared with Blender Exact. Needs in.npz (see LISEZMOI.md).
import numpy as np, manifold3d as m, trimesh, time
d=np.load('in.npz')
v,t=d['ouvert_Av'].astype(float),d['ouvert_At'].astype(np.uint64)
# boundary half-edges -> loop -> single triangle fan
he=np.vstack([t[:,[0,1]],t[:,[1,2]],t[:,[2,0]]]); s=set(map(tuple,he.tolist()))
nxt={b:a for a,b in s if (b,a) not in s}; print('bord',len(nxt))
st=next(iter(nxt)); loop=[st]
while nxt[loop[-1]]!=st: loop.append(nxt[loop[-1]])
fan=np.array([[loop[0],loop[i],loop[i+1]] for i in range(1,len(loop)-1)],np.uint64)
T=time.time()
A=m.Manifold(m.Mesh64(v,np.vstack([t,fan]))); B=m.Manifold(m.Mesh64(d['ouvert_Bv'].astype(float),d['ouvert_Bt'].astype(np.uint64)))
r=A-B; q=r.to_mesh64(); print('statut',r.status(),'temps',round(time.time()-T,3),'vol',r.volume(),'pieces',len(r.decompose()))
L=trimesh.Trimesh(np.asarray(q.vert_properties)[:,:3],np.asarray(q.tri_verts).astype(int),process=False)
E=trimesh.Trimesh(d['ouvert_EXACTv'],d['ouvert_EXACTt'],process=False)
a=trimesh.proximity.closest_point(L,E.vertices)[1].max()
dist=trimesh.proximity.closest_point(E,L.vertices)[1]
print('Exact->lib',a,'lib->Exact',dist.max(),'surface', L.area-E.area, 'aire du bouchon', trimesh.triangles.area(v[fan.astype(int)]).sum())
