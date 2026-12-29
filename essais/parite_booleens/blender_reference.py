import bpy, bmesh, numpy as np, time, math, sys
from mathutils import Matrix, noise
out=sys.argv[-1]
def new(name,bm):
    me=bpy.data.meshes.new(name); bmesh.ops.triangulate(bm,faces=bm.faces); bm.to_mesh(me); o=bpy.data.objects.new(name,me); bpy.context.collection.objects.link(o); return o
def arr(me):
    me.calc_loop_triangles()
    v=np.empty(len(me.vertices)*3,np.float32); me.vertices.foreach_get('co',v)
    t=np.empty(len(me.loop_triangles)*3,np.int32); me.loop_triangles.foreach_get('vertices',t)
    return v.reshape(-1,3),t.reshape(-1,3)
def bone(sub):
    bm=bmesh.new(); bmesh.ops.create_icosphere(bm,subdivisions=sub,radius=30)
    for v in bm.verts: v.co*=1+0.12*noise.noise(v.co*0.08)
    return bm
def cyl():
    bm=bmesh.new(); bmesh.ops.create_cone(bm,cap_ends=True,segments=64,radius1=2,radius2=2,depth=90,matrix=Matrix.Rotation(0.4,4,'X')); return bm
def box():
    bm=bmesh.new(); bmesh.ops.create_cube(bm,size=1,matrix=Matrix.Translation((3,2,-31))@Matrix.Rotation(0.2,4,'Y')@Matrix.Diagonal((80,80,50,1))); return bm
def openbone():
    bm=bone(7); bm.faces.ensure_lookup_table(); bmesh.ops.delete(bm,geom=[bm.faces[1000]],context='FACES'); return bm
def coplanar():
    bm=bmesh.new(); bmesh.ops.create_cube(bm,size=1,matrix=Matrix.Translation((10,0,0))@Matrix.Diagonal((20,20,20,1))); return bm
def cube0():
    bm=bmesh.new(); bmesh.ops.create_cube(bm,size=1,matrix=Matrix.Translation((-10,0,0))@Matrix.Diagonal((20,20,20,1))); return bm
cases={'vis':(bone(7),cyl(),'DIFFERENCE'),'coupe':(bone(7),box(),'DIFFERENCE'),'union':(bone(7),cyl(),'UNION'),'gros':(bone(9),cyl(),'DIFFERENCE'),'ouvert':(openbone(),cyl(),'DIFFERENCE'),'coplanaire':(cube0(),coplanar(),'UNION')}
d={}
for n,(a,b,op) in cases.items():
    A=new(n+'A',a);B=new(n+'B',b); d[n+'_op']=op
    d[n+'_Av'],d[n+'_At']=arr(A.data); d[n+'_Bv'],d[n+'_Bt']=arr(B.data)
    for s in ('MANIFOLD','EXACT'):
        if n=='gros' and s=='EXACT': continue
        m=A.modifiers.new('b','BOOLEAN'); m.operation=op;m.object=B;m.solver=s
        t=time.time(); e=A.evaluated_get(bpy.context.evaluated_depsgraph_get()).data; dt=time.time()-t
        d[f'{n}_{s}v'],d[f'{n}_{s}t']=arr(e); d[f'{n}_{s}dt']=dt; A.modifiers.clear()
np.savez(out,**d); print('version',bpy.app.version_string)
