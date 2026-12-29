import numpy as np, manifold3d as m, trimesh
d=np.load('in.npz')
def edges(t):
    e=np.sort(np.vstack([t[:,[0,1]],t[:,[1,2]],t[:,[2,0]]]),1); _,c=np.unique(e,axis=0,return_counts=True); return int((c!=2).sum())
for n in ('vis','coupe','union','coplanaire','ouvert'):
    op=str(d[n+'_op'])
    M,E=[trimesh.Trimesh(d[f'{n}_{s}v'],d[f'{n}_{s}t'],process=False) for s in ('MANIFOLD','EXACT')]
    print('==',n,'Blender MANIFOLD t',len(M.faces),'vol',round(M.volume,4),'ouvertes',edges(M.faces),'| EXACT t',len(E.faces),'vol',round(E.volume,4),'ouvertes',edges(E.faces), '| entree A vol',round(trimesh.Trimesh(d[n+'_Av'],d[n+'_At'],process=False).volume,4))
    for prec in (32,64):
        try:
            f=np.float32 if prec==32 else np.float64; C=m.Mesh if prec==32 else m.Mesh64; I=np.uint32 if prec==32 else np.uint64
            A,B=[m.Manifold(C(d[f'{n}_{k}v'].astype(f),d[f'{n}_{k}t'].astype(I))) for k in 'AB']
            r=(A-B if op=='DIFFERENCE' else A+B); q=r.to_mesh() if prec==32 else r.to_mesh64()
            L=trimesh.Trimesh(np.asarray(q.vert_properties)[:,:3],np.asarray(q.tri_verts).astype(int),process=False)
            a=trimesh.proximity.closest_point(L,M.vertices)[1].max(); b=trimesh.proximity.closest_point(M,L.vertices)[1].max()
            print(f'  lib{prec} t={len(L.faces)} vol={L.volume:.4f} ecart SURFACE max {max(a,b):.2e} mm')
        except Exception as e: print('  lib',prec,type(e).__name__,e)
