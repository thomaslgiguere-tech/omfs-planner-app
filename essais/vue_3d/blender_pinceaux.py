# Reference strokes made by Blender 5.2.2 itself, compared by `vue_3d --pinceaux <folder>`. Needs a window (a few seconds).
# TMPDIR=<folder> blender --factory-startup --no-window-focus --python blender_pinceaux.py -- <folder>
# TMPDIR matters: on quitting, Blender writes quit.blend there, over the "last session" of the user's own Blender.
import bpy, numpy as np, sys
assert bpy.app.version==(5,2,2), bpy.app.version
S=sys.argv[-1]
bpy.ops.object.select_all(action='SELECT'); bpy.ops.object.delete()
bpy.ops.mesh.primitive_uv_sphere_add(segments=512, ring_count=256, radius=30)
o=bpy.context.object
bpy.ops.object.modifier_add(type='TRIANGULATE'); bpy.ops.object.modifier_apply(modifier='Triangulate')
n=len(o.data.vertices); rng=np.random.default_rng(1)
v=np.empty(n*3,np.float32); o.data.vertices.foreach_get('co',v); v=v.reshape(-1,3); v*=1+0.004*rng.random((n,1),np.float32); o.data.vertices.foreach_set('co',v.ravel()); o.data.update()
t=np.empty(len(o.data.polygons)*3,np.int32); o.data.polygons.foreach_get('vertices',t)
v.astype('<f4').tofile(S+'/v.bin'); t.astype('<u4').tofile(S+'/t.bin')
win=bpy.context.window_manager.windows[0]
area=[a for a in win.screen.areas if a.type=='VIEW_3D'][0]; region=[r for r in area.regions if r.type=='WINDOW'][0]
sp=area.spaces[0]; r3=sp.region_3d
r3.view_perspective='ORTHO'; r3.view_rotation=(0.7071068,0.7071068,0,0); r3.view_location=(0,0,0); r3.view_distance=100
print('region',region.width,region.height)
def ovr(): return bpy.context.temp_override(window=win,area=area,region=region,space_data=sp,active_object=o,object=o)

from bpy_extras import view3d_utils
co0=v.ravel().copy()
def run():
    try: go()
    except Exception as e:
        import traceback; traceback.print_exc(); sys.stdout.flush()
    bpy.ops.wm.quit_blender()
def setmode(m):
    if o.mode!=m:
        with ovr(): bpy.ops.object.mode_set(mode=m)
def go():
    c=np.array([region.width/2,region.height/2])
    a=view3d_utils.region_2d_to_origin_3d(region,r3,c); b=view3d_utils.region_2d_to_origin_3d(region,r3,c+[100,0]); mm=(b-a).length/100
    np.array([mm],'<f4').tofile(S+'/mm.bin'); print('mm par px',mm,'ui',bpy.context.preferences.system.ui_scale, bpy.context.preferences.system.pixel_size)
    L=[('smooth1','Smooth','NORMAL',[(20,10)],None),('inflate1','Inflate/Deflate','NORMAL',[(20,10)],None),('deflate1','Inflate/Deflate','INVERT',[(20,10)],None),
       ('mask1','Mask','NORMAL',[(20,10)],None),('inflate_mask','Inflate/Deflate','NORMAL',[(20,10)],'half'),('smooth_mask','Smooth','NORMAL',[(20,10)],'half'),
       ('inflate_line','Inflate/Deflate','NORMAL',[(x,10) for x in range(-60,61,4)],None),('smooth_line','Smooth','NORMAL',[(x,10) for x in range(-60,61,4)],None),('mask_line','Mask','NORMAL',[(x,10) for x in range(-60,61,4)],None)]
    for name,brush,mode,pts,mk in L:
        setmode('OBJECT'); o.data.vertices.foreach_set('co',co0)
        at=o.data.attributes.get('.sculpt_mask') or o.data.attributes.new('.sculpt_mask','FLOAT','POINT')
        m=np.zeros(n,np.float32)
        if mk: m=np.clip(v[:,0]/10,0,1).astype(np.float32)
        at.data.foreach_set('value',m); o.data.update()
        setmode('SCULPT')
        with ovr():
            bpy.ops.brush.asset_activate(asset_library_type='ESSENTIALS',relative_asset_identifier=f'brushes/essentials_brushes-mesh_sculpt.blend/Brush/{brush}')
            br=bpy.context.tool_settings.sculpt.brush
            st=[dict(name='',location=(0,0,0),mouse=tuple(c+p),mouse_event=tuple(c+p),pressure=1.0,size=50,x_tilt=0,y_tilt=0,time=float(i)*0.01,is_start=i==0) for i,p in enumerate(pts)]
            r=bpy.ops.sculpt.brush_stroke('EXEC_DEFAULT',stroke=st,mode=mode,override_location=True)
        setmode('OBJECT')
        w=np.empty(n*3,np.float32); o.data.vertices.foreach_get('co',w); w.astype('<f4').tofile(f'{S}/{name}.co')
        at=o.data.attributes.get('.sculpt_mask'); q=np.zeros(n,np.float32)
        if at: at.data.foreach_get('value',q)
        q.astype('<f4').tofile(f'{S}/{name}.mask')
        d=np.linalg.norm((w-co0).reshape(-1,3),axis=1); print(name,r,'touches',(d>1e-6).sum(),'max',d.max(),'masque',(q!=m).sum(),q.max())
bpy.app.timers.register(run,first_interval=1.5)
