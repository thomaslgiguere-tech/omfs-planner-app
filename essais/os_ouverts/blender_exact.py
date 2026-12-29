# Reference: the same cut with Blender's Exact Boolean modifier, as osteotomy.py does. Blender 5.2.2 only.
# blender -b --factory-startup --python blender_exact.py -- <temp folder> <case>
import sys, time, bpy, numpy as np
assert bpy.app.version == (5, 2, 2), bpy.app.version
folder, case = sys.argv[sys.argv.index("--") + 1:]

def load(name):
    v = np.fromfile(f"{folder}/{case}_{name}.v").reshape(-1, 3)
    t = np.fromfile(f"{folder}/{case}_{name}.t", np.uint32).reshape(-1, 3)
    me = bpy.data.meshes.new(name)
    me.vertices.add(len(v)); me.vertices.foreach_set("co", v.astype(np.float32).ravel())
    me.loops.add(t.size); me.loops.foreach_set("vertex_index", t.astype(np.int32).ravel())
    me.polygons.add(len(t)); me.polygons.foreach_set("loop_start", np.arange(0, t.size, 3, dtype=np.int32))
    me.update(calc_edges=True)
    ob = bpy.data.objects.new(name, me); bpy.context.collection.objects.link(ob)
    return ob

a, b = load("A"), load("B")
mod = a.modifiers.new("cut", 'BOOLEAN'); mod.object = b; mod.operation = 'INTERSECT'; mod.solver = 'EXACT'
start = time.time()
me = bpy.data.meshes.new_from_object(a.evaluated_get(bpy.context.evaluated_depsgraph_get()))
seconds = time.time() - start
me.calc_loop_triangles()
v = np.empty(len(me.vertices) * 3); me.vertices.foreach_get("co", v)
t = np.empty(len(me.loop_triangles) * 3, np.int32); me.loop_triangles.foreach_get("vertices", t)
v.astype(np.float64).tofile(f"{folder}/{case}_E.v"); t.astype(np.uint32).tofile(f"{folder}/{case}_E.t")
print(f"EXACT {case}: {len(t) // 3} triangles, {seconds:.1f} s")
